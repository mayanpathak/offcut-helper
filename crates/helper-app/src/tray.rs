//! The tray icon (plan §5: Windows 11 hides it by default, so the page shows
//! all status). A hidden window owns it; its plain-text menu, reachable by
//! mouse or keyboard, shows the version and port and offers "Copy details"
//! (`details.rs`: versions and last error codes for a support message, no
//! links or titles) and "Quit". If the tray cannot be made, the helper
//! runs without it.
#![allow(unsafe_code)]

use std::cell::RefCell;

use helper_core::log::{self, Field};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_SETVERSION, NIN_SELECT,
    NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    GetSystemMetrics, HICON, LR_DEFAULTCOLOR, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG,
    PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SM_CXSMICON,
    SetForegroundWindow, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP, WM_CLOSE,
    WM_COMMAND, WM_CONTEXTMENU, WM_DESTROY, WM_NULL, WM_RBUTTONUP, WNDCLASSW,
};

const ICON_16: &[u8] = include_bytes!("../assets/icon-16.png");
const ICON_32: &[u8] = include_bytes!("../assets/icon-32.png");

/// The icon's messages come to the window as this.
const WM_TRAY: u32 = WM_APP + 1;
/// The keyboard's "select" on the icon (`NIN_SELECT | NINF_KEY`).
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
const ID_QUIT: usize = 1;
/// "Copy details". Tests send the window this command.
pub const ID_COPY: usize = 2;
const ICON_ID: u32 = 1;
/// The hidden window's class name.
pub const WINDOW_CLASS: &str = "OffcutHelperTray";

struct State {
    icon: HICON,
    status: String,
    /// Makes the text for "Copy details", when asked.
    details: Box<dyn Fn() -> String>,
    /// Explorer's "TaskbarCreated": the icon is added again after a restart.
    taskbar_created: u32,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Lets another thread ask the tray's thread to quit.
#[derive(Debug, Clone, Copy)]
pub struct QuitHandle(isize);

impl QuitHandle {
    /// Removes the icon and ends [`run`]'s loop.
    pub fn quit(self) {
        // SAFETY: posting to a window that is gone simply fails.
        unsafe { PostMessageW(self.0 as HWND, WM_CLOSE, 0, 0) };
    }
}

fn notify_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        ..Default::default()
    };
    data.uCallbackMessage = WM_TRAY;
    data
}

fn add_icon(hwnd: HWND, icon: HICON) -> bool {
    let mut data = notify_data(hwnd);
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
    data.hIcon = icon;
    for (slot, c) in data.szTip.iter_mut().zip("Offcut Helper".encode_utf16()) {
        *slot = c;
    }
    // SAFETY: `data` is a fully initialised NOTIFYICONDATAW of its own size.
    if unsafe { Shell_NotifyIconW(NIM_ADD, &data) } == 0 {
        return false;
    }
    data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    // SAFETY: as above.
    unsafe { Shell_NotifyIconW(NIM_SETVERSION, &data) };
    true
}

fn remove_icon(hwnd: HWND) {
    let data = notify_data(hwnd);
    // SAFETY: as in `add_icon`; removing an icon that is gone fails harmlessly.
    unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
}

fn load_icon() -> HICON {
    // SAFETY: a plain query.
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
    let png = if size >= 24 { ICON_32 } else { ICON_16 };
    // SAFETY: `png` is a whole PNG image, which Windows reads as icon bits
    // (format version 3); the length passed is its own.
    unsafe {
        CreateIconFromResourceEx(
            png.as_ptr(),
            png.len() as u32,
            1,
            0x0003_0000,
            size,
            size,
            LR_DEFAULTCOLOR,
        )
    }
}

