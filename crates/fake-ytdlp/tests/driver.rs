//! The helper's real yt-dlp driver (`helper_core::ytdlp`) running the fake
//! program as a process: its flags are understood, its output read, its
//! error lines mapped (contract §3).

use std::path::PathBuf;
use std::time::Duration;

use helper_core::ErrorCode;
use helper_core::ytdlp::Source;

fn source() -> Source {
    Source::Program {
        exe: PathBuf::from(env!("CARGO_BIN_EXE_fake-ytdlp")),
        deno: Some(PathBuf::from("C:/nowhere/deno.exe")),
        data_dir: std::env::temp_dir().join("offcut-helper-driver-test"),
    }
}

#[test]
fn details_through_the_program() {
    let text = source()
        .details("FAKEok00001", Duration::ZERO)
        .unwrap_or_else(|e| panic!("{e:?}"));
    let d = helper_core::details::parse(&text).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!((d.id.as_str(), d.duration_ms), ("FAKEok00001", 60_000));
}

#[test]
fn refusals_through_the_program() {
    for (id, code) in [
        ("FAKEprivat1", ErrorCode::Private),
        ("FAKEmember1", ErrorCode::MembersOnly),
        ("FAKEbot0001", ErrorCode::BotCheck),
        ("FAKEnonet01", ErrorCode::NoNetwork),
        ("FAKEbroken1", ErrorCode::ExtractFailed),
        ("NotScripted", ErrorCode::Unavailable),
    ] {
        assert_eq!(source().details(id, Duration::ZERO), Err(code), "{id}");
    }
}
