//! The update call and the update state over a real socket (contract §4,
//! §11), and a withdrawn helper (`helper_outdated`, §3). No network: the
//! updater here is offline and works from the list it kept.

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{get, keep, keep_error, post, probe, start_cfg};
use ed25519_dalek::{Signer, SigningKey};
use helper_core::Activity;
use helper_core::hello::{Update, UpdateState};
use helper_core::manifest::Version;
use helper_core::net::{Client, Mode};
use helper_core::update::{RECHECK, Settings, Updater};
use serde_json::json;

#[test]
fn the_fake_update_state_shows_in_hello_and_answers_the_update_call() {
    let f = start_cfg(
        "update-fake",
        |_| {},
        |cfg| {
            cfg.fake_update = Some(Update {
                state: UpdateState::Ready,
                version: Some("0.2.0".into()),
            });
        },
    );
    let hello = get(f.port, "/v1/hello");
    keep("hello", &hello.json());
    let wanted = json!({ "state": "ready", "version": "0.2.0" });
    assert_eq!((hello.status, &hello.json()["update"]), (200, &wanted));
    let a = post(f.port, "/v1/update", "");
    keep("update", &a.json());
    assert_eq!((a.status, a.json()), (202, wanted));
}

/// An updater that is offline, whose kept list (signed with a test key)
/// says the lowest allowed helper is `min`.
fn offline_updater(tag: &str, min: &str) -> Arc<Updater> {
    let root = std::env::temp_dir().join(format!("server-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("data").join("update");
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
    let sum = "0".repeat(64);
    let file = format!(r#"{{"url":"http://127.0.0.1:9/x","size":1,"sha256":"{sum}"}}"#);
    let list = format!(
        r#"{{"format":1,"serial":3,
  "helper":{{"version":"0.1.0","min_version":"{min}","blocked":[],"file":{file}}},
  "ytdlp":{{}},
  "deno":{{"version":"2.9.9","file":{file}}},
  "ffmpeg":{{"version":"9.0.3","file":{file}}}}}"#
    );
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let signature: String = key
        .sign(list.as_bytes())
        .to_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    std::fs::write(dir.join("manifest.json"), &list).unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(dir.join("manifest.json.sig"), signature).unwrap_or_else(|e| panic!("{e}"));
    let settings = Settings {
        base: "http://127.0.0.1:9/u".into(),
        ytdlp_releases: "http://127.0.0.1:9/yt".into(),
        manifest_key: key.verifying_key().to_bytes(),
        ytdlp_keys: Vec::new(),
        install_dir: root.join("install"),
        data_dir: root.join("data"),
        current: Version::parse("0.1.0").unwrap_or_else(|| panic!("version")),
        recheck: RECHECK,
        tick: Duration::from_millis(10),
        version_of: |_, _| None,
    };
    Updater::new(settings, Client::new(Mode::Loopback), Activity::new())
}

#[test]
fn a_withdrawn_helper_starts_no_new_work_but_still_answers() {
    let updater = offline_updater("withdrawn", "0.2.0");
    let f = start_cfg(
        "update-withdrawn",
        |_| {},
        |cfg| cfg.updater = Some(updater),
    );
    let a = probe(f.port, "FAKEok00001");
    assert_eq!(
        (a.status, keep_error(&a).as_str()),
        (426, "helper_outdated")
    );
    assert_eq!(a.json()["error"]["action"], "update_helper");
    let b = post(f.port, "/v1/jobs", "{}");
    assert_eq!((b.status, b.code().as_str()), (426, "helper_outdated"));
    // The page can still see it and ask it to update.
    assert_eq!(get(f.port, "/v1/hello").status, 200);
    assert_eq!(get(f.port, "/v1/jobs").status, 200);
    let c = post(f.port, "/v1/update", "");
    keep("update", &c.json());
    assert_eq!(c.status, 202);
    // Offline: the check it starts fails, sooner or later.
    assert!(matches!(
        c.json()["state"].as_str(),
        Some("none" | "failed")
    ));
}

#[test]
fn an_allowed_helper_with_an_updater_works_as_before() {
    let updater = offline_updater("allowed", "0.1.0");
    let f = start_cfg("update-allowed", |_| {}, |cfg| cfg.updater = Some(updater));
    assert!(!f.cfg.updater.as_ref().is_some_and(|u| u.helper_outdated()));
    let hello = get(f.port, "/v1/hello");
    assert_eq!(hello.json()["update"], json!({ "state": "none" }));
    assert_eq!(probe(f.port, "FAKEok00001").status, 200);
}
