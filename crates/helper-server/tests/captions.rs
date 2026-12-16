//! `GET /v1/probes/{id}/captions` (contract §6) over a real socket, against
//! the fake YouTube's three tracks; no job is needed.

mod common;

use common::{get, keep, keep_error, probe, start};
use serde_json::json;

fn probe_id(port: u16, id: &str) -> String {
    probe(port, id).json()["probe_id"]
        .as_str()
        .unwrap_or("")
        .to_string()
}

#[test]
fn each_kind_of_track() {
    let f = start("captions-kinds");
    for (id, kind, word_timed) in [
        ("FAKEok00001", "auto", true),
        ("FAKEok00002", "auto", true),
        ("FAKEok00003", "creator", false),
    ] {
        let p = probe_id(f.port, id);
        let a = get(f.port, &format!("/v1/probes/{p}/captions"));
        assert_eq!(a.status, 200, "{id}");
        let c = a.json();
        keep("captions", &c);
        assert_eq!(
            (c["kind"].clone(), c["word_timed"].clone()),
            (json!(kind), json!(word_timed)),
            "{id}"
        );
        assert_eq!(c["language"], json!("en"));
        assert!(c["words_count"].as_u64().unwrap_or(0) > 0, "{id}");
    }
    let long = probe_id(f.port, "FAKEok00002");
    let c = get(f.port, &format!("/v1/probes/{long}/captions")).json();
    assert!(
        c["speaker_marks"].as_u64().unwrap_or(0) > 0 && c["tags_dropped"].as_u64().unwrap_or(0) > 0
    );
}

#[test]
fn no_track_and_other_languages_are_unavailable() {
    let f = start("captions-none");
    let bare = probe_id(f.port, "FAKEnocaps1");
    let a = get(f.port, &format!("/v1/probes/{bare}/captions"));
    assert_eq!(
        (a.status, keep_error(&a).as_str()),
        (404, "captions_unavailable")
    );
    let p = probe_id(f.port, "FAKEok00001");
    for (q, status, code) in [
        ("?language=en", 200, ""),
        ("?language=en-US", 200, ""),
        ("?language=fr", 404, "captions_unavailable"),
        ("?language=", 400, "bad_request"),
        ("?language=e%6E", 400, "bad_request"),
        ("?language=en&language=fr", 400, "bad_request"),
    ] {
        let a = get(f.port, &format!("/v1/probes/{p}/captions{q}"));
        assert_eq!(a.status, status, "{q}");
        if status != 200 {
            assert_eq!(keep_error(&a), code, "{q}");
        }
    }
    let unknown = get(
        f.port,
        "/v1/probes/0123456789abcdef0123456789abcdef/captions",
    );
    assert_eq!(
        (unknown.status, keep_error(&unknown).as_str()),
        (404, "not_found")
    );
}

#[test]
fn too_many_requests_twice_is_rate_limited() {
    let f = start("captions-rate");
    let p = probe_id(f.port, "FAKErate001");
    let a = get(f.port, &format!("/v1/probes/{p}/captions"));
    assert_eq!((a.status, keep_error(&a).as_str()), (503, "rate_limited"));
    // The helper asked twice: the first time and its one retry.
    assert_eq!(f.youtube.hits("/captions/FAKErate001/en-orig.json3"), 2);
    // Later, YouTube answers again.
    assert_eq!(get(f.port, &format!("/v1/probes/{p}/captions")).status, 200);
}

#[test]
fn the_track_is_fetched_once_even_when_asked_at_once() {
    let f = start("captions-once");
    let p = probe_id(f.port, "FAKEok00002");
    let port = f.port;
    let path = format!("/v1/probes/{p}/captions");
    let callers: Vec<_> = (0..4)
        .map(|_| {
            let path = path.clone();
            std::thread::spawn(move || get(port, &path).status)
        })
        .collect();
    for c in callers {
        assert_eq!(c.join().unwrap_or(0), 200);
    }
    assert_eq!(get(port, &path).status, 200);
    assert_eq!(f.youtube.hits("/captions/FAKEok00002/en-orig.json3"), 1);
    assert_eq!(f.youtube.hits_under("/captions/"), 1);
}
