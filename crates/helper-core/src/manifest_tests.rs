use ed25519_dalek::{Signer, SigningKey};

use super::*;

/// A test key: never the founder's.
pub fn test_key() -> SigningKey {
    SigningKey::from_bytes(&[7u8; 32])
}

pub fn public(key: &SigningKey) -> [u8; 32] {
    key.verifying_key().to_bytes()
}

pub fn sign(key: &SigningKey, bytes: &[u8]) -> String {
    key.sign(bytes)
        .to_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub const SUM: &str = "4ecf269cf8d492df9a1e5c8b52658a2b531bb18cb7739045229707fa3d8c76b6";

pub fn list(serial: u64, helper: &str, min: &str, blocked: &str, ytdlp: &str) -> String {
    format!(
        r#"{{"format":1,"serial":{serial},
  "helper":{{"version":"{helper}","min_version":"{min}","blocked":[{blocked}],
            "file":{{"url":"https://example.invalid/h.exe","size":10,"sha256":"{SUM}"}}}},
  "ytdlp":{ytdlp},
  "deno":{{"version":"2.9.9","file":{{"url":"https://example.invalid/d.exe","size":10,"sha256":"{SUM}"}}}},
  "ffmpeg":{{"version":"9.0.3","file":{{"url":"https://example.invalid/f.exe","size":10,"sha256":"{SUM}"}}}},
  "a_later_field":true}}"#
    )
}

fn read(text: &str) -> Result<Manifest, ManifestError> {
    let key = test_key();
    Manifest::verified(text.as_bytes(), &sign(&key, text.as_bytes()), &public(&key))
}

fn v(text: &str) -> Version {
    Version::parse(text).unwrap_or_else(|| panic!("{text}"))
}

#[test]
fn versions_compare_number_by_number() {
    assert!(v("0.1.10") > v("0.1.9"));
    assert!(v("2026.12.12") > v("2026.2.28"));
    assert!(v("2026.12.12.1") > v("2026.12.12"));
    assert_eq!(v(" 1.2.3\n"), v("1.2.3"));
    assert_eq!(v("2026.12.12").to_string(), "2026.12.12");
    for bad in ["", "1..2", "1.x", "v1.2", "1.2-beta", "-1", "1.2.3.4.5.6.7"] {
        assert_eq!(Version::parse(bad), None, "{bad}");
    }
}

#[test]
fn the_built_in_key_is_a_real_key() {
    let key = key_from_hex(PUBLIC_KEY_HEX);
    assert!(key.is_some_and(|k| k != [0u8; 32] && VerifyingKey::from_bytes(&k).is_ok()));
    // And it is not the tests' key.
    assert_ne!(key, Some(public(&test_key())));
}

#[test]
fn only_the_keys_own_signature_over_the_exact_bytes_is_believed() {
    let key = test_key();
    let text = list(3, "0.1.1", "0.1.0", "", "{}");
    let sig = sign(&key, text.as_bytes());
    assert!(Manifest::verified(text.as_bytes(), &sig, &public(&key)).is_ok());
    // A trailing newline in the signature file is fine.
    assert!(Manifest::verified(text.as_bytes(), &format!("{sig}\n"), &public(&key)).is_ok());

    let bad = Err(ManifestError::BadSignature);
    // One character of the list changed (a higher version slipped in).
    let changed = text.replace("0.1.1", "0.1.2");
    assert_eq!(
        Manifest::verified(changed.as_bytes(), &sig, &public(&key)),
        bad
    );
    // Another key's signature.
    let other = SigningKey::from_bytes(&[8u8; 32]);
    let theirs = sign(&other, text.as_bytes());
    assert_eq!(
        Manifest::verified(text.as_bytes(), &theirs, &public(&key)),
        bad
    );
    // No signature, a cut one, nonsense.
    for s in ["", &sig[..100], "zz", &"0".repeat(128)] {
        assert_eq!(Manifest::verified(text.as_bytes(), s, &public(&key)), bad);
    }
    // The built-in key does not accept the tests' key.
    let built_in = key_from_hex(PUBLIC_KEY_HEX).unwrap_or_default();
    assert_eq!(Manifest::verified(text.as_bytes(), &sig, &built_in), bad);
}

