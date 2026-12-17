//! A job (contract §7): what the page asked for, what is delivered, and its
//! state as the page sees it. The work itself is in `worker.rs`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use serde_json::{Map, Value, json};

use crate::contract::MAX_DURATION_MS;
use crate::details::{Audio, Video};
use crate::log::Field;
use crate::probe::fps_value;
use crate::{Busy, ErrorCode};

/// At most this many ranges in one job (contract §7).
pub const MAX_RANGES: usize = 40;

/// The one codec v0.1 delivers.
pub const AVC1: &str = "avc1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    pub start_ms: u64,
    pub end_ms: u64,
}

/// What the job delivers: the whole video, one part, or one file per range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    Whole,
    Part(Range),
    Ranges(Vec<Range>),
}

/// `POST /v1/jobs`'s body, its shape checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobRequest {
    pub probe_id: String,
    pub height: u32,
    pub accept: Vec<String>,
    pub max_duration_ms: u64,
    pub what: What,
}

/// A refusal with its optional numbers (contract §3, `detail`).
#[derive(Debug, Clone, PartialEq)]
pub struct Refused {
    pub code: ErrorCode,
    pub detail: Option<Map<String, Value>>,
}

impl From<ErrorCode> for Refused {
    fn from(code: ErrorCode) -> Self {
        Self { code, detail: None }
    }
}

impl Refused {
    pub fn with(code: ErrorCode, numbers: &[(&str, u64)]) -> Self {
        let detail = numbers
            .iter()
            .map(|(k, v)| ((*k).to_string(), Value::from(*v)))
            .collect();
        Self {
            code,
            detail: Some(detail),
        }
    }
}

fn ms_field(m: &Map<String, Value>, name: &str) -> Result<u64, ErrorCode> {
    m.get(name)
        .and_then(Value::as_u64)
        .ok_or(ErrorCode::BadRequest)
}

fn range_of(v: &Value) -> Result<Range, ErrorCode> {
    let m = v.as_object().ok_or(ErrorCode::BadRequest)?;
    let r = Range {
        start_ms: ms_field(m, "start_ms")?,
        end_ms: ms_field(m, "end_ms")?,
    };
    if r.start_ms >= r.end_ms {
        return Err(ErrorCode::BadRequest);
    }
    Ok(r)
}

impl JobRequest {
    /// The field rules of contract §7 that need no probe. Fields v1 does not
    /// know are ignored (v1 only grows); `audio_language` is read and ignored.
    pub fn parse(body: &Value) -> Result<Self, ErrorCode> {
        let m = body.as_object().ok_or(ErrorCode::BadRequest)?;
        let probe_id = match m.get("probe_id") {
            Some(Value::String(s)) => s.clone(),
            _ => return Err(ErrorCode::BadRequest),
        };
        let height = match m.get("height").and_then(Value::as_u64) {
            Some(h @ (720 | 1080)) => h as u32,
            _ => return Err(ErrorCode::BadRequest),
        };
        let accept = match m.get("accept") {
            Some(Value::Array(a)) if !a.is_empty() && a.len() <= 16 => a
                .iter()
                .map(|c| c.as_str().map(str::to_string).ok_or(ErrorCode::BadRequest))
                .collect::<Result<Vec<_>, _>>()?,
            _ => return Err(ErrorCode::BadRequest),
        };
        let max_duration_ms = match m.get("max_duration_ms").and_then(Value::as_u64) {
            Some(n) if n >= 1 => n,
            _ => return Err(ErrorCode::BadRequest),
        };
        if m.get("audio_language").is_some_and(|l| !l.is_string()) {
            return Err(ErrorCode::BadRequest);
        }
        let what = match (m.get("part"), m.get("ranges")) {
            (Some(_), Some(_)) => return Err(ErrorCode::BadRequest),
            (Some(p), None) => What::Part(range_of(p)?),
            (None, Some(Value::Array(list))) if (1..=MAX_RANGES).contains(&list.len()) => {
                let ranges = list.iter().map(range_of).collect::<Result<Vec<_>, _>>()?;
                if ranges.windows(2).any(|w| w[1].start_ms < w[0].end_ms) {
                    return Err(ErrorCode::BadRequest);
                }
                What::Ranges(ranges)
            }
            (None, Some(_)) => return Err(ErrorCode::BadRequest),
            (None, None) => What::Whole,
        };
        Ok(Self {
            probe_id,
            height,
            accept,
            max_duration_ms,
            what,
        })
    }

