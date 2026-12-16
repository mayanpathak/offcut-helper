//! Probes (contract §5): the details of one video, kept in memory until
//! their links expire or the helper quits. A second probe of the same video
//! while its probe lives answers from memory, without another yt-dlp run.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::ErrorCode;
use crate::details::Details;

/// Probes kept at once; the oldest goes first.
pub const KEEP: usize = 32;

/// A probe lives at most this long, whatever its links say.
pub const MAX_LIFE_MS: u64 = 6 * 3600 * 1000;

/// When the links say nothing: five hours.
pub const DEFAULT_LIFE_MS: u64 = 5 * 3600 * 1000;

/// An image kept in memory: (content type, bytes).
pub type Image = Arc<(String, Vec<u8>)>;

#[derive(Debug)]
pub struct Probe {
    pub id: String,
    pub details: Details,
    pub expires_at_ms: u64,
    /// Whether the video's files have an index (§7 ranges, H1 §4).
    pub ranges: bool,
    /// Fetched on first ask: (content type, bytes).
    pub thumbnail: Mutex<Option<Image>>,
    /// The caption answer, fetched once (D-28: one track a video).
    pub captions: Mutex<Option<Arc<Value>>>,
    /// Still sheets fetched so far, by number (at most [`SHEETS_KEPT`]).
    pub sheets: Mutex<HashMap<usize, Image>>,
}

/// Sheets kept a probe (about 40 KB each; H1).
pub const SHEETS_KEPT: usize = 200;

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

/// A whole number when the frame rate is one (`30`), else as it is (`29.97`).
pub fn fps_value(fps: f64) -> Value {
    if fps.fract() == 0.0 && fps >= 0.0 {
        Value::from(fps as u64)
    } else {
        Value::from(fps)
    }
}

impl Probe {
    pub fn new(id: String, details: Details, ranges: bool) -> Self {
        let now = now_ms();
        let expires_at_ms = details
            .links_expire_ms
            .unwrap_or(now + DEFAULT_LIFE_MS)
            .min(now + MAX_LIFE_MS);
        Self {
            id,
            details,
            expires_at_ms,
            ranges,
            thumbnail: Mutex::new(None),
            captions: Mutex::new(None),
            sheets: Mutex::new(HashMap::new()),
        }
    }

    pub fn expired(&self) -> bool {
        now_ms() >= self.expires_at_ms
    }

    /// The answer of `POST /v1/probe` (contract §5).
    pub fn answer(&self) -> Value {
        let d = &self.details;
        let heights: Vec<Value> = d
            .heights()
            .iter()
            .map(|(v, bytes)| json!({ "height": v.height, "fps": fps_value(v.fps), "codec": "avc1", "bytes": bytes }))
            .collect();
        let captions: Vec<Value> = d
            .caption
            .iter()
            .map(|c| json!({ "language": c.language, "kind": c.kind.as_str() }))
            .collect();
        json!({
            "probe_id": self.id,
            "video_id": d.id,
            "title": d.title,
            "channel": d.channel,
            "duration_ms": d.duration_ms,
            "chapters": d.chapters.iter().map(|c| json!({ "title": c.title, "start_ms": c.start_ms, "end_ms": c.end_ms })).collect::<Vec<_>>(),
            "heights": heights,
            "audio": {
                "language": d.audio.as_ref().and_then(|a| a.language.clone()),
                "is_original": d.audio_is_original,
                "dubbed_languages": d.dubbed_languages,
            },
            "captions": captions,
            "stills": d.storyboard.is_some(),
            "ranges": self.ranges,
            "thumbnail": format!("/v1/probes/{}/thumbnail", self.id),
            "expires_at_ms": self.expires_at_ms,
        })
    }
}

#[derive(Debug, Default)]
pub struct ProbeStore {
    probes: Mutex<Vec<Arc<Probe>>>,
}

impl ProbeStore {
    fn with<R>(&self, f: impl FnOnce(&mut Vec<Arc<Probe>>) -> R) -> R {
        f(&mut self.probes.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// A live probe by its ID; `not_found` or `probe_expired` otherwise.
    pub fn get(&self, id: &str) -> Result<Arc<Probe>, ErrorCode> {
        let p = self
            .with(|v| v.iter().find(|p| p.id == id).cloned())
            .ok_or(ErrorCode::NotFound)?;
        if p.expired() {
            Err(ErrorCode::ProbeExpired)
        } else {
            Ok(p)
        }
    }

    /// A live probe of this video, if one is kept.
    pub fn live_for_video(&self, video_id: &str) -> Option<Arc<Probe>> {
        self.with(|v| {
            v.iter()
                .rev()
                .find(|p| p.details.id == video_id && !p.expired())
                .cloned()
        })
    }

    pub fn insert(&self, probe: Arc<Probe>) {
        self.with(|v| {
            v.push(probe);
            while v.len() > KEEP {
                v.remove(0);
            }
        });
    }

    pub fn len(&self) -> usize {
        self.with(|v| v.len())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(id: &str, video: &str, expire_ms: Option<u64>) -> Arc<Probe> {
        let text = fake_ytdlp::details_for("FAKEok00001", "http://127.0.0.1:9", 0, false)
            .unwrap_or_default();
        let mut d = crate::details::parse(&text).unwrap_or_else(|e| panic!("{e:?}"));
        d.id = video.to_string();
        d.links_expire_ms = expire_ms;
        Arc::new(Probe::new(id.to_string(), d, true))
    }

    #[test]
    fn found_expired_and_unknown() {
        let s = ProbeStore::default();
        s.insert(probe("a", "FAKEok00001", None));
        s.insert(probe("b", "FAKEok00002", Some(1)));
        assert!(s.get("a").is_ok());
        assert_eq!(s.get("b").err(), Some(ErrorCode::ProbeExpired));
        assert_eq!(s.get("c").err(), Some(ErrorCode::NotFound));
        assert_eq!(
            s.live_for_video("FAKEok00001").map(|p| p.id.clone()),
            Some("a".into())
        );
        assert!(s.live_for_video("FAKEok00002").is_none());
    }

    #[test]
    fn the_life_is_capped_and_the_oldest_goes() {
        let far = now_ms() + 100 * 3600 * 1000;
        let p = probe("a", "FAKEok00001", Some(far));
        assert!(p.expires_at_ms <= now_ms() + MAX_LIFE_MS);
        let s = ProbeStore::default();
        for i in 0..KEEP + 3 {
            s.insert(probe(&format!("{i}"), "FAKEok00001", None));
        }
        assert_eq!(s.len(), KEEP);
        assert_eq!(s.get("0").err(), Some(ErrorCode::NotFound));
    }

    #[test]
    fn the_answer_has_the_contracts_fields() {
        let a = probe("5f0c", "FAKEok00001", None).answer();
        for key in [
            "probe_id",
            "video_id",
            "title",
            "channel",
            "duration_ms",
            "chapters",
            "heights",
            "audio",
            "captions",
            "stills",
            "ranges",
            "thumbnail",
            "expires_at_ms",
        ] {
            assert!(a.get(key).is_some(), "{key}");
        }
        assert_eq!(a["heights"][0]["fps"], json!(30));
        assert_eq!(a["captions"], json!([{ "language": "en", "kind": "auto" }]));
        assert_eq!(fps_value(29.97), json!(29.97));
    }
}
