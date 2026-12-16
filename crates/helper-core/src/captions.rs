//! YouTube's `json3` caption file → the answer of contract §6: the words
//! (or lines), the cleaning rules and the measurements Offcut's filter
//! reads (D-27). The helper measures; it corrects nothing.
//!
//! Cleaning, always applied:
//! - a bracket tag (`[Music]`, `[ Applause ]`) is dropped and counted;
//! - `>>` is dropped, counted, and marks the next word `speaker_change`;
//! - a start never goes below the one before it (it is raised to it);
//! - an automatic word ends when the next word starts; the last word of a
//!   line ends when its line ends, or when the next word starts if that is
//!   sooner (YouTube's lines overlap on screen).

use serde_json::{Map, Value, json};

use crate::details::CaptionKind;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Token {
    text: String,
    start_ms: u64,
    speaker_change: bool,
    /// Which event (line) it came from.
    line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Line {
    text: String,
    start_ms: u64,
    end_ms: u64,
}

#[derive(Debug, Default)]
struct Cleaner {
    speaker_marks: u64,
    tags_dropped: u64,
    pending_speaker: bool,
    /// Inside a tag that spans several pieces (`[ Music ]`).
    in_tag: bool,
}

impl Cleaner {
    /// The words of one piece of text, cleaned. Each keeps whether a `>>`
    /// came before it.
    fn words(&mut self, text: &str) -> Vec<(String, bool)> {
        let mut out = Vec::new();
        for raw in text.split_whitespace() {
            let mut piece = raw;
            while let Some(rest) = piece.strip_prefix(">>") {
                self.speaker_marks += 1;
                self.pending_speaker = true;
                piece = rest;
            }
            if piece.is_empty() {
                continue;
            }
            if self.in_tag {
                if piece.ends_with(']') {
                    self.in_tag = false;
                }
                continue;
            }
            if piece.starts_with('[') {
                self.tags_dropped += 1;
                self.in_tag = !piece.ends_with(']');
                continue;
            }
            out.push((piece.to_string(), std::mem::take(&mut self.pending_speaker)));
        }
        out
    }
}

/// The caption answer for a `json3` file, or `None` if it is not one.
pub fn answer(text: &str, kind: CaptionKind, language: &str) -> Option<Value> {
    let doc: Value = serde_json::from_str(text).ok()?;
    let events = doc.get("events")?.as_array()?;
    let mut c = Cleaner::default();
    let mut tokens: Vec<Token> = Vec::new();
    let mut line_ends: Vec<Option<u64>> = Vec::new();
    let mut lines: Vec<Line> = Vec::new();
    let mut word_timed = kind == CaptionKind::Auto;
    for e in events {
        let Some(segs) = e.get("segs").and_then(Value::as_array) else {
            continue;
        };
        if e.get("aAppend").is_some() {
            continue;
        }
        let start = num(e, "tStartMs").unwrap_or(0);
        let end = num(e, "dDurationMs").map(|d| start + d);
        let index = line_ends.len();
        line_ends.push(end);
        let mut line_words: Vec<String> = Vec::new();
        for s in segs {
            let piece = s.get("utf8").and_then(Value::as_str).unwrap_or("");
            let at = start + num(s, "tOffsetMs").unwrap_or(0);
            let words = c.words(piece);
            if words.len() > 1 {
                word_timed = false;
            }
            for (w, speaker) in words {
                line_words.push(w.clone());
                tokens.push(Token {
                    text: w,
                    start_ms: at,
                    speaker_change: speaker,
                    line: index,
                });
            }
        }
        if !line_words.is_empty() {
            lines.push(Line {
                text: line_words.join(" "),
                start_ms: start,
                end_ms: end.unwrap_or(start),
            });
        }
    }
    let mut out = Map::new();
    out.insert("language".into(), json!(language));
    out.insert("kind".into(), json!(kind.as_str()));
    out.insert("word_timed".into(), json!(word_timed));
    let (words_count, sentence_ends, covers, starts, words, lines) = if word_timed {
        let words = timed_words(tokens, &line_ends);
        let starts: Vec<u64> = words.iter().map(|w| w.start_ms).collect();
        let covers = cover(&starts, words.last().map(|w| w.end_ms));
        let ends = words.iter().filter(|w| ends_sentence(&w.text)).count();
        let list: Vec<Value> = words.iter().map(word_json).collect();
        (words.len(), ends, covers, starts, list, Vec::new())
    } else {
        let lines = raise_starts(lines);
        let all: Vec<&str> = lines.iter().flat_map(|l| l.text.split(' ')).collect();
        let ends = all.iter().filter(|w| ends_sentence(w)).count();
        let starts: Vec<u64> = lines.iter().map(|l| l.start_ms).collect();
        let covers = cover(&starts, lines.last().map(|l| l.end_ms));
        let list: Vec<Value> = lines
            .iter()
            .map(|l| json!({ "text": l.text, "start_ms": l.start_ms, "end_ms": l.end_ms }))
            .collect();
        (all.len(), ends, covers, starts, Vec::new(), list)
    };
    out.insert("words_count".into(), json!(words_count));
    out.insert(
        "sentence_ends_per_100_words".into(),
        json!(per_100(sentence_ends, words_count)),
    );
    out.insert("speaker_marks".into(), json!(c.speaker_marks));
    out.insert("tags_dropped".into(), json!(c.tags_dropped));
    out.insert("covers_ms".into(), json!(covers));
    out.insert("longest_gap_ms".into(), json!(longest_gap(&starts)));
    out.insert("words".into(), Value::Array(words));
    out.insert("lines".into(), Value::Array(lines));
    Some(Value::Object(out))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Word {
    text: String,
    start_ms: u64,
    end_ms: u64,
    speaker_change: bool,
}

fn timed_words(mut tokens: Vec<Token>, line_ends: &[Option<u64>]) -> Vec<Word> {
    // A start never goes back.
    let mut floor = 0;
    for t in &mut tokens {
        t.start_ms = t.start_ms.max(floor);
        floor = t.start_ms;
    }
    let mut out = Vec::with_capacity(tokens.len());
    for (i, t) in tokens.iter().enumerate() {
        let next = tokens.get(i + 1);
        let line_end = line_ends.get(t.line).copied().flatten();
        let end = match (next, line_end) {
            (Some(n), _) if n.line == t.line => n.start_ms,
            (Some(n), Some(le)) => le.min(n.start_ms),
            (Some(n), None) => n.start_ms,
            (None, Some(le)) => le,
            (None, None) => t.start_ms,
        };
        out.push(Word {
            text: t.text.clone(),
            start_ms: t.start_ms,
            end_ms: end.max(t.start_ms),
            speaker_change: t.speaker_change,
        });
    }
    out
}

fn raise_starts(mut lines: Vec<Line>) -> Vec<Line> {
    let mut floor = 0;
    for l in &mut lines {
        l.start_ms = l.start_ms.max(floor);
        l.end_ms = l.end_ms.max(l.start_ms);
        floor = l.start_ms;
    }
    lines
}

fn word_json(w: &Word) -> Value {
    let mut v = json!({ "text": w.text, "start_ms": w.start_ms, "end_ms": w.end_ms });
    if w.speaker_change {
        v["speaker_change"] = json!(true);
    }
    v
}

fn cover(starts: &[u64], last_end: Option<u64>) -> [u64; 2] {
    match (starts.first(), last_end) {
        (Some(first), Some(end)) => [*first, end.max(*first)],
        _ => [0, 0],
    }
}

/// The longest stretch between one start and the next.
fn longest_gap(starts: &[u64]) -> u64 {
    starts
        .windows(2)
        .map(|w| w[1].saturating_sub(w[0]))
        .max()
        .unwrap_or(0)
}

fn ends_sentence(word: &str) -> bool {
    let w = word.trim_end_matches(['"', '\'', ')', '\u{201d}', '\u{2019}']);
    w.ends_with(['.', '?', '!'])
}

/// Per 100 words, one decimal.
fn per_100(count: usize, words: usize) -> f64 {
    if words == 0 {
        return 0.0;
    }
    (count as f64 * 1000.0 / words as f64).round() / 10.0
}

fn num(v: &Value, key: &str) -> Option<u64> {
    v.get(key).and_then(Value::as_u64)
}

#[cfg(test)]
#[path = "captions_tests.rs"]
mod tests;