    /// The longest file this job may deliver: the page's limit or the
    /// helper's own cap (4 hours), whichever is shorter.
    pub fn limit_ms(&self) -> u64 {
        self.max_duration_ms.min(MAX_DURATION_MS)
    }

    /// The rules that need the video's length: each range inside the video
    /// (`bad_request`) and no longer than [`Self::limit_ms`] (`too_long_pick_part`).
    pub fn check_ranges(&self, duration_ms: u64) -> Result<(), Refused> {
        let ranges: &[Range] = match &self.what {
            What::Whole => &[],
            What::Part(r) => std::slice::from_ref(r),
            What::Ranges(list) => list,
        };
        for r in ranges {
            if r.end_ms > duration_ms {
                return Err(ErrorCode::BadRequest.into());
            }
            if r.end_ms - r.start_ms > self.limit_ms() {
                return Err(Refused::with(
                    ErrorCode::TooLongPickPart,
                    &[("limit_ms", self.limit_ms())],
                ));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Queued,
    Downloading,
    Joining,
    Ready,
    Failed,
    Cancelled,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::Queued => "queued",
            State::Downloading => "downloading",
            State::Joining => "joining",
            State::Ready => "ready",
            State::Failed => "failed",
            State::Cancelled => "cancelled",
        }
    }

    /// The states after which nothing changes.
    pub fn is_end(self) -> bool {
        matches!(self, State::Ready | State::Failed | State::Cancelled)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Video,
    Audio,
    Ranges,
}

impl Phase {
    pub fn as_str(self) -> &'static str {
        match self {
            Phase::Video => "video",
            Phase::Audio => "audio",
            Phase::Ranges => "ranges",
        }
    }
}

/// One delivered file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivered {
    pub index: usize,
    pub path: PathBuf,
    pub bytes: u64,
    pub duration_ms: u64,
    pub start_ms: u64,
    pub end_ms: u64,
    pub sha256: String,
}

/// What changes while a job runs. `version` counts the changes.
#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    pub state: State,
    pub phase: Option<Phase>,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub speed_bps: u64,
    pub eta_ms: Option<u64>,
    pub files: Vec<Delivered>,
    pub error: Option<Refused>,
    /// When the job became `ready`: the 30-minute rule counts from here.
    pub ready_at: Option<Instant>,
    pub version: u64,
}

#[derive(Debug)]
pub struct Job {
    pub id: String,
    pub probe_id: String,
    pub what: What,
    pub video: Video,
    pub audio: Audio,
    pub duration_ms: u64,
    /// The job's own folder: `<data>\jobs\<job_id>`.
    pub dir: PathBuf,
    progress: Mutex<Progress>,
    changed: Condvar,
    /// Keeps the helper from quitting while the job runs or waits to be collected.
    hold: Mutex<Option<Busy>>,
    cancelled: AtomicBool,
}

