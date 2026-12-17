//! HTTP GETs through Windows' own WinHTTP (founder's choice, 2026-12-17):
//! Windows' encryption, certificates and proxy settings, no new library.
//! The second module of the helper with `unsafe` code; every call is a plain
//! WinHTTP call on handles this module owns.
//!
//! Only YouTube's own hosts are fetched (contract §9), and, by the updater
//! alone (`Mode::Updates`), the helper's update files: Offcut's file host
//! and GitHub's release hosts. `Mode::Loopback` (tests and `--fake`) fetches
//! only from 127.0.0.1. Redirects are followed by hand, at most three, each
//! to an allowed host. Cookies are off.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::io::Read;
use std::sync::Arc;

use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::Networking::WinHttp::{
    ERROR_WINHTTP_CANNOT_CONNECT, ERROR_WINHTTP_CONNECTION_ERROR,
    ERROR_WINHTTP_INVALID_SERVER_RESPONSE, ERROR_WINHTTP_NAME_NOT_RESOLVED,
    ERROR_WINHTTP_SECURE_FAILURE, ERROR_WINHTTP_TIMEOUT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_ACCESS_TYPE_NO_PROXY, WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE,
    WINHTTP_DISABLE_COOKIES, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_DISABLE_FEATURE,
    WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
    WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_CONTENT_RANGE, WINHTTP_QUERY_CONTENT_TYPE,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE,
    WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts,
};

/// Where a client may fetch from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// YouTube's hosts over HTTPS, through the user's proxy settings.
    Internet,
    /// 127.0.0.1 only, over plain HTTP: the fake YouTube.
    Loopback,
    /// The update files' hosts over HTTPS ([`UPDATE_HOSTS`]): never YouTube,
    /// as the YouTube client never reaches these.
    Updates,
}

/// Where update files come from (contract §9, "the helper's update files"):
/// Offcut's file host (the signed list, the helper, Deno, ffmpeg), and
/// GitHub, where yt-dlp publishes its releases, with the two hosts GitHub
/// sends a release download to.
pub const UPDATE_HOSTS: [&str; 4] = [
    "pub-f3fc62bf02b24aa59053b79f34d13f56.r2.dev",
    "github.com",
    "release-assets.githubusercontent.com",
    "objects.githubusercontent.com",
];

/// One of [`UPDATE_HOSTS`], exactly: no subdomains.
pub fn is_update_host(host: &str) -> bool {
    let h = host.to_ascii_lowercase();
    UPDATE_HOSTS.contains(&h.as_str())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetError {
    /// The name did not resolve or nothing answered: offline, most likely.
    Offline,
    /// A wait ran out.
    Timeout,
    /// The connection broke mid-way.
    Broken,
    /// The encrypted connection failed.
    Tls,
    /// A link the helper will not fetch (not YouTube's, or malformed).
    NotAllowed,
    /// Any other WinHTTP error code.
    Other(u32),
}

impl std::fmt::Display for NetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl From<NetError> for std::io::Error {
    fn from(e: NetError) -> Self {
        let kind = match e {
            NetError::Timeout => std::io::ErrorKind::TimedOut,
            NetError::Broken => std::io::ErrorKind::ConnectionReset,
            _ => std::io::ErrorKind::Other,
        };
        std::io::Error::new(kind, e.to_string())
    }
}

/// An owned WinHTTP handle, closed on drop.
#[derive(Debug)]
struct Handle(*mut c_void);

// SAFETY: WinHTTP handles may be used and closed from any thread; each is
// used by one owner at a time here.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: a handle this module opened and nothing else closes.
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

/// A WinHTTP session. Cheap to share: clone the `Arc`.
#[derive(Debug)]
pub struct Client {
    session: Arc<Handle>,
    mode: Mode,
    /// Why the session could not open, if it could not: every call fails with it.
    open_error: Option<NetError>,
}

/// A parsed link: (secure, host, port, path and query).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub secure: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}

/// A response whose body is read with [`Read`].
#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub content_type: Option<String>,
    pub content_length: Option<u64>,
    /// The whole file's size from a `206`'s `Content-Range: bytes a-b/total`.
    pub range_total: Option<u64>,
    request: Handle,
    _connect: Handle,
    _session: Arc<Handle>,
}

