//! The helper's working parts, shared by the server's threads: where the
//! details come from, the HTTP client, the tools, the probes and the jobs
//! (started in `worker.rs`).

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::Value;

use crate::captions;
use crate::collect::{KEEP_READY, SWEEP_EVERY};
use crate::details::{self, Details};
use crate::events::KEEPALIVE;
use crate::fetch::PIECE_BYTES;
use crate::hello;
use crate::job::JobStore;
use crate::join::Joiner;
use crate::log::{self, Field};
use crate::net::{Client, NetError};
use crate::probe::{Image, Probe, ProbeStore, SHEETS_KEPT};
use crate::sys;
use crate::tools::Tools;
use crate::ytdlp::Source;
use crate::{Activity, ErrorCode, link};

/// The helper's waits and sizes. Tests shorten them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// Before retrying a bot check or "too many requests" (plan §3).
    pub retry_pause: Duration,
    /// The longest silence on an event stream (contract §7: at most 15 s).
    pub keepalive: Duration,
    /// The size of one ranged request for media.
    pub piece_bytes: u64,
    /// Before a job's n-th try again, n times this (contract §7, resume).
    pub resume_pause: Duration,
    /// How long a ready job waits to be collected (30 minutes).
    pub keep_ready: Duration,
    /// How often the janitor looks for jobs and folders to delete.
    pub sweep_every: Duration,
    /// Before the probe reads a refused index again: once, then twice this.
    pub index_pause: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            retry_pause: Duration::from_secs(5),
            keepalive: KEEPALIVE,
            piece_bytes: PIECE_BYTES,
            resume_pause: Duration::from_secs(5),
            keep_ready: KEEP_READY,
            sweep_every: SWEEP_EVERY,
            index_pause: Duration::from_secs(1),
        }
    }
}

/// The largest thumbnail kept.
const THUMBNAIL_LIMIT: usize = 4 * 1024 * 1024;

/// The largest caption file read (a 3-hour episode's was 3.9 MB; H1).
const CAPTIONS_LIMIT: usize = 64 * 1024 * 1024;

/// The largest still sheet read (H1: 26 to 42 KB).
const SHEET_LIMIT: usize = 4 * 1024 * 1024;

/// yt-dlp runs allowed at once: a page asking for many probes waits rather
/// than starting dozens of programs (H11).
pub const DETAILS_AT_ONCE: usize = 3;

/// A counting gate: [`Slots::take`] waits for a free slot and holds it
/// until the returned guard is dropped.
#[derive(Debug)]
pub struct Slots {
    free: Mutex<usize>,
    freed: std::sync::Condvar,
}

impl Slots {
    pub fn new(n: usize) -> Self {
        Self {
            free: Mutex::new(n),
            freed: std::sync::Condvar::new(),
        }
    }

    pub fn take(&self) -> Slot<'_> {
        let mut free = self.free.lock().unwrap_or_else(PoisonError::into_inner);
        while *free == 0 {
            free = self
                .freed
                .wait(free)
                .unwrap_or_else(PoisonError::into_inner);
        }
        *free -= 1;
        Slot { slots: self }
    }
}

/// A held slot; dropping it frees it.
#[derive(Debug)]
pub struct Slot<'a> {
    slots: &'a Slots,
}

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        *self
            .slots
            .free
            .lock()
            .unwrap_or_else(PoisonError::into_inner) += 1;
        self.slots.freed.notify_one();
    }
}

#[derive(Debug)]
pub struct Engine {
    pub source: Source,
    pub net: Client,
    pub tools: Tools,
    /// The helper's own folder (jobs, caches).
    pub data_dir: PathBuf,
    pub probes: ProbeStore,
    pub jobs: JobStore,
    /// How video and sound are joined (ffmpeg, or `--fake`'s stand-in).
    pub joiner: Joiner,
    pub timing: Timing,
    pub activity: Arc<Activity>,
    versions: Mutex<hello::Tools>,
    /// At most [`DETAILS_AT_ONCE`] yt-dlp runs at a time (H11).
    details_slots: Slots,
    /// `--fake --free-bytes` and tests set the disk's free bytes.
    free_override: Mutex<Option<u64>>,
}

