//! A part of a long video (contract §7, `part`; D-7, H9a) over a real
//! socket: only the covering fragments are fetched, at the chosen height;
//! a video without an index is fetched whole at 720p and cut.

mod common;

use std::time::{Duration, Instant};

use common::{Fake, get, keep, post, probe, start};
use serde_json::{Value, json};

fn part_job(f: &Fake, video: &str, height: u32, part: (u64, u64)) -> Value {
    let p = probe(f.port, video).json();
    let body = json!({
        "probe_id": p["probe_id"], "height": height, "accept": ["avc1"], "max_duration_ms": 9_000_000,
        "part": { "start_ms": part.0, "end_ms": part.1 }
    });
    let made = post(f.port, "/v1/jobs", &body.to_string());
    assert_eq!(made.status, 201, "{}", String::from_utf8_lossy(&made.body));
    keep("jobState", &made.json());
    made.json()
}

fn wait_end(f: &Fake, job: &str) -> Value {
    let began = Instant::now();
    loop {
        let s = get(f.port, &format!("/v1/jobs/{job}")).json();
        if s["state"] == "ready"
            || s["state"] == "failed"
            || began.elapsed() > Duration::from_secs(20)
        {
            keep("jobState", &s);
            return s;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn hello_names_the_part_feature() {
    let f = start("part-hello");
    let h = get(f.port, "/v1/hello").json();
    let features: Vec<&str> = h["features"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    assert!(features.contains(&"part"), "{features:?}");
    assert!(!features.contains(&"ranges"));
}

#[test]
fn a_part_fetches_only_its_fragments_and_reports_its_real_place() {
    let f = start("part-index");
    let made = part_job(&f, "FAKEok00002", 1080, (101_000, 160_000));
    assert_eq!(made["height"], 1080);
    let job = made["job_id"].as_str().unwrap_or("");
    let end = wait_end(&f, job);
    assert_eq!(end["state"], "ready", "{end}");
    let file = &end["files"][0];
    // The cut starts on the fragment edge at or before the time asked.
    assert_eq!(file["start_ms"], 100_000);
    assert_eq!(
        file["end_ms"].as_u64(),
        file["duration_ms"].as_u64().map(|d| d + 100_000)
    );
    // The index (one request) and one 10 MB piece of fragments a stream,
    // plus the probe's own index check on the video: a small share of the
    // 20-minute files.
    assert_eq!(f.youtube.hits("/media/FAKEok00002/137"), 3);
    assert_eq!(f.youtube.hits("/media/FAKEok00002/140"), 2);
    let whole = fake_ytdlp::media::length("FAKEok00002", "137").unwrap_or(0)
        + fake_ytdlp::media::length("FAKEok00002", "140").unwrap_or(0);
    let fetched = end["bytes_total"].as_u64().unwrap_or(u64::MAX);
    assert!(fetched * 10 < whole, "{fetched} of {whole}");
    let names: Vec<String> = std::fs::read_dir(f.engine.data_dir.join("jobs").join(job))
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(names, ["0.mp4"]);
}

#[test]
fn a_video_without_an_index_is_fetched_whole_at_720p_and_cut() {
    let f = start("part-noindex");
    let made = part_job(&f, "FAKEnoindx1", 1080, (12_000, 30_000));
    // D-7: the fallback fetches at 720p at most, said from the first state.
    assert_eq!(made["height"], 720);
    let job = made["job_id"].as_str().unwrap_or("");
    let end = wait_end(&f, job);
    assert_eq!(end["state"], "ready", "{end}");
    assert_eq!(end["files"][0]["start_ms"], 10_000);
    // The whole files were fetched (no index to cut by).
    let whole = fake_ytdlp::media::length("FAKEnoindx1", "136").unwrap_or(0)
        + fake_ytdlp::media::length("FAKEnoindx1", "140").unwrap_or(0);
    assert_eq!(end["bytes_total"].as_u64(), Some(whole));
}
