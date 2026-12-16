//! yt-dlp's details (`-J`) → what the helper uses (contract §5, plan §3).
//!
//! The helper fetches media itself (founder, 2026-12-17), so it applies H1's
//! fixed format rule here, on the details:
//! `bv[vcodec^=avc1][height<=H][protocol=https]+ba[acodec^=mp4a][protocol=https]`,
//! the original language first, never a DRC variant when a plain one exists.

use serde_json::Value;

use crate::ErrorCode;

#[derive(Debug, Clone, PartialEq)]
pub struct Details {
    pub id: String,
    /// Kept in memory only, never logged or written (D-13).
    pub title: String,
    pub channel: String,
    pub duration_ms: u64,
    pub chapters: Vec<Chapter>,
    /// H.264 over HTTPS, best first.
    pub videos: Vec<Video>,
    /// The sound every job carries: the original language.
    pub audio: Option<Audio>,
    pub audio_is_original: bool,
    pub dubbed_languages: u32,
    pub caption: Option<Caption>,
    pub storyboard: Option<Storyboard>,
    pub thumbnail: Option<String>,
    /// When the links inside expire (ms since 1970), if they say.
    pub links_expire_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Chapter {
    pub title: String,
    pub start_ms: u64,
    pub end_ms: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Video {
    pub format_id: String,
    pub url: String,
    pub height: u32,
    pub fps: f64,
    pub bytes: Option<u64>,
    pub headers: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Audio {
    pub format_id: String,
    pub url: String,
    /// Lower-case base code (`en`), if the details name one.
    pub language: Option<String>,
    pub bytes: Option<u64>,
    pub headers: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptionKind {
    Auto,
    Creator,
}

impl CaptionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Creator => "creator",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Caption {
    pub language: String,
    pub kind: CaptionKind,
    /// The track as YouTube's `json3`.
    pub url: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Storyboard {
    pub tile_width: u32,
    pub tile_height: u32,
    pub columns: u32,
    pub rows: u32,
    pub interval_ms: u64,
    pub frames: u64,
    pub sheets: Vec<String>,
    pub format: &'static str,
    pub headers: Vec<(String, String)>,
}

impl Details {
    /// The video for a chosen height: the highest H.264 not above it.
    pub fn video_for(&self, height: u32) -> Option<&Video> {
        self.videos.iter().find(|v| v.height <= height)
    }

    /// The heights a page may choose (1080 and 720 when they exist), each
    /// matched with the sound: (video, expected bytes of video + sound).
    pub fn heights(&self) -> Vec<(&Video, u64)> {
        let mut out: Vec<(&Video, u64)> = Vec::new();
        let Some(audio) = &self.audio else {
            return out;
        };
        for h in [1080, 720] {
            if let Some(v) = self.video_for(h)
                && !out.iter().any(|(o, _)| o.format_id == v.format_id)
            {
                out.push((v, v.bytes.unwrap_or(0) + audio.bytes.unwrap_or(0)));
            }
        }
        out
    }
}

/// Reads the details, or the refusal their fields carry.
pub fn parse(text: &str) -> Result<Details, ErrorCode> {
    let d: Value = serde_json::from_str(text).map_err(|_| ErrorCode::ExtractFailed)?;
    refuse_by_fields(&d)?;
    let duration_ms = secs_to_ms(d.get("duration")).filter(|ms| *ms > 0);
    let Some(duration_ms) = duration_ms else {
        return Err(ErrorCode::Unavailable);
    };
    let id = str_of(&d, "id").unwrap_or_default();
    if !crate::link::is_id(&id) {
        return Err(ErrorCode::ExtractFailed);
    }
    let formats: Vec<&Value> = d
        .get("formats")
        .and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    let h264: Vec<&Value> = formats
        .iter()
        .copied()
        .filter(|f| starts(f, "vcodec", "avc1") && is_https(f))
        .collect();
    if !h264.is_empty() && h264.iter().all(|f| flag(f, "has_drm")) {
        return Err(ErrorCode::Drm);
    }
    let videos = videos(&h264);
    let (audio, audio_is_original, dubbed_languages) = audio(&formats);
    let spoken = audio
        .as_ref()
        .and_then(|a| a.language.clone())
        .or_else(|| str_of(&d, "language").map(|l| base(&l)));
    let caption = spoken.as_deref().and_then(|l| caption(&d, l));
    let mut expiry = videos.iter().map(|v| v.url.as_str()).collect::<Vec<_>>();
    expiry.extend(audio.iter().map(|a| a.url.as_str()));
    Ok(Details {
        id,
        title: str_of(&d, "title").unwrap_or_default(),
        channel: str_of(&d, "channel")
            .or_else(|| str_of(&d, "uploader"))
            .unwrap_or_default(),
        duration_ms,
        chapters: chapters(&d, duration_ms),
        audio_is_original,
        dubbed_languages,
        caption,
        storyboard: storyboard(&formats, duration_ms),
        thumbnail: str_of(&d, "thumbnail"),
        links_expire_ms: expiry.iter().filter_map(|u| link_expiry_ms(u)).min(),
        videos,
        audio,
    })
}

/// Refusals the details carry as fields (H1 §6): age, live, members.
fn refuse_by_fields(d: &Value) -> Result<(), ErrorCode> {
    if str_of(d, "_type").as_deref() == Some("playlist") {
        return Err(ErrorCode::Playlist);
    }
    match str_of(d, "live_status").as_deref() {
        Some("is_live" | "post_live") => return Err(ErrorCode::Live),
        Some("is_upcoming") => return Err(ErrorCode::Upcoming),
        _ => {}
    }
    if d.get("is_live").and_then(Value::as_bool) == Some(true) {
        return Err(ErrorCode::Live);
    }
    if d.get("age_limit").and_then(Value::as_u64).unwrap_or(0) >= 18 {
        return Err(ErrorCode::AgeRestricted);
    }
    match str_of(d, "availability").as_deref() {
        Some("private") => Err(ErrorCode::Private),
        Some("subscriber_only" | "premium_only") => Err(ErrorCode::MembersOnly),
        Some("needs_auth") => Err(ErrorCode::Unavailable),
        _ => Ok(()),
    }
}

fn videos(h264: &[&Value]) -> Vec<Video> {
    let mut out: Vec<Video> = h264
        .iter()
        .filter(|f| !flag(f, "has_drm"))
        .filter_map(|f| {
            Some(Video {
                format_id: str_of(f, "format_id")?,
                url: str_of(f, "url")?,
                height: u32::try_from(f.get("height")?.as_u64()?).ok()?,
                fps: f.get("fps").and_then(Value::as_f64).unwrap_or(30.0),
                bytes: size_of(f),
                headers: headers(f),
            })
        })
        .collect();
    // Height, then frame rate, then size (bitrate): yt-dlp's own order.
    out.sort_by(|a, b| {
        (b.height, b.fps, b.bytes.unwrap_or(0))
            .partial_cmp(&(a.height, a.fps, a.bytes.unwrap_or(0)))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out
}

/// The original-language AAC sound, and (is it marked original, how many
/// other languages were passed over).
fn audio(formats: &[&Value]) -> (Option<Audio>, bool, u32) {
    let aac: Vec<&Value> = formats
        .iter()
        .copied()
        .filter(|f| starts(f, "acodec", "mp4a") && is_https(f) && !flag(f, "has_drm"))
        .collect();
    let is_original = |f: &Value| {
        f.get("language_preference")
            .and_then(Value::as_i64)
            .unwrap_or(-1)
            >= 10
            || str_of(f, "format_note").is_some_and(|n| n.contains("original"))
    };
    let is_drc = |f: &Value| {
        str_of(f, "format_note").is_some_and(|n| n.contains("DRC"))
            || str_of(f, "format_id").is_some_and(|i| i.ends_with("-drc"))
    };
    let best = aac.iter().copied().max_by(|a, b| {
        let key = |f: &Value| {
            (
                is_original(f),
                !is_drc(f),
                f.get("abr")
                    .or_else(|| f.get("tbr"))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0),
            )
        };
        key(a)
            .partial_cmp(&key(b))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let Some(best) = best else {
        return (None, false, 0);
    };
    let language = str_of(best, "language").map(|l| base(&l));
    let mut others: Vec<String> = aac
        .iter()
        .filter_map(|f| str_of(f, "language").map(|l| base(&l)))
        .filter(|l| Some(l) != language.as_ref())
        .collect();
    others.sort();
    others.dedup();
    let dubbed = u32::try_from(others.len()).unwrap_or(u32::MAX);
    let original = is_original(best) || dubbed == 0;
    let chosen = str_of(best, "format_id")
        .zip(str_of(best, "url"))
        .map(|(format_id, url)| Audio {
            format_id,
            url,
            language,
            bytes: size_of(best),
            headers: headers(best),
        });
    (chosen, original, dubbed)
}

/// The one track of contract §6: the automatic track of the spoken
/// language (`<lang>-orig`), else the creator's own track in it (D-28).
fn caption(d: &Value, lang: &str) -> Option<Caption> {
    let json3 = |entries: &Value| -> Option<String> {
        entries
            .as_array()?
            .iter()
            .find(|e| str_of(e, "ext").as_deref() == Some("json3"))
            .and_then(|e| str_of(e, "url"))
    };
    let pick = |map: Option<&Value>, want: &dyn Fn(&str) -> bool| -> Option<String> {
        let map = map?.as_object()?;
        let mut keys: Vec<&String> = map.keys().filter(|k| want(k)).collect();
        keys.sort_by_key(|k| k.len());
        keys.into_iter().find_map(|k| json3(&map[k.as_str()]))
    };
    let auto = pick(d.get("automatic_captions"), &|k: &str| {
        k.strip_suffix("-orig").is_some_and(|l| base(l) == lang)
    });
    if let Some(url) = auto {
        return Some(Caption {
            language: lang.to_string(),
            kind: CaptionKind::Auto,
            url,
        });
    }
    pick(d.get("subtitles"), &|k: &str| {
        k != "live_chat" && base(k) == lang
    })
    .map(|url| Caption {
        language: lang.to_string(),
        kind: CaptionKind::Creator,
        url,
    })
}

/// The largest storyboard the video has (contract §6).
fn storyboard(formats: &[&Value], duration_ms: u64) -> Option<Storyboard> {
    let best = formats
        .iter()
        .copied()
        .filter(|f| {
            str_of(f, "format_note").as_deref() == Some("storyboard")
                || str_of(f, "format_id").is_some_and(|i| i.starts_with("sb"))
        })
        .filter(|f| {
            f.get("fragments")
                .and_then(Value::as_array)
                .is_some_and(|a| !a.is_empty())
        })
        .max_by_key(|f| f.get("width").and_then(Value::as_u64).unwrap_or(0))?;
    let num = |k: &str| {
        best.get(k)
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
    };
    let (tile_width, tile_height) = (num("width")?, num("height")?);
    let (columns, rows) = (num("columns")?.max(1), num("rows")?.max(1));
    let frags = best.get("fragments").and_then(Value::as_array)?;
    let sheets: Vec<String> = frags.iter().filter_map(|f| str_of(f, "url")).collect();
    if sheets.len() != frags.len() || tile_width == 0 || tile_height == 0 {
        return None;
    }
    let per_sheet = u64::from(columns * rows);
    let fps = best.get("fps").and_then(Value::as_f64).filter(|f| *f > 0.0);
    let interval_ms = match fps {
        Some(fps) => (1000.0 / fps).round() as u64,
        None => {
            let d = frags[0].get("duration").and_then(Value::as_f64)?;
            (d * 1000.0 / per_sheet as f64).round() as u64
        }
    }
    .max(1);
    let capacity = per_sheet * sheets.len() as u64;
    let frames = duration_ms.div_ceil(interval_ms).clamp(1, capacity);
    let format = if sheets[0]
        .split('?')
        .next()
        .is_some_and(|p| p.ends_with(".jpg"))
    {
        "image/jpeg"
    } else {
        "image/webp"
    };
    Some(Storyboard {
        tile_width,
        tile_height,
        columns,
        rows,
        interval_ms,
        frames,
        sheets,
        format,
        headers: headers(best),
    })
}

fn chapters(d: &Value, duration_ms: u64) -> Vec<Chapter> {
    let Some(list) = d.get("chapters").and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|c| {
            let start_ms = secs_to_ms(c.get("start_time"))?.min(duration_ms);
            let end_ms = secs_to_ms(c.get("end_time"))?.min(duration_ms);
            (start_ms <= end_ms).then(|| Chapter {
                title: str_of(c, "title").unwrap_or_default(),
                start_ms,
                end_ms,
            })
        })
        .collect()
}

/// The `expire=` of a googlevideo-style link, in ms; five minutes early.
pub fn link_expiry_ms(url: &str) -> Option<u64> {
    let query = url.split_once('?')?.1;
    let secs: u64 = query
        .split('&')
        .find_map(|kv| kv.strip_prefix("expire="))?
        .parse()
        .ok()?;
    Some(secs.saturating_sub(300) * 1000)
}

/// `en-US` → `en`.
pub fn base(lang: &str) -> String {
    lang.split(['-', '_'])
        .next()
        .unwrap_or(lang)
        .to_ascii_lowercase()
}

fn secs_to_ms(v: Option<&Value>) -> Option<u64> {
    let s = v?.as_f64()?;
    (s.is_finite() && s >= 0.0).then(|| (s * 1000.0).round() as u64)
}

fn str_of(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_string)
}

fn starts(f: &Value, key: &str, prefix: &str) -> bool {
    f.get(key)
        .and_then(Value::as_str)
        .is_some_and(|s| s.starts_with(prefix))
}

fn is_https(f: &Value) -> bool {
    f.get("protocol").and_then(Value::as_str) == Some("https")
}

fn flag(f: &Value, key: &str) -> bool {
    f.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn size_of(f: &Value) -> Option<u64> {
    f.get("filesize")
        .and_then(Value::as_u64)
        .or_else(|| f.get("filesize_approx").and_then(Value::as_u64))
}

fn headers(f: &Value) -> Vec<(String, String)> {
    f.get("http_headers")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                .filter(|(k, v)| is_token(k) && !v.contains(['\r', '\n']))
                .collect()
        })
        .unwrap_or_default()
}

fn is_token(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

#[cfg(test)]
#[path = "details_tests.rs"]
mod tests;