impl Engine {
    pub fn new(
        source: Source,
        net: Client,
        tools: Tools,
        data_dir: PathBuf,
        activity: Arc<Activity>,
    ) -> Self {
        let joiner = tools.ffmpeg.clone().map_or(Joiner::Missing, Joiner::Ffmpeg);
        Self {
            source,
            net,
            tools,
            data_dir,
            probes: ProbeStore::default(),
            jobs: JobStore::default(),
            joiner,
            timing: Timing::default(),
            activity,
            versions: Mutex::new(hello::Tools::default()),
            free_override: Mutex::new(None),
            details_slots: Slots::new(DETAILS_AT_ONCE),
        }
    }

    /// `%LOCALAPPDATA%\OffcutHelper`.
    pub fn default_data_dir() -> PathBuf {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(sys::profile_dir)
            .join("OffcutHelper")
    }

    pub fn versions(&self) -> hello::Tools {
        self.versions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn set_versions(&self, v: hello::Tools) {
        *self.versions.lock().unwrap_or_else(PoisonError::into_inner) = v;
    }

    pub fn set_free_bytes(&self, v: Option<u64>) {
        *self
            .free_override
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = v;
    }

    /// Free bytes on the disk holding `path` (or its nearest existing
    /// folder), unless set by [`Self::set_free_bytes`]; 0 if unknown.
    pub fn free_bytes_at(&self, path: &std::path::Path) -> u64 {
        if let Some(v) = *self
            .free_override
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
        {
            return v;
        }
        path.ancestors()
            .find(|p| p.exists())
            .and_then(|p| sys::free_bytes(p).ok())
            .unwrap_or(0)
    }

    /// `POST /v1/probe` (contract §5): the link rule, one yt-dlp run (or the
    /// probe already kept for this video), the field refusals, the index check.
    pub fn probe(&self, text: &str) -> Result<Arc<Probe>, ErrorCode> {
        let started = std::time::Instant::now();
        let result = self.probe_unlogged(text);
        // The log says that a probe ran and how it ended; never for what.
        match &result {
            Ok(_) => log::event(
                "probe",
                &[("ms", Field::Num(started.elapsed().as_millis() as u64))],
            ),
            Err(code) => log::error("probe", *code),
        }
        result
    }

    fn probe_unlogged(&self, text: &str) -> Result<Arc<Probe>, ErrorCode> {
        let video_id = link::video_id(text)?;
        if let Some(p) = self.probes.live_for_video(&video_id) {
            return Ok(p);
        }
        let json = {
            let _slot = self.details_slots.take();
            // Another call may have probed the same video while this one waited.
            if let Some(p) = self.probes.live_for_video(&video_id) {
                return Ok(p);
            }
            self.source.details(&video_id, self.timing.retry_pause)?
        };
        let details = details::parse(&json)?;
        if details.id != video_id {
            return Err(ErrorCode::ExtractFailed);
        }
        let ranges = self.has_index(&details);
        let id = sys::new_id().map_err(|_| ErrorCode::Internal)?;
        let probe = Arc::new(Probe::new(id, details, ranges));
        self.probes.insert(Arc::clone(&probe));
        Ok(probe)
    }

    /// Whether the video's best file starts with an index (H1 §4), read as a
    /// job reads it: the first 64 KB, then up to 2 MB when the index sits
    /// further in; a fresh link YouTube refuses is tried again twice. A file
    /// that cannot be read even then counts as having none.
    fn has_index(&self, d: &Details) -> bool {
        let Some(v) = d.videos.first() else {
            return false;
        };
        let src = crate::fetch::Source {
            url: &v.url,
            headers: &v.headers,
            total: v.bytes,
        };
        let p = self.timing.index_pause;
        matches!(
            crate::part::read_index_patiently(&self.net, src, &[p, p * 2]),
            Ok(Some(_))
        )
    }

    /// `GET /v1/probes/{id}/captions` (contract §6): the one track (D-28),
    /// fetched once a probe; a second caller waits for the first. A
    /// `language` other than the track's answers `captions_unavailable`.
    pub fn captions(&self, probe: &Probe, language: Option<&str>) -> Result<Arc<Value>, ErrorCode> {
        let track = probe
            .details
            .caption
            .as_ref()
            .ok_or(ErrorCode::CaptionsUnavailable)?;
        if language.is_some_and(|l| details::base(l) != track.language) {
            return Err(ErrorCode::CaptionsUnavailable);
        }
        let mut slot = probe
            .captions
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(done) = slot.as_ref() {
            return Ok(Arc::clone(done));
        }
        let text = self.fetch_captions(&track.url)?;
        let answer = captions::answer(&text, track.kind, &track.language)
            .ok_or(ErrorCode::CaptionsUnavailable)?;
        let answer = Arc::new(answer);
        *slot = Some(Arc::clone(&answer));
        Ok(answer)
    }

    /// One retry after a pause on "too many requests", then `rate_limited` (plan §3).
    fn fetch_captions(&self, url: &str) -> Result<String, ErrorCode> {
        for attempt in 0..2 {
            match self.net.get_bytes(url, &[], CAPTIONS_LIMIT) {
                Ok((200, _, body)) => {
                    return String::from_utf8(body).map_err(|_| ErrorCode::CaptionsUnavailable);
                }
                Ok((429, ..)) if attempt == 0 => std::thread::sleep(self.timing.retry_pause),
                Ok((429, ..)) => return Err(ErrorCode::RateLimited),
                // The links inside the probe have expired: probe again.
                Ok((403 | 410, ..)) => return Err(ErrorCode::ProbeExpired),
                Ok((status, ..)) if status >= 500 => return Err(ErrorCode::NoNetwork),
                Ok(_) => return Err(ErrorCode::CaptionsUnavailable),
                Err(NetError::Offline | NetError::Timeout | NetError::Broken) => {
                    return Err(ErrorCode::NoNetwork);
                }
                Err(_) => return Err(ErrorCode::CaptionsUnavailable),
            }
        }
        Err(ErrorCode::RateLimited)
    }

    /// `GET /v1/probes/{id}/stills` (contract §6): the largest storyboard's grid.
    pub fn stills(&self, probe: &Probe) -> Result<Value, ErrorCode> {
        let s = probe
            .details
            .storyboard
            .as_ref()
            .ok_or(ErrorCode::StillsUnavailable)?;
        Ok(serde_json::json!({
            "tile_width": s.tile_width,
            "tile_height": s.tile_height,
            "columns": s.columns,
            "rows": s.rows,
            "interval_ms": s.interval_ms,
            "frames": s.frames,
            "sheets": s.sheets.len(),
            "format": s.format,
        }))
    }

    /// `GET /v1/probes/{id}/stills/{n}`: sheet `n`, fetched once and kept
    /// with the probe (up to [`SHEETS_KEPT`] of them).
    pub fn still_sheet(&self, probe: &Probe, n: usize) -> Result<Image, ErrorCode> {
        let s = probe
            .details
            .storyboard
            .as_ref()
            .ok_or(ErrorCode::StillsUnavailable)?;
        let url = s.sheets.get(n).ok_or(ErrorCode::NotFound)?;
        if let Some(kept) = probe
            .sheets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&n)
        {
            return Ok(Arc::clone(kept));
        }
        let sheet = match self.net.get_bytes(url, &s.headers, SHEET_LIMIT) {
            Ok((200, _, bytes)) if !bytes.is_empty() => Arc::new((s.format.to_string(), bytes)),
            Ok((403 | 410, ..)) => return Err(ErrorCode::ProbeExpired),
            Ok((429, ..)) => return Err(ErrorCode::RateLimited),
            Ok((status, ..)) if status >= 500 => return Err(ErrorCode::NoNetwork),
            Ok(_) => return Err(ErrorCode::StillsUnavailable),
            Err(NetError::Offline | NetError::Timeout | NetError::Broken) => {
                return Err(ErrorCode::NoNetwork);
            }
            Err(_) => return Err(ErrorCode::StillsUnavailable),
        };
        let mut kept = probe.sheets.lock().unwrap_or_else(PoisonError::into_inner);
        if kept.len() < SHEETS_KEPT {
            kept.insert(n, Arc::clone(&sheet));
        }
        Ok(sheet)
    }

