//! `POST /v1/probe` and the thumbnail (contract §5) over a real socket,
//! against the fake yt-dlp and the fake YouTube (§10).

mod common;

use std::sync::Arc;

use common::{get, keep, keep_error, post, probe, start};
use helper_core::probe::Probe;
use serde_json::json;

/// Every scripted ID of §10 gives its outcome at the probe. IDs whose
/// outcome comes later (captions, the job) probe fine here.
#[test]
fn every_scripted_video_gives_its_outcome() {
    let f = start("probe-script");
    for (id, status, code) in [
        ("FAKEok00001", 200, ""),
        ("FAKEok00002", 200, ""),
        ("FAKEok00003", 200, ""),
        ("FAKEnocaps1", 200, ""),
        ("FAKEnoindx1", 200, ""),
        ("FAKEprivat1", 422, "private"),
        ("FAKEage0001", 422, "age_restricted"),
        ("FAKEage0002", 422, "age_restricted"),
        ("FAKEmember1", 422, "members_only"),
        ("FAKEgone001", 422, "unavailable"),
        ("FAKEgeo0001", 422, "geo_blocked"),
        ("FAKEdrm0001", 422, "drm"),
        ("FAKElive001", 422, "live"),
        ("FAKEsoon001", 422, "upcoming"),
        ("FAKEnoh2641", 200, ""),
        ("FAKEbot0001", 503, "bot_check"),
        ("FAKEbot0002", 200, ""),
        ("FAKErate001", 200, ""),
        ("FAKEbroken1", 502, "extract_failed"),
        ("FAKEslow001", 200, ""),
        ("FAKEdrop001", 200, ""),
        ("FAKEnonet01", 503, "no_network"),
        ("NotScripted", 422, "unavailable"),
    ] {
        let a = probe(f.port, id);
        assert_eq!(
            a.status,
            status,
            "{id}: {}",
            String::from_utf8_lossy(&a.body)
        );
        if status == 200 {
            let p = a.json();
            keep("probe", &p);
            assert_eq!(p["video_id"], json!(id));
        } else {
            assert_eq!(keep_error(&a), code, "{id}");
        }
    }
}

#[test]
fn the_answer_says_what_each_video_has() {
    let f = start("probe-has");
    let one = probe(f.port, "FAKEok00001").json();
    assert_eq!(one["duration_ms"], json!(60_000));
    assert_eq!(one["heights"].as_array().map(Vec::len), Some(2));
    assert_eq!(one["heights"][0]["height"], json!(1080));
    assert_eq!(one["heights"][1]["height"], json!(720));
    assert_eq!(
        one["captions"],
        json!([{ "language": "en", "kind": "auto" }])
    );
    assert_eq!(
        (one["stills"].clone(), one["ranges"].clone()),
        (json!(true), json!(true))
    );
    assert_eq!(
        one["audio"],
        json!({ "language": "en", "is_original": true, "dubbed_languages": 0 })
    );
    let id = one["probe_id"].as_str().unwrap_or("");
    assert_eq!(
        one["thumbnail"],
        json!(format!("/v1/probes/{id}/thumbnail"))
    );

    let bare = probe(f.port, "FAKEnocaps1").json();
    assert_eq!(
        (bare["captions"].clone(), bare["stills"].clone()),
        (json!([]), json!(false))
    );
    assert_eq!(probe(f.port, "FAKEnoindx1").json()["ranges"], json!(false));
    let dubbed = probe(f.port, "FAKEok00003").json();
    assert_eq!(dubbed["audio"]["dubbed_languages"], json!(13));
    assert_eq!(dubbed["heights"][0]["fps"], json!(60));
    assert_eq!(dubbed["captions"][0]["kind"], json!("creator"));
    let long = probe(f.port, "FAKEok00002").json();
    assert_eq!(long["chapters"].as_array().map(Vec::len), Some(3));
    assert_eq!(probe(f.port, "FAKEnoh2641").json()["heights"], json!([]));
}

#[test]
fn a_second_probe_of_the_same_video_comes_from_memory() {
    let f = start("probe-cache");
    let a = probe(f.port, "FAKEok00002").json();
    let index_reads = f.youtube.hits("/media/FAKEok00002/137");
    let again = post(
        f.port,
        "/v1/probe",
        &json!({ "url": "https://www.youtube.com/watch?v=FAKEok00002&t=5s" }).to_string(),
    )
    .json();
    assert_eq!(a["probe_id"], again["probe_id"]);
    assert_eq!(f.youtube.hits("/media/FAKEok00002/137"), index_reads);
    assert_eq!(f.engine.probes.len(), 1);
}

#[test]
fn links_and_bodies_that_are_refused() {
    let f = start("probe-refused");
    for (body, status, code) in [
        (
            json!({ "url": "hello there" }).to_string(),
            400,
            "link_not_supported",
        ),
        (
            json!({ "url": "https://www.youtube.com/playlist?list=PL1" }).to_string(),
            400,
            "playlist",
        ),
        (
            json!({ "url": "https://vimeo.com/1" }).to_string(),
            400,
            "link_not_supported",
        ),
        (
            json!({ "url": "x".repeat(2001) }).to_string(),
            400,
            "bad_request",
        ),
        (json!({ "url": 5 }).to_string(), 400, "bad_request"),
        (json!({}).to_string(), 400, "bad_request"),
        ("not json".to_string(), 400, "bad_request"),
        ("[]".to_string(), 400, "bad_request"),
    ] {
        let a = post(f.port, "/v1/probe", &body);
        assert_eq!(
            (a.status, keep_error(&a).as_str()),
            (status, code),
            "{}",
            &body[..body.len().min(40)]
        );
    }
}

#[test]
fn the_thumbnail_is_served_once_fetched() {
    let f = start("probe-thumb");
    let id = probe(f.port, "FAKEok00001").json()["probe_id"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let t = get(f.port, &format!("/v1/probes/{id}/thumbnail"));
    assert_eq!(t.status, 200);
    assert_eq!(t.header("content-type").as_deref(), Some("image/jpeg"));
    assert_eq!(t.body, fake_ytdlp::media::THUMBNAIL);
    let _ = get(f.port, &format!("/v1/probes/{id}/thumbnail"));
    assert_eq!(f.youtube.hits("/thumbs/FAKEok00001.jpg"), 1);
    for path in [
        "/v1/probes/0123456789abcdef0123456789abcdef/thumbnail".to_string(),
        "/v1/probes/NOT-AN-ID/thumbnail".to_string(),
        format!("/v1/probes/{}/thumbnail", id.to_uppercase()),
    ] {
        let a = get(f.port, &path);
        assert_eq!(
            (a.status, keep_error(&a).as_str()),
            (404, "not_found"),
            "{path}"
        );
    }
}

#[test]
fn an_expired_probe_answers_probe_expired() {
    let f = start("probe-expired");
    let text =
        fake_ytdlp::details_for("FAKEok00001", &f.youtube.base(), 0, false).unwrap_or_default();
    let mut d = helper_core::details::parse(&text).unwrap_or_else(|e| panic!("{e:?}"));
    d.links_expire_ms = Some(1);
    let id = "0123456789abcdef0123456789abcdef";
    f.engine
        .probes
        .insert(Arc::new(Probe::new(id.into(), d, true)));
    let a = get(f.port, &format!("/v1/probes/{id}/thumbnail"));
    assert_eq!((a.status, keep_error(&a).as_str()), (410, "probe_expired"));
    // A new probe of the video is made afresh.
    let fresh = probe(f.port, "FAKEok00001").json();
    assert_ne!(fresh["probe_id"], json!(id));
}
