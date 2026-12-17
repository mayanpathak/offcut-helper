//! Joining the video and the sound into one file (contract §8): a normal
//! MP4, `moov` after the data (no `faststart`), both streams copied, never
//! re-encoded, no metadata or chapters carried over. The real helper uses
//! ffmpeg; `--fake` hands back a 10-second stand-in, since it runs without
//! installed tools (contract §11).

use std::ffi::OsString;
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

/// What is joined: the two streams, and for a part the sound's head to
/// trim (the picture's first fragment starts this much after the sound's).
#[derive(Debug, Clone, Copy)]
pub struct Streams<'a> {
    pub video: &'a Path,
    pub audio: &'a Path,
    pub height: u32,
    pub fps: f64,
    /// `None`: a whole video, both streams from 0. `Some(ms)`: a part.
    pub trim_ms: Option<u64>,
}

fn os(list: &[&str]) -> Vec<OsString> {
    list.iter().map(Into::into).collect()
}

const QUIET: &[&str] = &["-nostdin", "-hide_banner", "-loglevel", "error", "-y"];
const CLEAN: &[&str] = &["-map_metadata", "-1", "-map_chapters", "-1", "-f", "mp4"];

/// ffmpeg's arguments for a whole video's join (H1 §5, without `+faststart`).
pub fn ffmpeg_args(video: &Path, audio: &Path, out: &Path) -> Vec<OsString> {
    let mut a = os(QUIET);
    a.extend([
        OsString::from("-i"),
        video.into(),
        "-i".into(),
        audio.into(),
    ]);
    a.extend(os(&["-map", "0:v:0", "-map", "1:a:0", "-c", "copy"]));
    a.extend(os(CLEAN));
    a.push(out.into());
    a
}

/// A part's first step, for each stream: copy it once so its clock starts
/// at zero (H1: keeping the original clock failed).
pub fn restart_args(input: &Path, stream: &str, out: &Path) -> Vec<OsString> {
    let mut a = os(QUIET);
    a.extend([OsString::from("-i"), input.into()]);
    a.extend(os(&["-map", stream, "-c", "copy"]));
    a.extend(os(CLEAN));
    a.push(out.into());
    a
}

/// A part's join: the sound trimmed by the difference of the two starts
/// (an input seek, which lands on a sound frame: within about 23 ms),
/// ending with the picture.
pub fn part_args(video0: &Path, audio0: &Path, trim_ms: u64, out: &Path) -> Vec<OsString> {
    let mut a = os(QUIET);
    a.extend([OsString::from("-i"), video0.into()]);
    a.push("-ss".into());
    a.push(format!("{}.{:03}", trim_ms / 1000, trim_ms % 1000).into());
    a.extend([OsString::from("-i"), audio0.into()]);
    a.extend(os(&[
        "-map",
        "0:v:0",
        "-map",
        "1:a:0",
        "-c",
        "copy",
        "-shortest",
    ]));
    a.extend(os(CLEAN));
    a.push(out.into());
    a
}

/// One ffmpeg run writing `out`, stopped by `stop`.
fn ffmpeg(
    exe: &Path,
    args: Vec<OsString>,
    out: &Path,
    stop: &dyn Fn() -> bool,
) -> Result<(), ErrorCode> {
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, CREATE_NO_WINDOW);
    match run_until(cmd, JOIN_TIMEOUT, stop) {
        Err(e) => Err(spawn_error(e)),
        Ok(Ran::TimedOut) if stop() => {
            let _ = std::fs::remove_file(out);
            Err(ErrorCode::Cancelled)
        }
        Ok(Ran::TimedOut) => Err(ErrorCode::MergeFailed),
        Ok(Ran::Done {
            ok: false, stderr, ..
        }) => {
            let text = String::from_utf8_lossy(&stderr);
            let full = text.contains("No space left") || text.contains("disk full");
            let _ = std::fs::remove_file(out);
            Err(if full {
                ErrorCode::DiskFull
            } else {
                ErrorCode::MergeFailed
            })
        }
        Ok(Ran::Done { ok: true, .. }) => Ok(()),
    }
}

