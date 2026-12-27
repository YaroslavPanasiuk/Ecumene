//! What the player knows, learnt from the answers in all games.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::model::World;
use crate::setup::{Topic, can_ask};

/// How far a right answer moves the confidence towards 1.
const GAIN: f64 = 0.4;
/// What a mistake leaves of it.
const KEPT: f64 = 1.0 / 3.0;
/// After so many right answers in a row a mistake is learnt.
const LEARNT: u32 = 3;

/// The confidence from which on something is being learnt, and from which on it is known.
const LEARNING: f64 = 0.4;
const KNOWN: f64 = 0.75;

/// How well the player knows something, in few enough steps to tell their colours apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    NotAsked,
    Practise,
    Learning,
    Known,
}

impl Step {
    pub const ALL: [Self; 4] = [Self::NotAsked, Self::Practise, Self::Learning, Self::Known];
}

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

    pub fn step(&self, id: &str) -> Step {
        // An answer that was wrong leaves the same confidence as none.
        if self.questions.get(id).is_none_or(|r| r.right == 0 && r.wrong == 0) {
            return Step::NotAsked;
        }
        match self.confidence(id) {
            KNOWN.. => Step::Known,
            LEARNING.. => Step::Learning,
            _ => Step::Practise,
        }
    }
}

/// How well the player knows each of today's places, by its number. Nothing for those that have no question
/// on the topic.
pub fn steps(world: &World, topic: Topic, progress: &Progress) -> Vec<Option<Step>> {
    let step = |key: &str| progress.step(&id(topic, None, key));
    let places = world.places.iter();
    places.map(|place| can_ask(world, place, topic).then(|| step(&place.key))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::playable_world;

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

    #[test]
    fn steps_follow_the_confidence() {
        let step = |answers: &[bool]| after(answers).step("flag:FRA");
        assert_eq!(step(&[]), Step::NotAsked);
        assert_eq!(step(&[false]), Step::Practise, "its confidence is also 0");
        assert_eq!(step(&[true, true, true, false]), Step::Practise);
        assert_eq!([step(&[true]), step(&[true; 2]), step(&[false, true])], [Step::Learning; 3]);
        assert_eq!(step(&[true; 3]), Step::Known);
    }

    #[test]
    fn limits_belong_to_the_higher_step() {
        let step = |record: Record| {
            Progress { questions: [("flag:FRA".into(), record)].into() }.step("flag:FRA")
        };
        let of = |confidence| step(Record { right: 1, confidence, ..Record::default() });
        assert_eq!(of(0.39), Step::Practise);
        assert_eq!([of(0.4), of(0.74)], [Step::Learning; 2]);
        assert_eq!([of(0.75), of(7.0)], [Step::Known; 2]);
        let unanswered = Record { confidence: 0.9, ..Record::default() };
        assert_eq!(step(unanswered), Step::NotAsked);
    }

    #[test]
    fn each_place_has_the_step_of_its_question() {
        let mut world = playable_world();
        for (place, key) in world.places.iter_mut().zip(["KEN", "TZA", "FRA", "ATA"]) {
            place.key = key.into();
            place.flag_png = None;
        }
        world.places[0].flag_png = Some(vec![1]);
        world.places[2].flag_png = Some(vec![2]);
        let mut progress = Progress::default();
        for id in ["flag:FRA", "find-places:KEN", "flag@1914:KEN", "flag:TZA"] {
            progress.note(id, true, 0);
        }
        let expected = [Some(Step::NotAsked), None, Some(Step::Learning), None];
        assert_eq!(steps(&world, Topic::Flag, &progress), expected);
    }
}
