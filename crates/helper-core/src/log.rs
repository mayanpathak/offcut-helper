//! The helper's log and its short list of last errors (plan D-13, H15).
//!
//! **A line cannot hold a link, a video's ID or a title, because there is
//! no way to hand one in.** A line is an event's fixed name and a few
//! fields, and a field is a number, an error code, a version number
//! (digits and dots only) or a word from the program's own text. No call
//! here takes free text, so no caller can leak what the user asked for,
//! by mistake or by a later change.
//!
//! The log is one small file in the helper's own folder
//! (`logs\helper.log`, with the one before it as `helper.old.log`); the
//! uninstaller removes it. The last errors are also kept in memory for the
//! tray's "Copy details".

use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::ErrorCode;

/// A log file larger than this becomes `helper.old.log`.
pub const MAX_BYTES: u64 = 512 * 1024;
/// How many errors "Copy details" shows.
pub const KEPT_ERRORS: usize = 10;

pub const FILE: &str = "helper.log";
pub const OLD_FILE: &str = "helper.old.log";

/// One value in a line. There is no variant for free text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Field {
    Num(u64),
    Code(ErrorCode),
    /// A word written in the program itself.
    Word(&'static str),
    /// Made only by [`Field::version`].
    Version(Digits),
}

/// Digits and dots, at most 24 characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Digits(String);

impl Field {
    /// A version number. Whatever else the text holds is dropped: only its
    /// leading digits and dots are kept (`none` when there are none).
    pub fn version(text: &str) -> Self {
        let kept: String = text
            .trim()
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .take(24)
            .collect();
        Self::Version(Digits(if kept.is_empty() { "none".into() } else { kept }))
    }

    /// A version that may be missing.
    pub fn version_of(text: Option<&str>) -> Self {
        text.map_or(Self::Word("missing"), Self::version)
    }

    /// Windows' own number for an error (never its text, which may name a
    /// file or a folder).
    pub fn os(e: &std::io::Error) -> Self {
        e.raw_os_error()
            .map_or(Self::Word("other"), |n| Self::Num(n.unsigned_abs().into()))
    }
}

impl std::fmt::Display for Field {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Num(n) => write!(f, "{n}"),
            Self::Code(c) => f.write_str(c.as_str()),
            Self::Word(w) => f.write_str(w),
            Self::Version(Digits(v)) => f.write_str(v),
        }
    }
}

/// An error the helper answered or met: when, where, which.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Noted {
    /// Seconds since 1970, UTC.
    pub at: u64,
    /// The part of the helper: `probe`, `job`, `update`, `start`.
    pub place: &'static str,
    pub code: &'static str,
}

/// A log: an optional file and the last errors.
#[derive(Debug)]
pub struct Log {
    dir: Option<PathBuf>,
    errors: VecDeque<Noted>,
}

impl Log {
    pub const fn new() -> Self {
        Self {
            dir: None,
            errors: VecDeque::new(),
        }
    }

    /// From now on lines are also written to `dir`.
    pub fn open(&mut self, dir: &Path) {
        if std::fs::create_dir_all(dir).is_ok() {
            self.dir = Some(dir.to_path_buf());
        }
    }

    pub fn event(&mut self, now: u64, name: &'static str, fields: &[(&'static str, Field)]) {
        let Some(dir) = &self.dir else {
            return;
        };
        let mut line = format!("{}Z {name}", stamp(now, 'T'));
        for (key, value) in fields {
            line.push_str(&format!(" {key}={value}"));
        }
        line.push('\n');
        let path = dir.join(FILE);
        if std::fs::metadata(&path).is_ok_and(|d| d.len() + line.len() as u64 > MAX_BYTES) {
            let old = dir.join(OLD_FILE);
            let _ = std::fs::remove_file(&old);
            let _ = std::fs::rename(&path, &old);
        }
        // A log that cannot be written never stops the helper.
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            let _ = f.write_all(line.as_bytes());
        }
    }

    pub fn error(&mut self, now: u64, place: &'static str, code: &'static str) {
        if self.errors.len() == KEPT_ERRORS {
            self.errors.pop_back();
        }
        self.errors.push_front(Noted {
            at: now,
            place,
            code,
        });
        self.event(
            now,
            "error",
            &[("at", Field::Word(place)), ("code", Field::Word(code))],
        );
    }

    /// The last errors, newest first.
    pub fn errors(&self) -> Vec<Noted> {
        self.errors.iter().copied().collect()
    }
}

impl Default for Log {
    fn default() -> Self {
        Self::new()
    }
}

static LOG: Mutex<Log> = Mutex::new(Log::new());

