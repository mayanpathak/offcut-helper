//! fake-ytdlp: takes `yt-dlp.exe`'s place in tests (contract §10).
//!
//! Built in H3: `--version`, and the details mode (`-J` /
//! `--dump-single-json`) for the 22 scripted videos. The download modes
//! come with the job (H7a), when the fake YouTube serves media.
//!
//! `FAKE_YOUTUBE` names the fake YouTube's address for every link in the
//! details. `FAKE_YTDLP_STATE` names a folder for scripts that change
//! between tries (`FAKEbot0002`).

mod details;
mod script;

use std::io::Write;
use std::process::ExitCode;

use script::{Outcome, outcome};

pub const VERSION: &str = "2026.12.12";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version") {
        println!("{VERSION}");
        return ExitCode::SUCCESS;
    }
    // For the tests: the scripted IDs, one per line.
    if args.iter().any(|a| a == "--fake-list-script") {
        for (id, _) in script::SCRIPT {
            println!("{id}");
        }
        return ExitCode::SUCCESS;
    }
    let wants_details = args.iter().any(|a| a == "-J" || a == "--dump-single-json");
    let Some(id) = args.iter().rev().find_map(|a| video_id(a)) else {
        eprintln!("ERROR: fake-ytdlp: no YouTube link among the arguments");
        return ExitCode::from(2);
    };
    if !wants_details {
        eprintln!("ERROR: fake-ytdlp: this mode comes with the job (H7a)");
        return ExitCode::from(2);
    }
    let result = match outcome(&id) {
        Outcome::Details(kind) => Ok(kind),
        Outcome::Error(text) => Err(text),
        Outcome::BotOnce => {
            if first_try(&id) {
                Err(script::BOT)
            } else {
                Ok(script::Kind::Short)
            }
        }
    };
    match result {
        Ok(kind) => {
            let text = details::details(&id, kind).to_string();
            let mut out = std::io::stdout().lock();
            if writeln!(out, "{text}").is_err() {
                return ExitCode::from(1);
            }
            ExitCode::SUCCESS
        }
        Err(text) => {
            eprintln!("ERROR: [youtube] {id}: {text}");
            ExitCode::from(1)
        }
    }
}

/// The ID from `https://www.youtube.com/watch?v=<ID>`: the only link form
/// the helper passes (contract §5).
fn video_id(arg: &str) -> Option<String> {
    let id = arg.strip_prefix("https://www.youtube.com/watch?v=")?;
    let ok = id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    ok.then(|| id.to_string())
}

/// True on the first call for this ID, as counted in `FAKE_YTDLP_STATE`.
/// Without the folder every call is a first try.
fn first_try(id: &str) -> bool {
    let Some(dir) = std::env::var_os("FAKE_YTDLP_STATE") else {
        return true;
    };
    let mark = std::path::Path::new(&dir).join(format!("{id}.tried"));
    if mark.exists() {
        return false;
    }
    let _ = std::fs::write(&mark, b"1");
    true
}
