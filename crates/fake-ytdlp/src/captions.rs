//! The fake YouTube's caption files, in YouTube's `json3` layout as H1
//! saved them: automatic tracks time each word (`tOffsetMs` inside a line
//! event, a `"\n"` append event between lines); creator tracks time lines.
//!
//! - `Kind::Short` and the like (60 s): automatic, with punctuation.
//! - `Kind::Long` (20 min): automatic, no punctuation, `>>` speaker marks,
//!   `[Music]` tags, one word whose time goes back, a 12-second silence.
//! - `Kind::CreatorDubbed60` (90 s): the creator's own lines.

use serde_json::{Value, json};

use crate::script::{Kind, kind_of};

const SENTENCES: [&str; 4] = [
    "So, I think the most important thing is to start.",
    "Why does it matter?",
    "Because nobody else will do it for you!",
    "And that is the whole idea.",
];

/// The `json3` text for `id` in `lang`, or `None` when the fake has no such track.
pub fn json3(id: &str, lang: &str) -> Option<String> {
    let kind = kind_of(id)?;
    let events = match (kind, lang) {
        (Kind::CreatorDubbed60, "en") => creator(),
        (Kind::Long, "en-orig" | "en") => long_auto(),
        (Kind::Bare | Kind::LiveNow | Kind::CreatorDubbed60, _) => return None,
        (_, "en-orig" | "en") => short_auto(),
        _ => return None,
    };
    Some(json!({ "wireMagic": "pb3", "pens": [{}], "events": events }).to_string())
}

/// One automatic line: words from `start`, each `step` ms apart.
fn auto_line(start: u64, words: &[String], step: u64, length: u64) -> Value {
    let segs: Vec<Value> = words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            if i == 0 {
                json!({ "utf8": w, "acAsrConf": 0 })
            } else {
                json!({ "utf8": format!(" {w}"), "tOffsetMs": i as u64 * step, "acAsrConf": 0 })
            }
        })
        .collect();
    json!({ "tStartMs": start, "dDurationMs": length, "wWinId": 1, "segs": segs })
}

fn newline(at: u64) -> Value {
    json!({ "tStartMs": at, "dDurationMs": 10, "wWinId": 1, "aAppend": 1, "segs": [{ "utf8": "\n" }] })
}

fn window(total: u64) -> Value {
    json!({ "tStartMs": 0, "dDurationMs": total, "id": 1, "wpWinPosId": 1, "wsWinStyleId": 1 })
}

/// 60 s: the sentences over and over, seven words a line, 400 ms a word,
/// with a 3-second pause at 30 s.
fn short_auto() -> Vec<Value> {
    let words: Vec<String> = SENTENCES
        .iter()
        .cycle()
        .take(12)
        .flat_map(|s| s.split_whitespace().map(str::to_string))
        .collect();
    let mut events = vec![window(60_000)];
    let mut t = 1_200u64;
    for line in words.chunks(7) {
        if t >= 58_000 {
            break;
        }
        let length = line.len() as u64 * 400;
        // Lines overlap, as YouTube's do: each shows until the next one's end.
        events.push(auto_line(t, line, 400, length + 2_000));
        t += length;
        events.push(newline(t.saturating_sub(10)));
        if (30_000..32_800).contains(&t) {
            t += 3_000;
        }
    }
    events
}

/// 20 min: no punctuation, a speaker mark every 10th line, `[Music]`
/// every 25th, one word whose time goes back, a 12-second silence at 10 min.
fn long_auto() -> Vec<Value> {
    let pool: Vec<String> = SENTENCES
        .iter()
        .flat_map(|s| s.split_whitespace())
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .collect();
    let mut events = vec![window(1_200_000)];
    let mut t = 500u64;
    let mut n = 0usize;
    while t < 1_195_000 {
        n += 1;
        if n.is_multiple_of(25) {
            events.push(json!({ "tStartMs": t, "dDurationMs": 2_000, "wWinId": 1, "segs": [{ "utf8": "[Music]" }] }));
            t += 2_000;
            continue;
        }
        let mut line: Vec<String> = (0..6)
            .map(|i| pool[(n * 6 + i) % pool.len()].clone())
            .collect();
        if n.is_multiple_of(10) {
            line.insert(0, ">>".to_string());
        }
        let mut e = auto_line(t, &line, 350, line.len() as u64 * 350);
        if n == 7 {
            // The fourth word's time goes back before the third's (H1 saw 7 such).
            e["segs"][3]["tOffsetMs"] = json!(300);
        }
        events.push(e);
        t += line.len() as u64 * 350;
        events.push(newline(t.saturating_sub(10)));
        if (600_000..603_000).contains(&t) {
            t += 12_000;
        }
    }
    events
}

/// 90 s of the creator's own lines, two text rows each, one with a tag and
/// one with a speaker mark.
fn creator() -> Vec<Value> {
    let mut events = Vec::new();
    let mut t = 300u64;
    for i in 0..20u64 {
        let text = match i {
            5 => "[Applause]\nThank you all for coming.".to_string(),
            9 => ">> Over to you now,\nwhat do you think?".to_string(),
            _ => {
                let s = SENTENCES[i as usize % SENTENCES.len()];
                let (a, b) = s.split_at(s.len() / 2);
                format!("{}\n{}", a.trim(), b.trim())
            }
        };
        events.push(json!({ "tStartMs": t, "dDurationMs": 4_000, "segs": [{ "utf8": text }] }));
        t += 4_300;
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_exist_where_the_details_say() {
        assert!(json3("FAKEok00001", "en-orig").is_some());
        assert!(json3("FAKEok00002", "en-orig").is_some());
        assert!(json3("FAKEok00003", "en").is_some());
        assert!(json3("FAKEok00003", "en-orig").is_none());
        assert!(json3("FAKEnocaps1", "en-orig").is_none());
        assert!(json3("FAKEprivat1", "en-orig").is_none());
    }

    #[test]
    fn the_long_track_has_its_scripted_oddities() {
        let t = json3("FAKEok00002", "en-orig").unwrap_or_default();
        assert!(t.contains(">>") && t.contains("[Music]"));
        assert!(!t.contains('.') && !t.contains('?'));
    }
}