    /// `GET /v1/probes/{id}/thumbnail`: (content type, bytes), fetched once.
    /// When YouTube has no largest size, its standard `hqdefault.jpg` is tried.
    pub fn thumbnail(&self, probe: &Probe) -> Result<Image, ErrorCode> {
        if let Some(t) = probe
            .thumbnail
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
        {
            return Ok(t);
        }
        let url = probe.details.thumbnail.clone().ok_or(ErrorCode::NotFound)?;
        let mut tries = vec![url.clone()];
        if let Some((dir, _)) = url.rsplit_once('/')
            && url.contains("/vi")
        {
            tries.push(format!(
                "{}/hqdefault.jpg",
                dir.replace("/vi_webp/", "/vi/")
            ));
        }
        for u in tries {
            match self.net.get_bytes(&u, &[], THUMBNAIL_LIMIT) {
                Ok((200, kind, bytes)) if !bytes.is_empty() => {
                    let kind = image_type(kind.as_deref(), &u);
                    let t = Arc::new((kind.to_string(), bytes));
                    *probe
                        .thumbnail
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&t));
                    return Ok(t);
                }
                Ok(_) => continue,
                Err(NetError::Offline | NetError::Timeout | NetError::Broken) => {
                    return Err(ErrorCode::NoNetwork);
                }
                Err(_) => continue,
            }
        }
        Err(ErrorCode::NotFound)
    }
}

