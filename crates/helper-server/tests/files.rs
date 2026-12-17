//! A finished job's file (contract §7): served whole or by one byte range,
//! `received`, the 30-minute rule (shortened here), stray folders.

mod common;

use std::time::{Duration, Instant};

use common::{Fake, delete, get, get_with, keep, keep_error, post, probe, start, start_with};
use serde_json::{Value, json};

fn start_job(f: &Fake, video: &str, height: u32) -> String {
    let pid = probe(f.port, video).json()["probe_id"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let body = json!({ "probe_id": pid, "height": height, "accept": ["avc1"], "max_duration_ms": 9_000_000 });
    let made = post(f.port, "/v1/jobs", &body.to_string());
    assert_eq!(made.status, 201, "{}", String::from_utf8_lossy(&made.body));
    made.json()["job_id"].as_str().unwrap_or("").to_string()
}

fn wait_ready(f: &Fake, job: &str) -> Value {
    let began = Instant::now();
    loop {
        let s = get(f.port, &format!("/v1/jobs/{job}")).json();
        if s["state"] == "ready" || began.elapsed() > Duration::from_secs(20) {
            keep("jobState", &s);
            return s;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn the_file_is_served_whole_and_by_one_range() {
    let f = start("files-serve");
    let job = start_job(&f, "FAKEok00001", 1080);
    let state = wait_ready(&f, &job);
    let want = fake_ytdlp::media::joined_stand_in(1080, 30);
    let len = want.len();
    let path = state["files"][0]["path"].as_str().unwrap_or("").to_string();

    let whole = get(f.port, &path);
    assert_eq!(whole.status, 200);
    assert_eq!(whole.header("Content-Type").as_deref(), Some("video/mp4"));
    assert_eq!(whole.header("Content-Length"), Some(len.to_string()));
    assert_eq!(whole.header("Accept-Ranges").as_deref(), Some("bytes"));
    assert!(whole.header("Access-Control-Expose-Headers").is_some());
    assert_eq!(whole.body, want);

    let part = get_with(f.port, &path, "Range: bytes=100-199\r\n");
    assert_eq!(part.status, 206);
    assert_eq!(
        part.header("Content-Range"),
        Some(format!("bytes 100-199/{len}"))
    );
    assert_eq!(part.header("Content-Length").as_deref(), Some("100"));
    assert_eq!(part.body, want[100..200]);
    let tail = get_with(f.port, &path, &format!("Range: bytes={}-\r\n", len - 10));
    assert_eq!(
        (tail.status, tail.body.as_slice()),
        (206, &want[len - 10..])
    );

    for range in [
        format!("bytes={len}-"),
        "bytes=0-1,5-9".to_string(),
        "bytes=x".to_string(),
    ] {
        let r = get_with(f.port, &path, &format!("Range: {range}\r\n"));
        assert_eq!(r.status, 416, "{range}");
        assert_eq!(r.header("Content-Range"), Some(format!("bytes */{len}")));
    }
    for (p, code) in [
        (format!("/v1/jobs/{job}/files/1"), "not_found"),
        (format!("/v1/jobs/{job}/files/abc"), "not_found"),
        (format!("/v1/jobs/{}/files/0", "e".repeat(32)), "not_found"),
    ] {
        let r = get(f.port, &p);
        assert_eq!((r.status, keep_error(&r).as_str()), (404, code), "{p}");
    }
}

#[test]
fn before_ready_the_file_is_busy_and_received_is_refused() {
    let f = start("files-early");
    let job = start_job(&f, "FAKEslow001", 720);
    let r = get(f.port, &format!("/v1/jobs/{job}/files/0"));
    assert_eq!((r.status, keep_error(&r).as_str()), (409, "helper_busy"));
    let r = post(f.port, &format!("/v1/jobs/{job}/received"), "");
    assert_eq!((r.status, keep_error(&r).as_str()), (409, "helper_busy"));
    assert_eq!(delete(f.port, &format!("/v1/jobs/{job}")).status, 204);
}

#[test]
fn received_deletes_the_copy_and_forgets_the_job() {
    let f = start("files-received");
    let job = start_job(&f, "FAKEok00001", 720);
    let _ = wait_ready(&f, &job);
    let dir = f.engine.data_dir.join("jobs").join(&job);
    assert!(dir.join("0.mp4").exists());
    let r = post(f.port, &format!("/v1/jobs/{job}/received"), "");
    assert_eq!(r.status, 204);
    assert!(!dir.exists());
    let gone = get(f.port, &format!("/v1/jobs/{job}"));
    assert_eq!(
        (gone.status, keep_error(&gone).as_str()),
        (404, "not_found")
    );
    let again = post(f.port, &format!("/v1/jobs/{job}/received"), "");
    assert_eq!(
        (again.status, keep_error(&again).as_str()),
        (404, "not_found")
    );
    assert_eq!(get(f.port, "/v1/hello").json()["busy"], json!(false));
}

#[test]
fn a_ready_job_nobody_collects_is_deleted_after_the_wait() {
    let f = start_with("files-reaper", |engine| {
        engine.timing.keep_ready = Duration::from_millis(400);
        engine.timing.sweep_every = Duration::from_millis(100);
    });
    let job = start_job(&f, "FAKEok00001", 1080);
    let ready = wait_ready(&f, &job);
    assert_eq!(ready["state"], "ready");
    let dir = f.engine.data_dir.join("jobs").join(&job);
    let began = Instant::now();
    while dir.exists() && began.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!dir.exists());
    assert!(began.elapsed() >= Duration::from_millis(200));
    assert_eq!(get(f.port, &format!("/v1/jobs/{job}")).status, 404);
    assert_eq!(get(f.port, "/v1/hello").json()["busy"], json!(false));
}

#[test]
fn stray_folders_are_swept_and_a_start_clears_every_folder() {
    let f = start_with("files-stray", |engine| {
        engine.timing.sweep_every = Duration::from_millis(100);
    });
    let stray = f.engine.data_dir.join("jobs").join("0".repeat(32));
    assert!(std::fs::create_dir_all(&stray).is_ok());
    assert!(std::fs::write(stray.join("video.part"), b"left over").is_ok());
    let began = Instant::now();
    while stray.exists() && began.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!stray.exists());
    // A held job's folder is not stray; the start's clean-up takes all.
    let job = start_job(&f, "FAKEok00001", 1080);
    let _ = wait_ready(&f, &job);
    std::thread::sleep(Duration::from_millis(300));
    let dir = f.engine.data_dir.join("jobs").join(&job);
    assert!(dir.join("0.mp4").exists());
    f.engine.clear_jobs();
    assert!(!f.engine.data_dir.join("jobs").exists());
}
