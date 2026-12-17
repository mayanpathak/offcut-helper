//! A finished job's files and their end (contract §7): the file the page
//! fetches, `received`, the 30-minute rule, and the clean start. Nothing
//! is kept after `received`, a cancel, or 30 minutes (contract §9).

use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use crate::ErrorCode;
use crate::engine::Engine;
use crate::job::State;

/// How long a ready job waits to be collected (contract §7).
pub const KEEP_READY: Duration = Duration::from_secs(30 * 60);

/// How often the janitor looks.
pub const SWEEP_EVERY: Duration = Duration::from_secs(30);

impl Engine {
    /// `GET /v1/jobs/{id}/files/{n}`: the file's path and size. Before
    /// `ready`: `helper_busy`; no such file: `not_found`.
    pub fn job_file(&self, id: &str, index: usize) -> Result<(PathBuf, u64), ErrorCode> {
        let job = self.jobs.get(id)?;
        let p = job.snapshot();
        match p.state {
            State::Queued | State::Downloading | State::Joining => Err(ErrorCode::HelperBusy),
            State::Ready => p
                .files
                .get(index)
                .map(|f| (f.path.clone(), f.bytes))
                .ok_or(ErrorCode::NotFound),
            State::Failed | State::Cancelled => Err(ErrorCode::NotFound),
        }
    }

    /// `POST /v1/jobs/{id}/received`: the page stored every file; the helper
    /// deletes its copies and forgets the job. A job still running:
    /// `helper_busy`.
    pub fn received(&self, id: &str) -> Result<(), ErrorCode> {
        let job = self.jobs.get(id)?;
        if !job.snapshot().state.is_end() {
            return Err(ErrorCode::HelperBusy);
        }
        self.forget(id);
        Ok(())
    }

    fn forget(&self, id: &str) {
        if let Some(job) = self.jobs.remove(id) {
            job.release();
            // A file the page is still reading is deleted when it closes;
            // its folder then goes at the next sweep.
            let _ = std::fs::remove_dir_all(&job.dir);
        }
    }

    /// The janitor's round: ready jobs older than `keep_ready` are deleted,
    /// and so is any folder under `jobs\` that no held job owns.
    pub fn sweep(&self, now: Instant) {
        for job in self.jobs.all() {
            let p = job.snapshot();
            let stale = p.state == State::Ready
                && p.ready_at
                    .is_some_and(|t| now.duration_since(t) >= self.timing.keep_ready);
            if stale {
                self.forget(&job.id);
            }
        }
        let held: Vec<PathBuf> = self.jobs.all().iter().map(|j| j.dir.clone()).collect();
        let Ok(entries) = std::fs::read_dir(self.data_dir.join("jobs")) else {
            return;
        };
        for e in entries.flatten() {
            let path = e.path();
            if !held.contains(&path) {
                let _ = std::fs::remove_dir_all(&path);
            }
        }
    }

    /// At the helper's start: every job folder is deleted (contract §7).
    pub fn clear_jobs(&self) {
        let _ = std::fs::remove_dir_all(self.data_dir.join("jobs"));
    }

    /// Runs [`Self::sweep`] every `sweep_every` until the engine is gone.
    pub fn start_janitor(self: &Arc<Self>) {
        let weak: Weak<Engine> = Arc::downgrade(self);
        let every = self.timing.sweep_every;
        let _ = std::thread::Builder::new()
            .name("janitor".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(every);
                    match weak.upgrade() {
                        Some(engine) => engine.sweep(Instant::now()),
                        None => return,
                    }
                }
            });
    }
}