const TIMEOUT_MS: i32 = 30_000;
const MAX_REDIRECTS: usize = 3;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn last_error() -> NetError {
    // SAFETY: reads the calling thread's last error; no arguments.
    let code = unsafe { GetLastError() };
    match code {
        ERROR_WINHTTP_NAME_NOT_RESOLVED | ERROR_WINHTTP_CANNOT_CONNECT => NetError::Offline,
        ERROR_WINHTTP_TIMEOUT => NetError::Timeout,
        // Reset, or closed before a whole answer arrived.
        ERROR_WINHTTP_CONNECTION_ERROR | ERROR_WINHTTP_INVALID_SERVER_RESPONSE => NetError::Broken,
        ERROR_WINHTTP_SECURE_FAILURE => NetError::Tls,
        other => NetError::Other(other),
    }
}

impl Client {
    pub fn new(mode: Mode) -> Self {
        let agent = wide("OffcutHelper/0.1");
        let access = match mode {
            Mode::Internet | Mode::Updates => WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            Mode::Loopback => WINHTTP_ACCESS_TYPE_NO_PROXY,
        };
        // SAFETY: `agent` is NUL-terminated and outlives the call; null proxy
        // names are allowed; flags 0 means synchronous use.
        let h = unsafe {
            WinHttpOpen(
                agent.as_ptr(),
                access,
                std::ptr::null(),
                std::ptr::null(),
                0,
            )
        };
        let open_error = h.is_null().then(last_error);
        let session = Handle(h);
        if open_error.is_none() {
            // SAFETY: a live session handle; the four values are milliseconds.
            unsafe {
                WinHttpSetTimeouts(session.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS)
            };
        }
        Self {
            session: Arc::new(session),
            mode,
            open_error,
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Parses `url` and checks it against this client's allowed hosts.
    pub fn target(&self, url: &str) -> Result<Target, NetError> {
        let t = parse_url(url).ok_or(NetError::NotAllowed)?;
        let allowed = match self.mode {
            Mode::Internet => t.secure && is_youtube_host(&t.host),
            Mode::Loopback => !t.secure && t.host == "127.0.0.1",
            Mode::Updates => t.secure && is_update_host(&t.host),
        };
        if allowed {
            Ok(t)
        } else {
            Err(NetError::NotAllowed)
        }
    }

    /// `GET url`, optionally for bytes `from..=to` (`to` open when `None`),
    /// with the given extra headers. Redirects are followed by hand.
    pub fn get(
        &self,
        url: &str,
        range: Option<(u64, Option<u64>)>,
        headers: &[(String, String)],
    ) -> Result<Response, NetError> {
        if let Some(e) = &self.open_error {
            return Err(e.clone());
        }
        let mut target = self.target(url)?;
        for _ in 0..=MAX_REDIRECTS {
            let response = self.once(&target, range, headers)?;
            if !matches!(response.status, 301 | 302 | 303 | 307 | 308) {
                return Ok(response);
            }
            let location = response
                .header_text(WINHTTP_QUERY_LOCATION)
                .ok_or(NetError::NotAllowed)?;
            let next = resolve(&target, &location);
            target = self.target(&next)?;
        }
        Err(NetError::NotAllowed)
    }

    /// Where `url` redirects to, without going there; `None` when it does
    /// not redirect. (yt-dlp's "latest release" link names the version.)
    pub fn redirect_of(&self, url: &str) -> Result<Option<String>, NetError> {
        if let Some(e) = &self.open_error {
            return Err(e.clone());
        }
        let target = self.target(url)?;
        let response = self.once(&target, None, &[])?;
        if !matches!(response.status, 301 | 302 | 303 | 307 | 308) {
            return Ok(None);
        }
        Ok(response
            .header_text(WINHTTP_QUERY_LOCATION)
            .map(|location| resolve(&target, &location)))
    }

    /// The whole body of a `200`, at most `limit` bytes; else `Err` with the status.
    pub fn get_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        limit: usize,
    ) -> Result<(u16, Option<String>, Vec<u8>), NetError> {
        let mut r = self.get(url, None, headers)?;
        let mut body = Vec::new();
        let mut chunk = vec![0u8; 64 * 1024];
        loop {
            let n = r.read(&mut chunk).map_err(|_| NetError::Broken)?;
            if n == 0 {
                break;
            }
            if body.len() + n > limit {
                return Err(NetError::NotAllowed);
            }
            body.extend_from_slice(&chunk[..n]);
        }
        Ok((r.status, r.content_type.clone(), body))
    }

    fn once(
        &self,
        t: &Target,
        range: Option<(u64, Option<u64>)>,
        headers: &[(String, String)],
    ) -> Result<Response, NetError> {
        let host = wide(&t.host);
        // SAFETY: live session; `host` is NUL-terminated and outlives the call.
        let c = unsafe { WinHttpConnect(self.session.0, host.as_ptr(), t.port, 0) };
        if c.is_null() {
            return Err(last_error());
        }
        let connect = Handle(c);
        let verb = wide("GET");
        let path = wide(&t.path);
        let flags = if t.secure { WINHTTP_FLAG_SECURE } else { 0 };
        // SAFETY: live connect handle; verb and path are NUL-terminated and
        // outlive the call; null version, referrer and accept types are allowed.
        let r = unsafe {
            WinHttpOpenRequest(
                connect.0,
                verb.as_ptr(),
                path.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                flags,
            )
        };
        if r.is_null() {
            return Err(last_error());
        }
        let request = Handle(r);
        set_u32(
            &request,
            WINHTTP_OPTION_REDIRECT_POLICY,
            WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
        );
        set_u32(
            &request,
            WINHTTP_OPTION_DISABLE_FEATURE,
            WINHTTP_DISABLE_COOKIES,
        );
        let mut lines = String::new();
        for (k, v) in headers.iter().filter(|(k, v)| sendable(k, v)) {
            lines.push_str(&format!("{k}: {v}\r\n"));
        }
        if let Some((from, to)) = range {
            let to = to.map(|t| t.to_string()).unwrap_or_default();
            lines.push_str(&format!("Range: bytes={from}-{to}\r\n"));
        }
        if !lines.is_empty() {
            let w: Vec<u16> = lines.encode_utf16().collect();
            let len = u32::try_from(w.len()).map_err(|_| NetError::NotAllowed)?;
            // SAFETY: live request; `w` holds `len` UTF-16 units and outlives the call.
            let ok = unsafe {
                WinHttpAddRequestHeaders(
                    request.0,
                    w.as_ptr(),
                    len,
                    WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
                )
            };
            if ok == 0 {
                return Err(last_error());
            }
        }
        // SAFETY: live request; no extra headers and no body.
        let sent = unsafe {
            WinHttpSendRequest(request.0, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0)
        };
        // SAFETY: live request whose send succeeded.
        if sent == 0 || unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) } == 0 {
            return Err(last_error());
        }
        let mut response = Response {
            status: 0,
            content_type: None,
            content_length: None,
            range_total: None,
            request,
            _connect: connect,
            _session: Arc::clone(&self.session),
        };
        response.status = response
            .header_number(WINHTTP_QUERY_STATUS_CODE)
            .unwrap_or(0) as u16;
        response.content_type = response.header_text(WINHTTP_QUERY_CONTENT_TYPE);
        response.content_length = response
            .header_text(WINHTTP_QUERY_CONTENT_LENGTH)
            .and_then(|s| s.trim().parse().ok());
        response.range_total = response
            .header_text(WINHTTP_QUERY_CONTENT_RANGE)
            .and_then(|s| range_total(&s));
        Ok(response)
    }
}

