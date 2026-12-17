//! "Copy details" with the real program (H15): a helper with its tray icon
//! is sent the menu's command, and the text is read back from the Windows
//! clipboard. The clipboard's own text is put back afterwards.
#![allow(unsafe_code)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{GlobalFree, HANDLE, HWND};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetWindowThreadProcessId, PostMessageW, WM_COMMAND,
};

const EXE: &str = env!("CARGO_BIN_EXE_offcut-helper");
const CF_UNICODETEXT: u32 = 13;
/// The tray menu's "Copy details" (`tray.rs`, `ID_COPY`).
const ID_COPY: usize = 2;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn open_clipboard() -> bool {
    for _ in 0..50 {
        // SAFETY: no owner window; closed by the caller.
        if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

/// The clipboard's text, if it holds text.
fn clipboard_text() -> Option<String> {
    if !open_clipboard() {
        return None;
    }
    // SAFETY: the clipboard is open and closed once here. The handle is
    // Windows' own; its memory is a NUL-terminated UTF-16 string while locked.
    unsafe {
        let handle = GetClipboardData(CF_UNICODETEXT);
        let mut out = None;
        if !handle.is_null() {
            let p = GlobalLock(handle).cast::<u16>();
            if !p.is_null() {
                let mut len = 0;
                while *p.add(len) != 0 {
                    len += 1;
                }
                out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, len)));
                GlobalUnlock(handle);
            }
        }
        CloseClipboard();
        out
    }
}

fn set_clipboard_text(text: &str) {
    let w = wide(text);
    if !open_clipboard() {
        return;
    }
    // SAFETY: as `clipboard.rs` in the program: the memory is ours until
    // SetClipboardData takes it.
    unsafe {
        EmptyClipboard();
        let mem = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
        if !mem.is_null() {
            let to = GlobalLock(mem).cast::<u16>();
            if !to.is_null() {
                std::ptr::copy_nonoverlapping(w.as_ptr(), to, w.len());
                GlobalUnlock(mem);
                if SetClipboardData(CF_UNICODETEXT, mem as HANDLE).is_null() {
                    GlobalFree(mem);
                }
            }
        }
        CloseClipboard();
    }
}

/// The hidden tray window of the process `pid`.
fn tray_window(pid: u32) -> Option<HWND> {
    let class = wide("OffcutHelperTray");
    let mut after: HWND = std::ptr::null_mut();
    loop {
        // SAFETY: `class` is NUL-terminated; a null parent walks the
        // top-level windows, starting after `after`.
        let hwnd = unsafe {
            FindWindowExW(
                std::ptr::null_mut(),
                after,
                class.as_ptr(),
                std::ptr::null(),
            )
        };
        if hwnd.is_null() {
            return None;
        }
        let mut owner = 0u32;
        // SAFETY: `hwnd` came from FindWindowExW; `owner` is a live out value.
        unsafe { GetWindowThreadProcessId(hwnd, &mut owner) };
        if owner == pid {
            return Some(hwnd);
        }
        after = hwnd;
    }
}

fn call(port: u16, method: &str, path: &str, body: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap_or_else(|e| panic!("{e}"));
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://localhost:5173\r\n\
         X-Offcut-Helper: 1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes())
        .unwrap_or_else(|e| panic!("{e}"));
    let mut answer = String::new();
    let _ = s.read_to_string(&mut answer);
    let status = answer
        .split(' ')
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    (status, answer)
}

#[test]
fn copy_details_puts_the_versions_and_last_errors_on_the_clipboard() {
    let name = format!("OffcutHelperTest-details-{}", std::process::id());
    let mut child = Command::new(EXE)
        .args(["--fake", "--port", "0", "--instance", &name])
        .args(["--idle-seconds", "120"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap_or_else(|e| panic!("spawn: {e}"));
    let out = child.stdout.take().unwrap_or_else(|| panic!("no stdout"));
    let mut line = String::new();
    let _ = BufReader::new(out).read_line(&mut line);
    let port: u16 = line
        .trim()
        .rsplit(':')
        .next()
        .and_then(|p| p.parse().ok())
        .unwrap_or_else(|| panic!("no port in {line:?}"));

    let began = Instant::now();
    let mut window = None;
    while window.is_none() && began.elapsed() < Duration::from_secs(15) {
        window = tray_window(child.id());
        std::thread::sleep(Duration::from_millis(100));
    }
    let quit = |child: &mut std::process::Child| {
        let _ = Command::new(EXE)
            .args(["--quit", "--instance", &name])
            .status();
        let _ = child.wait();
    };
    let Some(window) = window else {
        quit(&mut child);
        // A build machine without a desktop has no tray; a person's PC has.
        assert!(std::env::var_os("CI").is_some(), "no tray window");
        return;
    };

    // Two refused probes, so there are errors to show.
    let private = r#"{"url":"https://youtu.be/FAKEprivat1"}"#;
    assert_eq!(call(port, "POST", "/v1/probe", private).0, 422);
    let broken = r#"{"url":"https://youtu.be/FAKEbroken1"}"#;
    assert_eq!(call(port, "POST", "/v1/probe", broken).0, 502);

    let before = clipboard_text();
    set_clipboard_text("not the details");
    // SAFETY: a plain message to the helper's own window.
    unsafe { PostMessageW(window, WM_COMMAND, ID_COPY, 0) };
    let began = Instant::now();
    let mut text = String::new();
    while began.elapsed() < Duration::from_secs(10) {
        text = clipboard_text().unwrap_or_default();
        if text.starts_with("Offcut Helper ") {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    // The person's own text goes back before anything can fail.
    if let Some(theirs) = &before {
        set_clipboard_text(theirs);
    }
    quit(&mut child);

    let version = env!("CARGO_PKG_VERSION");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines.first().copied(),
        Some(format!("Offcut Helper {version} (fake build), port {port}").as_str()),
        "{text}"
    );
    assert!(
        lines[1].starts_with("Windows 1") && lines[1].contains("(build "),
        "{text}"
    );
    assert!(lines[2].starts_with("Tools: yt-dlp "), "{text}");
    assert_eq!(lines[3], "Update: not in this build", "{text}");
    assert!(
        lines[4].starts_with("Free disk space: ") && lines[4].ends_with(" GB"),
        "{text}"
    );
    assert_eq!(lines[5], "Downloading now: no", "{text}");
    assert_eq!(lines[6], "Last errors (UTC, newest first):", "{text}");
    assert!(lines[7].ends_with("  probe  extract_failed"), "{text}");
    assert!(lines[8].ends_with("  probe  private"), "{text}");
    assert_eq!(lines.len(), 9, "{text}");
    // Nothing of what was asked for.
    for secret in ["FAKE", "youtu", "http", "://"] {
        assert!(!text.contains(secret), "{secret} in:\n{text}");
    }
}
