//! A job's care (contract §7): cancelling, resuming after a break or an
//! expired link, giving up after five tries, and the free-disk check.

mod common;

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use common::{Fake, O, delete, get, keep, keep_error, post, probe, start, start_with};
use helper_core::ytdlp::Source;
use serde_json::{Value, json};

fn probe_id(f: &Fake, video: &str) -> String {
    let p = probe(f.port, video);
    assert_eq!(p.status, 200, "{video}");
    p.json()["probe_id"].as_str().unwrap_or("").to_string()
}

fn start_job(f: &Fake, video: &str, height: u32) -> String {
    let pid = probe_id(f, video);
    let body = json!({ "probe_id": pid, "height": height, "accept": ["avc1"], "max_duration_ms": 9_000_000 });
    let made = post(f.port, "/v1/jobs", &body.to_string());
    assert_eq!(made.status, 201, "{}", String::from_utf8_lossy(&made.body));
    made.json()["job_id"].as_str().unwrap_or("").to_string()
}

/// Every line of a job's event stream until it ends.
fn all_events(port: u16, job: &str) -> Vec<Value> {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap_or_else(|e| panic!("{e}"));
    let _ = s.set_read_timeout(Some(Duration::from_secs(30)));
    let req = format!(
        "GET /v1/jobs/{job}/events HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {O}\r\nX-Offcut-Helper: 1\r\n\r\n"
    );
    let _ = s.write_all(req.as_bytes());
    let r = BufReader::new(s);
    r.lines()
        .map_while(Result::ok)
        .skip_while(|l| !l.is_empty())
        .skip(1)
        .map(|l| serde_json::from_str::<Value>(&l).unwrap_or(Value::Null))
        .inspect(|v| keep("eventLine", v))
        .collect()
}

fn states(lines: &[Value]) -> Vec<String> {
    lines
        .iter()
        .filter_map(|l| l["state"].as_str().map(str::to_string))
        .collect()
}

#[test]
fn a_cancel_stops_the_download_ends_the_stream_and_deletes_the_folder() {
    let f = start("care-cancel");
    let job = start_job(&f, "FAKEslow001", 720);
    let port = f.port;
    let reader = {
        let job = job.clone();
        std::thread::spawn(move || all_events(port, &job))
    };
    std::thread::sleep(Duration::from_millis(800));
    let dir = f.engine.data_dir.join("jobs").join(&job);
    assert!(dir.exists());
    let gone = delete(f.port, &format!("/v1/jobs/{job}"));
    assert_eq!(gone.status, 204);
    let lines = reader.join().unwrap_or_default();
    let s = states(&lines);
    assert_eq!(s.last().map(String::as_str), Some("cancelled"), "{s:?}");
    assert!(!s.contains(&"failed".to_string()));
    assert_eq!(lines.last().map(|l| l["error"].clone()), Some(Value::Null));
    // Forgotten, its folder deleted (its thread finishes the cleanup).
    let a = get(f.port, &format!("/v1/jobs/{job}"));
    assert_eq!((a.status, keep_error(&a).as_str()), (404, "not_found"));
    let began = Instant::now();
    while dir.exists() && began.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!dir.exists());
    assert_eq!(get(f.port, "/v1/hello").json()["busy"], json!(false));
    let again = delete(f.port, &format!("/v1/jobs/{job}"));
    assert_eq!(
        (again.status, keep_error(&again).as_str()),
        (404, "not_found")
    );
    // The helper takes a new job at once.
    let next = start_job(&f, "FAKEok00001", 1080);
    assert_eq!(
        states(&all_events(f.port, &next))
            .last()
            .map(String::as_str),
        Some("ready")
    );
    // Dropping a finished job deletes its file too.
    assert_eq!(delete(f.port, &format!("/v1/jobs/{next}")).status, 204);
    assert!(!f.engine.data_dir.join("jobs").join(&next).exists());
    assert_eq!(get(f.port, "/v1/jobs").json(), json!({ "jobs": [] }));
}

