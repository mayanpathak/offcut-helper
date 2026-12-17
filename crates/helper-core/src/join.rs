//! Joining the video and the sound into one file (contract §8): a normal
//! MP4, `moov` after the data (no `faststart`), both streams copied, never
//! re-encoded, no metadata or chapters carried over. The real helper uses
//! ffmpeg; `--fake` hands back a 10-second stand-in, since it runs without
//! installed tools (contract §11).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::ErrorCode;
use crate::job::Delivered;
use crate::mp4::movie_duration_ms;
use crate::sys::sha256_file;
use crate::ytdlp::{CREATE_NO_WINDOW, Ran, run_until, spawn_error};

/// The longest a join may take (H1: a 3-hour file joins in under a minute).
pub const JOIN_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// How the helper joins.
#[derive(Debug, Clone)]
pub enum Joiner {
    Ffmpeg(PathBuf),
    /// `--fake`: the stand-in for a height and a frame rate.
    StandIn(fn(u32, u32) -> &'static [u8]),
    /// No ffmpeg was found: a job ends in `needs_update`.
    Missing,
}

/// ffmpeg's arguments for a join (H1 §5, without `+faststart`).
pub fn ffmpeg_args(video: &Path, audio: &Path, out: &Path) -> Vec<std::ffi::OsString> {
    let mut a: Vec<std::ffi::OsString> =
        ["-nostdin", "-hide_banner", "-loglevel", "error", "-y", "-i"]
            .iter()
            .map(Into::into)
            .collect();
    a.push(video.into());
    a.push("-i".into());
    a.push(audio.into());
    for s in [
        "-map",
        "0:v:0",
        "-map",
        "1:a:0",
        "-c",
        "copy",
        "-map_metadata",
        "-1",
        "-map_chapters",
        "-1",
        "-f",
        "mp4",
    ] {
        a.push(s.into());
    }
    a.push(out.into());
    a
}

impl Joiner {
    /// Joins `video` and `audio` into `out`; returns the file's length in ms.
    /// ffmpeg is stopped as soon as `stop` says so (`cancelled`).
    pub fn join(
        &self,
        video: &Path,
        audio: &Path,
        out: &Path,
        height: u32,
        fps: f64,
        stop: &dyn Fn() -> bool,
    ) -> Result<u64, ErrorCode> {
        match self {
            Joiner::Missing => return Err(ErrorCode::NeedsUpdate),
            Joiner::StandIn(make) => {
                let fps = if fps > 30.5 { 60 } else { 30 };
                std::fs::write(out, make(height, fps)).map_err(|e| disk(&e))?;
            }
            Joiner::Ffmpeg(exe) => {
                let mut cmd = Command::new(exe);
                cmd.args(ffmpeg_args(video, audio, out))
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::piped());
                std::os::windows::process::CommandExt::creation_flags(&mut cmd, CREATE_NO_WINDOW);
                match run_until(cmd, JOIN_TIMEOUT, stop) {
                    Err(e) => return Err(spawn_error(e)),
                    Ok(Ran::TimedOut) if stop() => {
                        let _ = std::fs::remove_file(out);
                        return Err(ErrorCode::Cancelled);
                    }
                    Ok(Ran::TimedOut) => return Err(ErrorCode::MergeFailed),
                    Ok(Ran::Done {
                        ok: false, stderr, ..
                    }) => {
                        let text = String::from_utf8_lossy(&stderr);
                        let full = text.contains("No space left") || text.contains("disk full");
                        let _ = std::fs::remove_file(out);
                        return Err(if full {
                            ErrorCode::DiskFull
                        } else {
                            ErrorCode::MergeFailed
                        });
                    }
                    Ok(Ran::Done { ok: true, .. }) => {}
                }
            }
        }
        match movie_duration_ms(out) {
            Ok(Some(ms)) if ms > 0 => Ok(ms),
            _ => Err(ErrorCode::MergeFailed),
        }
    }
}

fn disk(e: &std::io::Error) -> ErrorCode {
    if crate::fetch::is_disk_full(e) {
        ErrorCode::DiskFull
    } else {
        ErrorCode::Internal
    }
}

