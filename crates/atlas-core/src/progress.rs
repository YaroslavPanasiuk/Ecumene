//! What the player knows, learnt from the answers in all games.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::setup::Topic;

/// How far a right answer moves the confidence towards 1.
const GAIN: f64 = 0.4;
/// What a mistake leaves of it.
const KEPT: f64 = 1.0 / 3.0;
/// After so many right answers in a row a mistake is learnt.
const LEARNT: u32 = 3;

/// The answers to one question.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
struct Record {
    right: u32,
    wrong: u32,
    /// Right answers since the last mistake.
    in_a_row: u32,
    /// From 0 to 1.
    confidence: f64,
    /// When it was answered last, in Unix seconds. Not used yet.
    last: i64,
}

/// The answers to every question that was ever asked, by its `id`.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Progress {
    questions: BTreeMap<String, Record>,
}

/// Names a question in a way that stays the same in newer data. `key` is that of the place or feature.
pub fn id(topic: Topic, year: Option<i32>, key: &str) -> String {
    match year {
        Some(year) => format!("{}@{year}:{key}", topic.id()),
        None => format!("{}:{key}", topic.id()),
    }
}

impl Progress {
    /// Remembers an answer. `now` is in Unix seconds.
    pub fn note(&mut self, id: &str, is_right: bool, now: i64) {
        let record = self.questions.entry(id.into()).or_default();
        record.last = now;
        if is_right {
            record.right += 1;
            record.in_a_row += 1;
            record.confidence += GAIN * (1.0 - record.confidence);
        } else {
            record.wrong += 1;
            record.in_a_row = 0;
            record.confidence *= KEPT;
        }
    }

    /// How sure the player is, from 0 to 1. Without any answer it is 0.
    pub fn confidence(&self, id: &str) -> f64 {
        // The file may have been changed by hand.
        self.questions.get(id).map_or(0.0, |r| r.confidence.clamp(0.0, 1.0))
    }

    /// Whether it was missed and is not learnt yet.
    pub fn is_mistake(&self, id: &str) -> bool {
        self.questions.get(id).is_some_and(|r| r.wrong > 0 && r.in_a_row < LEARNT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(answers: &[bool]) -> Progress {
        let mut progress = Progress::default();
        answers.iter().for_each(|is_right| progress.note("flag:FRA", *is_right, 7));
        progress
    }

    #[test]
    fn confidence_grows_slowly_and_falls_fast() {
        let of = |answers: &[bool]| (after(answers).confidence("flag:FRA") * 100.0).round();
        assert_eq!(of(&[]), 0.0);
        assert_eq!([of(&[true]), of(&[true; 2]), of(&[true; 3])], [40.0, 64.0, 78.0]);
        assert_eq!(of(&[true, true, true, false]), 26.0);
        assert_eq!(of(&[false]), 0.0);
        assert_eq!(after(&[true]).confidence("flag:DEU"), 0.0, "each question by itself");
    }

    #[test]
    fn a_mistake_is_learnt_after_three_right_answers_in_a_row() {
        let is_mistake = |answers: &[bool]| after(answers).is_mistake("flag:FRA");
        assert!(!is_mistake(&[]) && !is_mistake(&[true]), "never missed");
        assert!(is_mistake(&[false]));
        assert!(is_mistake(&[false, true, true]));
        assert!(!is_mistake(&[false, true, true, true]));
        assert!(is_mistake(&[false, true, true, false, true]), "not in a row");
        assert!(is_mistake(&[false, true, true, true, false]), "missed again");
    }

    #[test]
    fn questions_have_names_of_their_own() {
        assert_eq!(id(Topic::Location, None, "FRA"), "find-places:FRA");
        assert_eq!(id(Topic::Flag, Some(-500), "Rome"), "flag@-500:Rome");
    }
}