fn show_menu(hwnd: HWND, anchor: Option<POINT>) {
    let status = STATE.with(|s| s.borrow().as_ref().map(|s| s.status.clone()));
    let status = wide(&status.unwrap_or_default());
    let copy = wide("&Copy details");
    let quit = wide("&Quit Offcut Helper");
    let mut at = anchor.unwrap_or(POINT { x: 0, y: 0 });
    if anchor.is_none() {
        // SAFETY: `at` is a live POINT.
        unsafe { GetCursorPos(&mut at) };
    }
    // SAFETY: the menu is made, shown and destroyed here; every string is
    // NUL-terminated and outlives the calls. SetForegroundWindow and the
    // WM_NULL after are what Windows asks for so the menu closes properly.
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, status.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(menu, MF_STRING, ID_COPY, copy.as_ptr());
        AppendMenuW(menu, MF_STRING, ID_QUIT, quit.as_ptr());
        SetForegroundWindow(hwnd);
        TrackPopupMenu(menu, TPM_RIGHTBUTTON, at.x, at.y, 0, hwnd, std::ptr::null());
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TRAY => {
            let event = (lp as u32) & 0xFFFF;
            if matches!(
                event,
                WM_CONTEXTMENU | WM_RBUTTONUP | NIN_SELECT | NIN_KEYSELECT
            ) {
                // Version 4 gives the anchor in `wp`: x low, y high.
                let anchor = POINT {
                    x: (wp & 0xFFFF) as u16 as i16 as i32,
                    y: ((wp >> 16) & 0xFFFF) as u16 as i16 as i32,
                };
                show_menu(hwnd, (anchor.x != 0 || anchor.y != 0).then_some(anchor));
            }
            0
        }
        WM_COMMAND if (wp & 0xFFFF) == ID_COPY => {
            let text = STATE.with(|s| s.borrow().as_ref().map(|s| (s.details)()));
            let copied = text.is_some_and(|t| crate::clipboard::set_text(hwnd, &t));
            log::event("details_copied", &[("ok", Field::Num(copied.into()))]);
            0
        }
        WM_COMMAND if (wp & 0xFFFF) == ID_QUIT => {
            log::event("quit", &[("why", Field::Word("menu"))]);
            // SAFETY: posting to our own window.
            unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) };
            0
        }
        WM_CLOSE => {
            remove_icon(hwnd);
            // SAFETY: our own window, destroyed once.
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_DESTROY => {
            // SAFETY: ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => {
            let again = STATE.with(|s| {
                s.borrow()
                    .as_ref()
                    .filter(|s| s.taskbar_created != 0 && s.taskbar_created == msg)
                    .map(|s| s.icon)
            });
            if let Some(icon) = again {
                add_icon(hwnd, icon);
                return 0;
            }
            // SAFETY: the default handling for every other message.
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
    }
}

/// Makes the window and the icon on this thread. `status` is the menu's
/// first, greyed line; `details` makes the text "Copy details" copies.
/// `None` when Windows refuses either.
pub fn start(status: String, details: Box<dyn Fn() -> String>) -> Option<QuitHandle> {
    let class = wide(WINDOW_CLASS);
    let title = wide("Offcut Helper");
    let taskbar = wide("TaskbarCreated");
    // SAFETY: every string is NUL-terminated and lives to the end of this
    // function (Windows copies the class name); the window is never shown.
    let hwnd = unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return None;
        }
        CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        )
    };
    if hwnd.is_null() {
        return None;
    }
    let icon = load_icon();
    // SAFETY: `taskbar` is NUL-terminated.
    let taskbar_created = unsafe { RegisterWindowMessageW(taskbar.as_ptr()) };
    if icon.is_null() || !add_icon(hwnd, icon) {
        // SAFETY: our own window and icon, released once.
        unsafe {
            if !icon.is_null() {
                DestroyIcon(icon);
            }
            DestroyWindow(hwnd);
        }
        return None;
    }
    STATE.with(|s| {
        *s.borrow_mut() = Some(State {
            icon,
            status,
            details,
            taskbar_created,
        })
    });
    Some(QuitHandle(hwnd as isize))
}

/// Runs the window's messages until the tray quits.
pub fn run() {
    let mut msg = MSG::default();
    // SAFETY: `msg` is a live MSG; a null window takes all of this thread's
    // messages; GetMessageW returns 0 on WM_QUIT and -1 on error.
    unsafe {
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    STATE.with(|s| {
        if let Some(state) = s.borrow_mut().take() {
            // SAFETY: the icon is ours and no longer shown.
            unsafe { DestroyIcon(state.icon) };
        }
    });
}
