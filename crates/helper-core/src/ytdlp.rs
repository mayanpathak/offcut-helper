//! The one yt-dlp call per video: the details (plan §3, H1 §7).
//!
//! Fixed flags on every run (plan B-3): the user's config ignored, no plugin
//! folders, no playlist, the helper's own cache, the bundled Deno named as
//! the JS runtime with its cache in the helper's folder, no remote
//! components, UTF-8 output. The link is always the helper's own
//! `https://www.youtube.com/watch?v=<ID>`. No console window opens.

use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::ErrorCode;
use crate::link::watch_link;
use crate::refusal::from_ytdlp_error;

/// Windows: start a console program without a window.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// How long one details run may take.
pub const DETAILS_TIMEOUT: Duration = Duration::from_secs(90);

/// An in-process stand-in for yt-dlp: `(id, first try for this id)` →
/// the details' JSON text, or yt-dlp's error output.
pub type InProcess = Box<dyn Fn(&str, bool) -> Result<String, String> + Send + Sync>;

/// Where the details come from.
pub enum Source {
    /// The real (or the fake) yt-dlp program.
    Program {
        exe: PathBuf,
        deno: Option<PathBuf>,
        /// The helper's folder: yt-dlp's and Deno's caches live in it.
        data_dir: PathBuf,
    },
    /// `--fake` mode (contract §11): the fake yt-dlp inside the helper.
    InProcess {
        run: InProcess,
        tried: Mutex<Vec<String>>,
    },
    /// No yt-dlp found: every probe answers `needs_update`.
    Missing,
}

impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Program { .. } => f.write_str("Source::Program"),
            Self::InProcess { .. } => f.write_str("Source::InProcess"),
            Self::Missing => f.write_str("Source::Missing"),
        }
    }
}

impl Source {
    pub fn in_process(run: InProcess) -> Self {
        Self::InProcess {
            run,
            tried: Mutex::new(Vec::new()),
        }
    }

    /// The details for `id`, with one retry after `pause` on a bot check or
    /// "too many requests" (plan §3), then the code.
    pub fn details(&self, id: &str, pause: Duration) -> Result<String, ErrorCode> {
        match self.once(id) {
            Err(ErrorCode::BotCheck | ErrorCode::RateLimited) => {
                std::thread::sleep(pause);
                self.once(id)
            }
            other => other,
        }
    }

    fn once(&self, id: &str) -> Result<String, ErrorCode> {
        match self {
            Self::Missing => Err(ErrorCode::NeedsUpdate),
            Self::InProcess { run, tried } => {
                let first = {
                    let mut t = tried
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    let first = !t.iter().any(|x| x == id);
                    if first {
                        t.push(id.to_string());
                    }
                    first
                };
                run(id, first).map_err(|stderr| from_ytdlp_error(&stderr))
            }
            Self::Program {
                exe,
                deno,
                data_dir,
            } => run_program(exe, deno.as_deref(), data_dir, id),
        }
    }
}

/// The arguments of a details run (plan §3, H1 §7).
pub fn details_args(id: &str, deno: Option<&Path>, data_dir: &Path) -> Vec<String> {
    let mut a: Vec<String> = [
        "--ignore-config",
        "--no-plugin-dirs",
        "--no-playlist",
        "--no-remote-components",
        "--encoding",
        "utf-8",
        "--cache-dir",
    ]
    .iter()
    .map(|s| (*s).to_string())
    .collect();
    a.push(data_dir.join("ytdlp-cache").display().to_string());
    if let Some(deno) = deno {
        a.push("--js-runtimes".into());
        a.push(format!("deno:{}", deno.display()));
    }
    a.extend(["-J".into(), "--".into(), watch_link(id)]);
    a
}

fn run_program(
    exe: &Path,
    deno: Option<&Path>,
    data_dir: &Path,
    id: &str,
) -> Result<String, ErrorCode> {
    let mut cmd = Command::new(exe);
    cmd.args(details_args(id, deno, data_dir))
        .env("DENO_DIR", data_dir.join("deno"))
        .env("PYTHONIOENCODING", "utf-8")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW);
    let output = run_with_timeout(cmd, DETAILS_TIMEOUT).map_err(spawn_error)?;
    match output {
        Ran::Done {
            ok: true, stdout, ..
        } => String::from_utf8(stdout).map_err(|_| ErrorCode::ExtractFailed),
        Ran::Done { stderr, .. } => Err(from_ytdlp_error(&String::from_utf8_lossy(&stderr))),
        // A run that hangs is almost always the network.
        Ran::TimedOut => Err(ErrorCode::NoNetwork),
    }
}

