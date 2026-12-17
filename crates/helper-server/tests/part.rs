//! A part of a long video (contract §7, `part`; D-7, H9a) and several
//! ranges in one job (`ranges`; D-9, H9b) over a real socket: only the
//! covering fragments are fetched, at the chosen height; a part of a video
//! without an index is fetched whole at 720p and cut; ranges need the index.

mod common;

use std::time::{Duration, Instant};

use common::{Fake, get, keep, keep_error, post, probe, start};
use serde_json::{Value, json};

fn part_job(f: &Fake, video: &str, height: u32, part: (u64, u64)) -> Value {
    job_with(
        f,
        video,
        height,
        json!({ "part": { "start_ms": part.0, "end_ms": part.1 } }),
    )
}

fn job_with(f: &Fake, video: &str, height: u32, what: Value) -> Value {
    let p = probe(f.port, video).json();
    let mut body = json!({
        "probe_id": p["probe_id"], "height": height, "accept": ["avc1"], "max_duration_ms": 9_000_000,
    });
    if let (Some(m), Value::Object(w)) = (body.as_object_mut(), what) {
        m.extend(w);
    }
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
fn hello_names_the_part_and_ranges_features() {
    let f = start("part-hello");
    let h = get(f.port, "/v1/hello").json();
    let features: Vec<&str> = h["features"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    assert!(features.contains(&"part"), "{features:?}");
    assert!(features.contains(&"ranges"), "{features:?}");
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

fn ranges_body(list: &[(u64, u64)]) -> Value {
    let ranges: Vec<Value> = list
        .iter()
        .map(|(a, b)| json!({ "start_ms": a, "end_ms": b }))
        .collect();
    json!({ "ranges": ranges })
}

#[test]
fn several_ranges_give_one_file_each_in_order() {
    let f = start("ranges-three");
    let list = [(31_000, 45_000), (46_000, 50_000), (600_000, 610_000)];
    let made = job_with(&f, "FAKEok00002", 720, ranges_body(&list));
    let job = made["job_id"].as_str().unwrap_or("").to_string();
    let end = wait_end(&f, &job);
    assert_eq!(end["state"], "ready", "{end}");
    let files = end["files"].as_array().cloned().unwrap_or_default();
    let starts: Vec<u64> = files
        .iter()
        .filter_map(|x| x["start_ms"].as_u64())
        .collect();
    // Each file starts on the fragment edge at or before its range.
    assert_eq!(starts, [30_000, 45_000, 600_000]);
    for (i, file) in files.iter().enumerate() {
        assert_eq!(file["index"], i);
        let path = format!("/v1/jobs/{job}/files/{i}");
        assert_eq!(file["path"].as_str(), Some(path.as_str()));
        let got = get(f.port, &path);
        assert_eq!(got.status, 200);
        assert_eq!(Some(got.body.len() as u64), file["bytes"].as_u64());
    }
    // Two index reads and one window a stream per range: never the whole file.
    assert_eq!(f.youtube.hits("/media/FAKEok00002/140"), 1 + 3);
    let whole = fake_ytdlp::media::length("FAKEok00002", "136").unwrap_or(0);
    assert!(end["bytes_total"].as_u64().is_some_and(|b| b * 10 < whole));
}

#[test]
fn forty_ranges_are_taken_and_the_stream_says_ranges() {
    let f = start("ranges-forty");
    let list: Vec<(u64, u64)> = (0..40u64)
        .map(|i| (i * 30_000, i * 30_000 + 2_000))
        .collect();
    let made = job_with(&f, "FAKEok00002", 1080, ranges_body(&list));
    let job = made["job_id"].as_str().unwrap_or("").to_string();
    let end = wait_end(&f, &job);
    assert_eq!(end["state"], "ready", "{end}");
    assert_eq!(end["files"].as_array().map(Vec::len), Some(40));
    assert_eq!(end["files"][39]["start_ms"], 1_170_000);
}

#[test]
fn ranges_on_a_video_without_an_index_are_not_supported() {
    let f = start("ranges-noindex");
    let p = probe(f.port, "FAKEnoindx1").json();
    let mut body = ranges_body(&[(0, 5_000)]);
    if let Some(m) = body.as_object_mut() {
        m.extend([
            ("probe_id".to_string(), p["probe_id"].clone()),
            ("height".to_string(), json!(1080)),
            ("accept".to_string(), json!(["avc1"])),
            ("max_duration_ms".to_string(), json!(9_000_000)),
        ]);
    }
    let a = post(f.port, "/v1/jobs", &body.to_string());
    assert_eq!((a.status, keep_error(&a).as_str()), (501, "not_supported"));
}
