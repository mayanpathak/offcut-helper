//! The security pass (H11) over every endpoint, against the fake helper:
//! the §2 checks refuse before any work, wrong methods and odd paths find
//! nothing, every answer carries its safety headers, the port cannot be
//! shared, and no answer but the probe's own carries the video's ID or a
//! media link (D-13, contract §9).

mod common;

use std::time::{Duration, Instant};

use common::{Answer, Fake, O, get, keep, post, probe, send, start};
use serde_json::json;

/// Every call of the contract, with a real probe and job where needed.
fn endpoints(probe_id: &str, job_id: &str) -> Vec<(&'static str, String)> {
    vec![
        ("GET", "/v1/hello".into()),
        ("POST", "/v1/update".into()),
        ("POST", "/v1/probe".into()),
        ("GET", format!("/v1/probes/{probe_id}/thumbnail")),
        ("GET", format!("/v1/probes/{probe_id}/captions")),
        ("GET", format!("/v1/probes/{probe_id}/stills")),
        ("GET", format!("/v1/probes/{probe_id}/stills/0")),
        ("POST", "/v1/jobs".into()),
        ("GET", "/v1/jobs".into()),
        ("GET", format!("/v1/jobs/{job_id}")),
        ("GET", format!("/v1/jobs/{job_id}/events")),
        ("GET", format!("/v1/jobs/{job_id}/files/0")),
        ("POST", format!("/v1/jobs/{job_id}/received")),
        ("POST", format!("/v1/jobs/{job_id}/release")),
        ("DELETE", format!("/v1/jobs/{job_id}")),
    ]
}

fn raw(method: &str, path: &str, headers: &str) -> String {
    format!("{method} {path} HTTP/1.1\r\n{headers}Content-Length: 0\r\n\r\n")
}

fn call(port: u16, method: &str, path: &str, headers: &str) -> Answer {
    send(
        port,
        raw(method, path, headers).as_bytes(),
        Duration::from_secs(10),
    )
}

#[test]
fn every_endpoint_refuses_a_wrong_host_origin_or_header_before_any_work() {
    let f = start("sec-refuse");
    let (pid, jid) = ("a".repeat(32), "b".repeat(32));
    let host = format!("Host: 127.0.0.1:{}\r\n", f.port);
    let origin = format!("Origin: {O}\r\n");
    let header = "X-Offcut-Helper: 1\r\n";
    let cases = [
        ("no origin", format!("{host}{header}"), false),
        (
            "another site",
            format!("{host}Origin: https://evil.example\r\n{header}"),
            false,
        ),
        (
            "a look-alike",
            format!("{host}Origin: https://offcut-one.vercel.app.evil.example\r\n{header}"),
            false,
        ),
        ("no header", format!("{host}{origin}"), true),
        (
            "header 2",
            format!("{host}{origin}X-Offcut-Helper: 2\r\n"),
            true,
        ),
        (
            "named host",
            format!("Host: localhost:{}\r\n{origin}{header}", f.port),
            false,
        ),
        (
            "other port",
            format!("Host: 127.0.0.1:1\r\n{origin}{header}"),
            false,
        ),
        ("two hosts", format!("{host}{host}{origin}{header}"), false),
        (
            "two origins",
            format!("{host}{origin}{origin}{header}"),
            false,
        ),
    ];
    for (method, path) in endpoints(&pid, &jid) {
        for (why, headers, cors) in &cases {
            let a = call(f.port, method, &path, headers);
            assert_eq!(a.status, 403, "{method} {path}: {why}");
            assert!(a.body.is_empty(), "{method} {path}: {why}");
            let allowed = a.header("Access-Control-Allow-Origin");
            assert_eq!(allowed.is_some(), *cors, "{method} {path}: {why}");
        }
    }
    // Nothing was started: no probe, no job, no request to YouTube.
    assert!(f.engine.probes.is_empty());
    assert!(f.engine.jobs.all().is_empty());
    assert_eq!(f.youtube.hits_under("/"), 0);
}

