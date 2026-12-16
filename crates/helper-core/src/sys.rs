//! The two Windows calls the helper needs: random bytes and free disk space.
//! The only `unsafe` code in the helper lives here.
#![allow(unsafe_code)]

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
};
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

/// 16 random bytes from Windows' system generator.
pub fn random_16() -> std::io::Result<[u8; 16]> {
    let mut buf = [0u8; 16];
    // SAFETY: `buf` is a live, writable buffer of exactly the length passed;
    // a null algorithm handle is allowed with BCRYPT_USE_SYSTEM_PREFERRED_RNG.
    let status = unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            buf.as_mut_ptr(),
            buf.len() as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status < 0 {
        return Err(std::io::Error::other(format!(
            "BCryptGenRandom failed: {status:#x}"
        )));
    }
    Ok(buf)
}

/// A new ID: 128 random bits as 32 lowercase hex characters (contract §2).
pub fn new_id() -> std::io::Result<String> {
    Ok(random_16()?.iter().map(|b| format!("{b:02x}")).collect())
}

/// Free bytes available to this user on the disk that holds `path`.
pub fn free_bytes(path: &Path) -> std::io::Result<u64> {
    let wide: Vec<u16> = OsStr::new(path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut available: u64 = 0;
    // SAFETY: `wide` is NUL-terminated and outlives the call; the one out
    // pointer is a live u64; the other two may be null.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(available)
}

/// The user's profile folder: where the browser's storage and the helper's
/// folder normally are (contract §4, `free_bytes`).
pub fn profile_dir() -> std::path::PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("LOCALAPPDATA"))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_32_hex_and_differ() {
        let a = new_id().unwrap_or_default();
        let b = new_id().unwrap_or_default();
        assert_eq!(a.len(), 32);
        assert!(
            a.bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        assert_ne!(a, b);
    }

    #[test]
    fn free_bytes_of_the_profile_disk_is_real() {
        let free = free_bytes(&profile_dir()).unwrap_or(0);
        assert!(free > 0);
    }

    #[test]
    fn free_bytes_of_a_missing_path_is_an_error() {
        assert!(free_bytes(Path::new("Q:\\no\\such\\folder")).is_err());
    }
}