/// What a tool's start failure means: missing, or stopped by Windows or
/// antivirus (contract §3, `tool_blocked`).
pub fn spawn_error(e: std::io::Error) -> ErrorCode {
    if e.kind() == std::io::ErrorKind::NotFound {
        return ErrorCode::NeedsUpdate;
    }
    match e.raw_os_error() {
        // Access denied; virus found; potentially unwanted; blocked by
        // policy; blocked by application control.
        Some(5 | 225 | 226 | 1260 | 4551 | 4553) => ErrorCode::ToolBlocked,
        Some(2 | 3) => ErrorCode::NeedsUpdate,
        _ => ErrorCode::ToolBlocked,
    }
}

#[derive(Debug)]
pub enum Ran {
    Done {
        ok: bool,
        stdout: Vec<u8>,
        stderr: Vec<u8>,
    },
    TimedOut,
}

/// Runs a prepared command, reading both outputs, killing it after `limit`.
pub fn run_with_timeout(cmd: Command, limit: Duration) -> std::io::Result<Ran> {
    run_until(cmd, limit, &|| false)
}

/// As [`run_with_timeout`], and also kills the command as soon as `stop`
/// says so (a cancelled job); that too answers [`Ran::TimedOut`].
pub fn run_until(
    mut cmd: Command,
    limit: Duration,
    stop: &dyn Fn() -> bool,
) -> std::io::Result<Ran> {
    let mut child = cmd.spawn()?;
    let mut out = child.stdout.take();
    let mut err = child.stderr.take();
    let reader = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut p) = pipe {
                let _ = p.read_to_end(&mut buf);
            }
            buf
        })
    };
    let out_t = reader(out.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let err_t = reader(err.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let began = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break Some(s);
        }
        if began.elapsed() >= limit || stop() {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    let stdout = out_t.join().unwrap_or_default();
    let stderr = err_t.join().unwrap_or_default();
    Ok(match status {
        Some(s) => Ran::Done {
            ok: s.success(),
            stdout,
            stderr,
        },
        None => Ran::TimedOut,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fixed_flags_and_the_helpers_own_link() {
        let a = details_args(
            "abcdefghijk",
            Some(Path::new("C:/h/deno.exe")),
            Path::new("C:/h"),
        );
        for flag in [
            "--ignore-config",
            "--no-plugin-dirs",
            "--no-playlist",
            "--no-remote-components",
            "-J",
        ] {
            assert!(a.iter().any(|x| x == flag), "{flag}");
        }
        assert!(a.iter().any(|x| x == "deno:C:/h/deno.exe"));
        assert_eq!(
            a.last().map(String::as_str),
            Some("https://www.youtube.com/watch?v=abcdefghijk")
        );
        assert_eq!(a[a.len() - 2], "--");
    }

    #[test]
    fn in_process_retries_a_bot_check_once() {
        let s = Source::in_process(Box::new(|id, first| {
            if (id == "FAKEbot0002" && first) || id == "FAKEbot0001" {
                Err("ERROR: [youtube] x: Sign in to confirm you're not a bot".into())
            } else {
                Ok("{}".into())
            }
        }));
        assert_eq!(s.details("FAKEbot0002", Duration::ZERO), Ok("{}".into()));
        assert_eq!(
            s.details("FAKEbot0001", Duration::ZERO),
            Err(ErrorCode::BotCheck)
        );
        assert_eq!(
            Source::Missing.details("x", Duration::ZERO),
            Err(ErrorCode::NeedsUpdate)
        );
    }

    #[test]
    fn a_missing_program_needs_an_update() {
        let s = Source::Program {
            exe: PathBuf::from("Q:/no/such/yt-dlp.exe"),
            deno: None,
            data_dir: std::env::temp_dir(),
        };
        assert_eq!(
            s.details("abcdefghijk", Duration::ZERO),
            Err(ErrorCode::NeedsUpdate)
        );
    }
}
