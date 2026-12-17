//! Tests of `fetch.rs` against the fake YouTube (no Internet).

use std::path::PathBuf;

use fake_ytdlp::youtube::FakeYouTube;

use super::*;
use crate::net::Mode;

fn dest(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("fetch-{tag}-{}.part", std::process::id()));
    let _ = std::fs::remove_file(&p);
    p
}

fn link(yt: &FakeYouTube, id: &str, format: &str) -> String {
    format!("{}/media/{id}/{format}?gen={}", yt.base(), yt.generation())
}

fn fetch(url: &str, to: &Path, total: Option<u64>, piece: u64) -> Result<u64, FetchError> {
    let src = Source {
        url,
        headers: &[],
        total,
    };
    fetch_to(&Client::new(Mode::Loopback), src, to, piece, &mut |_, _| {
        true
    })
}

fn start() -> FakeYouTube {
    FakeYouTube::start().unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn a_file_arrives_whole_in_pieces_and_the_count_grows() {
    let yt = start();
    let want = fake_ytdlp::media::file("FAKEok00001", "137").unwrap_or_default();
    let to = dest("whole");
    let mut seen = Vec::new();
    let src = Source {
        url: &link(&yt, "FAKEok00001", "137"),
        headers: &[],
        total: Some(want.len() as u64),
    };
    let got = fetch_to(
        &Client::new(Mode::Loopback),
        src,
        &to,
        50_000,
        &mut |n, t| {
            seen.push((n, t));
            true
        },
    );
    assert_eq!(got.ok(), Some(want.len() as u64));
    assert_eq!(std::fs::read(&to).ok(), Some(want.clone()));
    assert!(seen.windows(2).all(|w| w[0].0 < w[1].0));
    let pieces = (want.len() as u64).div_ceil(50_000) as u32;
    assert_eq!(yt.hits("/media/FAKEok00001/137"), pieces);
    let _ = std::fs::remove_file(&to);
}

#[test]
fn a_fetch_resumes_from_the_bytes_on_disk_and_learns_an_unknown_size() {
    let yt = start();
    let want = fake_ytdlp::media::file("FAKEok00002", "140").unwrap_or_default();
    let to = dest("resume");
    assert!(std::fs::write(&to, &want[..30_000]).is_ok());
    let want_len = want.len() as u64;
    let got = fetch(&link(&yt, "FAKEok00002", "140"), &to, None, 1_000_000);
    assert_eq!(got.ok(), Some(want_len));
    assert_eq!(std::fs::read(&to).ok(), Some(want));
    // The size came from the first Content-Range; the last piece was clipped.
    let pieces = (want_len - 30_000).div_ceil(1_000_000) as u32;
    assert!(pieces > 1);
    assert_eq!(yt.hits("/media/FAKEok00002/140"), pieces);
    // A finished file asks for nothing more.
    let again = fetch(&link(&yt, "FAKEok00002", "140"), &to, None, 1_000_000);
    assert!(again.is_ok());
    let _ = std::fs::remove_file(&to);
}

#[test]
fn a_break_is_a_network_error_and_the_next_fetch_finishes_the_file() {
    let yt = start();
    let want = fake_ytdlp::media::file("FAKEdrop001", "137").unwrap_or_default();
    let to = dest("drop");
    let url = link(&yt, "FAKEdrop001", "137");
    let first = fetch(&url, &to, Some(want.len() as u64), PIECE_BYTES);
    let code = first.as_ref().err().map(FetchError::code);
    assert_eq!(code, Some(ErrorCode::NoNetwork), "{first:?}");
    let kept = std::fs::metadata(&to).map(|m| m.len()).unwrap_or(0);
    assert!(kept > 0 && kept < want.len() as u64, "{kept}");
    let second = fetch(&url, &to, Some(want.len() as u64), PIECE_BYTES);
    assert_eq!(second.ok(), Some(want.len() as u64));
    assert_eq!(std::fs::read(&to).ok(), Some(want));
    let _ = std::fs::remove_file(&to);
}

#[test]
fn expired_links_missing_files_and_a_stop_have_their_codes() {
    let yt = start();
    let to = dest("codes");
    let old = link(&yt, "FAKEok00001", "136");
    yt.expire_links();
    let expired = fetch(&old, &to, None, PIECE_BYTES).err();
    assert_eq!(expired.map(|e| e.code()), Some(ErrorCode::ProbeExpired));
    let missing = fetch(&link(&yt, "FAKEok00001", "999"), &to, None, PIECE_BYTES).err();
    assert_eq!(missing.map(|e| e.code()), Some(ErrorCode::Unavailable));
    let src = Source {
        url: &link(&yt, "FAKEok00001", "136"),
        headers: &[],
        total: None,
    };
    let stopped = fetch_to(
        &Client::new(Mode::Loopback),
        src,
        &to,
        PIECE_BYTES,
        &mut |_, _| false,
    );
    assert_eq!(stopped.err().map(|e| e.code()), Some(ErrorCode::Cancelled));
    let _ = std::fs::remove_file(&to);
}

#[test]
fn the_meter_measures_over_its_window() {
    let mut m = Meter::new(Duration::from_secs(5));
    let t = Instant::now();
    assert_eq!(m.record(t, 0, 10_000_000), (0, None));
    let (speed, eta) = m.record(t + Duration::from_secs(2), 4_000_000, 10_000_000);
    assert_eq!((speed, eta), (2_000_000, Some(3000)));
    // Old samples fall out of the window: the speed follows the recent rate.
    let _ = m.record(t + Duration::from_secs(8), 5_000_000, 10_000_000);
    let (speed, _) = m.record(t + Duration::from_secs(9), 6_000_000, 10_000_000);
    assert_eq!(speed, 1_000_000);
}

#[test]
fn windows_disk_full_errors_are_recognised() {
    assert!(is_disk_full(&std::io::Error::from_raw_os_error(112)));
    assert!(is_disk_full(&std::io::Error::from_raw_os_error(39)));
    assert!(!is_disk_full(&std::io::Error::from_raw_os_error(5)));
    let e = FetchError::Disk(std::io::Error::from_raw_os_error(112));
    assert_eq!(e.code(), ErrorCode::DiskFull);
}
