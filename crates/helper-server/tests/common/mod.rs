//! Shared by the server's Phase 2 tests: a fake helper on a free port, and
//! calls over a real socket. Every JSON answer can be saved for the
//! contract's checker: with `CONTRACT_ANSWERS=<folder>`, each `keep` call
//! writes `{ "def": …, "value": … }` there, and
//! `python contract/v1/check.py --answers <folder>` checks them all.
#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use fake_ytdlp::youtube::FakeYouTube;
use helper_core::Activity;
use helper_core::engine::Engine;
use helper_server::{Config, bind, fake, serve};
use serde_json::{Value, json};

pub const O: &str = "https://offcut-one.vercel.app";

pub struct Fake {
    pub port: u16,
    pub youtube: FakeYouTube,
    pub engine: Arc<Engine>,
    pub cfg: Config,
}

/// A fake helper with its own folder, and the engine's waits set to nothing.
pub fn start(tag: &str) -> Fake {
    start_with(tag, |_| {})
}

pub fn start_with(tag: &str, adjust: impl FnOnce(&mut Engine)) -> Fake {
    start_cfg(tag, adjust, |_| {})
}

/// As [`start_with`], and the server's own settings can be changed too.
pub fn start_cfg(
    tag: &str,
    adjust: impl FnOnce(&mut Engine),
    tune: impl FnOnce(&mut Config),
) -> Fake {
    let activity = Activity::new();
    let dir = fake::temp_data_dir(tag);
    let _ = std::fs::remove_dir_all(&dir);
    let (mut engine, youtube) =
        fake::engine(dir, Arc::clone(&activity)).unwrap_or_else(|e| panic!("fake: {e}"));
    engine.timing.retry_pause = Duration::ZERO;
    engine.timing.resume_pause = Duration::from_millis(10);
    engine.set_free_bytes(Some(500_000_000_000));
    adjust(&mut engine);
    let mut cfg = Config::with_engine(engine, activity);
    cfg.fake = true;
    tune(&mut cfg);
    let (listener, port) = bind(&[0]).unwrap_or_else(|e| panic!("bind: {e}"));
    let served = cfg.clone();
    std::thread::spawn(move || serve(listener, port, served));
    Fake {
        port,
        youtube,
        engine: Arc::clone(&cfg.engine),
        cfg,
    }
}

pub struct Answer {
    pub status: u16,
    pub head: String,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn header(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case(name).then(|| v.trim().to_string())
        })
    }

    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    /// The error code of an error answer.
    pub fn code(&self) -> String {
        self.json()["error"]["code"]
            .as_str()
            .unwrap_or("")
            .to_string()
    }
}

pub fn send(port: u16, raw: &[u8], timeout: Duration) -> Answer {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap_or_else(|e| panic!("connect: {e}"));
    let _ = s.set_read_timeout(Some(timeout));
    let _ = s.write_all(raw);
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    let split = out
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .unwrap_or(out.len());
    let head = String::from_utf8_lossy(&out[..split]).to_string();
    let status = head
        .split(' ')
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let body = out.get(split + 4..).map(<[u8]>::to_vec).unwrap_or_default();
    Answer { status, head, body }
}

fn head(method: &str, port: u16, path: &str, extra: &str, len: usize) -> String {
    format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {O}\r\nX-Offcut-Helper: 1\r\nContent-Length: {len}\r\n{extra}\r\n"
    )
}

pub fn get(port: u16, path: &str) -> Answer {
    get_with(port, path, "")
}

pub fn get_with(port: u16, path: &str, extra: &str) -> Answer {
    send(
        port,
        head("GET", port, path, extra, 0).as_bytes(),
        Duration::from_secs(60),
    )
}

pub fn post(port: u16, path: &str, body: &str) -> Answer {
    let mut raw = head(
        "POST",
        port,
        path,
        "Content-Type: application/json\r\n",
        body.len(),
    )
    .into_bytes();
    raw.extend_from_slice(body.as_bytes());
    send(port, &raw, Duration::from_secs(60))
}

pub fn delete(port: u16, path: &str) -> Answer {
    send(
        port,
        head("DELETE", port, path, "", 0).as_bytes(),
        Duration::from_secs(60),
    )
}

/// `POST /v1/probe` for a scripted ID.
pub fn probe(port: u16, id: &str) -> Answer {
    post(
        port,
        "/v1/probe",
        &json!({ "url": format!("https://youtu.be/{id}") }).to_string(),
    )
}

/// Saves an answer for `check.py --answers` when `CONTRACT_ANSWERS` is set.
pub fn keep(def: &str, value: &Value) {
    static N: AtomicU32 = AtomicU32::new(0);
    let Some(dir) = std::env::var_os("CONTRACT_ANSWERS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let _ = std::fs::create_dir_all(&dir);
    let n = N.fetch_add(1, Ordering::SeqCst);
    let name = format!("{}-{def}-{n}.json", std::process::id());
    let _ = std::fs::write(
        dir.join(name),
        json!({ "def": def, "value": value }).to_string(),
    );
}

/// Keeps an error answer and returns its code.
pub fn keep_error(a: &Answer) -> String {
    keep("error", &a.json());
    a.code()
}