#[test]
fn a_signed_list_is_still_checked_before_it_is_used() {
    assert!(read(&list(1, "0.1.1", "0.1.0", "", "{}")).is_ok());
    // A newer format is left to a later helper.
    let newer = list(1, "0.1.1", "0.1.0", "", "{}").replace("\"format\":1", "\"format\":2");
    assert_eq!(read(&newer), Err(ManifestError::NewerFormat));
    let unreadable = Err(ManifestError::Unreadable);
    assert_eq!(read("{}"), unreadable);
    assert_eq!(read("not json"), unreadable);
    assert_eq!(read(&list(1, "one", "0.1.0", "", "{}")), unreadable);
    assert_eq!(read(&list(1, "0.1.1", "0.1.0", "\"x\"", "{}")), unreadable);
    assert_eq!(
        read(&list(1, "0.1.1", "0.1.0", "", r#"{"pin":"latest"}"#)),
        unreadable
    );
    // A checksum that is not 64 lowercase hex characters, or no size.
    let text = list(1, "0.1.1", "0.1.0", "", "{}");
    assert_eq!(read(&text.replace(SUM, &SUM.to_uppercase())), unreadable);
    assert_eq!(read(&text.replace(SUM, "abc")), unreadable);
    assert_eq!(read(&text.replace("\"size\":10", "\"size\":0")), unreadable);
}

#[test]
fn the_helper_only_goes_up_and_a_withdrawn_one_stops() {
    let m = read(&list(1, "0.1.2", "0.1.1", "\"0.1.3\"", "{}")).unwrap_or_else(|e| panic!("{e:?}"));
    // Below the lowest allowed version: outdated, and the newer one is offered.
    assert!(m.helper_outdated(&v("0.1.0")));
    assert_eq!(m.helper_update(&v("0.1.0")), Some(v("0.1.2")));
    // At the lowest allowed version: fine, and still offered the newer one.
    assert!(!m.helper_outdated(&v("0.1.1")));
    assert_eq!(m.helper_update(&v("0.1.1")), Some(v("0.1.2")));
    // Up to date, or ahead of the list: nothing, never a step down.
    assert_eq!(m.helper_update(&v("0.1.2")), None);
    assert_eq!(m.helper_update(&v("0.2.0")), None);
    assert!(!m.helper_outdated(&v("0.2.0")));
    // A withdrawn version is outdated even though it is the highest.
    assert!(m.helper_outdated(&v("0.1.3")));
    assert_eq!(m.helper_update(&v("0.1.3")), None);
    // A list never offers a version it blocks.
    let m = read(&list(1, "0.1.2", "0.1.0", "\"0.1.2\"", "{}")).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(m.helper_update(&v("0.1.0")), None);
}

#[test]
fn yt_dlp_follows_its_newest_release_unless_the_list_says_otherwise() {
    let plain = read(&list(1, "0.1.0", "0.1.0", "", "{}")).unwrap_or_else(|e| panic!("{e:?}"));
    let newest = v("2026.12.20");
    // Missing or older: the newest. Up to date or ahead: nothing.
    assert_eq!(plain.ytdlp_wanted(None, &newest), Some(newest.clone()));
    assert_eq!(
        plain.ytdlp_wanted(Some(&v("2026.12.12")), &newest),
        Some(newest.clone())
    );
    assert_eq!(plain.ytdlp_wanted(Some(&newest), &newest), None);
    assert_eq!(plain.ytdlp_wanted(Some(&v("2027.1.1")), &newest), None);

    // The newest is blocked: stay.
    let held = read(&list(
        1,
        "0.1.0",
        "0.1.0",
        "",
        r#"{"blocked":["2026.12.20"]}"#,
    ))
    .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(held.ytdlp_wanted(Some(&v("2026.12.12")), &newest), None);
    assert!(!held.ytdlp_allowed(&newest));

    // The installed one is blocked and a newer one exists: move on.
    let moved = read(&list(
        1,
        "0.1.0",
        "0.1.0",
        "",
        r#"{"blocked":["2026.12.12"]}"#,
    ))
    .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(
        moved.ytdlp_wanted(Some(&v("2026.12.12")), &newest),
        Some(newest.clone())
    );

    // A pin is exact, down as well as up, and nothing once it is met.
    let pinned = read(&list(1, "0.1.0", "0.1.0", "", r#"{"pin":"2026.12.12"}"#))
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(
        pinned.ytdlp_wanted(Some(&newest), &newest),
        Some(v("2026.12.12"))
    );
    assert_eq!(pinned.ytdlp_wanted(Some(&v("2026.12.12")), &newest), None);

    // A lowest allowed version: an older newest release is not taken.
    let floor = read(&list(
        1,
        "0.1.0",
        "0.1.0",
        "",
        r#"{"min_version":"2026.12.25"}"#,
    ))
    .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(floor.ytdlp_wanted(Some(&v("2026.12.12")), &newest), None);
    assert!(!floor.ytdlp_allowed(&v("2026.12.12")));
}
