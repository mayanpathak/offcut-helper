//! The bundled tools: yt-dlp, Deno and ffmpeg (plan §3, D-10).
//!
//! The installer puts them in `tools\` beside the helper (H12, H13). A
//! developer build also takes `OFFCUT_HELPER_YTDLP`, `OFFCUT_HELPER_DENO`
//! and `OFFCUT_HELPER_FFMPEG`, then the `PATH`; the installer's build looks
//! beside itself only, so nothing else on the PC can stand in for a tool.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::hello;
use crate::ytdlp::{CREATE_NO_WINDOW, Ran, run_with_timeout};

/// How long a tool may take to print its version. yt-dlp unpacks itself at
/// every start: about 4 s on the founder's PC (H1), but 36 s on a fresh,
/// slow Windows 11 (H17), where the 20 s this once was called it "missing"
/// and the helper could not work. A tool gets as long as a video's details do.
pub const VERSION_TIMEOUT: Duration = crate::ytdlp::DETAILS_TIMEOUT;
// Checked when the program is built: never again below what a slow PC needs.
const _: () = assert!(VERSION_TIMEOUT.as_secs() >= 60);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tools {
    pub ytdlp: Option<PathBuf>,
    pub deno: Option<PathBuf>,
    pub ffmpeg: Option<PathBuf>,
}

impl Tools {
    /// Finds the tools: `tools\` beside the program; in a developer build
    /// also the environment variables and the `PATH`.
    pub fn find(dev: bool) -> Self {
        let beside = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("tools")));
        let one = |file: &str, var: &str| -> Option<PathBuf> {
            if let Some(p) = beside
                .as_ref()
                .map(|d| d.join(file))
                .filter(|p| p.is_file())
            {
                return Some(p);
            }
            if !dev {
                return None;
            }
            if let Some(p) = std::env::var_os(var)
                .map(PathBuf::from)
                .filter(|p| p.is_file())
            {
                return Some(p);
            }
            on_path(file)
        };
        Self {
            ytdlp: one("yt-dlp.exe", "OFFCUT_HELPER_YTDLP"),
            deno: one("deno.exe", "OFFCUT_HELPER_DENO"),
            ffmpeg: one("ffmpeg.exe", "OFFCUT_HELPER_FFMPEG"),
        }
    }

    /// Each tool's version, `None` when missing or not answering. yt-dlp
    /// takes about 4 s to start (H1), so call this off the server's path.
    pub fn versions(&self) -> hello::Tools {
        hello::Tools {
            ytdlp: self.ytdlp.as_deref().and_then(|p| version(p, "--version")),
            deno: self.deno.as_deref().and_then(|p| version(p, "--version")),
            ffmpeg: self.ffmpeg.as_deref().and_then(|p| version(p, "-version")),
        }
    }
}

fn on_path(file: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join(file))
        .find(|p| p.is_file())
}

/// Runs `exe` with `flag` and reads the version it prints; `None` when it
/// does not start, does not answer within [`VERSION_TIMEOUT`], or prints no
/// version.
pub fn version(exe: &Path, flag: &str) -> Option<String> {
    let mut cmd = Command::new(exe);
    cmd.arg(flag)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    match run_with_timeout(cmd, VERSION_TIMEOUT).ok()? {
        Ran::Done {
            ok: true, stdout, ..
        } => parse_version(&String::from_utf8_lossy(&stdout)),
        _ => None,
    }
}

/// The version number in a tool's `--version` text: `2026.12.12`;
/// `deno 2.9.8 (…)` → `2.9.8`; `ffmpeg version 9.0.2-full_build…` → `9.0.2`.
pub fn parse_version(text: &str) -> Option<String> {
    let first = text.lines().next()?.trim();
    let word = first
        .split_whitespace()
        .find(|w| w.chars().next().is_some_and(|c| c.is_ascii_digit()))?;
    let v: String = word
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let v = v.trim_end_matches('.').to_string();
    (!v.is_empty()).then_some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_from_each_tools_own_text() {
        assert_eq!(parse_version("2026.12.12\n"), Some("2026.12.12".into()));
        assert_eq!(
            parse_version("deno 2.9.8 (stable, release, x86_64-pc-windows-msvc)\nv8 14"),
            Some("2.9.8".into())
        );
        assert_eq!(
            parse_version("ffmpeg version 9.0.2-full_build-www.gyan.dev Copyright (c)"),
            Some("9.0.2".into())
        );
        assert_eq!(parse_version("no numbers here"), None);
        assert_eq!(parse_version(""), None);
    }

    #[test]
    fn the_installers_build_looks_beside_itself_only() {
        // The test runner has no `tools\` folder beside it.
        let t = Tools::find(false);
        assert_eq!(t, Tools::default());
    }
}
