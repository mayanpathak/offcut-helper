//! The log after real use (plan D-13, H15): a fake helper probes a video,
//! is refused another, downloads one whole and has a job fail. The log
//! then says what happened, and holds nothing of what was asked for: no
//! link, no video ID, no title, no channel, no ID the page was given.
//!
//! This file is its own program, so the log it starts is its own.

mod common;

use std::time::{Duration, Instant};

use common::{get, post, probe, start};
use helper_core::log;
use serde_json::{Value, json};

fn job(port: u16, probe_id: &str) -> Value {
    let body = json!({
        "probe_id": probe_id, "height": 1080, "accept": ["avc1"], "max_duration_ms": 9_000_000
    });
    let made = post(port, "/v1/jobs", &body.to_string());
    assert_eq!(made.status, 201, "{}", String::from_utf8_lossy(&made.body));
    let id = made.json()["job_id"].as_str().unwrap_or("").to_string();
    let began = Instant::now();
    loop {
        let state = get(port, &format!("/v1/jobs/{id}")).json();
        if matches!(
            state["state"].as_str(),
            Some("ready" | "failed" | "cancelled")
        ) {
            return state;
        }
        assert!(
            began.elapsed() < Duration::from_secs(60),
            "the job did not end"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn the_log_says_what_happened_and_never_for_which_video() {
    let dir = std::env::temp_dir().join(format!("server-log-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    log::init(&dir);
    let f = start("log");

    // A probe that works, with a title and a channel of its own.
    let good = probe(f.port, "FAKEok00001");
    assert_eq!(good.status, 200);
    let seen = good.json();
    // Probes that are refused, each for its own reason.
    assert_eq!(probe(f.port, "FAKEprivat1").code(), "private");
    assert_eq!(probe(f.port, "FAKEbroken1").code(), "extract_failed");
    let not_a_link = post(
        f.port,
        "/v1/probe",
        r#"{"url":"https://example.com/watch?v=x"}"#,
    );
    assert_eq!(not_a_link.code(), "link_not_supported");
    // A download that ends well.
    let probe_id = seen["probe_id"].as_str().unwrap_or("").to_string();
    let done = job(f.port, &probe_id);
    assert_eq!(done["state"], "ready", "{done}");
    // A job that is refused (no such probe).
    let none = post(
        f.port,
        "/v1/jobs",
        &json!({ "probe_id": "0".repeat(32), "height": 720, "accept": ["avc1"] }).to_string(),
    );
    assert!(none.status >= 400);

    let text = std::fs::read_to_string(dir.join(log::FILE)).unwrap_or_default();
    // What happened is there…
    for wanted in [
        " probe ms=",
        " error at=probe code=private\n",
        " error at=probe code=extract_failed\n",
        " error at=probe code=link_not_supported\n",
        " job_start kind=whole pieces=1 height=1080\n",
        " job_end state=ready bytes=",
        " error at=job code=",
    ] {
        assert!(text.contains(wanted), "missing {wanted:?} in:\n{text}");
    }
    // …and nothing of what was asked for.
    let title = seen["title"].as_str().unwrap_or("");
    let channel = seen["channel"].as_str().unwrap_or("");
    let job_id = done["job_id"].as_str().unwrap_or("");
    assert!(title.len() > 3 && channel.len() > 3 && job_id.len() == 32);
    let lower = text.to_lowercase();
    for secret in [
        "FAKEok00001",
        "FAKEprivat1",
        "FAKEbroken1",
        "example.com",
        "youtu",
        "http",
        "://",
        "watch",
        title,
        channel,
        probe_id.as_str(),
        job_id,
    ] {
        assert!(
            !lower.contains(&secret.to_lowercase()),
            "the log holds {secret:?}:\n{text}"
        );
    }
    // Every line is a time, a name, and `key=value` fields of plain characters.
    for line in text.lines() {
        let mut parts = line.split(' ');
        let (time, name) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        assert!(time.len() == 20 && time.ends_with('Z'), "{line}");
        assert!(
            name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
            "{line}"
        );
        for field in parts {
            let (key, value) = field.split_once('=').unwrap_or(("", ""));
            let plain = |s: &str| {
                !s.is_empty()
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || b == b'-')
            };
            assert!(plain(key) && plain(value), "{line}");
        }
    }
    // The same errors are what "Copy details" will show, newest first.
    let last = log::last_errors();
    assert!(last.len() >= 4);
    assert_eq!(last[0].place, "job");
    assert!(
        last.iter()
            .any(|e| (e.place, e.code) == ("probe", "private"))
    );
    let _ = std::fs::remove_dir_all(&dir);
}