#[test]
fn wrong_methods_and_odd_paths_find_nothing() {
    let f = start("sec-paths");
    let pid = probe(f.port, "FAKEok00001").json()["probe_id"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let ok = format!(
        "Host: 127.0.0.1:{}\r\nOrigin: {O}\r\nX-Offcut-Helper: 1\r\n",
        f.port
    );
    for (method, path) in [
        ("PUT", "/v1/hello".to_string()),
        ("PATCH", "/v1/jobs".to_string()),
        ("DELETE", "/v1/hello".to_string()),
        ("POST", format!("/v1/probes/{pid}/captions")),
        ("GET", "/v1/probe".to_string()),
        ("GET", "/v1//hello".to_string()),
        ("GET", "/v1/hello/".to_string()),
        ("GET", "/V1/HELLO".to_string()),
        ("GET", "/v1/probes/../hello".to_string()),
        ("GET", format!("/v1/probes/{}/stills", pid.to_uppercase())),
        ("GET", format!("/v1/probes/{pid}x/stills")),
        ("GET", "/v1/jobs/..%2F..%2Fhello".to_string()),
        ("GET", format!("/v1/jobs/{}/files/0", "c".repeat(32))),
        ("GET", format!("/v1/jobs/{}/files/9999", "c".repeat(32))),
    ] {
        let a = call(f.port, method, &path, &ok);
        assert_eq!(a.status, 404, "{method} {path}");
        assert_eq!(a.code(), "not_found", "{method} {path}");
        keep("error", &a.json());
    }
}

/// The page's own calls, as F6 will make them; returns every answer.
fn a_whole_session(f: &Fake) -> Vec<(String, Answer)> {
    let mut out = Vec::new();
    let p = probe(f.port, "FAKEok00001");
    let pid = p.json()["probe_id"].as_str().unwrap_or("").to_string();
    for path in [
        "/v1/hello".to_string(),
        format!("/v1/probes/{pid}/thumbnail"),
        format!("/v1/probes/{pid}/captions"),
        format!("/v1/probes/{pid}/stills"),
        format!("/v1/probes/{pid}/stills/0"),
    ] {
        out.push((path.clone(), get(f.port, &path)));
    }
    let body = json!({ "probe_id": pid, "height": 1080, "accept": ["avc1"], "max_duration_ms": 9_000_000 });
    let made = post(f.port, "/v1/jobs", &body.to_string());
    let jid = made.json()["job_id"].as_str().unwrap_or("").to_string();
    out.push(("POST /v1/jobs".into(), made));
    out.push((
        "events".into(),
        get(f.port, &format!("/v1/jobs/{jid}/events")),
    ));
    out.push(("job".into(), get(f.port, &format!("/v1/jobs/{jid}"))));
    out.push(("jobs".into(), get(f.port, "/v1/jobs")));
    out.push((
        "file".into(),
        get(f.port, &format!("/v1/jobs/{jid}/files/0")),
    ));
    for id in ["FAKEprivat1", "FAKEbroken1", "FAKEnonet01", "FAKElive001"] {
        out.push((format!("refused probe {id}"), probe(f.port, id)));
    }
    let no_caps = probe(f.port, "FAKEnocaps1").json()["probe_id"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let path = format!("/v1/probes/{no_caps}/captions");
    out.push((path.clone(), get(f.port, &path)));
    out.push((
        "received".into(),
        post(f.port, &format!("/v1/jobs/{jid}/received"), ""),
    ));
    out
}

#[test]
fn answers_carry_their_safety_headers_and_no_id_or_media_link() {
    let f = start("sec-leaks");
    let youtube_host = f.youtube.base().trim_start_matches("http://").to_string();
    let answers = a_whole_session(&f);
    assert!(answers.len() > 15);
    for (what, a) in &answers {
        assert!((200..300).contains(&a.status) || a.status >= 400, "{what}");
        assert_eq!(
            a.header("X-Content-Type-Options").as_deref(),
            Some("nosniff"),
            "{what}"
        );
        assert_eq!(
            a.header("Cache-Control").as_deref(),
            Some("no-store"),
            "{what}"
        );
        assert_eq!(
            a.header("Access-Control-Allow-Origin").as_deref(),
            Some(O),
            "{what}"
        );
        assert_eq!(a.header("Vary").as_deref(), Some("Origin"), "{what}");
        assert!(a.header("Set-Cookie").is_none(), "{what}");
        // D-13: the media's text never names the video or its links. The
        // file (`file`) is the stand-in's bytes; the thumbnail and sheet
        // are images.
        let text = format!("{}\n{}", a.head, String::from_utf8_lossy(&a.body));
        for secret in [
            "FAKEok00001",
            "FAKEprivat1",
            "FAKEnocaps1",
            &youtube_host,
            "/media/",
            "?gen=",
        ] {
            assert!(!text.contains(secret), "{what} names {secret}");
        }
    }
    // Nothing named after the video on disk either.
    let mut names = Vec::new();
    let mut stack = vec![f.engine.data_dir.clone()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            names.push(e.file_name().to_string_lossy().into_owned());
            if e.path().is_dir() {
                stack.push(e.path());
            }
        }
    }
    assert!(names.iter().all(|n| !n.contains("FAKE")), "{names:?}");
}

#[test]
fn the_helpers_port_cannot_be_taken_while_it_serves() {
    let f = start("sec-port");
    assert!(helper_server::bind(&[f.port]).is_err());
    assert!(std::net::TcpListener::bind(("127.0.0.1", f.port)).is_err());
    let began = Instant::now();
    assert_eq!(get(f.port, "/v1/hello").status, 200);
    assert!(began.elapsed() < Duration::from_secs(5));
}