/// `image/webp` or `image/jpeg`, from the answer's type or the link's ending.
pub fn image_type(content_type: Option<&str>, url: &str) -> &'static str {
    let ct = content_type.unwrap_or("").to_ascii_lowercase();
    let path = url.split('?').next().unwrap_or("");
    if ct.starts_with("image/webp") || (!ct.starts_with("image/jpeg") && path.ends_with(".webp")) {
        "image/webp"
    } else {
        "image/jpeg"
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn no_more_than_the_slots_run_at_once() {
        let slots = Arc::new(Slots::new(DETAILS_AT_ONCE));
        let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let workers: Vec<_> = (0..10)
            .map(|_| {
                let (slots, now, most) = (Arc::clone(&slots), Arc::clone(&now), Arc::clone(&most));
                std::thread::spawn(move || {
                    let _slot = slots.take();
                    let n = now.fetch_add(1, Ordering::SeqCst) + 1;
                    most.fetch_max(n, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(30));
                    now.fetch_sub(1, Ordering::SeqCst);
                })
            })
            .collect();
        for w in workers {
            let _ = w.join();
        }
        assert_eq!(most.load(Ordering::SeqCst), DETAILS_AT_ONCE);
    }

    #[test]
    fn image_types() {
        assert_eq!(image_type(Some("image/webp"), "x.jpg"), "image/webp");
        assert_eq!(
            image_type(None, "https://i.ytimg.com/vi_webp/x/maxresdefault.webp?a=1"),
            "image/webp"
        );
        assert_eq!(image_type(Some("image/jpeg"), "x.webp"), "image/jpeg");
        assert_eq!(image_type(None, "x.jpg"), "image/jpeg");
    }
}