impl Joiner {
    /// Joins the streams into `out`; returns the file's length in ms.
    /// ffmpeg is stopped as soon as `stop` says so (`cancelled`).
    pub fn join(
        &self,
        s: &Streams<'_>,
        out: &Path,
        stop: &dyn Fn() -> bool,
    ) -> Result<u64, ErrorCode> {
        match self {
            Joiner::Missing => return Err(ErrorCode::NeedsUpdate),
            Joiner::StandIn(make) => {
                let fps = if s.fps > 30.5 { 60 } else { 30 };
                std::fs::write(out, make(s.height, fps)).map_err(|e| disk(&e))?;
            }
            Joiner::Ffmpeg(exe) => match s.trim_ms {
                None => ffmpeg(exe, ffmpeg_args(s.video, s.audio, out), out, stop)?,
                Some(trim) => {
                    let v0 = out.with_file_name("v0.mp4");
                    let a0 = out.with_file_name("a0.m4a");
                    let joined = ffmpeg(exe, restart_args(s.video, "0:v:0", &v0), &v0, stop)
                        .and_then(|()| ffmpeg(exe, restart_args(s.audio, "0:a:0", &a0), &a0, stop))
                        .and_then(|()| ffmpeg(exe, part_args(&v0, &a0, trim, out), out, stop));
                    let _ = std::fs::remove_file(&v0);
                    let _ = std::fs::remove_file(&a0);
                    joined?;
                }
            },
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
pub(crate) mod tests {
    use super::*;

    fn folder(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("join-{tag}-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        d
    }

    fn streams<'a>(v: &'a Path, a: &'a Path, height: u32, fps: f64) -> Streams<'a> {
        Streams {
            video: v,
            audio: a,
            height,
            fps,
            trim_ms: None,
        }
    }

    /// The installed ffmpeg (`OFFCUT_HELPER_FFMPEG`, else `ffmpeg` on PATH).
    pub fn ffmpeg_exe() -> PathBuf {
        std::env::var_os("OFFCUT_HELPER_FFMPEG")
            .map_or_else(|| PathBuf::from("ffmpeg"), PathBuf::from)
    }

    /// ffprobe for the tests' measurements: `OFFCUT_HELPER_FFPROBE`, else the
    /// one beside ffmpeg (the helper's own small ffmpeg comes without one).
    pub fn ffprobe_exe() -> PathBuf {
        std::env::var_os("OFFCUT_HELPER_FFPROBE")
            .map_or_else(|| ffmpeg_exe().with_file_name("ffprobe"), PathBuf::from)
    }

    /// Offcut's own checker on `file`, when `OFFCUT_ROUTE_PROBE` names it
    /// (contract §8's test of "right").
    pub fn route_probe_accepts(file: &Path) {
        if let Some(checker) = std::env::var_os("OFFCUT_ROUTE_PROBE") {
            let ran = Command::new(checker).arg(file).output();
            let text = ran.map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
            assert!(
                text.as_deref().is_ok_and(|t| t.contains("ACCEPTED")),
                "{text:?}"
            );
        }
    }

    #[test]
    fn the_stand_in_join_gives_a_ten_second_file_and_its_listing() {
        let d = folder("standin");
        let out = d.join("0.mp4");
        let j = Joiner::StandIn(fake_ytdlp::media::joined_stand_in);
        let (v, a) = (d.join("v"), d.join("a"));
        let ms = j.join(&streams(&v, &a, 1080, 59.94), &out, &|| false);
        assert!(ms.is_ok_and(|ms| (9_900..=10_100).contains(&ms)), "{ms:?}");
        let f = delivered(0, &out, 10_000, 0).unwrap_or_else(|e| panic!("{e:?}"));
        let want = fake_ytdlp::media::joined_stand_in(1080, 60);
        assert_eq!(f.bytes, want.len() as u64);
        assert_eq!((f.start_ms, f.end_ms, f.sha256.len()), (0, 10_000, 64));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_missing_ffmpeg_needs_an_update() {
        let d = folder("missing");
        let (v, a, out) = (d.join("v.mp4"), d.join("a.m4a"), d.join("0.mp4"));
        let s = streams(&v, &a, 720, 30.0);
        assert_eq!(
            Joiner::Missing.join(&s, &out, &|| false),
            Err(ErrorCode::NeedsUpdate)
        );
        let gone = Joiner::Ffmpeg(d.join("no-such-ffmpeg.exe"));
        assert_eq!(gone.join(&s, &out, &|| false), Err(ErrorCode::NeedsUpdate));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_arguments_copy_both_streams_and_drop_the_metadata() {
        let text = |a: Vec<OsString>| {
            a.iter()
                .map(|s| s.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(" ")
        };
        let whole = text(ffmpeg_args(
            Path::new("v.mp4"),
            Path::new("a.m4a"),
            Path::new("0.mp4"),
        ));
        assert!(whole.contains("-i v.mp4 -i a.m4a -map 0:v:0 -map 1:a:0 -c copy"));
        assert!(whole.contains("-map_metadata -1 -map_chapters -1"));
        assert!(!whole.contains("faststart"));
        assert!(whole.ends_with("-f mp4 0.mp4"));
        let restart = text(restart_args(
            Path::new("v.cut"),
            "0:v:0",
            Path::new("v0.mp4"),
        ));
        assert!(restart.contains("-i v.cut -map 0:v:0 -c copy"));
        let part = text(part_args(
            Path::new("v0.mp4"),
            Path::new("a0.m4a"),
            1234,
            Path::new("0.mp4"),
        ));
        assert!(
            part.contains("-i v0.mp4 -ss 1.234 -i a0.m4a -map 0:v:0 -map 1:a:0 -c copy -shortest")
        );
        assert!(part.ends_with("-f mp4 0.mp4"));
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
        let ffmpeg = Joiner::Ffmpeg(ffmpeg_exe());
        let ms = ffmpeg.join(&streams(&v, &a, 1080, 30.0), &out, &|| false);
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
        route_probe_accepts(&out);
        // A cancelled job stops ffmpeg and keeps no half-made file.
        let stopped = ffmpeg.join(&streams(&v, &a, 1080, 30.0), &out, &|| true);
        assert_eq!(stopped, Err(ErrorCode::Cancelled));
        assert!(!out.exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
