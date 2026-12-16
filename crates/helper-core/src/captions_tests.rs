//! Tests of `captions.rs`: each cleaning rule on a hand-made `json3`, then
//! the fake YouTube's three tracks.

use serde_json::{Value, json};

use super::*;

fn auto(events: Value) -> Value {
    let text = json!({ "events": events }).to_string();
    answer(&text, CaptionKind::Auto, "en").unwrap_or(Value::Null)
}

fn texts(a: &Value) -> Vec<String> {
    a["words"]
        .as_array()
        .map(|w| {
            w.iter()
                .map(|x| x["text"].as_str().unwrap_or("").to_string())
                .collect()
        })
        .unwrap_or_default()
}

fn fake(id: &str, lang: &str, kind: CaptionKind) -> Value {
    let text = fake_ytdlp::captions::json3(id, lang).unwrap_or_default();
    answer(&text, kind, "en").unwrap_or(Value::Null)
}

#[test]
fn tags_and_speaker_marks_are_dropped_and_counted() {
    let a = auto(json!([
        { "tStartMs": 0, "dDurationMs": 100000, "id": 1 },
        { "tStartMs": 1000, "dDurationMs": 3000, "segs": [
            { "utf8": "[Music]" },
            { "utf8": " so", "tOffsetMs": 500 },
            { "utf8": " >>", "tOffsetMs": 800 },
            { "utf8": " we", "tOffsetMs": 900 },
            { "utf8": " >>start", "tOffsetMs": 1200 },
            { "utf8": " [", "tOffsetMs": 1300 },
            { "utf8": " Applause", "tOffsetMs": 1400 },
            { "utf8": " ]", "tOffsetMs": 1500 },
            { "utf8": " now.", "tOffsetMs": 1600 }
        ] },
        { "tStartMs": 2700, "aAppend": 1, "segs": [{ "utf8": "\n" }] }
    ]));
    assert_eq!(texts(&a), ["so", "we", "start", "now."]);
    assert_eq!(
        (a["tags_dropped"].clone(), a["speaker_marks"].clone()),
        (json!(2), json!(2))
    );
    assert_eq!(a["words"][1]["speaker_change"], json!(true));
    assert_eq!(a["words"][2]["speaker_change"], json!(true));
    assert!(a["words"][0].get("speaker_change").is_none());
    assert_eq!(a["word_timed"], json!(true));
    assert_eq!(a["lines"], json!([]));
}

#[test]
fn times_never_go_back_and_words_end_where_the_next_starts() {
    let a = auto(json!([
        { "tStartMs": 1000, "dDurationMs": 5000, "segs": [
            { "utf8": "one" },
            { "utf8": " two", "tOffsetMs": 400 },
            { "utf8": " three", "tOffsetMs": 300 }
        ] },
        // The next line starts while the first still shows (YouTube's overlap).
        { "tStartMs": 2000, "dDurationMs": 1000, "segs": [
            { "utf8": "four" },
            { "utf8": " five", "tOffsetMs": 500 }
        ] },
        { "tStartMs": 9000, "dDurationMs": 800, "segs": [{ "utf8": "six" }] }
    ]));
    let w = &a["words"];
    let spans: Vec<(u64, u64)> = (0..6)
        .map(|i| {
            (
                w[i]["start_ms"].as_u64().unwrap_or(0),
                w[i]["end_ms"].as_u64().unwrap_or(0),
            )
        })
        .collect();
    assert_eq!(
        spans,
        [
            (1000, 1400),
            (1400, 1400),
            // "three" went back to 1300: raised to 1400; its line ends at 6000,
            // but "four" starts at 2000.
            (1400, 2000),
            (2000, 2500),
            // The line ends at 3000, before "six" starts.
            (2500, 3000),
            (9000, 9800),
        ]
    );
    assert_eq!(a["covers_ms"], json!([1000, 9800]));
    assert_eq!(a["longest_gap_ms"], json!(6500));
}

#[test]
fn measurements_count_words_and_sentence_ends() {
    let a = auto(json!([
        { "tStartMs": 0, "dDurationMs": 2000, "segs": [
            { "utf8": "Yes." }, { "utf8": " really?", "tOffsetMs": 100 },
            { "utf8": " \"wow!\"", "tOffsetMs": 200 }, { "utf8": " fine", "tOffsetMs": 300 }
        ] }
    ]));
    assert_eq!(a["words_count"], json!(4));
    assert_eq!(a["sentence_ends_per_100_words"], json!(75.0));
    let empty = auto(json!([]));
    assert_eq!(empty["words_count"], json!(0));
    assert_eq!(empty["covers_ms"], json!([0, 0]));
    assert_eq!(empty["sentence_ends_per_100_words"], json!(0.0));
    assert!(answer("not json", CaptionKind::Auto, "en").is_none());
}

#[test]
fn an_automatic_track_without_word_times_gives_lines() {
    let a = auto(json!([
        { "tStartMs": 0, "dDurationMs": 2000, "segs": [{ "utf8": "several words in one piece" }] }
    ]));
    assert_eq!(a["word_timed"], json!(false));
    assert_eq!(
        a["lines"],
        json!([{ "text": "several words in one piece", "start_ms": 0, "end_ms": 2000 }])
    );
    assert_eq!(a["words"], json!([]));
}

#[test]
fn the_fakes_short_automatic_track() {
    let a = fake("FAKEok00001", "en-orig", CaptionKind::Auto);
    assert_eq!(a["word_timed"], json!(true));
    assert_eq!(a["words_count"], json!(84));
    assert!(a["sentence_ends_per_100_words"].as_f64().unwrap_or(0.0) > 10.0);
    assert_eq!(a["covers_ms"][0], json!(1200));
    assert!(a["longest_gap_ms"].as_u64().unwrap_or(0) >= 3000);
}

#[test]
fn the_fakes_long_track_keeps_its_oddities_measured() {
    let a = fake("FAKEok00002", "en-orig", CaptionKind::Auto);
    assert_eq!(a["word_timed"], json!(true));
    assert_eq!(a["sentence_ends_per_100_words"], json!(0.0));
    assert!(a["speaker_marks"].as_u64().unwrap_or(0) > 10);
    assert!(a["tags_dropped"].as_u64().unwrap_or(0) > 10);
    assert!(a["longest_gap_ms"].as_u64().unwrap_or(0) >= 12_000);
    let starts: Vec<u64> = a["words"]
        .as_array()
        .map(|w| {
            w.iter()
                .map(|x| x["start_ms"].as_u64().unwrap_or(0))
                .collect()
        })
        .unwrap_or_default();
    assert!(starts.windows(2).all(|p| p[0] <= p[1]));
    assert!(
        !texts(&a)
            .iter()
            .any(|t| t.contains(">>") || t.starts_with('['))
    );
}

#[test]
fn the_fakes_creator_track_is_line_timed() {
    let a = fake("FAKEok00003", "en", CaptionKind::Creator);
    assert_eq!(
        (a["kind"].clone(), a["word_timed"].clone()),
        (json!("creator"), json!(false))
    );
    assert_eq!(a["lines"].as_array().map(Vec::len), Some(20));
    assert_eq!(a["lines"][5]["text"], json!("Thank you all for coming."));
    assert_eq!(
        a["lines"][9]["text"],
        json!("Over to you now, what do you think?")
    );
    assert_eq!(
        (a["tags_dropped"].clone(), a["speaker_marks"].clone()),
        (json!(1), json!(1))
    );
    assert_eq!(a["covers_ms"], json!([300, 300 + 19 * 4300 + 4000]));
}