impl Job {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: String,
        probe_id: String,
        what: What,
        video: Video,
        audio: Audio,
        duration_ms: u64,
        dir: PathBuf,
        hold: Busy,
    ) -> Self {
        let bytes_total = video.bytes.unwrap_or(0) + audio.bytes.unwrap_or(0);
        Self {
            id,
            probe_id,
            what,
            video,
            audio,
            duration_ms,
            dir,
            progress: Mutex::new(Progress {
                state: State::Queued,
                phase: None,
                bytes_done: 0,
                bytes_total,
                speed_bps: 0,
                eta_ms: None,
                files: Vec::new(),
                error: None,
                ready_at: None,
                version: 0,
            }),
            changed: Condvar::new(),
            hold: Mutex::new(Some(hold)),
            cancelled: AtomicBool::new(false),
        }
    }

    /// `DELETE`: a running job ends `cancelled` at once (open event streams
    /// send that line); its thread sees the flag, stops its tools and
    /// deletes the folder. A job that already ended keeps its state.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.update(|p| {
            p.state = State::Cancelled;
            p.phase = None;
            p.speed_bps = 0;
            p.eta_ms = None;
        });
        self.release();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    fn lock(&self) -> MutexGuard<'_, Progress> {
        self.progress.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn snapshot(&self) -> Progress {
        self.lock().clone()
    }

    /// Changes the progress and wakes every waiting event stream. A job that
    /// has ended is never changed again.
    pub fn update(&self, f: impl FnOnce(&mut Progress)) {
        let mut p = self.lock();
        if p.state.is_end() {
            return;
        }
        f(&mut p);
        p.version += 1;
        let state = p.state;
        if state.is_end() {
            // How the job ended, once; never which video it was.
            let code = p.error.as_ref().map(|refused| refused.code);
            let mut fields = vec![
                ("state", Field::Word(state.as_str())),
                ("bytes", Field::Num(p.bytes_done)),
                ("files", Field::Num(p.files.len() as u64)),
            ];
            if let Some(code) = code {
                fields.push(("code", Field::Code(code)));
            }
            crate::log::event("job_end", &fields);
            if let Some(code) = code {
                crate::log::error("job", code);
            }
        }
        drop(p);
        self.changed.notify_all();
        if state.is_end() && state != State::Ready {
            self.release();
        }
    }

    /// Lets the helper quit again (the job failed, or was collected or dropped).
    pub fn release(&self) {
        self.hold
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }

    /// Waits until the progress has a version other than `seen`, or until
    /// `deadline`; returns the progress as it is then.
    pub fn wait(&self, seen: u64, deadline: Instant) -> Progress {
        let mut p = self.lock();
        while p.version == seen {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            p = self
                .changed
                .wait_timeout(p, deadline - now)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        p.clone()
    }

    /// The state as the page sees it (contract §7).
    pub fn answer(&self) -> Value {
        self.answer_of(&self.snapshot())
    }

    pub fn answer_of(&self, p: &Progress) -> Value {
        let files: Vec<Value> = p
            .files
            .iter()
            .map(|f| {
                json!({
                    "index": f.index,
                    "path": format!("/v1/jobs/{}/files/{}", self.id, f.index),
                    "bytes": f.bytes,
                    "duration_ms": f.duration_ms,
                    "start_ms": f.start_ms,
                    "end_ms": f.end_ms,
                    "sha256": f.sha256,
                })
            })
            .collect();
        json!({
            "job_id": self.id,
            "probe_id": self.probe_id,
            "state": p.state.as_str(),
            "phase": p.phase.map(Phase::as_str),
            "bytes_done": p.bytes_done,
            "bytes_total": p.bytes_total,
            "speed_bps": p.speed_bps,
            "eta_ms": p.eta_ms,
            "height": self.video.height,
            "fps": fps_value(self.video.fps),
            "codec": AVC1,
            "audio_language": self.audio.language,
            "files": files,
            "error": p.error.as_ref().map(|r| r.code.object(r.detail.clone())),
        })
    }
}

/// The jobs the helper holds. One at a time (D-34): a job that failed or
/// was cancelled is replaced by the next; any other refuses a new one.
#[derive(Debug, Default)]
pub struct JobStore {
    jobs: Mutex<Vec<Arc<Job>>>,
}

impl JobStore {
    fn lock(&self) -> MutexGuard<'_, Vec<Arc<Job>>> {
        self.jobs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether a job is queued, running or waiting to be collected.
    pub fn busy(&self) -> bool {
        self.lock().iter().any(|j| holds(j))
    }

    /// Takes `job` unless another holds the helper (`helper_busy`).
    pub fn admit(&self, job: Arc<Job>) -> Result<(), ErrorCode> {
        let mut jobs = self.lock();
        if jobs.iter().any(|j| holds(j)) {
            return Err(ErrorCode::HelperBusy);
        }
        jobs.clear();
        jobs.push(job);
        Ok(())
    }

    pub fn get(&self, id: &str) -> Result<Arc<Job>, ErrorCode> {
        self.lock()
            .iter()
            .find(|j| j.id == id)
            .cloned()
            .ok_or(ErrorCode::NotFound)
    }

    pub fn all(&self) -> Vec<Arc<Job>> {
        self.lock().clone()
    }

    /// Forgets a job; returns it if it was held.
    pub fn remove(&self, id: &str) -> Option<Arc<Job>> {
        let mut jobs = self.lock();
        let at = jobs.iter().position(|j| j.id == id)?;
        Some(jobs.remove(at))
    }
}

fn holds(j: &Job) -> bool {
    !matches!(j.snapshot().state, State::Failed | State::Cancelled)
}

#[cfg(test)]
#[path = "job_tests.rs"]
mod tests;
