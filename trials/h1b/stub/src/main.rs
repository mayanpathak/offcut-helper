//! Trial B (H1b): a bare test program that stands where the helper will.
//!
//! It answers a test web page on 127.0.0.1 (three fixed ports), checks the
//! page's origin and the Host header, streams a generated dummy file, and
//! registers a link (`helper-trial://start`) that starts it. It downloads
//! nothing and touches no video. Everything it measures goes to its log:
//! `%LOCALAPPDATA%\HelperTrial\log.txt`.
//!
//! `helper-trial.exe --uninstall` removes the link and the log folder.

use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const PORTS: [u16; 3] = [38917, 41873, 46391];
/// The only website that may call. A local override exists for a dry run.
const ALLOWED_ORIGIN: &str = "https://mayanpathak.github.io";
const HEADER: &str = "x-helper-trial";
const SCHEME: &str = "helper-trial";
const MAX_HEAD: usize = 16 * 1024;
const MAX_REPORT: usize = 64 * 1024;
const MAX_FILE: u64 = 6 * 1024 * 1024 * 1024;

static START: OnceLock<Instant> = OnceLock::new();
static STARTED_UNIX_MS: OnceLock<u128> = OnceLock::new();
static BY_LINK: OnceLock<bool> = OnceLock::new();
static ORIGIN: OnceLock<String> = OnceLock::new();

fn unix_ms() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("HelperTrial")
}

fn log(line: &str) {
    let dir = data_dir();
    let _ = fs::create_dir_all(&dir);
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(dir.join("log.txt")) {
        let _ = writeln!(file, "{} {}", unix_ms(), line.replace(['\r', '\n'], " | "));
    }
    println!("{line}");
}

fn reg(args: &[&str]) -> bool {
    Command::new("reg").args(args).output().map(|o| o.status.success()).unwrap_or(false)
}

/// Registers `helper-trial://` for this Windows user only (no admin prompt).
fn register_link() {
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    let key = format!(r"HKCU\Software\Classes\{SCHEME}");
    let command = format!("\"{exe}\" \"%1\"");
    let ok = reg(&["add", &key, "/ve", "/d", "URL:Helper Trial", "/f"])
        && reg(&["add", &key, "/v", "URL Protocol", "/d", "", "/f"])
        && reg(&["add", &format!(r"{key}\shell\open\command"), "/ve", "/d", &command, "/f"]);
    log(&format!("link registered={ok}"));
}

fn uninstall() {
    let ok = reg(&["delete", &format!(r"HKCU\Software\Classes\{SCHEME}"), "/f"]);
    println!("link removed={ok}");
    let _ = fs::remove_dir_all(data_dir());
    println!("log folder removed");
}

/// True when another copy already answers on one of the ports.
fn already_running() -> bool {
    PORTS.iter().any(|port| {
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, *port));
        let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(300)) else {
            return false;
        };
        let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
        let request = format!(
            "GET /v1/hello HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {}\r\nX-Helper-Trial: 1\r\nConnection: close\r\n\r\n",
            ORIGIN.get().map(String::as_str).unwrap_or(ALLOWED_ORIGIN)
        );
        if stream.write_all(request.as_bytes()).is_err() {
            return false;
        }
        let mut answer = String::new();
        let _ = stream.read_to_string(&mut answer);
        answer.contains("\"app\":\"helper-trial\"")
    })
}

struct Request {
    method: String,
    path: String,
    query: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

fn read_request(stream: &mut TcpStream) -> Option<Request> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    let head_end = loop {
        if let Some(at) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
        if buf.len() > MAX_HEAD {
            return None;
        }
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let method = first.next()?.to_string();
    let target = first.next()?.to_string();
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target, String::new()),
    };
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    let length = headers
        .iter()
        .find(|(k, _)| k == "content-length")
        .and_then(|(_, v)| v.parse::<usize>().ok())
        .unwrap_or(0)
        .min(MAX_REPORT);
    let mut body = buf[head_end + 4..].to_vec();
    while body.len() < length {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(length);
    Some(Request { method, path, query, headers, body })
}

fn cors(origin: &str) -> String {
    format!(
        "Access-Control-Allow-Origin: {origin}\r\nVary: Origin\r\nAccess-Control-Expose-Headers: Content-Length, Content-Range\r\n"
    )
}

fn respond(stream: &mut TcpStream, status: &str, extra: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
}

/// `bytes=a-b` or `bytes=a-` against a file of `total` bytes.
fn parse_range(value: &str, total: u64) -> Option<(u64, u64)> {
    let spec = value.strip_prefix("bytes=")?;
    let (a, b) = spec.split_once('-')?;
    let start: u64 = a.parse().ok()?;
    let end: u64 = if b.is_empty() { total.checked_sub(1)? } else { b.parse().ok()? };
    (start <= end && end < total).then_some((start, end))
}

