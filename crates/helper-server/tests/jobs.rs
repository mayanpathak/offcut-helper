//! Jobs (contract §7) over a real socket, against the fake YouTube (§10)
//! and `--fake`'s joined stand-in (§11).

mod common;

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use common::{Fake, O, get, keep, keep_error, post, probe, start, start_with};
use helper_core::join::Joiner;
use serde_json::{Value, json};

fn probe_id(f: &Fake, video: &str) -> String {
    let p = probe(f.port, video);
    assert_eq!(p.status, 200, "{video}");
    p.json()["probe_id"].as_str().unwrap_or("").to_string()
}

fn job_body(probe_id: &str, height: u32, extra: Value) -> String {
    let mut b = json!({ "probe_id": probe_id, "height": height, "accept": ["avc1"], "max_duration_ms": 9_000_000 });
    if let (Some(m), Value::Object(e)) = (b.as_object_mut(), extra) {
        m.extend(e);
    }
    b.to_string()
}

/// Reads an event stream's lines until it ends, `stop` says so, or `limit` passes.
fn events(f: &Fake, job: &str, limit: Duration, stop: impl Fn(&Value) -> bool) -> Vec<Value> {
    let mut s = TcpStream::connect(("127.0.0.1", f.port)).unwrap_or_else(|e| panic!("{e}"));
    let _ = s.set_read_timeout(Some(Duration::from_secs(20)));
    let req = format!(
        "GET /v1/jobs/{job}/events HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nOrigin: {O}\r\nX-Offcut-Helper: 1\r\n\r\n",
        f.port
    );
    let _ = s.write_all(req.as_bytes());
    let mut r = BufReader::new(s);
    let mut head = String::new();
    while r.read_line(&mut head).is_ok_and(|n| n > 2) {}
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    assert!(
        head.contains("Content-Type: application/x-ndjson"),
        "{head}"
    );
    let began = Instant::now();
    let mut out = Vec::new();
    let mut line = String::new();
    while began.elapsed() < limit {
        line.clear();
        if r.read_line(&mut line).map_or(true, |n| n == 0) {
            break;
        }
        let v: Value = serde_json::from_str(line.trim_end()).unwrap_or(Value::Null);
        assert!(v.is_object(), "{line}");
        keep("eventLine", &v);
        let done = stop(&v);
        out.push(v);
        if done {
            break;
        }
    }
    out
}

#[test]
fn a_whole_video_runs_to_ready_with_its_file_listed() {
    let f = start("jobs-whole");
    let pid = probe_id(&f, "FAKEok00001");
    let made = post(f.port, "/v1/jobs", &job_body(&pid, 1080, json!({})));
    assert_eq!(made.status, 201, "{}", String::from_utf8_lossy(&made.body));
    let first = made.json();
    keep("jobState", &first);
    assert_eq!(
        (first["height"].as_u64(), first["codec"].as_str()),
        (Some(1080), Some("avc1"))
    );
    assert_eq!(first["probe_id"].as_str(), Some(pid.as_str()));
    let job = first["job_id"].as_str().unwrap_or("").to_string();

    let lines = events(&f, &job, Duration::from_secs(30), |_| false);
    let states: Vec<&str> = lines.iter().filter_map(|l| l["state"].as_str()).collect();
    assert_eq!(states.last(), Some(&"ready"), "{states:?}");
    let phases: Vec<&str> = lines.iter().filter_map(|l| l["phase"].as_str()).collect();
    // The stream may open after the video is fetched; the sound always follows it.
    assert!(!phases.contains(&"ranges") && phases.windows(2).all(|w| w != ["audio", "video"]));
    let done: Vec<u64> = lines
        .iter()
        .filter_map(|l| l["bytes_done"].as_u64())
        .collect();
    assert!(done.windows(2).all(|w| w[0] <= w[1]), "{done:?}");

    let ready = get(f.port, &format!("/v1/jobs/{job}"));
    assert_eq!(ready.status, 200);
    let ready = ready.json();
    keep("jobState", &ready);
    assert_eq!(
        (ready["phase"].clone(), ready["error"].clone()),
        (Value::Null, Value::Null)
    );
    assert_eq!(ready["bytes_done"], ready["bytes_total"]);
    let file = &ready["files"][0];
    let stand_in = fake_ytdlp::media::joined_stand_in(1080, 30);
    assert_eq!(file["bytes"].as_u64(), Some(stand_in.len() as u64));
    assert_eq!(
        file["path"].as_str(),
        Some(format!("/v1/jobs/{job}/files/0").as_str())
    );
    assert_eq!(file["start_ms"].as_u64(), Some(0));
    assert_eq!(file["end_ms"], file["duration_ms"]);
    let ms = file["duration_ms"].as_u64().unwrap_or(0);
    assert!((9_900..=10_100).contains(&ms), "{ms}");
    let mut sha = helper_core::sys::Sha256::new().unwrap_or_else(|e| panic!("{e}"));
    assert!(sha.update(stand_in).is_ok());
    assert_eq!(file["sha256"].as_str(), sha.finish().ok().as_deref());

    // On disk: the joined file only; the two streams are gone.
    let dir = f.engine.data_dir.join("jobs").join(&job);
    let names: Vec<String> = std::fs::read_dir(&dir)
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(names, ["0.mp4"]);

    // The job waits to be collected: listed, the helper busy, no second job.
    let all = get(f.port, "/v1/jobs").json();
    keep("jobs", &all);
    assert_eq!(all["jobs"].as_array().map(Vec::len), Some(1));
    let hello = get(f.port, "/v1/hello").json();
    assert_eq!(hello["busy"], json!(true));
    let second = post(f.port, "/v1/jobs", &job_body(&pid, 720, json!({})));
    assert_eq!(
        (second.status, keep_error(&second).as_str()),
        (409, "helper_busy")
    );
    // A stream opened now sends the end state and ends.
    let late = events(&f, &job, Duration::from_secs(5), |_| false);
    assert_eq!(late.len(), 1);
    assert_eq!(late[0]["state"], "ready");
}

