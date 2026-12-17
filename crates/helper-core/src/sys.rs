//! The Windows calls the helper needs: random bytes, free disk space,
//! SHA-256, keeping the computer awake while a job downloads, and a
//! listening socket no other program can share. With `net.rs`, the only `unsafe` code in `helper-core`.
#![allow(unsafe_code)]

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows_sys::Win32::Networking::WinSock::{
    AF_INET, IN_ADDR, IN_ADDR_0, INVALID_SOCKET, IPPROTO_TCP, SO_EXCLUSIVEADDRUSE, SOCK_STREAM,
    SOCKADDR_IN, SOCKET, SOCKET_ERROR, SOL_SOCKET, WSA_FLAG_NO_HANDLE_INHERIT, WSA_FLAG_OVERLAPPED,
    WSADATA, WSAGetLastError, WSASocketW, WSAStartup, bind, closesocket, listen, setsockopt,
};
use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_HASH_HANDLE, BCRYPT_KEY_HANDLE, BCRYPT_PAD_PKCS1, BCRYPT_PKCS1_PADDING_INFO,
    BCRYPT_RSA_ALG_HANDLE, BCRYPT_RSAPUBLIC_BLOB, BCRYPT_RSAPUBLIC_MAGIC, BCRYPT_SHA256_ALG_HANDLE,
    BCRYPT_SHA256_ALGORITHM, BCRYPT_SHA512_ALGORITHM, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
    BCryptCreateHash, BCryptDestroyHash, BCryptDestroyKey, BCryptFinishHash, BCryptGenRandom,
    BCryptHashData, BCryptImportKeyPair, BCryptVerifySignature,
};
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows_sys::Win32::System::Power::{
    ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
};

/// Random bytes from Windows' system generator.
pub fn random_bytes<const N: usize>() -> std::io::Result<[u8; N]> {
    let mut buf = [0u8; N];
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

/// 16 random bytes from Windows' system generator.
pub fn random_16() -> std::io::Result<[u8; 16]> {
    random_bytes()
}

/// A new ID: 128 random bits as 32 lowercase hex characters (contract §2).
pub fn new_id() -> std::io::Result<String> {
    Ok(random_16()?.iter().map(|b| format!("{b:02x}")).collect())
}

/// The hash a signature was made over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignedHash {
    Sha256,
    Sha512,
}