fn set_u32(h: &Handle, option: u32, value: u32) {
    // SAFETY: live handle; the buffer is one u32 of the stated length.
    unsafe {
        WinHttpSetOption(
            h.0,
            option,
            (&value as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    };
}

impl Response {
    fn header_number(&self, level: u32) -> Option<u32> {
        let mut value: u32 = 0;
        let mut len = std::mem::size_of::<u32>() as u32;
        // SAFETY: live request; the buffer is one u32 and `len` says so.
        let ok = unsafe {
            WinHttpQueryHeaders(
                self.request.0,
                level | WINHTTP_QUERY_FLAG_NUMBER,
                std::ptr::null(),
                (&mut value as *mut u32).cast(),
                &mut len,
                std::ptr::null_mut(),
            )
        };
        (ok != 0).then_some(value)
    }

    fn header_text(&self, level: u32) -> Option<String> {
        let mut buf = vec![0u16; 4096];
        let mut len = (buf.len() * 2) as u32;
        // SAFETY: live request; `buf` has `len` bytes of room.
        let ok = unsafe {
            WinHttpQueryHeaders(
                self.request.0,
                level,
                std::ptr::null(),
                buf.as_mut_ptr().cast(),
                &mut len,
                std::ptr::null_mut(),
            )
        };
        (ok != 0).then(|| String::from_utf16_lossy(&buf[..(len as usize / 2).min(buf.len())]))
    }
}

impl Read for Response {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let want = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        let mut got: u32 = 0;
        // SAFETY: live request; `buf` has `want` bytes of room.
        let ok =
            unsafe { WinHttpReadData(self.request.0, buf.as_mut_ptr().cast(), want, &mut got) };
        if ok == 0 {
            return Err(last_error().into());
        }
        Ok(got as usize)
    }
}

/// Whether a header from the details may go out: a plain name and a value
/// on one line, and never one the helper sets or one that identifies the
/// user (contract §9: no cookies, no sign-in).
pub fn sendable(name: &str, value: &str) -> bool {
    const NEVER: [&str; 6] = [
        "range",
        "cookie",
        "host",
        "authorization",
        "proxy-authorization",
        "content-length",
    ];
    !name.is_empty()
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && !value.contains(['\r', '\n', '\0'])
        && !NEVER.iter().any(|n| name.eq_ignore_ascii_case(n))
}

/// The total of `bytes a-b/total`; `None` for `*` or anything else.
pub fn range_total(value: &str) -> Option<u64> {
    value
        .trim()
        .strip_prefix("bytes ")?
        .rsplit_once('/')?
        .1
        .parse()
        .ok()
}

/// YouTube's own hosts (contract §9).
pub fn is_youtube_host(host: &str) -> bool {
    let h = host.to_ascii_lowercase();
    ["youtube.com", "googlevideo.com", "ytimg.com", "ggpht.com"]
        .iter()
        .any(|d| h == *d || h.ends_with(&format!(".{d}")))
}

/// `http(s)://host[:port]/path?query`; no user part, no fragment kept.
pub fn parse_url(url: &str) -> Option<Target> {
    let (secure, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else {
        (false, url.strip_prefix("http://")?)
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    if authority.is_empty() || authority.contains(['@', '\\', ' ']) {
        return None;
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().ok().filter(|p| *p != 0)?),
        None => (authority, if secure { 443 } else { 80 }),
    };
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        return None;
    }
    let mut path = rest[end..].split('#').next().unwrap_or("").to_string();
    if path.contains(['\r', '\n', ' ']) {
        return None;
    }
    if !path.starts_with('/') {
        path.insert(0, '/');
    }
    Some(Target {
        secure,
        host: host.to_ascii_lowercase(),
        port,
        path,
    })
}

/// A redirect's `Location`, absolute or relative to `from`.
fn resolve(from: &Target, location: &str) -> String {
    if location.starts_with("https://") || location.starts_with("http://") {
        return location.to_string();
    }
    let scheme = if from.secure { "https" } else { "http" };
    if let Some(rest) = location.strip_prefix("//") {
        return format!("{scheme}://{rest}");
    }
    format!("{scheme}://{}:{}{}", from.host, from.port, location)
}

#[cfg(test)]
#[path = "net_tests.rs"]
mod tests;