#[test]
fn the_job_delivers_the_height_and_rate_it_found() {
    let f = start("jobs-720");
    let pid = probe_id(&f, "FAKEok00003");
    let made = post(
        f.port,
        "/v1/jobs",
        &job_body(&pid, 720, json!({ "audio_language": "de" })),
    );
    assert_eq!(made.status, 201);
    let a = made.json();
    keep("jobState", &a);
    assert_eq!(
        (a["height"].as_u64(), a["fps"].as_u64()),
        (Some(720), Some(60))
    );
    // The original sound, whatever `audio_language` asked (reserved in v0.1).
    assert_eq!(a["audio_language"], "en");
    let job = a["job_id"].as_str().unwrap_or("").to_string();
    let lines = events(&f, &job, Duration::from_secs(30), |_| false);
    let end = lines.last().cloned().unwrap_or(Value::Null);
    let stand_in = fake_ytdlp::media::joined_stand_in(720, 60);
    assert_eq!(
        end["files"][0]["bytes"].as_u64(),
        Some(stand_in.len() as u64)
    );
}

#[test]
fn requests_the_helper_cannot_take_are_refused() {
    let f = start("jobs-refuse");
    let pid = probe_id(&f, "FAKEok00002");
    let long_limit = job_body(&pid, 1080, json!({ "max_duration_ms": 60_000 }));
    for (why, body, status, code) in [
        ("not json", "{".to_string(), 400, "bad_request"),
        ("a list", "[]".to_string(), 400, "bad_request"),
        (
            "height 480",
            job_body(&pid, 480, json!({})),
            400,
            "bad_request",
        ),
        (
            "unknown probe",
            job_body(&"0".repeat(32), 1080, json!({})),
            404,
            "not_found",
        ),
        (
            "vp9 only",
            job_body(&pid, 1080, json!({ "accept": ["vp09"] })),
            422,
            "no_supported_format",
        ),
        (
            "longer than the page's limit",
            long_limit,
            422,
            "too_long_pick_part",
        ),
        (
            "part and ranges",
            job_body(
                &pid,
                1080,
                json!({ "part": { "start_ms": 0, "end_ms": 1 }, "ranges": [{ "start_ms": 0, "end_ms": 1 }] }),
            ),
            400,
            "bad_request",
        ),
        (
            "part past the end",
            job_body(
                &pid,
                1080,
                json!({ "part": { "start_ms": 0, "end_ms": 1_200_001 } }),
            ),
            400,
            "bad_request",
        ),
        (
            "a part longer than the page's limit",
            job_body(
                &pid,
                1080,
                json!({ "part": { "start_ms": 0, "end_ms": 70_000 }, "max_duration_ms": 60_000 }),
            ),
            422,
            "too_long_pick_part",
        ),
        (
            "a range past the end",
            job_body(
                &pid,
                1080,
                json!({ "ranges": [{ "start_ms": 0, "end_ms": 60_000 }, { "start_ms": 1_199_000, "end_ms": 1_200_001 }] }),
            ),
            400,
            "bad_request",
        ),
    ] {
        let a = post(f.port, "/v1/jobs", &body);
        assert_eq!((a.status, keep_error(&a).as_str()), (status, code), "{why}");
        if code == "too_long_pick_part" {
            assert_eq!(a.json()["error"]["detail"]["limit_ms"], 60_000);
            assert_eq!(a.json()["error"]["action"], "pick_part");
        }
    }
    let no_h264 = probe_id(&f, "FAKEnoh2641");
    let a = post(f.port, "/v1/jobs", &job_body(&no_h264, 1080, json!({})));
    assert_eq!(
        (a.status, keep_error(&a).as_str()),
        (422, "no_supported_format")
    );
    let unknown = "f".repeat(32);
    for (path, status, code) in [
        (format!("/v1/jobs/{unknown}"), 404, "not_found"),
        (format!("/v1/jobs/{unknown}/events"), 404, "not_found"),
        ("/v1/jobs/short".to_string(), 404, "not_found"),
    ] {
        let a = get(f.port, &path);
        assert_eq!(
            (a.status, keep_error(&a).as_str()),
            (status, code),
            "{path}"
        );
    }
    let release = post(f.port, &format!("/v1/jobs/{unknown}/release"), "");
    assert_eq!(
        (release.status, keep_error(&release).as_str()),
        (501, "not_supported")
    );
    // Nothing was started.
    assert_eq!(get(f.port, "/v1/jobs").json(), json!({ "jobs": [] }));
    assert_eq!(get(f.port, "/v1/hello").json()["busy"], json!(false));
}

