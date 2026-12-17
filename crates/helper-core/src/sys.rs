//! The Windows calls the helper needs: random bytes, free disk space,
//! SHA-256, and keeping the computer awake while a job downloads. With `net.rs`, the only `unsafe` code in `helper-core`.
#![allow(unsafe_code)]

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_HASH_HANDLE, BCRYPT_SHA256_ALG_HANDLE, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
    BCryptCreateHash, BCryptDestroyHash, BCryptFinishHash, BCryptGenRandom, BCryptHashData,
};
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows_sys::Win32::System::Power::{
    ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
};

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

/// Keeps Windows from sleeping when idle while it lives, on the thread that
/// made it (the founder's choice, 2026-12-17). Closing the lid or choosing
/// Sleep still sleeps; the job then resumes (contract §7).
#[derive(Debug)]
pub struct KeepAwake {
    /// The call's answer: the state before, or 0 if it failed.
    pub before: u32,
}

impl KeepAwake {
    pub fn new() -> Self {
        // SAFETY: plain flags; no pointers.
        let before = unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
        Self { before }
    }
}

impl Default for KeepAwake {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        // SAFETY: plain flags; clears this thread's request.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    }
}

/// A SHA-256 being computed, by Windows' own CNG.
#[derive(Debug)]
pub struct Sha256 {
    handle: BCRYPT_HASH_HANDLE,
}

fn status(what: &str, s: i32) -> std::io::Result<()> {
    if s < 0 {
        Err(std::io::Error::other(format!("{what} failed: {s:#x}")))
    } else {
        Ok(())
    }
}

impl Sha256 {
    pub fn new() -> std::io::Result<Self> {
        let mut handle: BCRYPT_HASH_HANDLE = std::ptr::null_mut();
        // SAFETY: the SHA-256 pseudo-handle needs no provider; the hash object
        // is allocated by CNG (null buffer, length 0); no secret.
        let s = unsafe {
            BCryptCreateHash(
                BCRYPT_SHA256_ALG_HANDLE,
                &mut handle,
                std::ptr::null_mut(),
                0,
                std::ptr::null(),
                0,
                0,
            )
        };
        status("BCryptCreateHash", s)?;
        Ok(Self { handle })
    }

    pub fn update(&mut self, data: &[u8]) -> std::io::Result<()> {
        for piece in data.chunks(u32::MAX as usize) {
            // SAFETY: live hash handle; `piece` is readable for its length.
            let s = unsafe { BCryptHashData(self.handle, piece.as_ptr(), piece.len() as u32, 0) };
            status("BCryptHashData", s)?;
        }
        Ok(())
    }

    /// The digest as 64 lowercase hex characters.
    pub fn finish(self) -> std::io::Result<String> {
        let mut out = [0u8; 32];
        // SAFETY: live hash handle; `out` is exactly SHA-256's 32 bytes.
        let s = unsafe { BCryptFinishHash(self.handle, out.as_mut_ptr(), out.len() as u32, 0) };
        status("BCryptFinishHash", s)?;
        Ok(out.iter().map(|b| format!("{b:02x}")).collect())
    }
}

impl Drop for Sha256 {
    fn drop(&mut self) {
        // SAFETY: the handle came from BCryptCreateHash and is freed once.
        unsafe { BCryptDestroyHash(self.handle) };
    }
}

/// The SHA-256 of a file, read in 1 MB pieces.
pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new()?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            return h.finish();
        }
        h.update(&buf[..n])?;
    }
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
    fn keeping_awake_is_asked_and_let_go() {
        let first = KeepAwake::new();
        // Windows answers with the previous state; 0 means the call failed.
        assert_ne!(first.before, 0);
        let second = KeepAwake::new();
        assert_ne!(second.before & ES_SYSTEM_REQUIRED, 0);
        drop(second);
        drop(first);
        let after = KeepAwake::new();
        assert_eq!(after.before & ES_SYSTEM_REQUIRED, 0);
    }

    #[test]
    fn sha256_matches_the_known_digests() {
        let digest = |parts: &[&[u8]]| {
            let mut h = Sha256::new().unwrap_or_else(|e| panic!("{e}"));
            for p in parts {
                assert!(h.update(p).is_ok());
            }
            h.finish().unwrap_or_default()
        };
        assert_eq!(
            digest(&[]),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            digest(&[b"ab", b"c"]),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let file = std::env::temp_dir().join(format!("sha-{}.bin", std::process::id()));
        assert!(std::fs::write(&file, b"abc").is_ok());
        assert_eq!(sha256_file(&file).ok(), Some(digest(&[b"abc"])));
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn free_bytes_of_a_missing_path_is_an_error() {
        assert!(free_bytes(Path::new("Q:\\no\\such\\folder")).is_err());
    }
}
