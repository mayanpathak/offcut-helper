//! The idle rule (contract §7, plan D-4): the helper quits 10 minutes after
//! the last moment with a job, an open event stream or a file waiting.
//!
//! [`IdleClock`] is the pure rule; [`Activity`] shares it between threads and
//! hands out a [`Busy`] guard for each job, stream or waiting file.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long the helper stays with nothing to do (D-4).
pub const IDLE_LIMIT: Duration = Duration::from_secs(10 * 60);

/// Counts what keeps the helper busy, and when it last stopped being busy.
#[derive(Debug, Clone)]
pub struct IdleClock {
    busy: u32,
    since: Instant,
}

impl IdleClock {
    /// A clock that starts idle at `now` (the helper's start).
    pub fn new(now: Instant) -> Self {
        Self {
            busy: 0,
            since: now,
        }
    }

    /// A job, stream or waiting file begins.
    pub fn begin(&mut self) {
        self.busy += 1;
    }

    /// One of them ends at `now`.
    pub fn end(&mut self, now: Instant) {
        self.busy = self.busy.saturating_sub(1);
        if self.busy == 0 {
            self.since = now;
        }
    }

    pub fn is_busy(&self) -> bool {
        self.busy > 0
    }

    /// True once nothing has kept the helper busy for `limit`.
    pub fn should_quit(&self, now: Instant, limit: Duration) -> bool {
        !self.is_busy() && now.saturating_duration_since(self.since) >= limit
    }
}

/// The shared clock. Clone the `Arc` into every place that starts work.
#[derive(Debug)]
pub struct Activity {
    clock: Mutex<IdleClock>,
}

impl Activity {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            clock: Mutex::new(IdleClock::new(Instant::now())),
        })
    }

    /// Marks the helper busy until the returned guard is dropped.
    pub fn busy(self: &Arc<Self>) -> Busy {
        self.with(|c| c.begin());
        Busy {
            activity: Arc::clone(self),
        }
    }

    pub fn should_quit(&self, limit: Duration) -> bool {
        self.with(|c| c.should_quit(Instant::now(), limit))
    }

    /// A job, an open progress stream or a file waiting to be collected.
    pub fn is_busy(&self) -> bool {
        self.with(|c| c.is_busy())
    }

    fn with<R>(&self, f: impl FnOnce(&mut IdleClock) -> R) -> R {
        // A panic while holding the lock leaves the counts whole: keep going.
        let mut clock = self.clock.lock().unwrap_or_else(PoisonError::into_inner);
        f(&mut clock)
    }
}

/// Held while a job, stream or waiting file exists.
#[derive(Debug)]
pub struct Busy {
    activity: Arc<Activity>,
}

impl Drop for Busy {
    fn drop(&mut self) {
        self.activity.with(|c| c.end(Instant::now()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: Duration = Duration::from_secs(600);

    #[test]
    fn quits_only_after_the_limit_from_start() {
        let t0 = Instant::now();
        let c = IdleClock::new(t0);
        assert!(!c.should_quit(t0, LIMIT));
        assert!(!c.should_quit(t0 + LIMIT - Duration::from_millis(1), LIMIT));
        assert!(c.should_quit(t0 + LIMIT, LIMIT));
    }

    #[test]
    fn never_quits_while_busy() {
        let t0 = Instant::now();
        let mut c = IdleClock::new(t0);
        c.begin();
        assert!(!c.should_quit(t0 + LIMIT * 10, LIMIT));
    }

    #[test]
    fn the_limit_counts_from_the_last_end() {
        let t0 = Instant::now();
        let mut c = IdleClock::new(t0);
        c.begin();
        c.begin();
        c.end(t0 + LIMIT);
        // One still open: busy.
        assert!(!c.should_quit(t0 + LIMIT * 3, LIMIT));
        c.end(t0 + LIMIT * 2);
        assert!(!c.should_quit(t0 + LIMIT * 3 - Duration::from_secs(1), LIMIT));
        assert!(c.should_quit(t0 + LIMIT * 3, LIMIT));
    }

    #[test]
    fn an_extra_end_does_not_underflow() {
        let t0 = Instant::now();
        let mut c = IdleClock::new(t0);
        c.end(t0);
        assert!(!c.is_busy());
        c.begin();
        assert!(c.is_busy());
    }

    #[test]
    fn the_guard_marks_busy_until_dropped() {
        let a = Activity::new();
        let guard = a.busy();
        assert!(!a.should_quit(Duration::ZERO));
        drop(guard);
        assert!(a.should_quit(Duration::ZERO));
    }
}
