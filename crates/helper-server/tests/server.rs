//! The server over a real socket on 127.0.0.1: the contract's §2 checks,
//! `hello` (§4), and the error body (§3).

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use helper_core::Origins;
use helper_server::{Config, bind, serve};
use serde_json::Value;

const O: &str = "https://offcut-one.vercel.app";

fn start(origins: Origins) -> u16 {
    let (listener, port) = bind(&[0]).unwrap_or_else(|e| panic!("bind: {e}"));
    let cfg = Config {
        origins,
        ..Config::for_this_build()
    };
    cfg.engine.set_free_bytes(Some(123_456_789));
    std::thread::spawn(move || serve(listener, port, cfg));
    port
}

struct Answer {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Answer {
    fn header(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case(name).then(|| v.trim().to_string())
        })
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

fn send(port: u16, raw: &str) -> Answer {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap_or_else(|e| panic!("connect: {e}"));
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = s.write_all(raw.as_bytes());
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

fn get(port: u16, path: &str, extra: &str) -> Answer {
    send(
        port,
        &format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{extra}\r\n"),
    )
}

fn good(port: u16, path: &str) -> Answer {
    get(
        port,
        path,
        &format!("Origin: {O}\r\nX-Offcut-Helper: 1\r\n"),
    )
}

#[test]
fn hello_answers_with_cors_and_the_contracts_fields() {
    let port = start(Origins::release());
    let a = good(port, "/v1/hello");
    assert_eq!(a.status, 200);
    assert_eq!(a.header("Access-Control-Allow-Origin").as_deref(), Some(O));
    assert_eq!(a.header("Vary").as_deref(), Some("Origin"));
    assert_eq!(
        a.header("Cross-Origin-Resource-Policy").as_deref(),
        Some("cross-origin")
    );
    assert_eq!(a.header("Cache-Control").as_deref(), Some("no-store"));
    assert_eq!(
        a.header("Content-Type").as_deref(),
        Some("application/json")
    );
    let h = a.json();
    assert_eq!(h["app"], "offcut-helper");
    assert_eq!(h["api"], 1);
    assert_eq!(h["free_bytes"], 123_456_789);
    assert_eq!(h["caps"]["max_duration_ms"], 14_400_000);
    assert_eq!(h["busy"], false);
    assert_eq!(h["update"]["state"], "none");
    assert!(h.get("fake").is_none());
}

/// The same field names as the contract's own example, at every level.
#[test]
fn hello_has_exactly_the_examples_keys() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../contract/v1/examples/hello.json"
    );
    let example: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap_or_default())
        .unwrap_or_default();
    let port = start(Origins::release());
    let h = good(port, "/v1/hello").json();
    fn keys(v: &Value) -> Vec<String> {
        let mut k: Vec<String> = v
            .as_object()
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default();
        k.sort();
        k
    }
    let want = &example["value"];
    assert!(!keys(want).is_empty());
    assert_eq!(keys(&h), keys(want));
    for part in ["caps", "tools", "update"] {
        assert_eq!(keys(&h[part]), keys(&want[part]), "{part}");
    }
}

#[test]
fn refusals_are_403_without_cors() {
    let port = start(Origins::release());
    let cases = [
        format!(
            "GET /v1/hello HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: https://evil.example\r\nX-Offcut-Helper: 1\r\n\r\n"
        ),
        format!("GET /v1/hello HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Offcut-Helper: 1\r\n\r\n"),
        format!(
            "GET /v1/hello HTTP/1.1\r\nHost: localhost:{port}\r\nOrigin: {O}\r\nX-Offcut-Helper: 1\r\n\r\n"
        ),
        format!(
            "GET /v1/hello HTTP/1.1\r\nHost: evil.example\r\nOrigin: {O}\r\nX-Offcut-Helper: 1\r\n\r\n"
        ),
        format!("GET /v1/hello HTTP/1.1\r\nOrigin: {O}\r\nX-Offcut-Helper: 1\r\n\r\n"),
        format!(
            "OPTIONS /v1/hello HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: https://evil.example\r\n\r\n"
        ),
    ];
    for raw in cases {
        let a = send(port, &raw);
        assert_eq!(a.status, 403, "{raw}");
        assert!(a.header("Access-Control-Allow-Origin").is_none(), "{raw}");
        assert!(a.body.is_empty(), "{raw}");
    }
}

