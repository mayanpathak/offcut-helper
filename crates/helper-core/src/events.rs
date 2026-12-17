//! The pace of `GET /v1/jobs/{id}/events` (contract §7): the full state
//! first, then a line at each change of `state` or `phase`, at most twice a
//! second while bytes move, `{"keepalive":true}` when nothing changes for
//! the keepalive time, and nothing after the line with an end state.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::job::{Job, Phase, State};

/// The shortest gap between two lines while only the bytes change.
pub const MIN_GAP: Duration = Duration::from_millis(500);

/// The longest silence before a keepalive line (contract: at most 15 s).
pub const KEEPALIVE: Duration = Duration::from_secs(15);

/// Where one stream is.
#[derive(Debug)]
pub struct Cursor {
    /// The progress version last sent; `None` before the first line.
    sent: Option<u64>,
    key: (State, Option<Phase>),
    last_line: Instant,
    keepalive: Duration,
    ended: bool,
}

/// The stream's next line, or its end.
#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    State(Value),
    Keepalive,
    End,
}

impl Line {
    /// The line as sent, with its newline.
    pub fn text(&self) -> Option<String> {
        match self {
            Line::State(v) => Some(format!("{v}\n")),
            Line::Keepalive => Some(format!("{}\n", json!({ "keepalive": true }))),
            Line::End => None,
        }
    }
}

impl Cursor {
    pub fn new(keepalive: Duration) -> Self {
        Self {
            sent: None,
            key: (State::Queued, None),
            last_line: Instant::now(),
            keepalive,
            ended: false,
        }
    }

    /// Waits for and returns the next line.
    pub fn next(&mut self, job: &Job) -> Line {
        if self.ended {
            return Line::End;
        }
        let Some(seen) = self.sent else {
            return self.send(job, job.snapshot());
        };
        loop {
            let now = Instant::now();
            let moved_at = self.last_line + MIN_GAP;
            let quiet_at = self.last_line + self.keepalive;
            let p = job.snapshot();
            if p.version != seen {
                if (p.state, p.phase) != self.key || now >= moved_at {
                    return self.send(job, p);
                }
                // Bytes moved too soon after the last line: wait out the gap.
                std::thread::sleep(moved_at - now);
                continue;
            }
            if now >= quiet_at {
                self.last_line = now;
                return Line::Keepalive;
            }
            job.wait(seen, quiet_at);
        }
    }

    fn send(&mut self, job: &Job, p: crate::job::Progress) -> Line {
        self.sent = Some(p.version);
        self.key = (p.state, p.phase);
        self.last_line = Instant::now();
        self.ended = p.state.is_end();
        Line::State(job.answer_of(&p))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::Activity;
    use crate::details::{Audio, Video};
    use crate::job::What;

    fn job(activity: &Arc<Activity>) -> Arc<Job> {
        let video = Video {
            format_id: "136".into(),
            url: String::new(),
            height: 720,
            fps: 30.0,
            bytes: Some(1_000_000),
            headers: Vec::new(),
        };
        let audio = Audio {
            format_id: "140".into(),
            url: String::new(),
            language: None,
            bytes: Some(0),
            headers: Vec::new(),
        };
        Arc::new(Job::new(
            "c".repeat(32),
            "d".repeat(32),
            What::Whole,
            video,
            audio,
            1000,
            std::env::temp_dir(),
            activity.busy(),
        ))
    }

    fn state_of(line: &Line) -> Option<(String, u64)> {
        match line {
            Line::State(v) => Some((
                v["state"].as_str().unwrap_or("").to_string(),
                v["bytes_done"].as_u64().unwrap_or(0),
            )),
            _ => None,
        }
    }

    #[test]
    fn first_the_state_then_keepalives_when_nothing_moves() {
        let activity = Activity::new();
        let j = job(&activity);
        let mut c = Cursor::new(Duration::from_millis(100));
        assert_eq!(state_of(&c.next(&j)), Some(("queued".into(), 0)));
        let t = Instant::now();
        assert_eq!(c.next(&j), Line::Keepalive);
        assert!(t.elapsed() >= Duration::from_millis(90));
        assert_eq!(
            Line::Keepalive.text().as_deref(),
            Some("{\"keepalive\":true}\n")
        );
    }

    #[test]
    fn bytes_are_sent_at_most_twice_a_second_but_state_changes_at_once() {
        let activity = Activity::new();
        let j = job(&activity);
        let mut c = Cursor::new(KEEPALIVE);
        let _ = c.next(&j);
        // The state changes: sent at once.
        j.update(|p| p.state = State::Downloading);
        let t = Instant::now();
        assert_eq!(
            state_of(&c.next(&j)).map(|s| s.0),
            Some("downloading".into())
        );
        assert!(t.elapsed() < Duration::from_millis(200));
        // Bytes move many times: the next line waits for the gap and holds
        // the latest count.
        let feeder = {
            let j = Arc::clone(&j);
            std::thread::spawn(move || {
                for i in 1..=20u64 {
                    j.update(|p| p.bytes_done = i * 1000);
                    std::thread::sleep(Duration::from_millis(10));
                }
            })
        };
        let t = Instant::now();
        let line = c.next(&j);
        assert!(
            t.elapsed() >= Duration::from_millis(400),
            "{:?}",
            t.elapsed()
        );
        let _ = feeder.join();
        assert!(state_of(&line).is_some_and(|(_, b)| b > 1000));
    }

    #[test]
    fn the_stream_ends_after_the_end_state() {
        let activity = Activity::new();
        let j = job(&activity);
        let mut c = Cursor::new(KEEPALIVE);
        let _ = c.next(&j);
        j.update(|p| p.state = State::Cancelled);
        assert_eq!(state_of(&c.next(&j)).map(|s| s.0), Some("cancelled".into()));
        assert_eq!(c.next(&j), Line::End);
        assert_eq!(Line::End.text(), None);
        // A stream opened on an ended job sends its state, then ends.
        let mut late = Cursor::new(KEEPALIVE);
        assert!(matches!(late.next(&j), Line::State(_)));
        assert_eq!(late.next(&j), Line::End);
    }
}