fn send_file(stream: &mut TcpStream, request: &Request, origin: &str) {
    let total = request
        .query
        .split('&')
        .find_map(|pair| pair.strip_prefix("bytes="))
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    if total == 0 || total > MAX_FILE {
        respond(stream, "400 Bad Request", &cors(origin), b"bytes");
        return;
    }
    let (status, start, end, range_line) = match request.header("range") {
        Some(value) => match parse_range(value, total) {
            Some((a, b)) => ("206 Partial Content", a, b, format!("Content-Range: bytes {a}-{b}/{total}\r\n")),
            None => {
                respond(stream, "416 Range Not Satisfiable", &cors(origin), b"");
                return;
            }
        },
        None => ("200 OK", 0, total - 1, String::new()),
    };
    let length = end - start + 1;
    let head = format!(
        "HTTP/1.1 {status}\r\n{}{range_line}Content-Type: application/octet-stream\r\nAccept-Ranges: bytes\r\nContent-Length: {length}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        cors(origin)
    );
    if stream.write_all(head.as_bytes()).is_err() {
        return;
    }
    // Generated bytes: each byte depends on its position, so the page can check a sample.
    let mut block = vec![0u8; 1024 * 1024];
    let began = Instant::now();
    let mut at = start;
    while at <= end {
        let n = ((end - at + 1) as usize).min(block.len());
        for (i, byte) in block[..n].iter_mut().enumerate() {
            let pos = at + i as u64;
            *byte = (pos ^ (pos >> 8) ^ (pos >> 16) ^ (pos >> 24) ^ (pos >> 32)) as u8;
        }
        if stream.write_all(&block[..n]).is_err() {
            log(&format!("file: client stopped at {at} of {total}"));
            return;
        }
        at += n as u64;
    }
    log(&format!("file: sent {length} bytes from {start} in {} ms", began.elapsed().as_millis()));
}

fn handle(mut stream: TcpStream, port: u16) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let Some(request) = read_request(&mut stream) else { return };
    let origin = request.header("origin").unwrap_or("").to_string();
    let host_ok = request.header("host") == Some(format!("127.0.0.1:{port}").as_str());
    let origin_ok = Some(&origin) == ORIGIN.get();
    if !host_ok || !origin_ok {
        log(&format!(
            "refused {} {} host_ok={host_ok} origin_ok={origin_ok} origin={origin:?} host={:?}",
            request.method,
            request.path,
            request.header("host")
        ));
        respond(&mut stream, "403 Forbidden", "", b"");
        return;
    }
    if request.method == "OPTIONS" {
        let asked: Vec<String> = request
            .headers
            .iter()
            .filter(|(k, _)| k.starts_with("access-control-request-"))
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        log(&format!("preflight {} asked: {}", request.path, asked.join("; ")));
        let extra = format!(
            "{}Access-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: {HEADER}, content-type\r\nAccess-Control-Max-Age: 600\r\n",
            cors(&origin)
        );
        respond(&mut stream, "204 No Content", &extra, b"");
        return;
    }
    if request.header(HEADER) != Some("1") {
        log(&format!("refused {} {}: the custom header is missing", request.method, request.path));
        respond(&mut stream, "403 Forbidden", &cors(&origin), b"");
        return;
    }
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/v1/hello") => {
            let body = format!(
                "{{\"app\":\"helper-trial\",\"version\":\"0.0.1\",\"pid\":{},\"port\":{port},\"uptime_ms\":{},\"started_unix_ms\":{},\"by_link\":{}}}",
                std::process::id(),
                START.get().map(|s| s.elapsed().as_millis()).unwrap_or(0),
                STARTED_UNIX_MS.get().copied().unwrap_or(0),
                BY_LINK.get().copied().unwrap_or(false)
            );
            let extra = format!("{}Content-Type: application/json\r\n", cors(&origin));
            respond(&mut stream, "200 OK", &extra, body.as_bytes());
        }
        ("GET", "/v1/file") => send_file(&mut stream, &request, &origin),
        ("POST", "/v1/report") => {
            log(&format!("report: {}", String::from_utf8_lossy(&request.body)));
            respond(&mut stream, "204 No Content", &cors(&origin), b"");
        }
        ("POST", "/v1/quit") => {
            respond(&mut stream, "204 No Content", &cors(&origin), b"");
            log("quit asked by the page");
            std::process::exit(0);
        }
        _ => respond(&mut stream, "404 Not Found", &cors(&origin), b""),
    }
}

fn main() {
    let _ = START.set(Instant::now());
    let _ = STARTED_UNIX_MS.set(unix_ms());
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--uninstall") {
        uninstall();
        return;
    }
    let by_link = args.iter().any(|a| a.starts_with(&format!("{SCHEME}:")));
    let _ = BY_LINK.set(by_link);
    let origin = std::env::var("HELPER_TRIAL_ORIGIN").unwrap_or_else(|_| ALLOWED_ORIGIN.to_string());
    let _ = ORIGIN.set(origin);
    // The link is accepted only in its one exact form.
    if by_link && !args.iter().any(|a| a == "helper-trial://start" || a == "helper-trial://start/") {
        log(&format!("link refused: {:?}", args));
        return;
    }
    log(&format!("start pid={} by_link={by_link} args={}", std::process::id(), args.len()));
    if already_running() {
        log("already running: this second start ends here");
        return;
    }
    register_link();
    let bound = PORTS.iter().find_map(|port| {
        TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, *port))).ok().map(|l| (l, *port))
    });
    let Some((listener, port)) = bound else {
        log("no port free: all three are taken");
        return;
    };
    log(&format!(
        "listening port={port} ready_after_ms={}",
        START.get().map(|s| s.elapsed().as_millis()).unwrap_or(0)
    ));
    println!();
    println!("Helper Trial is running. Keep this window open during the test.");
    println!("Close this window to stop it.");
    for stream in listener.incoming().flatten() {
        std::thread::spawn(move || handle(stream, port));
    }
}