#[test]
fn a_missing_header_is_403_that_the_page_can_read() {
    let port = start(Origins::release());
    let a = get(port, "/v1/hello", &format!("Origin: {O}\r\n"));
    assert_eq!(a.status, 403);
    assert_eq!(a.header("Access-Control-Allow-Origin").as_deref(), Some(O));
}

#[test]
fn preflight_names_the_methods_and_header() {
    let port = start(Origins::release());
    let a = send(
        port,
        &format!(
            "OPTIONS /v1/jobs HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {O}\r\nAccess-Control-Request-Method: POST\r\nAccess-Control-Request-Headers: x-offcut-helper\r\n\r\n"
        ),
    );
    assert_eq!(a.status, 204);
    assert_eq!(a.header("Access-Control-Allow-Origin").as_deref(), Some(O));
    assert_eq!(
        a.header("Access-Control-Allow-Methods").as_deref(),
        Some("GET, POST, DELETE, OPTIONS")
    );
    assert_eq!(
        a.header("Access-Control-Allow-Headers").as_deref(),
        Some("x-offcut-helper, content-type")
    );
    assert_eq!(a.header("Access-Control-Max-Age").as_deref(), Some("600"));
}

#[test]
fn unknown_paths_and_unbuilt_calls_answer_the_contracts_errors() {
    let port = start(Origins::release());
    let a = good(port, "/v1/nothing");
    assert_eq!(a.status, 404);
    assert_eq!(a.json()["error"]["code"], "not_found");
    assert_eq!(a.header("Access-Control-Allow-Origin").as_deref(), Some(O));
    // The helper's own update comes with H14: until then, `not_supported`.
    let b = send(
        port,
        &format!(
            "POST /v1/update HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {O}\r\nX-Offcut-Helper: 1\r\n\r\n"
        ),
    );
    assert_eq!(b.status, 501);
    assert_eq!(b.json()["error"]["code"], "not_supported");
    assert_eq!(b.json()["error"]["action"], "none");
}

#[test]
fn a_body_over_16_kb_is_bad_request_after_the_checks() {
    let port = start(Origins::release());
    let big = 16 * 1024 + 1;
    let ok_origin = format!(
        "POST /v1/probe HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {O}\r\nX-Offcut-Helper: 1\r\nContent-Length: {big}\r\n\r\n"
    );
    let a = send(port, &ok_origin);
    assert_eq!(a.status, 400);
    assert_eq!(a.json()["error"]["code"], "bad_request");
    assert_eq!(a.header("Access-Control-Allow-Origin").as_deref(), Some(O));
    let bad_origin = format!(
        "POST /v1/probe HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: https://evil.example\r\nX-Offcut-Helper: 1\r\nContent-Length: {big}\r\n\r\n"
    );
    assert_eq!(send(port, &bad_origin).status, 403);
}

#[test]
fn malformed_requests_get_a_bare_400() {
    let port = start(Origins::release());
    for raw in [
        "GARBAGE\r\n\r\n".to_string(),
        format!(
            "POST /v1/probe HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {O}\r\nTransfer-Encoding: chunked\r\n\r\n"
        ),
    ] {
        let a = send(port, &raw);
        assert_eq!(a.status, 400, "{raw}");
        assert!(a.header("Access-Control-Allow-Origin").is_none());
    }
}

#[test]
fn dev_origins_only_when_allowed() {
    let dev = start(Origins {
        exact: vec![],
        dev: true,
    });
    let a = get(
        dev,
        "/v1/hello",
        "Origin: http://localhost:5173\r\nX-Offcut-Helper: 1\r\n",
    );
    assert_eq!(a.status, 200);
    let release = start(Origins::release());
    let b = get(
        release,
        "/v1/hello",
        "Origin: http://localhost:5173\r\nX-Offcut-Helper: 1\r\n",
    );
    assert_eq!(b.status, 403);
}

#[test]
fn bind_takes_the_next_port_when_one_is_taken() {
    let (_held, taken) = bind(&[0]).unwrap_or_else(|e| panic!("{e}"));
    let (_l, port) = bind(&[taken, 0]).unwrap_or_else(|e| panic!("{e}"));
    assert_ne!(port, taken);
    assert!(bind(&[taken]).is_err());
}

#[test]
fn many_callers_at_once_are_all_answered() {
    let port = start(Origins::release());
    let threads: Vec<_> = (0..20)
        .map(|_| std::thread::spawn(move || good(port, "/v1/hello").status))
        .collect();
    for t in threads {
        assert_eq!(t.join().unwrap_or(0), 200);
    }
}
