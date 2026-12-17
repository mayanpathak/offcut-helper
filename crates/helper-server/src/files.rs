//! `GET /v1/jobs/{id}/files/{n}` (contract §7): the joined file, whole or
//! one byte range, streamed from disk; and `POST …/received`.

use std::io::{Read, Seek, SeekFrom};

use helper_core::ErrorCode;

use crate::Config;
use crate::http::{Request, Response, Single};
use crate::routes::{checked_id, error};

/// What the `Range` header asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Whole,
    /// First and last byte, both included.
    Part(u64, u64),
    /// Several ranges, a bad header, or a range outside the file: `416`.
    Refused,
}

/// `bytes=a-b`, `bytes=a-` or `bytes=-n` (the last n bytes); one only.
pub fn parse_range(header: Option<&str>, len: u64) -> Ask {
    let Some(h) = header else {
        return Ask::Whole;
    };
    let Some(spec) = h.trim().strip_prefix("bytes=") else {
        return Ask::Refused;
    };
    if spec.contains(',') || len == 0 {
        return Ask::Refused;
    }
    let Some((a, b)) = spec.split_once('-') else {
        return Ask::Refused;
    };
    let num = |s: &str| {
        (!s.is_empty() && s.len() <= 20 && s.bytes().all(|c| c.is_ascii_digit()))
            .then(|| s.parse::<u64>().ok())
            .flatten()
    };
    let last = len - 1;
    match (a.is_empty(), b.is_empty()) {
        (true, false) => match num(b) {
            Some(n) if n > 0 => Ask::Part(len.saturating_sub(n), last),
            _ => Ask::Refused,
        },
        (false, true) => match num(a) {
            Some(start) if start <= last => Ask::Part(start, last),
            _ => Ask::Refused,
        },
        (false, false) => match (num(a), num(b)) {
            (Some(start), Some(end)) if start <= end && start <= last => {
                Ask::Part(start, end.min(last))
            }
            _ => Ask::Refused,
        },
        (true, true) => Ask::Refused,
    }
}

/// The file `n` of a ready job.
pub fn file(req: &Request, id: &str, n: &str, cfg: &Config) -> Response {
    let index = if !n.is_empty() && n.len() <= 3 && n.bytes().all(|b| b.is_ascii_digit()) {
        n.parse::<usize>().map_err(|_| ErrorCode::NotFound)
    } else {
        Err(ErrorCode::NotFound)
    };
    let found = index.and_then(|i| {
        let id = checked_id(id)?;
        cfg.engine.job_file(id, i)
    });
    let (path, len) = match found {
        Ok(f) => f,
        Err(code) => return error(code),
    };
    let header = match req.single("range") {
        Single::Missing => None,
        Single::One(v) => Some(v),
        Single::Repeated => return refused_range(len),
    };
    let (status, start, end) = match parse_range(header, len) {
        Ask::Whole => (200, 0, len.saturating_sub(1)),
        Ask::Part(a, b) => (206, a, b),
        Ask::Refused => return refused_range(len),
    };
    let mut f = match std::fs::File::open(&path) {
        Ok(f) => f,
        // Deleted under the page (received, dropped, or the 30-minute rule).
        Err(_) => return error(ErrorCode::NotFound),
    };
    let count = if len == 0 { 0 } else { end + 1 - start };
    if f.seek(SeekFrom::Start(start)).is_err() {
        return error(ErrorCode::Internal);
    }
    let hold = cfg.activity.busy();
    let mut r = Response::streamed(
        status,
        "video/mp4",
        Box::new(move |out| {
            let _hold = hold;
            let mut left = count;
            let mut buf = vec![0u8; 256 * 1024];
            while left > 0 {
                let want = usize::try_from(left.min(buf.len() as u64)).unwrap_or(buf.len());
                let n = f.read(&mut buf[..want])?;
                if n == 0 {
                    return Err(std::io::ErrorKind::UnexpectedEof.into());
                }
                out.write_all(&buf[..n])?;
                left -= n as u64;
            }
            Ok(())
        }),
    )
    .header("Content-Length", &count.to_string())
    .header("Accept-Ranges", "bytes");
    if status == 206 {
        r = r.header("Content-Range", &format!("bytes {start}-{end}/{len}"));
    }
    r
}

fn refused_range(len: u64) -> Response {
    Response::empty(416)
        .header("Content-Range", &format!("bytes */{len}"))
        .header("Accept-Ranges", "bytes")
}

/// `POST /v1/jobs/{id}/received`: `204`.
pub fn received(id: &str, cfg: &Config) -> Response {
    match checked_id(id).and_then(|id| cfg.engine.received(id)) {
        Ok(()) => Response::empty(204),
        Err(code) => error(code),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_are_read_as_the_contract_says() {
        let len = 1000;
        for (h, want) in [
            (None, Ask::Whole),
            (Some("bytes=0-99"), Ask::Part(0, 99)),
            (Some("bytes=900-"), Ask::Part(900, 999)),
            (Some("bytes=900-5000"), Ask::Part(900, 999)),
            (Some("bytes=-100"), Ask::Part(900, 999)),
            (Some("bytes=-5000"), Ask::Part(0, 999)),
            (Some(" bytes=5-5 "), Ask::Part(5, 5)),
            (Some("bytes=0-1,5-9"), Ask::Refused),
            (Some("bytes=1000-"), Ask::Refused),
            (Some("bytes=9-5"), Ask::Refused),
            (Some("bytes=-0"), Ask::Refused),
            (Some("bytes=-"), Ask::Refused),
            (Some("bytes=a-b"), Ask::Refused),
            (Some("bytes=+1-2"), Ask::Refused),
            (Some("items=0-9"), Ask::Refused),
            (Some("bytes=0-99999999999999999999999"), Ask::Refused),
        ] {
            assert_eq!(parse_range(h, len), want, "{h:?}");
        }
        assert_eq!(parse_range(Some("bytes=0-"), 0), Ask::Refused);
    }
}
