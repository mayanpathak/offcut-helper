//! "Copy details" (plan §3 "The program", H15): a few plain lines for a
//! support message: the helper's and its tools' versions, the Windows
//! build, the update state and the last error codes. **No link, no video
//! ID, no title, no file or user name:** every line is made of numbers,
//! version numbers and the program's own words (`helper_core::log` keeps
//! the errors that way).

use helper_core::hello::{Tools, Update, UpdateState};
use helper_core::log::{Field, Noted, stamp};

#[derive(Debug, Clone)]
pub struct Details {
    pub version: &'static str,
    /// `installer`, `store`, `developer` or `fake`.
    pub build: &'static str,
    pub port: u16,
    pub windows: String,
    pub tools: Tools,
    /// `None`: this build has no updater.
    pub update: Option<Update>,
    pub free_bytes: u64,
    pub busy: bool,
    /// Newest first.
    pub errors: Vec<Noted>,
}

fn version(v: Option<&str>) -> String {
    // Through the log's own filter: digits and dots, or "missing".
    Field::version_of(v).to_string()
}

fn update_line(update: Option<&Update>) -> String {
    let Some(u) = update else {
        return "not in this build".into();
    };
    let state = match u.state {
        UpdateState::None => "none",
        UpdateState::Available => "available",
        UpdateState::Downloading => "downloading",
        UpdateState::Ready => "ready",
        UpdateState::Failed => "failed",
    };
    match u.version.as_deref() {
        Some(v) => format!("{state} {}", version(Some(v))),
        None => state.into(),
    }
}

/// The text put on the clipboard. Lines end as Windows' Notepad expects.
pub fn text(d: &Details) -> String {
    let mut lines = vec![
        format!(
            "Offcut Helper {} ({} build), port {}",
            d.version, d.build, d.port
        ),
        d.windows.clone(),
        format!(
            "Tools: yt-dlp {}, Deno {}, ffmpeg {}",
            version(d.tools.ytdlp.as_deref()),
            version(d.tools.deno.as_deref()),
            version(d.tools.ffmpeg.as_deref())
        ),
        format!("Update: {}", update_line(d.update.as_ref())),
        format!("Free disk space: {} GB", d.free_bytes / (1 << 30)),
        format!("Downloading now: {}", if d.busy { "yes" } else { "no" }),
        "Last errors (UTC, newest first):".to_string(),
    ];
    if d.errors.is_empty() {
        lines.push("  none".into());
    }
    for e in &d.errors {
        lines.push(format!("  {}  {}  {}", stamp(e.at, ' '), e.place, e.code));
    }
    let mut out = lines.join("\r\n");
    out.push_str("\r\n");
    out
}

/// `Windows 11 24H2 (build 26300.1234)`. Windows' own product name is not
/// used: it still says "Windows 10" on Windows 11. The build number tells.
pub fn windows_line(build: Option<u32>, release: Option<&str>, patch: Option<u32>) -> String {
    let Some(build) = build else {
        return "Windows (build unknown)".into();
    };
    let name = if build >= 22_000 {
        "Windows 11"
    } else {
        "Windows 10"
    };
    // `24H2`, `22H2`: letters and digits only, whatever the registry holds.
    let release: String = release
        .unwrap_or("")
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(8)
        .collect();
    let release = if release.is_empty() {
        String::new()
    } else {
        format!(" {release}")
    };
    match patch {
        Some(p) => format!("{name}{release} (build {build}.{p})"),
        None => format!("{name}{release} (build {build})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Details {
        Details {
            version: "0.1.0",
            build: "installer",
            port: 38917,
            windows: windows_line(Some(26_300), Some("24H2"), Some(1234)),
            tools: Tools {
                ytdlp: Some("2026.12.12".into()),
                deno: Some("2.9.9".into()),
                ffmpeg: None,
            },
            update: Some(Update {
                state: UpdateState::Ready,
                version: Some("0.2.0".into()),
            }),
            free_bytes: 120 * (1 << 30) + 5,
            busy: true,
            errors: vec![
                Noted {
                    at: 1_797_516_131,
                    place: "job",
                    code: "no_network",
                },
                Noted {
                    at: 1_797_516_000,
                    place: "probe",
                    code: "extract_failed",
                },
            ],
        }
    }

    #[test]
    fn the_details_are_these_lines() {
        assert_eq!(
            text(&sample()),
            "Offcut Helper 0.1.0 (installer build), port 38917\r\n\
             Windows 11 24H2 (build 26300.1234)\r\n\
             Tools: yt-dlp 2026.12.12, Deno 2.9.9, ffmpeg missing\r\n\
             Update: ready 0.2.0\r\n\
             Free disk space: 120 GB\r\n\
             Downloading now: yes\r\n\
             Last errors (UTC, newest first):\r\n  \
             2026-12-17 14:02:11  job  no_network\r\n  \
             2026-12-17 14:00:00  probe  extract_failed\r\n"
        );
    }

    #[test]
    fn nothing_and_no_updater_read_plainly() {
        let mut d = sample();
        d.update = None;
        d.errors.clear();
        d.busy = false;
        let t = text(&d);
        assert!(t.contains("Update: not in this build\r\n"));
        assert!(t.contains("Downloading now: no\r\n"));
        assert!(t.ends_with("Last errors (UTC, newest first):\r\n  none\r\n"));
    }

    #[test]
    fn a_tool_that_printed_something_odd_cannot_put_it_in_the_details() {
        let mut d = sample();
        d.tools.ytdlp = Some("https://youtu.be/abcdefghijk".into());
        d.tools.deno = Some("2.9.9 A Video Title".into());
        let t = text(&d);
        assert!(t.contains("yt-dlp none, Deno 2.9.9, ffmpeg missing"));
        assert!(!t.contains("youtu") && !t.contains("Title"));
    }

    #[test]
    fn the_windows_line_goes_by_the_build_number() {
        assert_eq!(
            windows_line(Some(19_045), Some("22H2"), Some(5247)),
            "Windows 10 22H2 (build 19045.5247)"
        );
        assert_eq!(
            windows_line(Some(22_631), None, None),
            "Windows 11 (build 22631)"
        );
        assert_eq!(
            windows_line(Some(26_100), Some("24H2 <x>"), None),
            "Windows 11 24H2x (build 26100)"
        );
        assert_eq!(
            windows_line(None, Some("24H2"), Some(1)),
            "Windows (build unknown)"
        );
    }
}
