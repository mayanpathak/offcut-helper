//! A small, strict HTTP/1.1 reader and writer for one local page.
//!
//! Strict on purpose: a request head of at most 16 KB, a body only by
//! `Content-Length` (at most 16 KB), no chunked bodies, one request per
//! connection (`Connection: close`). An answer is either bytes or a stream
//! written straight to the connection (job events, files).

use std::io::{Read, Write};

use helper_core::contract::{MAX_BODY, MAX_HEAD};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub query: String,
    /// Header names in lower case, in the order sent; repeats kept.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    /// The header's value if it appears exactly once.
    pub fn single(&self, name: &str) -> Single<'_> {
        let mut it = self.headers.iter().filter(|(k, _)| k == name);
        match (it.next(), it.next()) {
            (None, _) => Single::Missing,
            (Some((_, v)), None) => Single::One(v),
            (Some(_), Some(_)) => Single::Repeated,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Single<'a> {
    Missing,
    One(&'a str),
    Repeated,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    /// The client went away or timed out before a full head.
    Closed,
    /// Head over 16 KB, a bad request line, a chunked body, a bad length.
    Malformed,
    /// A body over 16 KB. The head is kept, so the §2 checks can still run.
    TooLarge(Box<Request>),
}

pub fn read_request(stream: &mut impl Read) -> Result<Request, ReadError> {
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];
    let head_end = loop {
        if let Some(at) = find(&buf, b"\r\n\r\n") {
            break at;
        }
        if buf.len() > MAX_HEAD {
            return Err(ReadError::Malformed);
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return Err(ReadError::Closed),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    };
    if head_end > MAX_HEAD {
        return Err(ReadError::Malformed);
    }
    let head = std::str::from_utf8(&buf[..head_end]).map_err(|_| ReadError::Malformed)?;
    let mut lines = head.split("\r\n");
    let first = lines.next().ok_or(ReadError::Malformed)?;
    let mut parts = first.split(' ');
    let (method, target, version) = match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(m), Some(t), Some(v), None) => (m, t, v),
        _ => return Err(ReadError::Malformed),
    };
    if version != "HTTP/1.1" && version != "HTTP/1.0" {
        return Err(ReadError::Malformed);
    }
    if method.is_empty()
        || !method.bytes().all(|b| b.is_ascii_uppercase())
        || !target.starts_with('/')
    {
        return Err(ReadError::Malformed);
    }
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target.to_string(), String::new()),
    };
    let mut headers = Vec::new();
    for line in lines {
        let (k, v) = line.split_once(':').ok_or(ReadError::Malformed)?;
        if k.is_empty() || k.bytes().any(|b| b.is_ascii_whitespace()) {
            return Err(ReadError::Malformed);
        }
        headers.push((k.to_ascii_lowercase(), v.trim().to_string()));
    }
    let request = Request {
        method: method.to_string(),
        path,
        query,
        headers,
        body: Vec::new(),
    };
    if request
        .headers
        .iter()
        .any(|(k, _)| k == "transfer-encoding")
    {
        return Err(ReadError::Malformed);
    }
    let length = match request.single("content-length") {
        Single::Missing => 0,
        Single::One(v) => v.parse::<usize>().map_err(|_| ReadError::Malformed)?,
        Single::Repeated => return Err(ReadError::Malformed),
    };
    if length > MAX_BODY {
        return Err(ReadError::TooLarge(Box::new(request)));
    }
    let mut body = buf[head_end + 4..].to_vec();
    while body.len() < length {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return Err(ReadError::Closed),
            Ok(n) => body.extend_from_slice(&chunk[..n]),
        }
    }
    if body.len() > length {
        // A second request on the same connection: refused (one per connection).
        return Err(ReadError::Malformed);
    }
    Ok(Request { body, ..request })
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// A body written by the route itself after the head.
pub type Writer = Box<dyn FnOnce(&mut dyn Write) -> std::io::Result<()> + Send>;

pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// When set, written after the head in place of `body`, with no
    /// `Content-Length` but the route's own.
    pub stream: Option<Writer>,
}

impl std::fmt::Debug for Response {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Response")
            .field("status", &self.status)
            .field("headers", &self.headers)
            .field("body", &self.body.len())
            .field("stream", &self.stream.is_some())
            .finish()
    }
}

impl Response {
    pub fn empty(status: u16) -> Self {
        Self::bytes(status, None, Vec::new())
    }

    pub fn bytes(status: u16, content_type: Option<&str>, body: Vec<u8>) -> Self {
        Self {
            status,
            headers: content_type
                .map(|t| vec![("Content-Type".to_string(), t.to_string())])
                .unwrap_or_default(),
            body,
            stream: None,
        }
    }

