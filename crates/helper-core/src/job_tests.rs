//! Tests of `job.rs`: the request's rules, the state and the store.

use std::time::Duration;

use super::*;
use crate::Activity;

const ID: &str = "0123456789abcdef0123456789abcdef";

fn body(extra: Value) -> Value {
    let mut b =
        json!({ "probe_id": ID, "height": 1080, "accept": ["avc1"], "max_duration_ms": 9_000_000 });
    if let (Some(m), Value::Object(e)) = (b.as_object_mut(), extra) {
        m.extend(e);
    }
    b
}

fn job(id: &str, activity: &Arc<Activity>) -> Job {
    Job::new(
        id.to_string(),
        ID.to_string(),
        What::Whole,
        Video {
            format_id: "137".into(),
            url: "http://127.0.0.1:1/v".into(),
            height: 1080,
            fps: 30.0,
            bytes: Some(1000),
            headers: Vec::new(),
        },
        Audio {
            format_id: "140".into(),
            url: "http://127.0.0.1:1/a".into(),
            language: Some("en".into()),
            bytes: Some(200),
            headers: Vec::new(),
        },
        60_000,
        std::env::temp_dir(),
        activity.busy(),
    )
}

#[test]
fn a_whole_video_request_reads_every_field() {
    let r = JobRequest::parse(&body(json!({ "audio_language": "de", "later": 1 })));
    assert_eq!(
        r,
        Ok(JobRequest {
            probe_id: ID.into(),
            height: 1080,
            accept: vec!["avc1".into()],
            max_duration_ms: 9_000_000,
            what: What::Whole,
        })
    );
}

#[test]
fn a_part_or_ranges_are_read_in_order() {
    let part = JobRequest::parse(&body(json!({ "part": { "start_ms": 5, "end_ms": 9 } })));
    assert_eq!(
        part.map(|r| r.what),
        Ok(What::Part(Range {
            start_ms: 5,
            end_ms: 9
        }))
    );
    let ranges = JobRequest::parse(&body(json!({ "ranges": [
        { "start_ms": 0, "end_ms": 10 }, { "start_ms": 10, "end_ms": 20 }
    ] })));
    assert!(matches!(ranges.map(|r| r.what), Ok(What::Ranges(v)) if v.len() == 2));
}

#[test]
fn malformed_requests_are_bad_requests() {
    let forty_one: Vec<Value> = (0..41u64)
        .map(|i| json!({ "start_ms": i * 10, "end_ms": i * 10 + 5 }))
        .collect();
    for (why, b) in [
        ("not an object", json!([1])),
        (
            "no probe",
            json!({ "height": 1080, "accept": ["avc1"], "max_duration_ms": 1 }),
        ),
        ("height 480", body(json!({ "height": 480 }))),
        ("height text", body(json!({ "height": "1080" }))),
        ("empty accept", body(json!({ "accept": [] }))),
        ("accept number", body(json!({ "accept": [1] }))),
        ("zero limit", body(json!({ "max_duration_ms": 0 }))),
        ("negative limit", body(json!({ "max_duration_ms": -5 }))),
        ("language number", body(json!({ "audio_language": 5 }))),
        (
            "both",
            body(
                json!({ "part": { "start_ms": 0, "end_ms": 1 }, "ranges": [{ "start_ms": 0, "end_ms": 1 }] }),
            ),
        ),
        (
            "part backwards",
            body(json!({ "part": { "start_ms": 9, "end_ms": 9 } })),
        ),
        (
            "part missing end",
            body(json!({ "part": { "start_ms": 1 } })),
        ),
        ("ranges empty", body(json!({ "ranges": [] }))),
        (
            "ranges not a list",
            body(json!({ "ranges": { "start_ms": 0 } })),
        ),
        ("ranges 41", body(json!({ "ranges": forty_one }))),
        (
            "ranges overlap",
            body(
                json!({ "ranges": [{ "start_ms": 0, "end_ms": 10 }, { "start_ms": 9, "end_ms": 20 }] }),
            ),
        ),
        (
            "ranges out of order",
            body(
                json!({ "ranges": [{ "start_ms": 20, "end_ms": 30 }, { "start_ms": 0, "end_ms": 10 }] }),
            ),
        ),
    ] {
        assert_eq!(JobRequest::parse(&b), Err(ErrorCode::BadRequest), "{why}");
    }
}

#[test]
fn ranges_must_fit_the_video_and_the_pages_limit() {
    let r = |part: Value, max: u64| {
        JobRequest::parse(&body(json!({ "part": part, "max_duration_ms": max })))
            .unwrap_or_else(|e| panic!("{e:?}"))
    };
    let fits = r(json!({ "start_ms": 0, "end_ms": 60_000 }), 60_000);
    assert_eq!(fits.check_ranges(60_000), Ok(()));
    let past_end = r(json!({ "start_ms": 0, "end_ms": 60_001 }), 90_000);
    assert_eq!(
        past_end.check_ranges(60_000),
        Err(ErrorCode::BadRequest.into())
    );
    let too_long = r(json!({ "start_ms": 0, "end_ms": 50_000 }), 40_000);
    let refused = too_long.check_ranges(60_000).err();
    assert_eq!(
        refused.as_ref().map(|r| r.code),
        Some(ErrorCode::TooLongPickPart)
    );
    assert_eq!(
        refused
            .and_then(|r| r.detail)
            .and_then(|d| d.get("limit_ms").cloned()),
        Some(json!(40_000))
    );
}

