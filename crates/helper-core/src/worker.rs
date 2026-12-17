//! Starting and running a job (contract §7): the checks of `POST /v1/jobs`,
//! then on the job's own thread the video, the sound, the join and the
//! listing of the file.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::engine::Engine;
use crate::fetch::{self, FetchError, Meter, Source};
use crate::job::{AVC1, Delivered, Job, JobRequest, Phase, Refused, State, What};
use crate::join::delivered;
use crate::{ErrorCode, sys};

/// The window of the speed shown to the page.
const SPEED_WINDOW: Duration = Duration::from_secs(5);

impl Engine {
    /// `POST /v1/jobs`: checks the request against its probe, then starts
    /// the job on its own thread. One job at a time (`helper_busy`).
    pub fn start_job(self: &Arc<Self>, body: &Value) -> Result<Arc<Job>, Refused> {
        let req = JobRequest::parse(body)?;
        let probe = self.probes.get(&req.probe_id)?;
        if self.jobs.busy() {
            return Err(ErrorCode::HelperBusy.into());
        }
        let d = &probe.details;
        if !req.accept.iter().any(|c| c == AVC1) {
            return Err(ErrorCode::NoSupportedFormat.into());
        }
        let video = d
            .video_for(req.height)
            .ok_or(ErrorCode::NoSupportedFormat)?
            .clone();
        let audio = d.audio.clone().ok_or(ErrorCode::NoSupportedFormat)?;
        req.check_ranges(d.duration_ms)?;
        if req.what != What::Whole {
            // A part (H9a) and several ranges (H9b) are not in this build;
            // `hello` does not name them.
            return Err(ErrorCode::NotSupported.into());
        }
        if d.duration_ms > req.max_duration_ms {
            return Err(Refused::with(
                ErrorCode::TooLongPickPart,
                &[("limit_ms", req.max_duration_ms)],
            ));
        }
        let id = sys::new_id().map_err(|_| ErrorCode::Internal)?;
        let dir = self.data_dir.join("jobs").join(&id);
        std::fs::create_dir_all(&dir).map_err(|e| disk_code(&e))?;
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
        if let Err(code) = self.jobs.admit(Arc::clone(&job)) {
            let _ = std::fs::remove_dir_all(&job.dir);
            return Err(code.into());
        }
        let (engine, worker) = (Arc::clone(self), Arc::clone(&job));
        let spawned = std::thread::Builder::new()
            .name("job".into())
            .spawn(move || run(&engine, &worker));
        if spawned.is_err() {
            job.update(|p| {
                p.state = State::Failed;
                p.error = Some(ErrorCode::Internal.into());
            });
            return Err(ErrorCode::Internal.into());
        }
        Ok(job)
    }
}

fn disk_code(e: &std::io::Error) -> ErrorCode {
    if fetch::is_disk_full(e) {
        ErrorCode::DiskFull
    } else {
        ErrorCode::Internal
    }
}

/// The job's thread: its work, then its end state.
fn run(engine: &Engine, job: &Job) {
    match whole(engine, job) {
        Ok(files) => job.update(|p| {
            p.state = State::Ready;
            p.phase = None;
            p.bytes_done = p.bytes_total;
            p.speed_bps = 0;
            p.eta_ms = None;
            p.files = files;
        }),
        Err(refused) => {
            job.update(|p| {
                p.state = State::Failed;
                p.phase = None;
                p.speed_bps = 0;
                p.eta_ms = None;
                p.error = Some(refused);
            });
            let _ = std::fs::remove_dir_all(&job.dir);
        }
    }
}

/// The whole video: video, then sound, then the join (contract §8).
fn whole(engine: &Engine, job: &Job) -> Result<Vec<Delivered>, Refused> {
    let video_path = job.dir.join("video.part");
    let audio_path = job.dir.join("audio.part");
    let mut meter = Meter::new(SPEED_WINDOW);
    job.update(|p| p.state = State::Downloading);
    let video = Source {
        url: &job.video.url,
        headers: &job.video.headers,
        total: job.video.bytes,
    };
    let audio_hint = job.audio.bytes.unwrap_or(0);
    let video_len = stream(
        engine,
        job,
        &mut meter,
        (Phase::Video, video),
        &video_path,
        (0, audio_hint),
    )?;
    let audio = Source {
        url: &job.audio.url,
        headers: &job.audio.headers,
        total: job.audio.bytes,
    };
    stream(
        engine,
        job,
        &mut meter,
        (Phase::Audio, audio),
        &audio_path,
        (video_len, 0),
    )?;
    job.update(|p| {
        p.state = State::Joining;
        p.phase = None;
        p.speed_bps = 0;
        p.eta_ms = None;
    });
    let out = job.dir.join("0.mp4");
    let ms = engine.joiner.join(
        &video_path,
        &audio_path,
        &out,
        job.video.height,
        job.video.fps,
    )?;
    let _ = std::fs::remove_file(&video_path);
    let _ = std::fs::remove_file(&audio_path);
    Ok(vec![delivered(0, &out, ms, 0)?])
}

/// One stream into `path`. `(before, after)`: the bytes counted before
/// this stream and still expected after it, for the job's totals.
fn stream(
    engine: &Engine,
    job: &Job,
    meter: &mut Meter,
    (phase, src): (Phase, Source<'_>),
    path: &Path,
    (before, after): (u64, u64),
) -> Result<u64, Refused> {
    job.update(|p| p.phase = Some(phase));
    let mut on_bytes = |have: u64, total: Option<u64>| {
        let done = before + have;
        let all = before + total.unwrap_or(have) + after;
        let (speed, eta) = meter.record(Instant::now(), done, all);
        job.update(|p| {
            p.bytes_done = done;
            p.bytes_total = all;
            p.speed_bps = speed;
            p.eta_ms = eta;
        });
        true
    };
    fetch::fetch_to(
        &engine.net,
        src,
        path,
        engine.timing.piece_bytes,
        &mut on_bytes,
    )
    .map_err(|e: FetchError| e.code().into())
}