    pub fn json(status: u16, value: &serde_json::Value) -> Self {
        let body = serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec());
        Self::bytes(status, Some("application/json"), body)
    }

    /// An answer whose body `write` produces as it goes.
    pub fn streamed(status: u16, content_type: &str, write: Writer) -> Self {
        Self {
            stream: Some(write),
            ..Self::bytes(status, Some(content_type), Vec::new())
        }
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    pub fn write_to(self, out: &mut impl Write) -> std::io::Result<()> {
        let mut head = format!("HTTP/1.1 {} {}\r\n", self.status, reason(self.status));
        for (k, v) in &self.headers {
            head.push_str(&format!("{k}: {v}\r\n"));
        }
        // No answer is ever to be read as another type than it says (H11).
        head.push_str("X-Content-Type-Options: nosniff\r\n");
        if self.stream.is_none() {
            head.push_str(&format!("Content-Length: {}\r\n", self.body.len()));
        }
        head.push_str("Connection: close\r\n\r\n");
        out.write_all(head.as_bytes())?;
        match self.stream {
            Some(write) => {
                out.flush()?;
                write(out)?;
            }
            None => out.write_all(&self.body)?,
        }
        out.flush()
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        206 => "Partial Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        410 => "Gone",
        416 => "Range Not Satisfiable",
        422 => "Unprocessable Content",
        426 => "Upgrade Required",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        507 => "Insufficient Storage",
        _ => "Status",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(raw: &str) -> Result<Request, ReadError> {
        read_request(&mut raw.as_bytes())
    }

    #[test]
    fn reads_a_simple_get() {
        let r = read("GET /v1/hello?x=1 HTTP/1.1\r\nHost: 127.0.0.1:1\r\nOrigin: o\r\n\r\n");
        let r = r.unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(
            (r.method.as_str(), r.path.as_str(), r.query.as_str()),
            ("GET", "/v1/hello", "x=1")
        );
        assert_eq!(r.single("host"), Single::One("127.0.0.1:1"));
        assert_eq!(r.single("cookie"), Single::Missing);
    }

    #[test]
    fn reads_a_body_by_length() {
        let r = read("POST /v1/probe HTTP/1.1\r\nContent-Length: 4\r\n\r\nabcd");
        assert_eq!(r.map(|r| r.body), Ok(b"abcd".to_vec()));
    }

    #[test]
    fn keeps_repeated_headers_visible() {
        let r = read("GET / HTTP/1.1\r\nHost: a\r\nHost: b\r\n\r\n");
        assert_eq!(r.map(|r| r.single("host") == Single::Repeated), Ok(true));
    }

    #[test]
    fn refuses_what_it_should() {
        let big_head = format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(MAX_HEAD + 10));
        let big_body = format!(
            "POST / HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
            MAX_BODY + 1
        );
        for (raw, want) in [
            (big_head.as_str(), ReadError::Malformed),
            (
                "POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n",
                ReadError::Malformed,
            ),
            (
                "POST / HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 1\r\n\r\na",
                ReadError::Malformed,
            ),
            (
                "POST / HTTP/1.1\r\nContent-Length: x\r\n\r\n",
                ReadError::Malformed,
            ),
            (
                "GET / HTTP/1.1\r\n\r\nGET / HTTP/1.1\r\n\r\n",
                ReadError::Malformed,
            ),
            ("GET http://evil/ HTTP/1.1\r\n\r\n", ReadError::Malformed),
            ("get / HTTP/1.1\r\n\r\n", ReadError::Malformed),
            ("GET / HTTP/2\r\n\r\n", ReadError::Malformed),
            ("GET /  HTTP/1.1\r\n\r\n", ReadError::Malformed),
            (
                "GET / HTTP/1.1\r\nBad Header: x\r\n\r\n",
                ReadError::Malformed,
            ),
            ("GET / HTTP/1.1\r\nHost: a\r\n", ReadError::Closed),
            (
                "POST / HTTP/1.1\r\nContent-Length: 9\r\n\r\nabc",
                ReadError::Closed,
            ),
        ] {
            assert_eq!(read(raw).err(), Some(want), "{}", &raw[..raw.len().min(60)]);
        }
        assert!(matches!(read(&big_body), Err(ReadError::TooLarge(r)) if r.method == "POST"));
    }

    #[test]
    fn writes_status_headers_and_length() {
        let mut out = Vec::new();
        let r = Response::empty(204).header("Vary", "Origin");
        assert!(r.write_to(&mut out).is_ok());
        let text = String::from_utf8_lossy(&out);
        assert!(text.starts_with("HTTP/1.1 204 No Content\r\n"));
        assert!(text.contains("Vary: Origin\r\n"));
        assert!(text.ends_with("Content-Length: 0\r\nConnection: close\r\n\r\n"));
    }

    #[test]
    fn a_streamed_answer_has_no_length_of_its_own() {
        let mut out = Vec::new();
        let r = Response::streamed(
            200,
            "application/x-ndjson",
            Box::new(|w| w.write_all(b"{}\n{}\n")),
        );
        assert!(r.write_to(&mut out).is_ok());
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("Content-Type: application/x-ndjson\r\n"));
        assert!(!text.contains("Content-Length"));
        assert!(text.ends_with("Connection: close\r\n\r\n{}\n{}\n"));
    }
}