#[test]
fn a_failed_job_says_why_and_makes_way_for_the_next() {
    // No ffmpeg on this computer: the join cannot run.
    let f = start_with("jobs-fail", |engine| engine.joiner = Joiner::Missing);
    let pid = probe_id(&f, "FAKEok00001");
    let made = post(f.port, "/v1/jobs", &job_body(&pid, 1080, json!({})));
    assert_eq!(made.status, 201);
    let job = made.json()["job_id"].as_str().unwrap_or("").to_string();
    let lines = events(&f, &job, Duration::from_secs(30), |_| false);
    let end = lines.last().cloned().unwrap_or(Value::Null);
    keep("jobState", &end);
    assert_eq!(end["state"], "failed");
    assert_eq!(end["error"]["code"], "needs_update");
    assert_eq!(end["error"]["action"], "update_helper");
    assert_eq!(end["files"], json!([]));
    assert!(!f.engine.data_dir.join("jobs").join(&job).exists());
    assert_eq!(get(f.port, "/v1/hello").json()["busy"], json!(false));
    // A new probe, a new job: the failed one makes way.
    let fresh = probe_id(&f, "FAKEok00003");
    let next = post(f.port, "/v1/jobs", &job_body(&fresh, 720, json!({})));
    assert_eq!(next.status, 201);
    let all = get(f.port, "/v1/jobs").json();
    assert_eq!(all["jobs"].as_array().map(Vec::len), Some(1));
}

/// FAKEslow001 arrives at 200 kB/s: the stream paces its lines, shows the
/// speed and the time left, and captions and stills still answer at once.
#[test]
fn progress_is_paced_and_captions_and_stills_run_beside_the_job() {
    let f = start("jobs-slow");
    let pid = probe_id(&f, "FAKEslow001");
    let made = post(f.port, "/v1/jobs", &job_body(&pid, 720, json!({})));
    assert_eq!(made.status, 201);
    let job = made.json()["job_id"].as_str().unwrap_or("").to_string();

    let began = Instant::now();
    let captions = get(f.port, &format!("/v1/probes/{pid}/captions"));
    let stills = get(f.port, &format!("/v1/probes/{pid}/stills"));
    assert_eq!((captions.status, stills.status), (200, 200));
    assert!(
        began.elapsed() < Duration::from_secs(2),
        "{:?}",
        began.elapsed()
    );

    let began = Instant::now();
    let lines = events(&f, &job, Duration::from_millis(3200), |_| false);
    let secs = began.elapsed().as_secs_f64();
    // The first line, then at most two a second while bytes move.
    assert!(lines.len() >= 4, "{}", lines.len());
    assert!(
        (lines.len() as f64) <= 2.0 + 2.0 * secs,
        "{} in {secs}",
        lines.len()
    );
    let last = lines.last().cloned().unwrap_or(Value::Null);
    assert_eq!(
        (last["state"].as_str(), last["phase"].as_str()),
        (Some("downloading"), Some("video"))
    );
    let speed = last["speed_bps"].as_u64().unwrap_or(0);
    assert!((100_000..=320_000).contains(&speed), "{speed}");
    assert!(last["eta_ms"].as_u64().is_some_and(|e| e > 1000));
    assert!(last["bytes_done"].as_u64() < last["bytes_total"].as_u64());
    assert_eq!(get(f.port, "/v1/hello").json()["busy"], json!(true));
}
