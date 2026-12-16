//! The fake YouTube (contract §10): a local HTTP server for tests and for
//! `--fake`. It serves what the details' links point at: media in YouTube's
//! layout (with byte ranges), caption files, still sheets and thumbnails.
//!
//! Scripted behaviour: `FAKEslow001` media at 200 kB/s; `FAKEdrop001` breaks
//! the connection once in the middle of its video; `FAKErate001` captions
//! answer 429 twice. Links carry a generation (`?gen=N`); after
//! [`FakeYouTube::expire_links`] older links answer 403, as YouTube's do when
//! they expire.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::media;
use crate::script::kind_of;

/// Bytes a second for `FAKEslow001` (contract §10).
pub const SLOW_BPS: usize = 200_000;

#[derive(Debug, Default)]
struct State {
    generation: AtomicU32,
    dropped: AtomicBool,
    /// Caption requests of `FAKErate001` so far.
    rate_hits: AtomicU32,
    /// Requests by path (without the query), for tests.
    hits: Mutex<HashMap<String, u32>>,
    files: Mutex<HashMap<String, Arc<Vec<u8>>>>,
}

/// A running fake YouTube on 127.0.0.1. It runs until the process ends.
#[derive(Debug, Clone)]
pub struct FakeYouTube {
    addr: SocketAddr,
    state: Arc<State>,
}

impl FakeYouTube {
    /// Starts on a free port of 127.0.0.1.
    pub fn start() -> std::io::Result<Self> {
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))?;
        let addr = listener.local_addr()?;
        let state = Arc::new(State::default());
        let shared = Arc::clone(&state);
        std::thread::Builder::new()
            .name("fake-youtube".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let state = Arc::clone(&shared);
                    let _ = std::thread::Builder::new()
                        .name("fake-youtube-conn".into())
                        .spawn(move || serve(stream, &state));
                }
            })?;
        Ok(Self { addr, state })
    }

    /// `http://127.0.0.1:<port>`: the base of every link in the details.
    pub fn base(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// The links' current generation.
    pub fn generation(&self) -> u32 {
        self.state.generation.load(Ordering::SeqCst)
    }

    /// Every link handed out so far now answers 403.
    pub fn expire_links(&self) {
        self.state.generation.fetch_add(1, Ordering::SeqCst);
    }

    /// How many requests a path (without its query) has had.
    pub fn hits(&self, path: &str) -> u32 {
        let hits = self
            .state
            .hits
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        hits.get(path).copied().unwrap_or(0)
    }

    /// Requests whose path starts with `prefix`.
    pub fn hits_under(&self, prefix: &str) -> u32 {
        let hits = self
            .state
            .hits
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        hits.iter()
            .filter(|(p, _)| p.starts_with(prefix))
            .map(|(_, n)| *n)
            .sum()
    }
}

struct Req {
    path: String,
    query: String,
    range: Option<String>,
}

fn read_head(stream: &mut TcpStream) -> Option<Req> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 || buf.len() > 32 * 1024 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let head = String::from_utf8_lossy(&buf).to_string();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let (method, target) = (first.next()?, first.next()?);
    if method != "GET" {
        return None;
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let range = lines.find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.eq_ignore_ascii_case("range")
            .then(|| v.trim().to_string())
    });
    Some(Req {
        path: path.to_string(),
        query: query.to_string(),
        range,
    })
}

fn serve(mut stream: TcpStream, state: &State) {
    let Some(req) = read_head(&mut stream) else {
        return;
    };
    {
        let mut hits = state.hits.lock().unwrap_or_else(PoisonError::into_inner);
        *hits.entry(req.path.clone()).or_default() += 1;
    }
    let parts: Vec<&str> = req.path.trim_start_matches('/').split('/').collect();
    let current = state.generation.load(Ordering::SeqCst);
    let generation = req
        .query
        .split('&')
        .find_map(|kv| kv.strip_prefix("gen="))
        .and_then(|g| g.parse::<u32>().ok())
        .unwrap_or(current);
    if generation < current {
        return plain(&mut stream, 403, "text/plain", b"expired");
    }
    match parts.as_slice() {
        ["media", id, format] => media_file(&mut stream, state, id, format, req.range.as_deref()),
        ["captions", id, file] => captions(&mut stream, state, id, file),
        ["stills", id, file] => still(&mut stream, id, file),
        ["thumbs", name] if name.ends_with(".jpg") => {
            plain(&mut stream, 200, "image/jpeg", media::THUMBNAIL)
        }
        _ => plain(&mut stream, 404, "text/plain", b"not found"),
    }
}

