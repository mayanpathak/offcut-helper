//! Tests of `details.rs`: H1's real details (stripped: no ID, title or real
//! link; `tests/samples/`) and the fake yt-dlp's scripted ones.

use super::*;

fn sample(name: &str) -> String {
    let path = format!("{}/tests/samples/{name}.json", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn fake(id: &str) -> Result<Details, ErrorCode> {
    match fake_ytdlp::details_for(id, "http://127.0.0.1:9", 0, false) {
        Ok(text) => parse(&text),
        Err(e) => panic!("{id} is not a details script: {e}"),
    }
}

fn ok(text: &str) -> Details {
    parse(text).unwrap_or_else(|e| panic!("{e:?}"))
}

/// H1 §3: the formats yt-dlp chose for the four real downloads.
#[test]
fn h1s_real_choices() {
    for (name, height, video, audio) in [
        ("h1-a-talk", 1080, "137", "140-20"),
        ("h1-b-podcast", 720, "136", "140"),
        ("h1-c-60fps", 1080, "299", "140"),
        ("h1-d-dubbed", 720, "136", "140-13"),
    ] {
        let d = ok(&sample(name));
        assert_eq!(
            d.video_for(height).map(|v| v.format_id.as_str()),
            Some(video),
            "{name}"
        );
        assert_eq!(
            d.audio.as_ref().map(|a| a.format_id.as_str()),
            Some(audio),
            "{name}"
        );
    }
}

#[test]
fn heights_are_1080_and_720_with_the_sound_added() {
    let d = ok(&sample("h1-b-podcast"));
    let h: Vec<(u32, u64)> = d.heights().iter().map(|(v, b)| (v.height, *b)).collect();
    assert_eq!(
        h,
        vec![
            (1080, 1_796_996_116 + 193_406_609),
            (720, 344_691_489 + 193_406_609)
        ]
    );
    let c = ok(&sample("h1-c-60fps"));
    assert_eq!(c.heights().first().map(|(v, _)| v.fps), Some(60.0));
}

#[test]
fn the_original_voice_and_the_dubs_passed_over() {
    let d = ok(&sample("h1-d-dubbed"));
    assert!(d.audio_is_original);
    assert_eq!(
        d.audio.as_ref().and_then(|a| a.language.as_deref()),
        Some("en")
    );
    assert!(d.dubbed_languages >= 10, "{}", d.dubbed_languages);
    // No language anywhere and no dubs: the one sound is the original.
    let c = ok(&sample("h1-c-60fps"));
    assert!(c.audio_is_original);
    assert_eq!(c.audio.as_ref().and_then(|a| a.language.clone()), None);
    assert_eq!(c.dubbed_languages, 0);
}

#[test]
fn one_caption_track_the_spoken_languages_automatic_one() {
    // A dubbed video has many `-orig` tracks; the spoken language's is taken.
    let a = ok(&sample("h1-a-talk"));
    let cap = a.caption.unwrap_or_else(|| panic!("no caption"));
    assert_eq!((cap.language.as_str(), cap.kind), ("en", CaptionKind::Auto));
    assert!(cap.url.contains("lang=en-orig") && cap.url.contains("fmt=json3"));
    // No language and no tracks: none.
    assert!(ok(&sample("h1-c-60fps")).caption.is_none());
    // Creator captions only.
    let creator = fake("FAKEok00003").map(|d| d.caption.map(|c| c.kind));
    assert_eq!(creator, Ok(Some(CaptionKind::Creator)));
    assert_eq!(fake("FAKEnocaps1").map(|d| d.caption), Ok(None));
}

#[test]
fn stills_from_the_largest_storyboard() {
    let b = ok(&sample("h1-b-podcast"));
    let s = b.storyboard.unwrap_or_else(|| panic!("no stills"));
    assert_eq!(
        (s.tile_width, s.tile_height, s.columns, s.rows),
        (320, 180, 3, 3)
    );
    assert_eq!(s.sheets.len(), 133);
    assert_eq!(s.interval_ms, 9984);
    assert_eq!(s.frames, 1197);
    assert_eq!(s.format, "image/webp");
    // The older video's largest is 160 x 90, 5 x 5.
    let c = ok(&sample("h1-c-60fps"))
        .storyboard
        .map(|s| (s.tile_width, s.columns));
    assert_eq!(c, Some((160, 5)));
    assert_eq!(fake("FAKEnocaps1").map(|d| d.storyboard), Ok(None));
}

#[test]
fn chapters_title_duration_and_expiry() {
    let d = ok(&sample("h1-d-dubbed"));
    assert_eq!(d.duration_ms, 6_028_000);
    assert_eq!(d.chapters.len(), 14);
    assert_eq!(d.chapters[0].start_ms, 0);
    assert_eq!(d.links_expire_ms, Some((1_797_460_000 - 300) * 1000));
    assert_eq!(d.title, "A title");
}

#[test]
fn refusals_by_field() {
    assert_eq!(fake("FAKEage0002"), Err(ErrorCode::AgeRestricted));
    assert_eq!(fake("FAKElive001"), Err(ErrorCode::Live));
    let base = ok(&sample("h1-b-podcast"));
    assert!(!base.videos.is_empty());
    for (field, value, code) in [
        ("live_status", "is_upcoming", ErrorCode::Upcoming),
        ("live_status", "post_live", ErrorCode::Live),
        ("availability", "subscriber_only", ErrorCode::MembersOnly),
        ("availability", "premium_only", ErrorCode::MembersOnly),
        ("availability", "private", ErrorCode::Private),
        ("_type", "playlist", ErrorCode::Playlist),
    ] {
        let mut v: Value = serde_json::from_str(&sample("h1-b-podcast")).unwrap_or(Value::Null);
        v[field] = Value::from(value);
        assert_eq!(parse(&v.to_string()), Err(code), "{field}={value}");
    }
    let mut v: Value = serde_json::from_str(&sample("h1-b-podcast")).unwrap_or(Value::Null);
    if let Some(formats) = v["formats"].as_array_mut() {
        for f in formats {
            f["has_drm"] = Value::Bool(true);
        }
    }
    assert_eq!(parse(&v.to_string()), Err(ErrorCode::Drm));
    // Unlisted is allowed, like a public video (H1 §6).
    let mut v: Value = serde_json::from_str(&sample("h1-b-podcast")).unwrap_or(Value::Null);
    v["availability"] = Value::from("unlisted");
    assert!(parse(&v.to_string()).is_ok());
    assert_eq!(parse("not json"), Err(ErrorCode::ExtractFailed));
}

#[test]
fn no_h264_leaves_no_height_but_still_details() {
    let d = fake("FAKEnoh2641").unwrap_or_else(|e| panic!("{e:?}"));
    assert!(d.videos.is_empty() && d.heights().is_empty());
    assert!(d.audio.is_none());
}

#[test]
fn the_fakes_have_what_contract_10_says() {
    let one = fake("FAKEok00001").unwrap_or_else(|e| panic!("{e:?}"));
    let heights: Vec<u32> = one.heights().iter().map(|(v, _)| v.height).collect();
    assert_eq!(heights, vec![1080, 720]);
    assert_eq!(one.caption.map(|c| c.kind), Some(CaptionKind::Auto));
    assert!(one.storyboard.is_some() && one.links_expire_ms.is_some());
    let two = fake("FAKEok00002").unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!((two.duration_ms, two.chapters.len()), (1_200_000, 3));
    let three = fake("FAKEok00003").unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(three.dubbed_languages, 13);
    assert!(three.audio_is_original);
    assert_eq!(three.heights().first().map(|(v, _)| v.fps), Some(60.0));
}
