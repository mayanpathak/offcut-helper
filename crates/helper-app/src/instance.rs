//! One helper per Windows session (plan D-4): a named mutex. A second copy,
//! started by the link while the first runs, simply exits: the page finds
//! the first one on its port.
#![allow(unsafe_code)]

use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows_sys::Win32::System::Threading::CreateMutexW;

/// The lock's name. `Local\` keeps it to this user's session.
pub const DEFAULT_NAME: &str = "OffcutHelper-v1";

/// How long a second copy waits for a first copy that is just quitting
/// (idle or "Quit") before it gives way.
pub const WAIT_FOR_QUITTING: Duration = Duration::from_secs(2);

/// Held for the helper's whole life; Windows frees it when the process ends.
#[derive(Debug)]
pub struct Instance {
    handle: HANDLE,
}

// SAFETY: a mutex handle is a process-wide kernel handle; nothing here
// depends on the thread that opened it.
unsafe impl Send for Instance {}

impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: `handle` came from CreateMutexW and is closed once, here.
        unsafe { CloseHandle(self.handle) };
    }
}

pub enum Claim {
    /// This copy is the only one.
    First(Instance),
    /// Another copy holds the lock.
    Taken,
}

fn try_claim(name: &str) -> std::io::Result<Claim> {
    let wide: Vec<u16> = format!("Local\\{name}")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `wide` is NUL-terminated and outlives the call; null security
    // attributes are allowed; the mutex is created unowned.
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, wide.as_ptr()) };
    // SAFETY: read straight after the call, on the same thread.
    let last = unsafe { GetLastError() };
    if handle.is_null() {
        return Err(std::io::Error::from_raw_os_error(last as i32));
    }
    let instance = Instance { handle };
    if last == ERROR_ALREADY_EXISTS {
        drop(instance);
        return Ok(Claim::Taken);
    }
    Ok(Claim::First(instance))
}

/// Claims the lock, waiting up to `wait` for a copy that is on its way out:
/// [`WAIT_FOR_QUITTING`] as a rule; the new copy after an update waits
/// longer for the old one.
pub fn claim_within(name: &str, wait: Duration) -> std::io::Result<Claim> {
    let until = Instant::now() + wait;
    loop {
        match try_claim(name)? {
            Claim::Taken if Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(200));
            }
            other => return Ok(other),
        }
    }
}