fn plain(stream: &mut TcpStream, status: u16, kind: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
}

/// `bytes=a-b` or `bytes=a-`, clamped to the file; `None` if unusable.
fn parse_range(range: &str, len: u64) -> Option<(u64, u64)> {
    let spec = range.strip_prefix("bytes=")?;
    let (a, b) = spec.split_once('-')?;
    let start: u64 = a.parse().ok()?;
    let end: u64 = if b.is_empty() {
        len.checked_sub(1)?
    } else {
        b.parse::<u64>().ok()?.min(len.checked_sub(1)?)
    };
    (start <= end).then_some((start, end))
}

fn media_file(stream: &mut TcpStream, state: &State, id: &str, format: &str, range: Option<&str>) {
    let key = format!("{id}/{format}");
    let cached = {
        let files = state.files.lock().unwrap_or_else(PoisonError::into_inner);
        files.get(&key).cloned()
    };
    let file = match cached {
        Some(f) => f,
        None => match media::file(id, format) {
            Some(f) => {
                let f = Arc::new(f);
                let mut files = state.files.lock().unwrap_or_else(PoisonError::into_inner);
                files.insert(key, Arc::clone(&f));
                f
            }
            None => return plain(stream, 404, "text/plain", b"no such format"),
        },
    };
    let len = file.len() as u64;
    let (status, start, end) = match range {
        None => (200, 0, len.saturating_sub(1)),
        Some(r) => match parse_range(r, len) {
            Some((a, b)) => (206, a, b),
            None => {
                let head = format!(
                    "HTTP/1.1 416 X\r\nContent-Range: bytes */{len}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(head.as_bytes());
                return;
            }
        },
    };
    let mut head = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: {}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n",
        if format.starts_with("140") {
            "audio/mp4"
        } else {
            "video/mp4"
        },
        end + 1 - start
    );
    if status == 206 {
        head.push_str(&format!("Content-Range: bytes {start}-{end}/{len}\r\n"));
    }
    head.push_str("\r\n");
    if stream.write_all(head.as_bytes()).is_err() {
        return;
    }
    let body = &file[start as usize..=end as usize];
    // FAKEdrop001: the first video request that covers the middle breaks there.
    let middle = len / 2;
    let is_video = !format.starts_with("140");
    let breaks = id == "FAKEdrop001"
        && is_video
        && start <= middle
        && end > middle
        && !state.dropped.swap(true, Ordering::SeqCst);
    let body = if breaks {
        &body[..(middle - start) as usize]
    } else {
        body
    };
    let slow = kind_of(id).is_some() && id == "FAKEslow001";
    if slow {
        // 200 kB/s, in tenths of a second.
        for piece in body.chunks(SLOW_BPS / 10) {
            if stream.write_all(piece).is_err() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    } else if stream.write_all(body).is_err() {
        return;
    }
    if breaks {
        let _ = stream.shutdown(std::net::Shutdown::Both);
    }
}

/// A caption file; `FAKErate001` answers 429 to its first two requests.
fn captions(stream: &mut TcpStream, state: &State, id: &str, file: &str) {
    if id == "FAKErate001" && state.rate_hits.fetch_add(1, Ordering::SeqCst) < 2 {
        return plain(stream, 429, "text/plain", b"Too Many Requests");
    }
    let lang = file.strip_suffix(".json3").unwrap_or("");
    match crate::captions::json3(id, lang) {
        Some(text) => plain(
            stream,
            200,
            "application/json; charset=UTF-8",
            text.as_bytes(),
        ),
        None => plain(stream, 404, "text/plain", b"no such track"),
    }
}

/// Still sheet `n` of a video that has stills (one sheet per 90 s, as in the details).
fn still(stream: &mut TcpStream, id: &str, file: &str) {
    let n = file
        .strip_suffix(".webp")
        .and_then(|n| n.parse::<u64>().ok());
    let sheets = kind_of(id)
        .filter(|k| !matches!(k, crate::script::Kind::Bare | crate::script::Kind::LiveNow))
        .and_then(media::duration_s)
        .map(|secs| secs.div_ceil(90).max(1));
    match (n, sheets) {
        (Some(n), Some(count)) if n < count => plain(stream, 200, "image/webp", media::STILL_SHEET),
        _ => plain(stream, 404, "text/plain", b"no such sheet"),
    }
}