/// Checks an RSA signature (PKCS #1 v1.5) with Windows' own CNG: `digest`
/// is the hash of the signed bytes; the key is its modulus and public
/// exponent, big-endian as OpenPGP and X.509 write them. Any failure,
/// malformed input included, is `false`.
pub fn rsa_pkcs1_verify(
    modulus: &[u8],
    exponent: &[u8],
    hash: SignedHash,
    digest: &[u8],
    signature: &[u8],
) -> bool {
    let strip = |v: &[u8]| -> Vec<u8> { v.iter().copied().skip_while(|b| *b == 0).collect() };
    let (n, e, sig) = (strip(modulus), strip(exponent), strip(signature));
    if n.len() < 256 || n.len() > 1024 || e.is_empty() || e.len() > 8 || sig.len() > n.len() {
        // Under 2048 bits is not accepted at all.
        return false;
    }
    // The signature as wide as the modulus, zeroes in front.
    let mut padded = vec![0u8; n.len() - sig.len()];
    padded.extend_from_slice(&sig);
    // BCRYPT_RSAKEY_BLOB: six little-endian numbers, then exponent and modulus.
    let mut blob = Vec::with_capacity(24 + e.len() + n.len());
    for field in [
        BCRYPT_RSAPUBLIC_MAGIC,
        (n.len() * 8) as u32,
        e.len() as u32,
        n.len() as u32,
        0,
        0,
    ] {
        blob.extend_from_slice(&field.to_le_bytes());
    }
    blob.extend_from_slice(&e);
    blob.extend_from_slice(&n);

    let mut key: BCRYPT_KEY_HANDLE = std::ptr::null_mut();
    // SAFETY: the RSA pseudo-handle needs no provider; `blob` is a whole
    // public-key blob of the length passed; `key` is a live out pointer.
    let imported = unsafe {
        BCryptImportKeyPair(
            BCRYPT_RSA_ALG_HANDLE,
            std::ptr::null_mut(),
            BCRYPT_RSAPUBLIC_BLOB,
            &mut key,
            blob.as_ptr(),
            blob.len() as u32,
            0,
        )
    };
    if imported < 0 {
        return false;
    }
    let padding = BCRYPT_PKCS1_PADDING_INFO {
        pszAlgId: match hash {
            SignedHash::Sha256 => BCRYPT_SHA256_ALGORITHM,
            SignedHash::Sha512 => BCRYPT_SHA512_ALGORITHM,
        },
    };
    // SAFETY: `key` was imported above and is destroyed once, below; the
    // padding info, the digest and the signature outlive the call and are
    // readable for the lengths passed.
    let verified = unsafe {
        let status = BCryptVerifySignature(
            key,
            std::ptr::from_ref(&padding).cast(),
            digest.as_ptr(),
            digest.len() as u32,
            padded.as_ptr(),
            padded.len() as u32,
            BCRYPT_PAD_PKCS1,
        );
        BCryptDestroyKey(key);
        status
    };
    verified == 0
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

fn wsa_error() -> std::io::Error {
    // SAFETY: reads the calling thread's last WinSock error; no arguments.
    std::io::Error::from_raw_os_error(unsafe { WSAGetLastError() })
}

/// WinSock started once for the process (std does the same for its own sockets).
fn winsock() -> std::io::Result<()> {
    static STARTED: std::sync::OnceLock<i32> = std::sync::OnceLock::new();
    let code = *STARTED.get_or_init(|| {
        // SAFETY: `data` is a live, writable WSADATA; 2.2 is the version std asks for.
        let mut data: WSADATA = unsafe { std::mem::zeroed() };
        unsafe { WSAStartup(0x0202, &mut data) }
    });
    if code == 0 {
        Ok(())
    } else {
        Err(std::io::Error::from_raw_os_error(code))
    }
}

/// A listening socket on 127.0.0.1:`port` (0: any free port) that no other
/// program can bind as well (`SO_EXCLUSIVEADDRUSE`, H11) and that the
/// tools the helper starts do not inherit.
pub fn listen_exclusive(port: u16) -> std::io::Result<std::net::TcpListener> {
    use std::os::windows::io::FromRawSocket;
    winsock()?;
    let flags = WSA_FLAG_OVERLAPPED | WSA_FLAG_NO_HANDLE_INHERIT;
    // SAFETY: plain arguments; no protocol info.
    let s: SOCKET = unsafe {
        WSASocketW(
            i32::from(AF_INET),
            SOCK_STREAM,
            IPPROTO_TCP,
            std::ptr::null(),
            0,
            flags,
        )
    };
    if s == INVALID_SOCKET {
        return Err(wsa_error());
    }
    let fail = |s: SOCKET| {
        let e = wsa_error();
        // SAFETY: `s` is a live socket of ours, closed once.
        unsafe { closesocket(s) };
        Err(e)
    };
    let one: i32 = 1;
    // SAFETY: live socket; the option value is one i32 of the stated length.
    let set = unsafe {
        setsockopt(
            s,
            SOL_SOCKET,
            SO_EXCLUSIVEADDRUSE,
            (&one as *const i32).cast(),
            4,
        )
    };
    if set == SOCKET_ERROR {
        return fail(s);
    }
    let addr = SOCKADDR_IN {
        sin_family: AF_INET,
        sin_port: port.to_be(),
        sin_addr: IN_ADDR {
            S_un: IN_ADDR_0 {
                S_addr: u32::from(std::net::Ipv4Addr::LOCALHOST).to_be(),
            },
        },
        sin_zero: [0; 8],
    };
    let size = std::mem::size_of::<SOCKADDR_IN>() as i32;
    // SAFETY: live socket; `addr` is a SOCKADDR_IN of `size` bytes.
    if unsafe { bind(s, (&addr as *const SOCKADDR_IN).cast(), size) } == SOCKET_ERROR {
        return fail(s);
    }
    // SAFETY: live, bound socket.
    if unsafe { listen(s, 128) } == SOCKET_ERROR {
        return fail(s);
    }
    // SAFETY: `s` is a live listening socket that nothing else owns.
    Ok(unsafe { std::net::TcpListener::from_raw_socket(s as u64) })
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

    /// Whether another socket, asking to share (`SO_REUSEADDR`), can bind.
    fn shared_bind_works(port: u16) -> bool {
        use windows_sys::Win32::Networking::WinSock::SO_REUSEADDR;
        let s = unsafe {
            WSASocketW(
                i32::from(AF_INET),
                SOCK_STREAM,
                IPPROTO_TCP,
                std::ptr::null(),
                0,
                0,
            )
        };
        assert_ne!(s, INVALID_SOCKET);
        let one: i32 = 1;
        unsafe { setsockopt(s, SOL_SOCKET, SO_REUSEADDR, (&one as *const i32).cast(), 4) };
        let addr = SOCKADDR_IN {
            sin_family: AF_INET,
            sin_port: port.to_be(),
            sin_addr: IN_ADDR {
                S_un: IN_ADDR_0 {
                    S_addr: u32::from(std::net::Ipv4Addr::LOCALHOST).to_be(),
                },
            },
            sin_zero: [0; 8],
        };
        let size = std::mem::size_of::<SOCKADDR_IN>() as i32;
        let ok = unsafe { bind(s, (&addr as *const SOCKADDR_IN).cast(), size) } != SOCKET_ERROR;
        unsafe { closesocket(s) };
        ok
    }

    #[test]
    fn the_listening_socket_cannot_be_shared_or_taken() {
        let l = listen_exclusive(0).unwrap_or_else(|e| panic!("{e}"));
        let port = l.local_addr().map(|a| a.port()).unwrap_or(0);
        assert_ne!(port, 0);
        assert_eq!(
            l.local_addr().map(|a| a.ip().is_loopback()).ok(),
            Some(true)
        );
        // Another program asking to share the port is refused, and so is a plain bind.
        assert!(!shared_bind_works(port));
        assert!(std::net::TcpListener::bind(("127.0.0.1", port)).is_err());
        assert!(listen_exclusive(port).is_err());
        // It still serves: a connection is accepted.
        let c = std::net::TcpStream::connect(("127.0.0.1", port));
        assert!(c.is_ok());
        // The helper's side closes first (Connection: close), as it does.
        let served = l.accept();
        assert!(served.is_ok());
        drop(served);
        drop(c);
        drop(l);
        // Once closed, the port is free again for the helper.
        assert!(listen_exclusive(port).is_ok());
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
