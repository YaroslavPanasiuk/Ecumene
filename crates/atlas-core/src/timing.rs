//! The time that a game takes. Told from outside, so that the rules need no clock of their own.

use std::time::Duration;

/// Every `now` is a time since any fixed moment.
pub struct Clock {
    /// How long each question may take.
    limit: Option<Duration>,
    /// When the current question came.
    asked_at: Duration,
    /// What the questions before it took.
    before: Duration,
    /// What the current one took, once that is settled.
    paused: Option<Duration>,
}

impl Clock {
    /// Starts with the first question.
    pub fn new(limit: Option<Duration>, now: Duration) -> Self {
        Self { limit, asked_at: now, before: Duration::ZERO, paused: None }
    }

    /// The next question comes. Ends a pause.
    pub fn ask(&mut self, now: Duration) {
        self.before = self.elapsed(now);
        self.asked_at = now;
        self.paused = None;
    }

    /// Stands still until the next question.
    pub fn pause(&mut self, now: Duration) {
        self.paused = Some(self.spent(now));
    }

    /// Since the first question, without pauses and never past the end of the current question.
    pub fn elapsed(&self, now: Duration) -> Duration {
        self.before + self.spent(now)
    }

    /// Which part of the question's time is left, from 1 to 0. Nothing without a limit.
    pub fn left(&self, now: Duration) -> Option<f64> {
        let limit = self.limit?;
        Some(1.0 - self.spent(now).as_secs_f64() / limit.as_secs_f64())
    }

    /// Whether the time is up. Never during a pause.
    pub fn is_up(&self, now: Duration) -> bool {
        self.paused.is_none() && self.limit.is_some_and(|limit| self.spent(now) >= limit)
    }

    /// On the current question.
    fn spent(&self, now: Duration) -> Duration {
        let running = now.saturating_sub(self.asked_at);
        self.paused.unwrap_or(self.limit.map_or(running, |limit| running.min(limit)))
    }
}

/// How well a game went.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Score {
    pub points: u32,
    /// How long it took. Unknown for scores from before games were timed.
    pub millis: Option<u32>,
}

impl Score {
    /// Equal scores are decided by time, and any time is better than an unknown one.
    pub fn beats(self, other: Self) -> bool {
        let time = |score: Self| score.millis.unwrap_or(u32::MAX);
        self.points > other.points
            || (self.points > 0 && self.points == other.points && time(self) < time(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn time_runs_without_pauses() {
        let mut c = Clock::new(None, s(100));
        assert_eq!((c.elapsed(s(107)), c.left(s(107)), c.is_up(s(9999))), (s(7), None, false));
        c.pause(s(110));
        assert_eq!(c.elapsed(s(112)), s(10));
        c.ask(s(112));
        assert_eq!(c.elapsed(s(115)), s(13));
    }

    #[test]
    fn each_question_has_the_whole_time() {
        let mut c = Clock::new(Some(s(10)), s(0));
        assert_eq!((c.left(s(0)), c.left(s(5)), c.left(s(10))), (Some(1.0), Some(0.5), Some(0.0)));
        assert!(!c.is_up(s(9)) && c.is_up(s(10)));
        c.ask(s(4));
        assert_eq!((c.left(s(4)), c.is_up(s(13)), c.is_up(s(14))), (Some(1.0), false, true));
        c.pause(s(9));
        assert_eq!((c.left(s(60)), c.is_up(s(60))), (Some(0.5), false));
    }

    #[test]
    fn a_late_look_does_not_count_past_the_deadline() {
        let mut c = Clock::new(Some(s(10)), s(0));
        assert_eq!(c.elapsed(s(500)), s(10));
        c.pause(s(500));
        c.ask(s(502));
        assert_eq!(c.elapsed(s(503)), s(11));
    }

    #[test]
    fn a_shorter_time_decides_between_equal_scores() {
        let of = |points, millis| Score { points, millis };
        assert!(of(6, Some(9000)).beats(of(5, Some(1))));
        assert!(of(5, Some(1)).beats(of(5, Some(2))) && of(5, Some(2)).beats(of(5, None)));
        assert!(!of(5, Some(2)).beats(of(5, Some(2))) && !of(5, None).beats(of(5, Some(2))));
        assert!(!of(0, Some(1)).beats(Score::default()), "nothing to remember");
    }
}
