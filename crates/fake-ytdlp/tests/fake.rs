//! The fake yt-dlp does what contract §10 says, for every scripted ID.

use std::collections::BTreeSet;
use std::process::{Command, Output};

use serde_json::Value;

const EXE: &str = env!("CARGO_BIN_EXE_fake-ytdlp");

fn run(args: &[&str], state: Option<&std::path::Path>) -> Output {
    let mut c = Command::new(EXE);
    c.args(args).env("FAKE_YOUTUBE", "http://127.0.0.1:5555");
    match state {
        Some(dir) => c.env("FAKE_YTDLP_STATE", dir),
        None => c.env_remove("FAKE_YTDLP_STATE"),
    };
    c.output().unwrap_or_else(|e| panic!("run: {e}"))
}

fn details(id: &str) -> Value {
    let url = format!("https://www.youtube.com/watch?v={id}");
    let out = run(&["--ignore-config", "-J", "--", &url], None);
    assert!(
        out.status.success(),
        "{id}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap_or(Value::Null)
}

fn error(id: &str) -> String {
    let url = format!("https://www.youtube.com/watch?v={id}");
    let out = run(&["-J", &url], None);
    assert_eq!(out.status.code(), Some(1), "{id}");
    String::from_utf8_lossy(&out.stderr).trim().to_string()
}

/// The fake's IDs are exactly the 22 the contract's §10 table lists.
#[test]
fn ids_match_the_contract() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/contract-v1.md");
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let section = text
        .split("## 10.")
        .nth(1)
        .and_then(|s| s.split("## 11.").next())
        .unwrap_or("");
    let in_doc: BTreeSet<String> = section
        .split('`')
        .filter(|s| s.len() == 11 && s.starts_with("FAKE"))
        .map(String::from)
        .collect();
    assert_eq!(in_doc.len(), 22, "{in_doc:?}");
    let listed = run(&["--fake-list-script"], None);
    let in_fake: BTreeSet<String> = String::from_utf8_lossy(&listed.stdout)
        .lines()
        .map(String::from)
        .collect();
    assert_eq!(in_fake, in_doc);
}

#[test]
fn version_answers() {
    let out = run(&["--version"], None);
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "2026.12.12");
}

#[test]
fn ok_videos_have_h264_and_aac_with_the_original_voice() {
    for id in [
        "FAKEok00001",
        "FAKEok00002",
        "FAKEok00003",
        "FAKEnocaps1",
        "FAKEslow001",
    ] {
        let d = details(id);
        assert_eq!(d["id"], id);
        let formats = d["formats"].as_array().cloned().unwrap_or_default();
        assert!(
            formats
                .iter()
                .any(|f| f["vcodec"].as_str().is_some_and(|c| c.starts_with("avc1"))),
            "{id}"
        );
        assert!(
            formats
                .iter()
                .any(|f| f["acodec"].as_str().is_some_and(|c| c.starts_with("mp4a"))),
            "{id}"
        );
        assert!(
            formats.iter().all(|f| f["url"]
                .as_str()
                .is_none_or(|u| u.starts_with("http://127.0.0.1:5555/"))),
            "{id}"
        );
    }
    let dubbed = details("FAKEok00003");
    let originals: Vec<&Value> = dubbed["formats"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|f| {
            f["format_note"]
                .as_str()
                .is_some_and(|n| n.contains("original"))
        })
        .collect();
    assert_eq!(originals.len(), 1);
    assert_eq!(originals[0]["language"], "en");
    let mp4a = dubbed["formats"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|f| f["acodec"] == "mp4a.40.2")
        .count();
    assert_eq!(mp4a, 14);
    assert!(
        dubbed["formats"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|f| f["fps"] == 60)
    );
}

#[test]
fn captions_and_stills_follow_the_script() {
    let short = details("FAKEok00001");
    assert!(short["automatic_captions"]["en-orig"].is_array());
    assert!(
        short["formats"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|f| f["format_id"] == "sb0")
    );
    let creator = details("FAKEok00003");
    assert!(
        creator["automatic_captions"]
            .as_object()
            .is_some_and(|m| m.is_empty())
    );
    assert!(creator["subtitles"]["en"].is_array());
    let bare = details("FAKEnocaps1");
    assert!(
        bare["automatic_captions"]
            .as_object()
            .is_some_and(|m| m.is_empty())
    );
    assert!(bare["subtitles"].as_object().is_some_and(|m| m.is_empty()));
    assert!(
        !bare["formats"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|f| f["format_id"] == "sb0")
    );
    let long = details("FAKEok00002");
    assert_eq!(long["chapters"].as_array().map(Vec::len), Some(3));
    assert_eq!(long["duration"], 1200);
}

#[test]
fn refusals_by_field() {
    let age = details("FAKEage0002");
    assert_eq!(
        (age["age_limit"].as_u64(), age["availability"].as_str()),
        (Some(18), Some("needs_auth"))
    );
    let live = details("FAKElive001");
    assert_eq!(live["live_status"], "is_live");
    assert!(live["duration"].is_null());
    let no264 = details("FAKEnoh2641");
    assert!(
        !no264["formats"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|f| f["vcodec"].as_str().is_some_and(|c| c.starts_with("avc1")))
    );
}

#[test]
fn refusals_by_error_text() {
    for (id, text) in [
        ("FAKEprivat1", "Private video"),
        ("FAKEage0001", "Sign in to confirm your age"),
        ("FAKEmember1", "members-only content"),
        ("FAKEgone001", "This video is unavailable"),
        ("FAKEgeo0001", "available in your country"),
        ("FAKEdrm0001", "DRM protected"),
        ("FAKEsoon001", "live event will begin"),
        ("FAKEbot0001", "not a bot"),
        ("FAKEbroken1", "Unable to extract"),
        ("FAKEnonet01", "getaddrinfo failed"),
        ("NOTSCRIPTED", "This video is unavailable"),
    ] {
        let e = error(id);
        assert!(e.starts_with(&format!("ERROR: [youtube] {id}: ")), "{e}");
        assert!(e.contains(text), "{id}: {e}");
    }
}

#[test]
fn bot_once_then_details() {
    let dir = std::env::temp_dir().join(format!("fake-ytdlp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    let url = "https://www.youtube.com/watch?v=FAKEbot0002";
    let first = run(&["-J", url], Some(&dir));
    assert_eq!(first.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&first.stderr).contains("not a bot"));
    let second = run(&["-J", url], Some(&dir));
    assert!(second.status.success());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn only_the_helpers_link_form_is_read() {
    for bad in [
        "https://youtu.be/FAKEok00001",
        "https://www.youtube.com/watch?v=FAKEok0000",
        "FAKEok00001",
    ] {
        let out = run(&["-J", bad], None);
        assert_eq!(out.status.code(), Some(2), "{bad}");
    }
}
