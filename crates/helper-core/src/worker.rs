//! Starting, running and cancelling a job (contract §7): the checks of
//! `POST /v1/jobs` (the helper's caps and the free disk included), then on
//! the job's own thread the video, the sound, the join and the listing of
//! the file, with up to five tries again after a lost network, an expired
//! link or a crashed tool, and the computer kept awake meanwhile.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::contract::MAX_BYTES;
use crate::details::{self, Audio, Video};
use crate::engine::Engine;
use crate::fetch::{self, FetchError, Meter, Source, Window};
use crate::job::{AVC1, Delivered, Job, JobRequest, Phase, Refused, State, What};
use crate::join::{Streams, delivered};
use crate::log::Field;
use crate::net::NetError;
use crate::{ErrorCode, sys};

/// The window of the speed shown to the page.
pub(crate) const SPEED_WINDOW: Duration = Duration::from_secs(5);

/// Tries again after the first failure, at most (contract §7).
pub const MAX_RESUMES: u32 = 5;

/// Free disk needed before a job starts, as a multiple of its expected size
/// (the two streams, then the joined file beside them).
pub const DISK_FACTOR_TENTHS: u64 = 22;

/// The size and disk rules: the helper's 16 GiB cap (`too_long_pick_part`)
/// and 2.2 × the expected bytes free (`disk_full`, with both numbers).
pub fn check_room(expected: u64, free: u64) -> Result<(), Refused> {
    if expected > MAX_BYTES {
        return Err(Refused::with(
            ErrorCode::TooLongPickPart,
            &[("max_bytes", MAX_BYTES)],
        ));
    }
    let needed = expected.saturating_mul(DISK_FACTOR_TENTHS) / 10;
    if free < needed {
        return Err(Refused::with(
            ErrorCode::DiskFull,
            &[("needed_bytes", needed), ("free_bytes", free)],
        ));
    }
    Ok(())
}

impl Engine {
    /// `POST /v1/jobs`: checks the request against its probe, then starts
    /// the job on its own thread. One job at a time (`helper_busy`).
    pub fn start_job(self: &Arc<Self>, body: &Value) -> Result<Arc<Job>, Refused> {
        let result = self.start_job_unlogged(body);
        match &result {
            Ok(job) => {
                let (kind, pieces) = match &job.what {
                    What::Whole => ("whole", 1),
                    What::Part(_) => ("part", 1),
                    What::Ranges(list) => ("ranges", list.len() as u64),
                };
                crate::log::event(
                    "job_start",
                    &[
                        ("kind", Field::Word(kind)),
                        ("pieces", Field::Num(pieces)),
                        ("height", Field::Num(job.video.height.into())),
                    ],
                );
            }
            Err(refused) => crate::log::error("job", refused.code),
        }
        result
    }

    fn start_job_unlogged(self: &Arc<Self>, body: &Value) -> Result<Arc<Job>, Refused> {
        let req = JobRequest::parse(body)?;
        let probe = self.probes.get(&req.probe_id)?;
        if self.jobs.busy() {
            return Err(ErrorCode::HelperBusy.into());
        }
        let d = &probe.details;
        if !req.accept.iter().any(|c| c == AVC1) {
            return Err(ErrorCode::NoSupportedFormat.into());
        }
        // A part of a video without an index is cut from the whole video,
        // fetched at 720p at most (D-7).
        let height = match req.what {
            What::Part(_) if !probe.ranges => req.height.min(720),
            _ => req.height,
        };
        let video = d
            .video_for(height)
            .ok_or(ErrorCode::NoSupportedFormat)?
            .clone();
        let audio = d.audio.clone().ok_or(ErrorCode::NoSupportedFormat)?;
        req.check_ranges(d.duration_ms)?;
        let whole_bytes = video.bytes.unwrap_or(0) + audio.bytes.unwrap_or(0);
        let expected = match &req.what {
            What::Whole if d.duration_ms > req.limit_ms() => {
                return Err(Refused::with(
                    ErrorCode::TooLongPickPart,
                    &[("limit_ms", req.limit_ms())],
                ));
            }
            What::Whole => whole_bytes,
            What::Part(_) if !probe.ranges => whole_bytes,
            What::Part(r) => share(whole_bytes, r.end_ms - r.start_ms, d.duration_ms),
            // Several ranges need the index (contract §3, `not_supported`).
            What::Ranges(_) if !probe.ranges => return Err(ErrorCode::NotSupported.into()),
            What::Ranges(list) => list
                .iter()
                .map(|r| share(whole_bytes, r.end_ms - r.start_ms, d.duration_ms))
                .sum(),
        };
        check_room(expected, self.free_bytes_at(&self.data_dir))?;
        let id = sys::new_id().map_err(|_| ErrorCode::Internal)?;
        let dir = self.data_dir.join("jobs").join(&id);
        let job = Arc::new(Job::new(
            id,
            probe.id.clone(),
            req.what,
            video,
            audio,
            d.duration_ms,
            dir,
            self.activity.busy(),
        ));
        self.jobs.admit(Arc::clone(&job))?;
        // The folder is made once the job is held, so the janitor's sweep
        // of stray folders never takes it.
        if let Err(e) = std::fs::create_dir_all(&job.dir) {
            let code = disk_code(&e);
            job.update(|p| {
                p.state = State::Failed;
                p.error = Some(code.into());
            });
            return Err(code.into());
        }
        let (engine, worker, video_id) = (Arc::clone(self), Arc::clone(&job), d.id.clone());
        let spawned = std::thread::Builder::new()
            .name("job".into())
            .spawn(move || run(&engine, &worker, &video_id));
        if spawned.is_err() {
            job.update(|p| {
                p.state = State::Failed;
                p.error = Some(ErrorCode::Internal.into());
            });
            return Err(ErrorCode::Internal.into());
        }
        Ok(job)
    }