#[test]
fn a_break_in_the_middle_is_resumed_and_the_page_sees_downloading_throughout() {
    let f = start("care-drop");
    let job = start_job(&f, "FAKEdrop001", 720);
    let lines = all_events(f.port, &job);
    let s = states(&lines);
    assert_eq!(s.last().map(String::as_str), Some("ready"), "{s:?}");
    assert!(!s.iter().any(|x| x == "failed"));
    // One request broke in the middle; the next began where it stopped.
    assert_eq!(f.youtube.hits("/media/FAKEdrop001/136"), 2);
    let done: Vec<u64> = lines
        .iter()
        .filter_map(|l| l["bytes_done"].as_u64())
        .collect();
    assert!(done.windows(2).all(|w| w[0] <= w[1]), "{done:?}");
}

#[test]
fn expired_links_are_renewed_and_the_job_finishes() {
    let f = start("care-expire");
    let pid = probe_id(&f, "FAKEok00001");
    f.youtube.expire_links();
    let body = json!({ "probe_id": pid, "height": 1080, "accept": ["avc1"], "max_duration_ms": 9_000_000 });
    let made = post(f.port, "/v1/jobs", &body.to_string());
    let job = made.json()["job_id"].as_str().unwrap_or("").to_string();
    let lines = all_events(f.port, &job);
    assert_eq!(states(&lines).last().map(String::as_str), Some("ready"));
    // The old link answered 403 once; the fresh one served the file.
    assert!(f.youtube.hits("/media/FAKEok00001/137") >= 2);
}

/// A media host that accepts and at once closes every connection.
fn breaking_host() -> (String, Arc<AtomicU32>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let base = format!(
        "http://{}",
        listener
            .local_addr()
            .map(|a| a.to_string())
            .unwrap_or_default()
    );
    let count = Arc::new(AtomicU32::new(0));
    let seen = Arc::clone(&count);
    std::thread::spawn(move || {
        for s in listener.incoming().flatten() {
            seen.fetch_add(1, Ordering::SeqCst);
            drop(s);
        }
    });
    (base, count)
}

#[test]
fn after_five_tries_again_the_job_fails_with_the_reason() {
    let (base, count) = breaking_host();
    let f = start_with("care-five", |engine| {
        let base = base.clone();
        engine.source = Source::in_process(Box::new(move |id, first| {
            fake_ytdlp::details_for(id, &base, 0, first)
        }));
        engine.timing.resume_pause = Duration::from_millis(40);
    });
    let pid = probe_id(&f, "FAKEok00001");
    let before = count.load(Ordering::SeqCst);
    let body = json!({ "probe_id": pid, "height": 1080, "accept": ["avc1"], "max_duration_ms": 9_000_000 });
    let began = Instant::now();
    let made = post(f.port, "/v1/jobs", &body.to_string());
    let job = made.json()["job_id"].as_str().unwrap_or("").to_string();
    let lines = all_events(f.port, &job);
    let end = lines.last().cloned().unwrap_or(Value::Null);
    keep("jobState", &end);
    assert_eq!(
        (end["state"].as_str(), end["error"]["code"].as_str()),
        (Some("failed"), Some("no_network"))
    );
    assert_eq!(end["error"]["action"], "retry");
    // The first try and five more, with growing pauses (40 ms × 1…5).
    assert_eq!(count.load(Ordering::SeqCst) - before, 6);
    assert!(began.elapsed() >= Duration::from_millis(600));
    assert!(!f.engine.data_dir.join("jobs").join(&job).exists());
}

#[test]
fn too_little_free_disk_is_refused_with_both_numbers() {
    let f = start_with("care-disk", |engine| engine.set_free_bytes(Some(1000)));
    let pid = probe_id(&f, "FAKEok00002");
    let body = json!({ "probe_id": pid, "height": 1080, "accept": ["avc1"], "max_duration_ms": 9_000_000 });
    let a = post(f.port, "/v1/jobs", &body.to_string());
    assert_eq!((a.status, keep_error(&a).as_str()), (507, "disk_full"));
    let detail = a.json()["error"]["detail"].clone();
    let expected = fake_ytdlp::media::length("FAKEok00002", "137").unwrap_or(0)
        + fake_ytdlp::media::length("FAKEok00002", "140").unwrap_or(0);
    assert_eq!(detail["needed_bytes"].as_u64(), Some(expected * 22 / 10));
    assert_eq!(detail["free_bytes"].as_u64(), Some(1000));
    assert_eq!(a.json()["error"]["action"], "free_disk");
    assert_eq!(get(f.port, "/v1/hello").json()["free_bytes"], 1000);
    assert_eq!(get(f.port, "/v1/jobs").json(), json!({ "jobs": [] }));
}
