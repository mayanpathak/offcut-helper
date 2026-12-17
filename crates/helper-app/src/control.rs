//! Asking a running helper to quit (plan H13).
//!
//! The setup program must close a running helper before it replaces the
//! files, and must never do so during a download; the uninstaller must close
//! it whatever it is doing. Both run the installed helper with a switch:
//!
//! - `--quit-if-idle`: the running copy quits unless it is busy (a job, an
//!   open progress stream or a file waiting to be collected). Exit code 0:
//!   it quit, or none was running. 3: it is busy and stays.
//! - `--quit`: the running copy cancels its job and quits. Exit code 0.
//!
//! Either ends with 4 when the running copy does not answer in time.
//!
//! The two copies talk through three named Windows events in this user's
//! session, next to the single-instance lock. No page can reach them: the
//! browser can only start the helper with the exact start link (`args.rs`).
#![allow(unsafe_code)]

use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, INFINITE, OpenEventW, OpenMutexW, ResetEvent, SetEvent,
    WaitForMultipleObjects, WaitForSingleObject,
};

/// Exit code: the running copy is busy and was left alone.
pub const EXIT_BUSY: u8 = 3;
/// Exit code: the running copy did not answer in time.
pub const EXIT_NO_ANSWER: u8 = 4;

/// How long the asking copy waits for the running one.
pub const ANSWER_LIMIT: Duration = Duration::from_secs(20);

// Access rights (winnt.h): signal or reset an event; wait on a handle.
const EVENT_MODIFY_STATE: u32 = 0x0002;
const SYNCHRONIZE: u32 = 0x0010_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// Quit unless busy (`--quit-if-idle`).
    IfIdle,
    /// Cancel and quit (`--quit`).
    Now,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// No copy was running.
    NotRunning,
    /// The running copy has quit.
    Quit,
    /// The running copy is busy and stays (only for [`Ask::IfIdle`]).
    Busy,
    /// The running copy did not answer in time.
    Silent,
}

fn wide(name: &str, tail: &str) -> Vec<u16> {
    format!("Local\\{name}{tail}")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect()
}

/// A kernel handle, closed when dropped.
#[derive(Debug)]
struct Handle(HANDLE);

// SAFETY: event and mutex handles are process-wide kernel handles; nothing
// here depends on the thread that opened them.
unsafe impl Send for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from a Create or Open call and is closed once.
        unsafe { CloseHandle(self.0) };
    }
}

fn create_event(name: &str, tail: &str) -> std::io::Result<Handle> {
    let w = wide(name, tail);
    // SAFETY: `w` is NUL-terminated and outlives the call; null security
    // attributes are allowed; an auto-reset event, not signalled.
    let h = unsafe { CreateEventW(std::ptr::null(), 0, 0, w.as_ptr()) };
    if h.is_null() {
        return Err(std::io::Error::last_os_error());
    }
    Ok(Handle(h))
}

fn open_event(name: &str, tail: &str) -> Option<Handle> {
    let w = wide(name, tail);
    // SAFETY: `w` is NUL-terminated and outlives the call.
    let h = unsafe { OpenEventW(EVENT_MODIFY_STATE | SYNCHRONIZE, 0, w.as_ptr()) };
    (!h.is_null()).then_some(Handle(h))
}

fn copy_is_running(name: &str) -> bool {
    let w = wide(name, "");
    // SAFETY: `w` is NUL-terminated and outlives the call.
    let h = unsafe { OpenMutexW(SYNCHRONIZE, 0, w.as_ptr()) };
    if h.is_null() {
        return false;
    }
    drop(Handle(h));
    true
}

/// Ties every program the helper starts (yt-dlp, Deno under it, ffmpeg) to
/// the helper's own life: Windows ends them when the helper ends, whether it
/// quits, is closed by the uninstaller or crashes. So no tool keeps running,
/// or keeps a file open, after the helper is gone. A program started with
/// the "break away" flag (the helper's own restart after an update) is left
/// out. Returns false if Windows refuses; the helper then works as before.
pub fn tie_children_to_this_process() -> bool {
    // SAFETY: plain calls on a job object made here. `info` is a plain data
    // structure for which all zeroes is valid, and it outlives the call that
    // reads it. On success the job's handle is kept open on purpose for the
    // process's whole life: its closing, when the process ends, is what
    // ends the tools.
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return false;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK;
        let size = std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
        let ok = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&info).cast(),
            size,
        ) != 0
            && AssignProcessToJobObject(job, GetCurrentProcess()) != 0;
        if !ok {
            CloseHandle(job);
        }
        ok
    }
}

/// The running copy's side: the events it listens on.
#[derive(Debug)]
pub struct Listener {
    if_idle: Handle,
    now: Handle,
    busy: Handle,
}

impl Listener {
    /// `name` is the single-instance lock's name.
    pub fn open(name: &str) -> std::io::Result<Self> {
        Ok(Self {
            if_idle: create_event(name, "-quit-if-idle")?,
            now: create_event(name, "-quit-now")?,
            busy: create_event(name, "-busy")?,
        })
    }

    /// Blocks until another copy asks. `None` if waiting itself fails.
    pub fn wait(&self) -> Option<Ask> {
        let handles = [self.now.0, self.if_idle.0];
        // SAFETY: both handles are open events owned by `self`.
        let got = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
        match got.wrapping_sub(WAIT_OBJECT_0) {
            0 => Some(Ask::Now),
            1 => Some(Ask::IfIdle),
            _ => None,
        }
    }

    /// Answers a polite ask: busy, staying.
    pub fn say_busy(&self) {
        // SAFETY: an open event owned by `self`.
        unsafe { SetEvent(self.busy.0) };
    }
}

/// The asking copy's side: asks the copy holding `name`, then waits up to
/// `limit` for it to quit or to say it is busy. A copy that is just starting
/// holds the lock before its events exist: the ask is sent once they do.
pub fn ask(name: &str, what: Ask, limit: Duration) -> Answer {
    let tail = match what {
        Ask::IfIdle => "-quit-if-idle",
        Ask::Now => "-quit-now",
    };
    let until = Instant::now() + limit;
    let mut seen = false;
    let mut asked: Option<Handle> = None;
    loop {
        if !copy_is_running(name) {
            return if seen {
                Answer::Quit
            } else {
                Answer::NotRunning
            };
        }
        seen = true;
        if asked.is_none()
            && let (Some(event), Some(busy)) = (open_event(name, tail), open_event(name, "-busy"))
        {
            // SAFETY: both are open events.
            unsafe {
                ResetEvent(busy.0);
                SetEvent(event.0);
            }
            asked = Some(busy);
        }
        if Instant::now() >= until {
            return Answer::Silent;
        }
        match &asked {
            Some(busy) => {
                // SAFETY: an open event.
                if unsafe { WaitForSingleObject(busy.0, 100) } == WAIT_OBJECT_0 {
                    return Answer::Busy;
                }
            }
            None => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}
