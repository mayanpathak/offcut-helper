//! The details (`-J`) a scripted video prints: the parts of yt-dlp's own
//! shape the helper reads. Every link points at the fake YouTube, whose
//! address is in `FAKE_YOUTUBE` (default `http://127.0.0.1:9`, which
//! nothing answers).

use serde_json::{Value, json};

use crate::script::Kind;

/// The details for the fake YouTube named by `FAKE_YOUTUBE` (generation
/// `FAKE_YOUTUBE_GEN`, default 0): what the fake yt-dlp program prints.
pub fn details(id: &str, kind: Kind) -> Value {
    let base = std::env::var("FAKE_YOUTUBE").unwrap_or_else(|_| "http://127.0.0.1:9".to_string());
    let generation = std::env::var("FAKE_YOUTUBE_GEN")
        .ok()
        .and_then(|g| g.parse().ok())
        .unwrap_or(0);
    details_at(id, kind, &base, generation)
}

/// The details with every link on `base`, media links of generation `gen`.
pub fn details_at(id: &str, kind: Kind, base: &str, generation: u32) -> Value {
    // Like YouTube's: the links say when they expire (6 hours from now).
    let expire = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() + 6 * 3600)
        .unwrap_or(0);
    let media = |f: &str| format!("{base}/media/{id}/{f}?gen={generation}&expire={expire}");
    let duration = crate::media::duration_s(kind);
    let secs = duration.unwrap_or(0);
    // The real size where the fake serves the file; a made-up one where it does not.
    let bytes = |f: &str, kbps: u64| crate::media::length(id, f).unwrap_or(secs * kbps * 125);
    let fps = if kind == Kind::CreatorDubbed60 {
        60
    } else {
        30
    };
    let (v1080, v720) = if fps == 60 {
        ("299", "298")
    } else {
        ("137", "136")
    };

    let mut formats = Vec::new();
    if kind == Kind::NoH264 {
        formats.push(video(
            "248",
            1080,
            fps,
            "vp9",
            "webm",
            &media("248"),
            bytes("248", 1500),
        ));
        formats.push(video(
            "399",
            1080,
            fps,
            "av01.0.08M.08",
            "mp4",
            &media("399"),
            bytes("399", 1200),
        ));
        formats.push(audio(
            "251",
            "opus",
            "webm",
            &media("251"),
            bytes("251", 130),
            "en",
            true,
        ));
    } else {
        formats.push(video(
            v1080,
            1080,
            fps,
            "avc1.640028",
            "mp4",
            &media(v1080),
            bytes(v1080, 2500),
        ));
        formats.push(video(
            v720,
            720,
            fps,
            "avc1.4D401F",
            "mp4",
            &media(v720),
            bytes(v720, 1200),
        ));
        formats.push(video(
            "248",
            1080,
            fps,
            "vp9",
            "webm",
            &media("248"),
            bytes("248", 1500),
        ));
        if kind == Kind::CreatorDubbed60 {
            let dubs = [
                "ar", "de", "es", "fr", "hi", "id", "it", "ja", "ko", "pl", "pt", "ro", "zh-Hans",
            ];
            for (i, lang) in dubs.iter().enumerate() {
                let f = format!("140-{i}");
                formats.push(audio(
                    &f,
                    "mp4a.40.2",
                    "m4a",
                    &media(&f),
                    bytes(&f, 130),
                    lang,
                    false,
                ));
            }
            let f = format!("140-{}", dubs.len());
            formats.push(audio(
                &f,
                "mp4a.40.2",
                "m4a",
                &media(&f),
                bytes(&f, 130),
                "en",
                true,
            ));
        } else {
            formats.push(audio(
                "140",
                "mp4a.40.2",
                "m4a",
                &media("140"),
                bytes("140", 130),
                "en",
                false,
            ));
        }
        formats.push(audio(
            "251",
            "opus",
            "webm",
            &media("251"),
            bytes("251", 130),
            "en",
            false,
        ));
    }
    let has_stills = !matches!(kind, Kind::Bare | Kind::LiveNow);
    if has_stills {
        let sheets = secs.div_ceil(90).max(1);
        let fragments: Vec<Value> = (0..sheets)
            .map(|n| json!({ "url": format!("{base}/stills/{id}/{n}.webp"), "duration": 90.0 }))
            .collect();
        formats.push(json!({
            "format_id": "sb0", "format_note": "storyboard", "ext": "mhtml", "protocol": "mhtml",
            "vcodec": "none", "acodec": "none", "width": 320, "height": 180,
            "columns": 3, "rows": 3, "fps": 0.1, "fragments": fragments
        }));
    }

    let caption = |lang: &str| json!([{ "ext": "json3", "url": format!("{base}/captions/{id}/{lang}.json3") }]);
    let (automatic, creator) = match kind {
        Kind::Bare | Kind::LiveNow => (json!({}), json!({})),
        Kind::CreatorDubbed60 => (json!({}), json!({ "en": caption("en") })),
        _ => (
            json!({ "en-orig": caption("en-orig"), "en": caption("en") }),
            json!({}),
        ),
    };
    let chapters = if kind == Kind::Long {
        json!([
            { "title": "Start", "start_time": 0.0, "end_time": 300.0 },
            { "title": "Middle", "start_time": 300.0, "end_time": 900.0 },
            { "title": "End", "start_time": 900.0, "end_time": 1200.0 }
        ])
    } else {
        Value::Null
    };
    let (live_status, availability, age_limit) = match kind {
        Kind::LiveNow => ("is_live", "public", 0),
        Kind::AgeByField => ("not_live", "needs_auth", 18),
        _ => ("not_live", "public", 0),
    };
    json!({
        "id": id,
        "title": format!("Fake video {id}"),
        "channel": "Fake channel",
        "duration": duration,
        "live_status": live_status,
        "availability": availability,
        "age_limit": age_limit,
        "language": "en",
        "chapters": chapters,
        "thumbnail": format!("{base}/thumbs/{id}.jpg"),
        "formats": formats,
        "automatic_captions": automatic,
        "subtitles": creator,
        "webpage_url": format!("https://www.youtube.com/watch?v={id}"),
        "extractor": "youtube"
    })
}

fn video(id: &str, height: u32, fps: u32, vcodec: &str, ext: &str, url: &str, bytes: u64) -> Value {
    json!({
        "format_id": id, "url": url, "protocol": "https", "ext": ext,
        "vcodec": vcodec, "acodec": "none", "height": height, "width": height * 16 / 9,
        "fps": fps, "filesize": bytes
    })
}

fn audio(
    id: &str,
    acodec: &str,
    ext: &str,
    url: &str,
    bytes: u64,
    lang: &str,
    original: bool,
) -> Value {
    let note = if original {
        format!("{lang} original (default), medium")
    } else {
        "medium".to_string()
    };
    json!({
        "format_id": id, "url": url, "protocol": "https", "ext": ext,
        "vcodec": "none", "acodec": acodec, "filesize": bytes, "abr": 129.5,
        "language": lang, "language_preference": if original { 10 } else { -1 }, "format_note": note
    })
}
