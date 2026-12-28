//! What the player knows, learnt from the answers in all games.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::model::World;
use crate::setup::{Topic, can_ask};

/// The score from which on something is known. A right answer adds 1 to it, up to this.
pub const FULL: u8 = 10;
/// What a mistake divides the score by.
const LOSS: u8 = 3;
/// After so many right answers in a row a mistake is learnt.
const LEARNT: u32 = 3;

/// The score from which on something is being learnt.
const LEARNING: u8 = 4;

/// How well the player knows something, in few enough steps to name them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    NotAsked,
    Practise,
    Learning,
    Known,
}

impl Step {
    pub const ALL: [Self; 4] = [Self::NotAsked, Self::Practise, Self::Learning, Self::Known];

    /// All levels of this step, from low to high.
    pub fn levels(self) -> Vec<Level> {
        let all = [Level::NotAsked].into_iter().chain((0..=FULL).map(Level::Asked));
        all.filter(|level| level.step() == self).collect()
    }
}

/// How well the player knows something, exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    NotAsked,
    /// The score, from 0 to `FULL`.
    Asked(u8),
}

impl Level {
    pub fn step(self) -> Step {
        match self {
            Self::NotAsked => Step::NotAsked,
            Self::Asked(FULL..) => Step::Known,
            Self::Asked(LEARNING..) => Step::Learning,
            Self::Asked(_) => Step::Practise,
        }
    }
}

/// The answers to one question.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
struct Record {
    right: u32,
    wrong: u32,
    /// Right answers since the last mistake.
    in_a_row: u32,
    /// From 0 to `FULL`. Files from before there were scores have none.
    score: Option<u8>,
    /// When it was answered last, in Unix seconds. Not used yet.
    last: i64,
}

impl Record {
    /// Without a score of its own, it is the current run of right answers.
    fn score(&self) -> u8 {
        let run = || self.in_a_row.min(FULL.into()) as u8;
        // The file may have been changed by hand.
        self.score.unwrap_or_else(run).min(FULL)
    }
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
        let score = record.score();
        if is_right {
            record.right += 1;
            record.in_a_row += 1;
            record.score = Some((score + 1).min(FULL));
        } else {
            record.wrong += 1;
            record.in_a_row = 0;
            record.score = Some(score / LOSS);
        }
    }

    /// How well the player knows it, from 0 to `FULL`. Without any answer it is 0.
    pub fn score(&self, id: &str) -> u8 {
        self.questions.get(id).map_or(0, Record::score)
    }

    /// Whether it was missed and is not learnt yet.
    pub fn is_mistake(&self, id: &str) -> bool {
        self.questions.get(id).is_some_and(|r| r.wrong > 0 && r.in_a_row < LEARNT)
    }

    pub fn level(&self, id: &str) -> Level {
        // An answer that was wrong leaves the same score as none.
        match self.questions.get(id) {
            Some(record) if record.right > 0 || record.wrong > 0 => Level::Asked(record.score()),
            _ => Level::NotAsked,
        }
    }
}

/// How well the player knows each of today's places, by its number. Nothing for those that have no question
/// on the topic.
pub fn levels(world: &World, topic: Topic, progress: &Progress) -> Vec<Option<Level>> {
    let level = |key: &str| progress.level(&id(topic, None, key));
    let places = world.places.iter();
    places.map(|place| can_ask(world, place, topic).then(|| level(&place.key))).collect()
}

/// The steps of `levels`.
pub fn steps(world: &World, topic: Topic, progress: &Progress) -> Vec<Option<Step>> {
    levels(world, topic, progress).into_iter().map(|level| level.map(Level::step)).collect()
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
    fn a_mistake_leaves_a_third_of_the_score() {
        let of = |right: usize, then: &[bool]| {
            after(&[&vec![true; right], then].concat()).score("flag:FRA")
        };
        let right = [0, 1, 9, 10, 30].map(|right| of(right, &[]));
        assert_eq!(right, [0, 1, 9, 10, 10]);
        let missed = [0, 2, 9, 30].map(|right| of(right, &[false]));
        assert_eq!(missed, [0, 0, 3, 3]);
        assert_eq!(of(9, &[false, true]), 4);
        assert_eq!(after(&[true]).score("flag:DEU"), 0, "each question by itself");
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
    fn known_takes_ten() {
        let step = |right| after(&vec![true; right]).level("flag:FRA").step();
        assert_eq!([step(1), step(3)], [Step::Practise; 2]);
        assert_eq!([step(4), step(9)], [Step::Learning; 2]);
        assert_eq!(step(10), Step::Known);
        assert_eq!(after(&[]).level("flag:FRA"), Level::NotAsked);
        assert_eq!(after(&[false]).level("flag:FRA"), Level::Asked(0));
    }

    #[test]
    fn every_level_belongs_to_its_step() {
        let all: Vec<Level> = Step::ALL.into_iter().flat_map(Step::levels).collect();
        let expected = [Level::NotAsked].into_iter().chain((0..=FULL).map(Level::Asked));
        assert_eq!(all, expected.collect::<Vec<_>>());
        assert!(Step::ALL.into_iter().all(|step| step.levels().iter().all(|l| l.step() == step)));
    }

    #[test]
    fn earlier_files_start_from_the_run_of_right_answers() {
        let read = |record: &str| -> Progress {
            serde_json::from_str(&format!(r#"{{"questions":{{"flag:FRA":{record}}}}}"#)).unwrap()
        };
        let mut old = read(r#"{"right":8,"wrong":1,"in_a_row":7,"confidence":0.97,"last":5}"#);
        assert_eq!(old.level("flag:FRA"), Level::Asked(7));
        old.note("flag:FRA", false, 9);
        assert_eq!(old.score("flag:FRA"), 2);
        assert_eq!(read(r#"{"right":400,"in_a_row":400}"#).score("flag:FRA"), 10);
        let mut edited = read(r#"{"right":1,"score":99}"#);
        assert_eq!(edited.score("flag:FRA"), 10);
        edited.note("flag:FRA", false, 9);
        assert_eq!(edited.score("flag:FRA"), 3);
        assert_eq!(read(r#"{"score":9}"#).level("flag:FRA"), Level::NotAsked, "never answered");
    }

    #[test]
    fn each_place_has_the_level_of_its_question() {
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
        let expected = [Some(Level::NotAsked), None, Some(Level::Asked(1)), None];
        assert_eq!(levels(&world, Topic::Flag, &progress), expected);
    }
}