    /// `DELETE /v1/jobs/{id}`: cancels a running job or drops an ended one,
    /// deletes its folder and forgets it.
    pub fn drop_job(&self, id: &str) -> Result<(), ErrorCode> {
        let job = self.jobs.remove(id).ok_or(ErrorCode::NotFound)?;
        job.cancel();
        // A running job's thread deletes the folder again when it stops.
        let _ = std::fs::remove_dir_all(&job.dir);
        Ok(())
    }
}

/// The bytes of `length_ms` out of a file of `whole` bytes lasting
/// `duration_ms`, with one fragment's margin (about 12 s) for the edges.
pub fn share(whole: u64, length_ms: u64, duration_ms: u64) -> u64 {
    if duration_ms == 0 {
        return whole;
    }
    let ms = (length_ms + 12_000).min(duration_ms);
    u64::try_from(u128::from(whole) * u128::from(ms) / u128::from(duration_ms)).unwrap_or(whole)
}

fn disk_code(e: &std::io::Error) -> ErrorCode {
    if fetch::is_disk_full(e) {
        ErrorCode::DiskFull
    } else {
        ErrorCode::Internal
    }
}

/// Why one step stopped.
#[derive(Debug, Clone, PartialEq)]
pub enum Trouble {
    /// Worth another try after a pause (offline, a break, YouTube's 5xx or
    /// 429, a crashed join): the code is the job's error if tries run out.
    Again(ErrorCode),
    /// The links expired: fetch fresh ones, then try again.
    Refresh,
    /// No point trying again.
    Fail(Refused),
    /// The job was cancelled.
    Stop,
}

impl From<FetchError> for Trouble {
    fn from(e: FetchError) -> Self {
        match e {
            FetchError::Net(NetError::Offline | NetError::Timeout | NetError::Broken) => {
                Trouble::Again(ErrorCode::NoNetwork)
            }
            FetchError::Status(403 | 410) => Trouble::Refresh,
            FetchError::Status(s) if s == 429 || s >= 500 => Trouble::Again(e.code()),
            FetchError::Stopped => Trouble::Stop,
            other => Trouble::Fail(other.code().into()),
        }
    }
}

/// The links a job fetches from; renewed when they expire.
pub(crate) struct Links {
    pub video: Video,
    pub audio: Audio,
}

impl Links {
    pub fn video(&self) -> Source<'_> {
        Source {
            url: &self.video.url,
            headers: &self.video.headers,
            total: self.video.bytes,
        }
    }

    pub fn audio(&self) -> Source<'_> {
        Source {
            url: &self.audio.url,
            headers: &self.audio.headers,
            total: self.audio.bytes,
        }
    }
}

/// The job's thread: its work with the computer kept awake, then its end
/// state; a job that does not end `ready` leaves no folder behind.
fn run(engine: &Engine, job: &Job, video_id: &str) {
    let _awake = sys::KeepAwake::new();
    let mut links = Links {
        video: job.video.clone(),
        audio: job.audio.clone(),
    };
    let mut tries = Tries {
        engine,
        job,
        video_id,
        used: 0,
    };
    job.update(|p| {
        p.state = State::Downloading;
        p.phase = Some(Phase::Video);
    });
    let done = match &job.what {
        What::Whole => whole(engine, job, &mut tries, &mut links),
        What::Part(r) => crate::part::part(engine, job, &mut tries, &mut links, *r),
        What::Ranges(list) => crate::part::ranges(engine, job, &mut tries, &mut links, list),
    };
    match done {
        Ok(files) => job.update(|p| {
            p.state = State::Ready;
            p.ready_at = Some(Instant::now());
            p.phase = None;
            p.bytes_done = p.bytes_total;
            p.speed_bps = 0;
            p.eta_ms = None;
            p.files = files;
        }),
        Err(refused) => {
            // The folder goes first: a page told `failed` finds nothing left.
            let _ = std::fs::remove_dir_all(&job.dir);
            job.update(|p| {
                p.state = State::Failed;
                p.phase = None;
                p.speed_bps = 0;
                p.eta_ms = None;
                p.error = Some(refused);
            });
        }
    }
    if job.is_cancelled() {
        let _ = std::fs::remove_dir_all(&job.dir);
    }
}