/// A joined file as the job lists it: its size and SHA-256 read from disk.
pub fn delivered(
    index: usize,
    path: &Path,
    duration_ms: u64,
    start_ms: u64,
) -> Result<Delivered, ErrorCode> {
    let bytes = std::fs::metadata(path).map_err(|e| disk(&e))?.len();
    let sha256 = sha256_file(path).map_err(|_| ErrorCode::Internal)?;
    Ok(Delivered {
        index,
        path: path.to_path_buf(),
        bytes,
        duration_ms,
        start_ms,
        end_ms: start_ms + duration_ms,
        sha256,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("join-{tag}-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        d
    }

    #[test]
    fn the_stand_in_join_gives_a_ten_second_file_and_its_listing() {
        let d = folder("standin");
        let out = d.join("0.mp4");
        let j = Joiner::StandIn(fake_ytdlp::media::joined_stand_in);
        let ms = j.join(&d.join("v"), &d.join("a"), &out, 1080, 59.94, &|| false);
        assert!(ms.is_ok_and(|ms| (9_900..=10_100).contains(&ms)), "{ms:?}");
        let f = delivered(0, &out, 10_000, 0).unwrap_or_else(|e| panic!("{e:?}"));
        let want = fake_ytdlp::media::joined_stand_in(1080, 60);
        assert_eq!(f.bytes, want.len() as u64);
        assert_eq!((f.start_ms, f.end_ms, f.sha256.len()), (0, 10_000, 64));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_missing_ffmpeg_needs_an_update_and_a_bad_join_fails() {
        let d = folder("missing");
        let (v, a, out) = (d.join("v.mp4"), d.join("a.m4a"), d.join("0.mp4"));
        assert_eq!(
            Joiner::Missing.join(&v, &a, &out, 720, 30.0, &|| false),
            Err(ErrorCode::NeedsUpdate)
        );
        let gone = Joiner::Ffmpeg(d.join("no-such-ffmpeg.exe"));
        assert_eq!(
            gone.join(&v, &a, &out, 720, 30.0, &|| false),
            Err(ErrorCode::NeedsUpdate)
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_arguments_copy_both_streams_and_drop_the_metadata() {
        let a = ffmpeg_args(Path::new("v.mp4"), Path::new("a.m4a"), Path::new("0.mp4"));
        let text: Vec<String> = a.iter().map(|s| s.to_string_lossy().into_owned()).collect();
        let joined = text.join(" ");
        assert!(joined.contains("-i v.mp4 -i a.m4a -map 0:v:0 -map 1:a:0 -c copy"));
        assert!(joined.contains("-map_metadata -1 -map_chapters -1"));
        assert!(!joined.contains("faststart"));
        assert!(joined.ends_with("-f mp4 0.mp4"));
    }

    /// The real join of the fake YouTube's streams with the installed
    /// ffmpeg. Run with `--include-ignored` on a machine with ffmpeg.
    #[test]
    #[ignore = "needs ffmpeg"]
    fn ffmpeg_joins_the_fake_streams_into_a_normal_file() {
        let d = folder("ffmpeg");
        let (v, a, out) = (d.join("v.mp4"), d.join("a.m4a"), d.join("0.mp4"));
        let file = |f| fake_ytdlp::media::file("FAKEok00001", f).unwrap_or_default();
        assert!(std::fs::write(&v, file("137")).is_ok());
        assert!(std::fs::write(&a, file("140")).is_ok());
        let exe = std::env::var_os("OFFCUT_HELPER_FFMPEG")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("ffmpeg"));
        let ms = Joiner::Ffmpeg(exe).join(&v, &a, &out, 1080, 30.0, &|| false);
        assert!(ms.is_ok_and(|ms| (59_000..=61_000).contains(&ms)), "{ms:?}");
        // Not fragmented: the data comes before `moov`, and no `moof`.
        let bytes = std::fs::read(&out).unwrap_or_default();
        let kinds: Vec<[u8; 4]> = crate::mp4::top_boxes(&bytes, 0)
            .iter()
            .map(|b| b.kind)
            .collect();
        let at = |k: &[u8; 4]| kinds.iter().position(|x| x == k);
        assert!(
            at(b"mdat") < at(b"moov") && at(b"mdat").is_some(),
            "{kinds:?}"
        );
        assert!(at(b"moof").is_none());
        // Offcut's own checker (contract §8's test of "right"), when given.
        if let Some(checker) = std::env::var_os("OFFCUT_ROUTE_PROBE") {
            let ran = std::process::Command::new(checker).arg(&out).output();
            let text = ran.map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
            assert!(
                text.as_deref().is_ok_and(|t| t.contains("ACCEPTED")),
                "{text:?}"
            );
        }
        // A cancelled job stops ffmpeg and keeps no half-made file.
        let stopped =
            Joiner::Ffmpeg(PathBuf::from("ffmpeg")).join(&v, &a, &out, 1080, 30.0, &|| true);
        assert_eq!(stopped, Err(ErrorCode::Cancelled));
        assert!(!out.exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
