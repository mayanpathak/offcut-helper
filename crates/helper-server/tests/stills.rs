//! `GET /v1/probes/{id}/stills` and `…/stills/{n}` (contract §6) over a
//! real socket, against the fake YouTube; no job is needed.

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
fn the_grid_of_each_video() {
    let f = start("stills-grid");
    for (id, frames, sheets) in [
        ("FAKEok00001", 6, 1),
        ("FAKEok00002", 120, 14),
        ("FAKEok00003", 9, 1),
    ] {
        let p = probe_id(f.port, id);
        let a = get(f.port, &format!("/v1/probes/{p}/stills"));
        assert_eq!(a.status, 200, "{id}");
        let s = a.json();
        keep("stills", &s);
        assert_eq!(
            s,
            json!({
                "tile_width": 320, "tile_height": 180, "columns": 3, "rows": 3,
                "interval_ms": 10000, "frames": frames, "sheets": sheets, "format": "image/webp"
            }),
            "{id}"
        );
    }
}

#[test]
fn a_sheet_is_an_image_fetched_once() {
    let f = start("stills-sheet");
    let p = probe_id(f.port, "FAKEok00002");
    for _ in 0..3 {
        let a = get(f.port, &format!("/v1/probes/{p}/stills/13"));
        assert_eq!(a.status, 200);
        assert_eq!(a.header("content-type").as_deref(), Some("image/webp"));
        assert_eq!(a.body, fake_ytdlp::media::STILL_SHEET);
    }
    assert_eq!(f.youtube.hits("/stills/FAKEok00002/13.webp"), 1);
    for n in ["14", "999999", "1234567", "-1", "a", "01x"] {
        let a = get(f.port, &format!("/v1/probes/{p}/stills/{n}"));
        assert_eq!(
            (a.status, keep_error(&a).as_str()),
            (404, "not_found"),
            "{n}"
        );
    }
}

#[test]
fn a_video_without_stills_says_so() {
    let f = start("stills-none");
    let p = probe_id(f.port, "FAKEnocaps1");
    for path in [
        format!("/v1/probes/{p}/stills"),
        format!("/v1/probes/{p}/stills/0"),
    ] {
        let a = get(f.port, &path);
        assert_eq!(
            (a.status, keep_error(&a).as_str()),
            (404, "stills_unavailable"),
            "{path}"
        );
    }
    let unknown = get(f.port, "/v1/probes/0123456789abcdef0123456789abcdef/stills");
    assert_eq!(
        (unknown.status, keep_error(&unknown).as_str()),
        (404, "not_found")
    );
}
