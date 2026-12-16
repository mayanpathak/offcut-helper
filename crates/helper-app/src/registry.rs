//! The developer switch for the start link (plan H5). The installer (H13)
//! registers `offcut-helper://` for the user; until then `--register-link`
//! writes the same keys under `HKEY_CURRENT_USER\Software\Classes`, and
//! `--unregister-link` removes them. The helper never registers at start.
#![allow(unsafe_code)]

use std::path::Path;

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW,
};

/// The link's key name: the scheme itself.
pub const DEFAULT_KEY: &str = "offcut-helper";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn check(code: u32) -> std::io::Result<()> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(std::io::Error::from_raw_os_error(code as i32))
    }
}

fn set(path: &str, name: Option<&str>, value: &str) -> std::io::Result<()> {
    let path_w = wide(path);
    let mut key: HKEY = std::ptr::null_mut();
    // SAFETY: `path_w` is NUL-terminated; `key` is a live out pointer; the
    // class, security attributes and disposition may be null.
    check(unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            path_w.as_ptr(),
            0,
            std::ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            std::ptr::null(),
            &mut key,
            std::ptr::null_mut(),
        )
    })?;
    let name_w = name.map(wide);
    let value_w = wide(value);
    let bytes = (value_w.len() * 2) as u32;
    // SAFETY: `key` is open; the name is NUL-terminated or null (the default
    // value); the data is a NUL-terminated UTF-16 string of `bytes` bytes.
    let set = unsafe {
        RegSetValueExW(
            key,
            name_w.as_ref().map_or(std::ptr::null(), |n| n.as_ptr()),
            0,
            REG_SZ,
            value_w.as_ptr().cast(),
            bytes,
        )
    };
    // SAFETY: `key` is open and closed once.
    unsafe { RegCloseKey(key) };
    check(set)
}

/// Registers `<key>://` to start `exe` with the link as its one argument.
pub fn register(key: &str, exe: &Path) -> std::io::Result<()> {
    let base = format!("Software\\Classes\\{key}");
    set(&base, None, "URL:Offcut Helper")?;
    set(&base, Some("URL Protocol"), "")?;
    let command = format!("\"{}\" \"%1\"", exe.display());
    set(&format!("{base}\\shell\\open\\command"), None, &command)
}

/// Removes what [`register`] wrote. Removing a key that is not there is fine.
pub fn unregister(key: &str) -> std::io::Result<()> {
    let base = wide(&format!("Software\\Classes\\{key}"));
    // SAFETY: `base` is NUL-terminated and outlives the call.
    let code = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, base.as_ptr()) };
    if code == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    check(code)
}
