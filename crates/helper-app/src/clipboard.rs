//! Text onto the clipboard, for the tray's "Copy details" (H15).
#![allow(unsafe_code)]

use std::time::Duration;

use windows_sys::Win32::Foundation::{GlobalFree, HANDLE, HWND};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};

/// Windows' clipboard format for UTF-16 text.
pub const CF_UNICODETEXT: u32 = 13;

/// Puts `text` on the clipboard in the name of the window `owner`. False
/// when Windows refuses (another program holds the clipboard for too long).
pub fn set_text(owner: HWND, text: &str) -> bool {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    // Another program may hold the clipboard for a moment: a few tries.
    let mut open = false;
    for _ in 0..10 {
        // SAFETY: `owner` is a window of this thread, or null.
        if unsafe { OpenClipboard(owner) } != 0 {
            open = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    if !open {
        return false;
    }
    // SAFETY: the clipboard is open and is closed once, below. The memory
    // is allocated for exactly `wide`'s bytes and filled while locked; once
    // SetClipboardData succeeds Windows owns it, otherwise it is freed here.
    unsafe {
        EmptyClipboard();
        let mem = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
        let mut ok = false;
        if !mem.is_null() {
            let to = GlobalLock(mem).cast::<u16>();
            if !to.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), to, wide.len());
                GlobalUnlock(mem);
                ok = !SetClipboardData(CF_UNICODETEXT, mem as HANDLE).is_null();
            }
            if !ok {
                GlobalFree(mem);
            }
        }
        CloseClipboard();
        ok
    }
}