#[test]
fn the_helpers_four_hour_cap_bounds_every_limit() {
    let r = |max: u64| {
        JobRequest::parse(&body(json!({ "max_duration_ms": max })))
            .unwrap_or_else(|e| panic!("{e:?}"))
    };
    assert_eq!(r(60_000).limit_ms(), 60_000);
    assert_eq!(r(99_000_000).limit_ms(), MAX_DURATION_MS);
    let five_hours = JobRequest::parse(&body(json!({
        "max_duration_ms": 99_000_000, "part": { "start_ms": 0, "end_ms": 18_000_000 }
    })));
    let refused = five_hours.map(|r| r.check_ranges(20_000_000));
    assert!(matches!(
        refused,
        Ok(Err(Refused {
            code: ErrorCode::TooLongPickPart,
            ..
        }))
    ));
}

#[test]
fn a_cancel_ends_a_running_job_but_not_a_finished_one() {
    let activity = Activity::new();
    let running = job(ID, &activity);
    running.update(|p| p.state = State::Downloading);
    running.cancel();
    assert!(running.is_cancelled());
    assert_eq!(running.snapshot().state, State::Cancelled);
    assert_eq!(running.answer()["error"], Value::Null);
    let done = job(ID, &activity);
    done.update(|p| p.state = State::Ready);
    done.cancel();
    assert_eq!(done.snapshot().state, State::Ready);
    // Neither keeps the helper awake any more.
    assert!(activity.should_quit(Duration::ZERO));
}

#[test]
fn a_new_job_answers_queued_with_what_it_delivers() {
    let activity = Activity::new();
    let j = job(ID, &activity);
    let a = j.answer();
    assert_eq!(a["state"], "queued");
    assert_eq!(a["phase"], Value::Null);
    assert_eq!(
        (a["bytes_done"].as_u64(), a["bytes_total"].as_u64()),
        (Some(0), Some(1200))
    );
    assert_eq!(
        (a["height"].as_u64(), a["codec"].as_str()),
        (Some(1080), Some("avc1"))
    );
    assert_eq!(
        (a["fps"].as_u64(), a["audio_language"].as_str()),
        (Some(30), Some("en"))
    );
    assert_eq!(
        (a["files"].as_array().map(Vec::len), &a["error"]),
        (Some(0), &Value::Null)
    );
}

#[test]
fn updates_wake_waiters_and_an_ended_job_never_changes() {
    let activity = Activity::new();
    let j = Arc::new(job(ID, &activity));
    let waiter = {
        let j = Arc::clone(&j);
        std::thread::spawn(move || j.wait(0, Instant::now() + Duration::from_secs(5)))
    };
    std::thread::sleep(Duration::from_millis(50));
    j.update(|p| {
        p.state = State::Downloading;
        p.phase = Some(Phase::Video);
    });
    let seen = waiter.join().unwrap_or_else(|_| panic!("waiter"));
    assert_eq!((seen.version, seen.state), (1, State::Downloading));
    // Nothing new: the wait ends at its deadline with the same version.
    assert_eq!(
        j.wait(1, Instant::now() + Duration::from_millis(30))
            .version,
        1
    );
    j.update(|p| {
        p.state = State::Failed;
        p.error = Some(ErrorCode::NoNetwork.into());
    });
    j.update(|p| p.state = State::Ready);
    let end = j.answer();
    assert_eq!(
        (end["state"].as_str(), end["error"]["code"].as_str()),
        (Some("failed"), Some("no_network"))
    );
    // A failed job no longer keeps the helper awake.
    assert!(activity.should_quit(Duration::ZERO));
}

#[test]
fn one_job_at_a_time_but_a_failed_one_makes_way() {
    let activity = Activity::new();
    let store = JobStore::default();
    let first = Arc::new(job("a".repeat(32).as_str(), &activity));
    assert_eq!(store.admit(Arc::clone(&first)), Ok(()));
    assert!(store.busy());
    let second = Arc::new(job("b".repeat(32).as_str(), &activity));
    assert_eq!(store.admit(Arc::clone(&second)), Err(ErrorCode::HelperBusy));
    first.update(|p| p.state = State::Failed);
    assert!(!store.busy());
    assert_eq!(store.admit(second), Ok(()));
    assert_eq!(store.all().len(), 1);
    assert_eq!(store.get(&"a".repeat(32)).err(), Some(ErrorCode::NotFound));
    assert!(store.remove(&"b".repeat(32)).is_some());
    assert!(store.all().is_empty());
}

#[test]
fn states_and_phases_have_the_contracts_names() {
    let names: Vec<&str> = [
        State::Queued,
        State::Downloading,
        State::Joining,
        State::Ready,
        State::Failed,
        State::Cancelled,
    ]
    .iter()
    .map(|s| s.as_str())
    .collect();
    assert_eq!(
        names,
        [
            "queued",
            "downloading",
            "joining",
            "ready",
            "failed",
            "cancelled"
        ]
    );
    assert_eq!(
        [Phase::Video, Phase::Audio, Phase::Ranges].map(Phase::as_str),
        ["video", "audio", "ranges"]
    );
}
