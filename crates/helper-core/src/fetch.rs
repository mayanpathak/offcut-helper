//! Fetching a media file, or a window of it, in ranged pieces (H1: YouTube
//! serves large files fastest in pieces of about 10 MB), appended to a file
//! on disk. A fetch starts after what the file already holds, so bytes
//! already on disk are kept.

use std::collections::VecDeque;
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use crate::ErrorCode;
use crate::net::{Client, NetError};

/// The size of one ranged request.
pub const PIECE_BYTES: u64 = 10 * 1024 * 1024;

/// How a fetch failed.
#[derive(Debug)]
pub enum FetchError {
    Net(NetError),
    /// An answer other than `206` (or `200` for a fetch from the start).
    Status(u16),
    /// Writing to the job's folder failed.
    Disk(std::io::Error),
    /// The caller asked to stop.
    Stopped,
}

impl FetchError {
    /// The contract's code for this failure.
    pub fn code(&self) -> ErrorCode {
        match self {
            FetchError::Net(NetError::Offline | NetError::Timeout | NetError::Broken) => {
                ErrorCode::NoNetwork
            }
            FetchError::Net(_) => ErrorCode::Internal,
            // The links expired: the probe is old.
            FetchError::Status(403 | 410) => ErrorCode::ProbeExpired,
            FetchError::Status(429) => ErrorCode::RateLimited,
            FetchError::Status(s) if *s >= 500 => ErrorCode::NoNetwork,
            FetchError::Status(_) => ErrorCode::Unavailable,
            FetchError::Disk(e) if is_disk_full(e) => ErrorCode::DiskFull,
            FetchError::Disk(_) => ErrorCode::Internal,
            FetchError::Stopped => ErrorCode::Cancelled,
        }
    }
}

/// Windows' "disk full" (112) and "handle disk full" (39).
pub fn is_disk_full(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::StorageFull || matches!(e.raw_os_error(), Some(112 | 39))
}

/// One media file to fetch.
#[derive(Debug, Clone, Copy)]
pub struct Source<'a> {
    pub url: &'a str,
    pub headers: &'a [(String, String)],
    /// The file's size when the details give it.
    pub total: Option<u64>,
}

/// Appends `src` to `dest` from `dest`'s current length to the file's end.
/// `on_bytes(length_now, total)` is called after every read; it returns
/// `false` to stop. Returns the file's whole length.
pub fn fetch_to(
    net: &Client,
    src: Source<'_>,
    dest: &Path,
    piece: u64,
    on_bytes: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<u64, FetchError> {
    let window = Window {
        base: 0,
        from: 0,
        to: src.total,
    };
    fetch_window(net, src, dest, window, piece, on_bytes)
}

/// Which bytes of the source go after which bytes of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    /// The file's own bytes before the window (a part's opening bytes).
    pub base: u64,
    /// The source's bytes `[from, to)`; `to` unknown: to the source's end.
    pub from: u64,
    pub to: Option<u64>,
}

/// Appends the source's bytes `[from, to)` to `dest`, which already holds
/// `base` bytes of its own, starting after what an earlier try wrote.
/// `on_bytes(window_bytes_now, window_size)`; returns the window's bytes.
pub fn fetch_window(
    net: &Client,
    src: Source<'_>,
    dest: &Path,
    w: Window,
    piece: u64,
    on_bytes: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<u64, FetchError> {
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(dest)
        .map_err(FetchError::Disk)?;
    let length = file.metadata().map_err(FetchError::Disk)?.len();
    let mut have = length
        .checked_sub(w.base)
        .ok_or_else(|| FetchError::Disk(std::io::ErrorKind::InvalidData.into()))?;
    let mut to = w.to;
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let at = w.from + have;
        let size = to.map(|t| t.saturating_sub(w.from));
        if to.is_some_and(|t| at >= t) {
            return Ok(have);
        }
        let last = match to {
            Some(t) => (at + piece).min(t) - 1,
            None => at + piece - 1,
        };
        let mut r = net
            .get(src.url, Some((at, Some(last))), src.headers)
            .map_err(FetchError::Net)?;
        match r.status {
            206 => {
                if to.is_none() {
                    to = r.range_total;
                }
            }
            200 if at == 0 => to = to.or(r.content_length),
            // Asked past the end of a file whose size was not known.
            416 if to.is_none() && have > 0 => return Ok(have),
            s => return Err(FetchError::Status(s)),
        }
        let size = to.map(|t| t.saturating_sub(w.from)).or(size);
        // What this answer says it carries: the server clips the last piece
        // of a file whose size was not known.
        let asked = last + 1 - at;
        let expect = r.content_length.unwrap_or(asked);
        let mut got = 0u64;
        loop {
            let n = r
                .read(&mut buf)
                .map_err(|_| FetchError::Net(NetError::Broken))?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n]).map_err(FetchError::Disk)?;
            got += n as u64;
            have += n as u64;
            if !on_bytes(have, size) {
                return Err(FetchError::Stopped);
            }
        }
        file.flush().map_err(FetchError::Disk)?;
        if r.status == 200 {
            return Ok(have);
        }
        if got < expect {
            return Err(FetchError::Net(NetError::Broken));
        }
        if to.is_none() && got < asked {
            // No size known and a short piece: the source ended inside it.
            return Ok(have);
        }
    }
}

/// The first bytes of a source (for its index): `[0, n)` or fewer.
pub fn head(net: &Client, src: Source<'_>, n: u64) -> Result<Vec<u8>, FetchError> {
    bytes_at(net, src, 0, n)
}

/// The source's bytes `[at, at + n)` (fewer at its end), read whole.
pub fn bytes_at(net: &Client, src: Source<'_>, at: u64, n: u64) -> Result<Vec<u8>, FetchError> {
    let mut r = net
        .get(src.url, Some((at, Some(at + n - 1))), src.headers)
        .map_err(FetchError::Net)?;
    if !matches!(r.status, 200 | 206) || (r.status == 200 && at > 0) {
        return Err(FetchError::Status(r.status));
    }
    let mut out = Vec::new();
    std::io::Read::take(&mut r, n)
        .read_to_end(&mut out)
        .map_err(|_| FetchError::Net(NetError::Broken))?;
    Ok(out)
}

/// Bytes a second over the last few seconds, and the time left.
#[derive(Debug)]
pub struct Meter {
    window: Duration,
    samples: VecDeque<(Instant, u64)>,
}

impl Meter {
    pub fn new(window: Duration) -> Self {
        Self {
            window,
            samples: VecDeque::new(),
        }
    }

    /// Records `done` bytes now; returns (bytes a second, time left in ms).
    pub fn record(&mut self, now: Instant, done: u64, total: u64) -> (u64, Option<u64>) {
        self.samples.push_back((now, done));
        while self
            .samples
            .front()
            .is_some_and(|(t, _)| now.duration_since(*t) > self.window)
        {
            self.samples.pop_front();
        }
        let Some((t0, d0)) = self.samples.front().copied() else {
            return (0, None);
        };
        let secs = now.duration_since(t0).as_secs_f64();
        if secs < 0.2 || done <= d0 {
            return (0, None);
        }
        let speed = ((done - d0) as f64 / secs) as u64;
        let eta = (speed > 0).then(|| total.saturating_sub(done).saturating_mul(1000) / speed);
        (speed, eta)
    }
}

#[cfg(test)]
#[path = "fetch_tests.rs"]
mod tests;
