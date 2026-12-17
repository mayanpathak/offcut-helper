//! The developer switch for the start link (plan H5). The installer (H13)
//! registers `offcut-helper://` for the user; until then `--register-link`
//! writes the same keys under `HKEY_CURRENT_USER\Software\Classes`, and
//! `--unregister-link` removes them. The helper never registers at start.
//!
//! Also the version Windows shows under "Installed apps" (H14): the setup
//! program wrote it, and a helper that updated itself corrects it.
#![allow(unsafe_code)]

use std::path::Path;

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegOpenKeyExW, RegSetValueExW,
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
    set_in(key, name, value)
}

/// Writes one text value into an open key, and closes the key.
fn set_in(key: HKEY, name: Option<&str>, value: &str) -> std::io::Result<()> {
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

/// The setup program's entry under "Installed apps" (its `AppId`, `_is1`
/// added by Inno Setup).
pub const INSTALLED_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{1DAFEA6C-F422-4C80-890A-2B7C9175397E}_is1";

/// Sets the version shown under "Installed apps" to this helper's, after it
/// updated itself. Only where the setup program made the entry: a key that
/// is not there is never created (that would list a program nobody installed).
pub fn note_version(path: &str, version: &str) -> std::io::Result<bool> {
    let path_w = wide(path);
    let open = || -> std::io::Result<Option<HKEY>> {
        let mut key: HKEY = std::ptr::null_mut();
        // SAFETY: `path_w` is NUL-terminated and outlives the call; `key` is
        // a live out pointer.
        let code = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                path_w.as_ptr(),
                0,
                KEY_SET_VALUE,
                &mut key,
            )
        };
        if code == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        check(code).map(|()| Some(key))
    };
    // One open per value: `set_in` closes the key it is given.
    for (name, value) in [
        ("DisplayVersion", version.to_string()),
        ("DisplayName", format!("Offcut Helper {version}")),
    ] {
        let Some(key) = open()? else {
            return Ok(false);
        };
        set_in(key, Some(name), &value)?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    fn query(path: &str) -> (bool, String) {
        let out = Command::new("reg")
            .args(["query", &format!("HKCU\\{path}")])
            .output()
            .unwrap_or_else(|e| panic!("reg: {e}"));
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).to_string(),
        )
    }

    #[test]
    fn the_shown_version_is_corrected_only_where_setup_made_the_entry() {
        let path = format!("Software\\OffcutHelperTest-{}", std::process::id());
        // No entry: nothing is created.
        assert!(matches!(note_version(&path, "0.2.0"), Ok(false)));
        assert!(!query(&path).0);
        // An entry as the setup program leaves it.
        set(&path, Some("DisplayVersion"), "0.1.0").unwrap_or_else(|e| panic!("{e}"));
        assert!(matches!(note_version(&path, "0.2.0"), Ok(true)));
        let (found, text) = query(&path);
        let _ = Command::new("reg")
            .args(["delete", &format!("HKCU\\{path}"), "/f"])
            .output();
        assert!(found && text.contains("0.2.0") && text.contains("Offcut Helper 0.2.0"));
        assert!(!text.contains("0.1.0"));
    }
}