/// The tries of one job: shared by all its steps, at most [`MAX_RESUMES`].
pub(crate) struct Tries<'a> {
    engine: &'a Engine,
    job: &'a Job,
    video_id: &'a str,
    used: u32,
}

impl Tries<'_> {
    /// Runs `step` until it succeeds, tries run out, or the job is cancelled.
    pub fn run<T>(
        &mut self,
        links: &mut Links,
        mut step: impl FnMut(&Links) -> Result<T, Trouble>,
    ) -> Result<T, Refused> {
        loop {
            if self.job.is_cancelled() {
                return Err(ErrorCode::Cancelled.into());
            }
            let trouble = match step(links) {
                Ok(v) => return Ok(v),
                Err(t) => t,
            };
            let last = match trouble {
                Trouble::Stop => return Err(ErrorCode::Cancelled.into()),
                Trouble::Fail(r) => return Err(r),
                Trouble::Again(code) => code,
                Trouble::Refresh => ErrorCode::ProbeExpired,
            };
            if self.used >= MAX_RESUMES {
                return Err(last.into());
            }
            self.used += 1;
            self.job.update(|p| {
                p.speed_bps = 0;
                p.eta_ms = None;
            });
            if !self.pause(self.engine.timing.resume_pause * self.used) {
                return Err(ErrorCode::Cancelled.into());
            }
            if trouble == Trouble::Refresh {
                match self.refresh(links) {
                    Ok(()) | Err(Trouble::Again(_) | Trouble::Refresh) => {}
                    Err(Trouble::Fail(r)) => return Err(r),
                    Err(Trouble::Stop) => return Err(ErrorCode::Cancelled.into()),
                }
            }
        }
    }

    /// Waits, waking early only to stop; `false` if the job was cancelled.
    fn pause(&self, d: Duration) -> bool {
        let until = Instant::now() + d;
        while Instant::now() < until {
            if self.job.is_cancelled() {
                return false;
            }
            std::thread::sleep((until - Instant::now()).min(Duration::from_millis(50)));
        }
        !self.job.is_cancelled()
    }

    /// Fresh links for the same video and the same two formats.
    fn refresh(&self, links: &mut Links) -> Result<(), Trouble> {
        let fresh = self
            .engine
            .source
            .details(self.video_id, self.engine.timing.retry_pause)
            .and_then(|json| details::parse(&json));
        let d = match fresh {
            Ok(d) => d,
            Err(code @ (ErrorCode::NoNetwork | ErrorCode::BotCheck | ErrorCode::RateLimited)) => {
                return Err(Trouble::Again(code));
            }
            Err(code) => return Err(Trouble::Fail(code.into())),
        };
        let video = d
            .videos
            .iter()
            .find(|v| v.format_id == links.video.format_id);
        let audio = d
            .audio
            .as_ref()
            .filter(|a| a.format_id == links.audio.format_id);
        match (video, audio) {
            (Some(v), Some(a)) => {
                links.video.url.clone_from(&v.url);
                links.video.headers.clone_from(&v.headers);
                links.audio.url.clone_from(&a.url);
                links.audio.headers.clone_from(&a.headers);
                Ok(())
            }
            _ => Err(Trouble::Fail(ErrorCode::Unavailable.into())),
        }
    }
}

/// The whole video: video, then sound, then the join (contract §8).
fn whole(
    engine: &Engine,
    job: &Job,
    tries: &mut Tries<'_>,
    links: &mut Links,
) -> Result<Vec<Delivered>, Refused> {
    let video_path = job.dir.join("video.part");
    let audio_path = job.dir.join("audio.part");
    let mut meter = Meter::new(SPEED_WINDOW);
    let audio_hint = job.audio.bytes.unwrap_or(0);
    let video_len = tries.run(links, |l| {
        let src = l.video();
        let w = Window {
            base: 0,
            from: 0,
            to: src.total,
        };
        stream(
            engine,
            job,
            &mut meter,
            (src, w),
            &video_path,
            (0, audio_hint),
        )
    })?;
    job.update(|p| p.phase = Some(Phase::Audio));
    tries.run(links, |l| {
        let src = l.audio();
        let w = Window {
            base: 0,
            from: 0,
            to: src.total,
        };
        stream(
            engine,
            job,
            &mut meter,
            (src, w),
            &audio_path,
            (video_len, 0),
        )
    })?;
    let out = job.dir.join("0.mp4");
    let streams = Streams {
        video: &video_path,
        audio: &audio_path,
        height: job.video.height,
        fps: job.video.fps,
        trim_ms: None,
    };
    let ms = join_step(engine, job, tries, links, &streams, &out)?;
    let _ = std::fs::remove_file(&video_path);
    let _ = std::fs::remove_file(&audio_path);
    Ok(vec![delivered(0, &out, ms, 0)?])
}