fn with<R>(f: impl FnOnce(&mut Log) -> R) -> R {
    f(&mut LOG.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Seconds since 1970, UTC.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Starts the helper's own log in `dir`. Before this (and in tests that
/// never call it) lines go nowhere; the last errors are kept all the same.
pub fn init(dir: &Path) {
    with(|log| log.open(dir));
}

/// One line: the event's name and its fields.
pub fn event(name: &'static str, fields: &[(&'static str, Field)]) {
    with(|log| log.event(now(), name, fields));
}

/// An error the helper answered or met, by its contract code.
pub fn error(place: &'static str, code: ErrorCode) {
    with(|log| log.error(now(), place, code.as_str()));
}

/// A failure that has no contract code, by a word of the program's own.
pub fn problem(place: &'static str, what: &'static str) {
    with(|log| log.error(now(), place, what));
}

/// The last errors, newest first.
pub fn last_errors() -> Vec<Noted> {
    with(|log| log.errors())
}

/// `2026-12-17T14:02:11` (UTC) with the given mark between day and time.
pub fn stamp(unix: u64, mark: char) -> String {
    let (days, rest) = (unix / 86_400, unix % 86_400);
    // Days since 1970-01-01 to a calendar date (Howard Hinnant's method).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}{mark}{:02}:{:02}:{:02}",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("log-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn a_line_is_a_time_a_name_and_fields() {
        let d = dir("line");
        let mut log = Log::new();
        // Before the file is opened, nothing is written anywhere.
        log.event(0, "early", &[]);
        log.open(&d);
        log.event(
            1_797_516_131,
            "job_end",
            &[
                ("state", Field::Word("failed")),
                ("code", Field::Code(ErrorCode::NoNetwork)),
                ("bytes", Field::Num(12_345)),
                ("ytdlp", Field::version("2026.12.12")),
            ],
        );
        let text = std::fs::read_to_string(d.join(FILE)).unwrap_or_default();
        assert_eq!(
            text,
            "2026-12-17T14:02:11Z job_end state=failed code=no_network bytes=12345 ytdlp=2026.12.12\n"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn dates_are_right_across_leap_years() {
        assert_eq!(stamp(0, ' '), "1970-01-01 00:00:00");
        assert_eq!(stamp(951_782_399, ' '), "2000-02-28 23:59:59");
        assert_eq!(stamp(951_782_400, ' '), "2000-02-29 00:00:00");
        assert_eq!(stamp(1_709_251_199, 'T'), "2024-02-29T23:59:59");
        assert_eq!(stamp(1_709_251_200, 'T'), "2024-03-01T00:00:00");
        assert_eq!(stamp(4_102_444_800, ' '), "2100-01-01 00:00:00");
    }

    #[test]
    fn a_version_field_keeps_digits_and_dots_only() {
        let shown = |t: &str| Field::version(t).to_string();
        assert_eq!(shown(" 2026.12.12\n"), "2026.12.12");
        assert_eq!(shown("9.0.3-full_build-www.example.com"), "9.0.3");
        // Whatever a broken tool printed, none of it reaches the log.
        assert_eq!(shown("https://youtu.be/abcdefghijk"), "none");
        assert_eq!(shown("My video title 2"), "none");
        assert_eq!(shown(&"1".repeat(100)).len(), 24);
        assert_eq!(Field::version_of(None).to_string(), "missing");
        // An error's text may name a folder; only its number is kept.
        let e = std::io::Error::from_raw_os_error(5);
        assert_eq!(Field::os(&e).to_string(), "5");
        let e = std::io::Error::other("C:\\Users\\someone\\a title.mp4");
        assert_eq!(Field::os(&e).to_string(), "other");
    }

    #[test]
    fn the_last_ten_errors_are_kept_newest_first() {
        let mut log = Log::new();
        for n in 0..12u64 {
            log.error(n, "probe", ErrorCode::ExtractFailed.as_str());
        }
        log.error(99, "job", ErrorCode::NoNetwork.as_str());
        let kept = log.errors();
        assert_eq!(kept.len(), KEPT_ERRORS);
        assert_eq!(
            kept[0],
            Noted {
                at: 99,
                place: "job",
                code: "no_network"
            }
        );
        assert_eq!((kept[1].at, kept[9].at), (11, 3));
    }

    #[test]
    fn a_full_log_starts_again_and_keeps_the_one_before() {
        let d = dir("full");
        let mut log = Log::new();
        log.open(&d);
        std::fs::write(d.join(FILE), vec![b'x'; MAX_BYTES as usize - 10])
            .unwrap_or_else(|e| panic!("{e}"));
        log.event(5, "start", &[("port", Field::Num(38_917))]);
        let old = std::fs::metadata(d.join(OLD_FILE)).map(|m| m.len());
        assert_eq!(old.ok(), Some(MAX_BYTES - 10));
        let text = std::fs::read_to_string(d.join(FILE)).unwrap_or_default();
        assert_eq!(text, "1970-01-01T00:00:05Z start port=38917\n");
        let _ = std::fs::remove_dir_all(&d);
    }
}