/// `joining`, then the join, tried again if the tool crashed.
pub(crate) fn join_step(
    engine: &Engine,
    job: &Job,
    tries: &mut Tries<'_>,
    links: &mut Links,
    streams: &Streams<'_>,
    out: &Path,
) -> Result<u64, Refused> {
    job.update(|p| {
        p.state = State::Joining;
        p.phase = None;
        p.speed_bps = 0;
        p.eta_ms = None;
    });
    let stop = || job.is_cancelled();
    tries.run(links, |_| {
        engine
            .joiner
            .join(streams, out, &stop)
            .map_err(|code| match code {
                ErrorCode::Cancelled => Trouble::Stop,
                ErrorCode::MergeFailed => Trouble::Again(code),
                other => Trouble::Fail(other.into()),
            })
    })
}

/// One stream's window into `path`. `(before, after)`: the bytes counted
/// before this stream and still expected after it, for the job's totals.
/// A file growing past the helper's cap stops with `too_long_pick_part`.
pub(crate) fn stream(
    engine: &Engine,
    job: &Job,
    meter: &mut Meter,
    (src, window): (Source<'_>, Window),
    path: &Path,
    (before, after): (u64, u64),
) -> Result<u64, Trouble> {
    let mut over_cap = false;
    let mut on_bytes = |have: u64, total: Option<u64>| {
        let done = before + have;
        let all = before + total.unwrap_or(have) + after;
        if done > MAX_BYTES {
            over_cap = true;
            return false;
        }
        let (speed, eta) = meter.record(Instant::now(), done, all);
        job.update(|p| {
            p.bytes_done = done;
            p.bytes_total = all;
            p.speed_bps = speed;
            p.eta_ms = eta;
        });
        !job.is_cancelled()
    };
    let fetched = fetch::fetch_window(
        &engine.net,
        src,
        path,
        window,
        engine.timing.piece_bytes,
        &mut on_bytes,
    );
    if over_cap {
        return Err(Trouble::Fail(Refused::with(
            ErrorCode::TooLongPickPart,
            &[("max_bytes", MAX_BYTES)],
        )));
    }
    fetched.map_err(Trouble::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_needs_two_point_two_times_and_the_cap_holds() {
        assert_eq!(check_room(1000, 2200), Ok(()));
        let short = check_room(1000, 2199).err();
        assert_eq!(short.as_ref().map(|r| r.code), Some(ErrorCode::DiskFull));
        let detail = short.and_then(|r| r.detail).unwrap_or_default();
        assert_eq!(
            (
                detail["needed_bytes"].as_u64(),
                detail["free_bytes"].as_u64()
            ),
            (Some(2200), Some(2199))
        );
        let huge = check_room(MAX_BYTES + 1, u64::MAX).err();
        assert_eq!(huge.map(|r| r.code), Some(ErrorCode::TooLongPickPart));
        // An unknown size checks nothing but the disk's own errors later.
        assert_eq!(check_room(0, 0), Ok(()));
    }

    #[test]
    fn failures_sort_into_again_refresh_fail_and_stop() {
        let t = |e| Trouble::from(e);
        assert_eq!(
            t(FetchError::Net(NetError::Broken)),
            Trouble::Again(ErrorCode::NoNetwork)
        );
        assert_eq!(
            t(FetchError::Net(NetError::Offline)),
            Trouble::Again(ErrorCode::NoNetwork)
        );
        assert_eq!(
            t(FetchError::Status(503)),
            Trouble::Again(ErrorCode::NoNetwork)
        );
        assert_eq!(
            t(FetchError::Status(429)),
            Trouble::Again(ErrorCode::RateLimited)
        );
        assert_eq!(t(FetchError::Status(403)), Trouble::Refresh);
        assert_eq!(
            t(FetchError::Status(404)),
            Trouble::Fail(ErrorCode::Unavailable.into())
        );
        assert_eq!(
            t(FetchError::Net(NetError::Tls)),
            Trouble::Fail(ErrorCode::Internal.into())
        );
        let full = FetchError::Disk(std::io::Error::from_raw_os_error(112));
        assert_eq!(t(full), Trouble::Fail(ErrorCode::DiskFull.into()));
        assert_eq!(t(FetchError::Stopped), Trouble::Stop);
    }
}
