//! The rules of the game: what is asked, whether a click answers it, and the score.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use crate::geography::{Feature, FeatureId, Group, Kind};
use crate::model::{Parts, Place, PlaceId, World};
use crate::progress::{self, FULL, Progress};
use crate::setup::{Catalog, Pick, Setup, Topic, same_flag};
use crate::spatial::Click;
use crate::thing::Thing;

/// What the player is shown.
#[derive(Clone, Debug, PartialEq)]
pub enum Prompt {
    Name(String),
    /// A PNG image.
    Flag(Vec<u8>),
    Capital(String),
    Feature {
        kind: Kind,
        name: String,
    },
    /// A subdivision, and its country if the game has several.
    Unit {
        name: String,
        country: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    /// Its name in `Progress`.
    pub id: String,
    pub prompt: Prompt,
    /// What it is about.
    pub thing: Thing,
    /// Everything that it fits, such as two places with the same capital, or the parts of a sea.
    pub answers: Vec<Thing>,
    pub topic: Topic,
}

/// How something on the map stands in a game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// A click on it means something, even if it was right before.
    Open,
    /// Has no questions left. Clicks on it are ignored.
    Found,
    /// Takes no part.
    Outside,
    /// Clicked by mistake.
    Wrong,
    /// Should have been clicked instead.
    Answer,
    /// Was right just now. The rules do not use it; it is for showing.
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Ignored,
    /// What was clicked, or the answer if a part of it was clicked that takes no part itself.
    Found(Thing),
    /// The last question was answered rightly.
    Won,
    /// A mistake with lives and questions left. `go_on` asks the next one. Nothing was clicked if time ran
    /// out.
    Missed {
        clicked: Option<Thing>,
        answer: Thing,
    },
    /// A mistake that ended the game.
    Lost {
        clicked: Option<Thing>,
        answer: Thing,
    },
}

pub struct Game {
    questions: Vec<Question>,
    /// The number of the current one.
    asked: usize,
    /// How many were answered rightly.
    found: usize,
    /// Of everything that takes part.
    marks: HashMap<Thing, Mark>,
    /// How many questions there still are about each.
    left: HashMap<Thing, usize>,
    gray_out: bool,
    /// How many more mistakes end the game, or nothing if none do.
    lives: Option<u32>,
    /// Set while a mistake is shown before the next question.
    paused: bool,
    /// Set by the mistake that ended the game.
    lost: bool,
    /// Whether missed questions come back and cost no life.
    repeats: bool,
    /// The `id` of every question that was missed at least once.
    stumbled: HashSet<String>,
    /// The question that was answered last, and whether rightly.
    answered: Option<(String, bool)>,
}

/// How many others come before a missed question comes back.
const BEFORE_AGAIN: usize = 3;

impl Game {
    /// Asks each question once, or until it is answered rightly if the game repeats. The world must be of the chosen
    /// year, or today's with the places of the chosen list. The same seed and progress give the same order.
    /// `None` without questions.
    pub fn new(world: &World, setup: &Setup, progress: &Progress, seed: u64) -> Option<Self> {
        let catalog = Catalog::new(world);
        let things = catalog.things(setup);
        let mut drawn = catalog.asked(setup, progress);
        match setup.pick {
            Pick::Random | Pick::Mistakes => shuffle(&mut drawn, seed),
            Pick::WeakFirst => draw(&mut drawn, seed, |(thing, topic)| {
                weight(progress.score(&id(world, *thing, *topic)))
            }),
        }
        let limit = setup.limited(drawn.len());
        match &world.parts {
            Some(parts) if limit < drawn.len() => {
                let home = |thing| match thing {
                    Thing::Place(id) => Some(parts.home[id.index()]),
                    Thing::Feature(_) => None,
                };
                take_turns(&mut drawn, limit, seed, |(thing, _)| home(*thing));
            }
            _ => drawn.truncate(limit),
        }
        if drawn.is_empty() {
            return None;
        }
        let marks = things.iter().map(|thing| (*thing, Mark::Open)).collect();
        let has_several = has_several_countries(world, &things);
        let ask = |(thing, topic)| match (thing, topic) {
            (Thing::Place(id), Topic::Subdivision) => about_unit(world, has_several, id),
            _ => question(world, &things, thing, topic),
        };
        let left = count(&drawn);
        let questions = space_out(drawn).into_iter().map(ask).collect();
        Some(Self {
            questions,
            asked: 0,
            found: 0,
            marks,
            left,
            gray_out: setup.gray_out,
            lives: setup.lives.map(|lives| lives.max(1)),
            paused: false,
            lost: false,
            repeats: setup.repeats(),
            stumbled: HashSet::new(),
            answered: None,
        })
    }

    /// Still the missed one while a mistake is shown. `None` once the game is over.
    pub fn question(&self) -> Option<&Question> {
        self.questions.get(self.asked).filter(|_| !self.lost)
    }

    /// The question that was not answered, while its mistake is shown or after it ended the game.
    pub fn missed(&self) -> Option<&Question> {
        self.questions.get(self.asked).filter(|_| self.paused || self.lost)
    }

    pub fn judge(&mut self, click: &Click) -> Verdict {
        if self.paused {
            return Verdict::Ignored;
        }
        let Some(question) = self.question() else { return Verdict::Ignored };
        let answer = question.thing;
        let is_right = |thing: &Thing| question.answers.contains(thing);
        let right = click.on.filter(is_right).or(click.reach.iter().copied().find(is_right));
        if let Some(clicked) = right {
            let clicked = if self.mark(clicked) == Mark::Outside { answer } else { clicked };
            self.answered = Some((question.id.clone(), true));
            self.found += 1;
            self.finish_question(answer);
            let more = self.question().is_some();
            return if more { Verdict::Found(clicked) } else { Verdict::Won };
        }
        // A gray place can be clicked safely right after its question, even if others are within reach.
        let last = self.asked.checked_sub(1).map(|i| self.questions[i].thing);
        let is_done = |x: &Thing| self.mark(*x) == Mark::Found && click.reach.contains(x);
        if last.as_ref().is_some_and(is_done) {
            return Verdict::Ignored;
        }
        match click.on {
            Some(clicked) if self.mark(clicked) == Mark::Open => {
                self.marks.insert(clicked, Mark::Wrong);
                self.miss(Some(clicked), answer)
            }
            _ => Verdict::Ignored,
        }
    }

    /// The time for the question is up, which is a mistake.
    pub fn run_out(&mut self) -> Verdict {
        match self.question().map(|question| question.thing) {
            Some(answer) if !self.paused => self.miss(None, answer),
            _ => Verdict::Ignored,
        }
    }

    /// Asks the next question after a mistake. Does nothing unless one is being shown.
    pub fn go_on(&mut self) {
        if !self.paused {
            return;
        }
        self.paused = false;
        for mark in self.marks.values_mut() {
            if matches!(mark, Mark::Wrong | Mark::Answer) {
                *mark = Mark::Open;
            }
        }
        if self.repeats {
            return self.ask_again();
        }
        self.finish_question(self.questions[self.asked].thing);
    }

    /// Puts the current question behind some others, away from those about the same thing if possible.
    fn ask_again(&mut self) {
        let missed = self.questions.remove(self.asked);
        let is_same = |at: usize| self.questions.get(at).is_some_and(|q| q.thing == missed.thing);
        let (first, end) = (self.asked + BEFORE_AGAIN, self.questions.len());
        let apart = (first..=end).find(|at| !is_same(at - 1) && !is_same(*at));
        self.questions.insert(apart.unwrap_or(first.min(end)), missed);
    }

    /// The question that was answered or missed last by its `id`, and whether it was right.
    pub fn answered(&self) -> Option<(&str, bool)> {
        self.answered.as_ref().map(|(id, is_right)| (id.as_str(), *is_right))
    }

    fn miss(&mut self, clicked: Option<Thing>, answer: Thing) -> Verdict {
        self.marks.insert(answer, Mark::Answer);
        let id = self.questions[self.asked].id.clone();
        self.stumbled.insert(id.clone());
        self.answered = Some((id, false));
        if self.repeats {
            self.paused = true;
            return Verdict::Missed { clicked, answer };
        }
        self.lives = self.lives.map(|lives| lives - 1);
        if self.lives == Some(0) || self.asked + 1 == self.questions.len() {
            self.lost = true;
            return Verdict::Lost { clicked, answer };
        }
        self.paused = true;
        Verdict::Missed { clicked, answer }
    }

    /// Moves on to the next question. What the last one was about turns gray if there are no more about it.
    fn finish_question(&mut self, about: Thing) {
        let left = self.left.entry(about).or_default();
        *left = left.saturating_sub(1);
        if self.gray_out && *left == 0 {
            self.marks.insert(about, Mark::Found);
        }
        self.asked += 1;
    }

    /// Whether a mistake is being shown.
    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// How many are left, or nothing if they are unlimited.
    pub fn lives(&self) -> Option<u32> {
        self.lives
    }

    /// Whether the game is over because every question was asked, and not because the last life was lost.
    pub fn reached_end(&self) -> bool {
        self.question().is_none() && self.lives != Some(0)
    }

    /// The score.
    pub fn found(&self) -> usize {
        self.found
    }

    /// How many of those that were answered rightly were never missed in this game.
    pub fn right_first_time(&self) -> usize {
        self.questions[..self.asked].iter().filter(|q| !self.stumbled.contains(&q.id)).count()
    }

    pub fn total(&self) -> usize {
        self.questions.len()
    }

    pub fn mark(&self, thing: Thing) -> Mark {
        self.marks.get(&thing).copied().unwrap_or(Mark::Outside)
    }

    /// The group that is asked, or that was asked last if the game is over. Nothing for countries.
    pub fn group(&self) -> Option<Group> {
        let last = self.questions.len().checked_sub(1)?;
        self.questions[self.asked.min(last)].topic.group()
    }

    /// The features that a click may mean now, in order: those of the group that is asked, and every part of
    /// the answer. Empty while a country is asked.
    pub fn targets(&self, world: &World) -> Vec<FeatureId> {
        let Some(question) = self.question() else { return vec![] };
        let Some(group) = question.topic.group() else { return vec![] };
        let takes_part = |thing| self.mark(thing) != Mark::Outside;
        let fits = |id: &FeatureId| {
            let (thing, f) = (Thing::Feature(*id), &world.features[id.index()]);
            (f.kind.group() == group && takes_part(thing)) || question.answers.contains(&thing)
        };
        (0..world.features.len()).map(|i| FeatureId(i as u16)).filter(fits).collect()
    }
}

fn id(world: &World, thing: Thing, topic: Topic) -> String {
    let key = match thing {
        Thing::Place(id) => &world.places[id.index()].key,
        Thing::Feature(id) => &world.features[id.index()].key,
    };
    progress::id(topic, world.old.as_ref().map(|old| old.year), key)
}

/// `among` is everything that takes part.
fn question(world: &World, among: &[Thing], thing: Thing, topic: Topic) -> Question {
    match thing {
        Thing::Place(id) => about_place(world, among, id, topic),
        Thing::Feature(id) => about_feature(world, among, id, topic),
    }
}

fn about_feature(world: &World, among: &[Thing], id: FeatureId, topic: Topic) -> Question {
    let feature = &world.features[id.index()];
    let is_namesake = |id: FeatureId| {
        let f = &world.features[id.index()];
        f.name == feature.name && Some(f.kind.group()) == topic.group()
    };
    let above = |f: &Feature| f.play.as_ref()?.part_of;
    // Itself, then what it is part of, and so on. The world has no circles.
    let fits = |id: &FeatureId| {
        let mut wholes = std::iter::successors(Some(*id), |id| above(&world.features[id.index()]));
        wholes.any(|id| is_namesake(id) && among.contains(&Thing::Feature(id)))
    };
    let all = (0..world.features.len()).map(|i| FeatureId(i as u16));
    let answers = all.filter(fits).map(Thing::Feature).collect();
    let prompt = Prompt::Feature { kind: feature.kind, name: feature.name.clone() };
    let thing = Thing::Feature(id);
    Question { id: self::id(world, thing, topic), prompt, thing, answers, topic }
}

fn about_place(world: &World, among: &[Thing], id: PlaceId, topic: Topic) -> Question {
    let place = &world.places[id.index()];
    let fits = |other: &Place| match topic {
        Topic::Location => other.name == place.name,
        Topic::Capital => other.capital() == place.capital(),
        Topic::Flag => same_flag(world, place, other),
        Topic::Nature(_) | Topic::Subdivision => false,
    };
    let is_right = |thing: &Thing| match thing {
        Thing::Place(id) => fits(&world.places[id.index()]),
        Thing::Feature(_) => false,
    };
    let answers = among.iter().copied().filter(is_right).collect();
    let prompt = match topic {
        Topic::Location | Topic::Nature(_) | Topic::Subdivision => Prompt::Name(place.name.clone()),
        Topic::Capital => Prompt::Capital(place.capital().unwrap_or_default().into()),
        Topic::Flag => Prompt::Flag(place.flag().unwrap_or_default().to_vec()),
    };
    let thing = Thing::Place(id);
    Question { id: self::id(world, thing, topic), prompt, thing, answers, topic }
}

/// Only the unit itself is right. Namesakes are in other countries, and the question says which one is meant.
fn about_unit(world: &World, has_several: bool, id: PlaceId) -> Question {
    let name = world.places[id.index()].name.clone();
    let parts = world.parts.as_ref().filter(|_| has_several);
    let country =
        |parts: &Parts| parts.countries.places[parts.home[id.index()].index()].name.clone();
    let prompt = Prompt::Unit { name, country: parts.map(country) };
    let (thing, topic) = (Thing::Place(id), Topic::Subdivision);
    Question { id: self::id(world, thing, topic), prompt, thing, answers: vec![thing], topic }
}

/// Whether units of more than one country take part.
fn has_several_countries(world: &World, among: &[Thing]) -> bool {
    let Some(parts) = &world.parts else { return false };
    let mut homes = among.iter().filter_map(|thing| match thing {
        Thing::Place(id) => Some(parts.home[id.index()]),
        Thing::Feature(_) => None,
    });
    let first = homes.next();
    homes.any(|home| Some(home) != first)
}

/// How many questions there are about each.
fn count(questions: &[(Thing, Topic)]) -> HashMap<Thing, usize> {
    let mut count = HashMap::new();
    for (thing, _) in questions {
        *count.entry(*thing).or_default() += 1;
    }
    count
}

/// Keeps questions about the same thing apart where possible, and otherwise their order.
fn space_out(mut rest: Vec<(Thing, Topic)>) -> Vec<(Thing, Topic)> {
    let mut left = count(&rest);
    if left.len() == rest.len() {
        return rest; // One about each.
    }
    let mut out: Vec<(Thing, Topic)> = Vec::with_capacity(rest.len());
    while !rest.is_empty() {
        let last = out.last().map(|(id, _)| *id);
        // One with more than half of the questions has to come now, or some would meet at the end.
        let urgent = |id: Thing| left[&id] * 2 > rest.len();
        let allowed = |(id, _): &(Thing, Topic)| Some(*id) != last;
        let next = rest
            .iter()
            .position(|q| allowed(q) && urgent(q.0))
            .or_else(|| rest.iter().position(allowed))
            .unwrap_or(0);
        let next = rest.remove(next);
        *left.entry(next.0).or_default() -= 1;
        out.push(next);
    }
    out
}

/// SplitMix64.
fn random(mut seed: u64) -> impl FnMut() -> u64 {
    move || {
        seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (seed ^ (seed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

/// Fisher–Yates.
fn shuffle<T>(items: &mut [T], seed: u64) {
    let mut random = random(seed);
    for i in (1..items.len()).rev() {
        items.swap(i, (random() % (i as u64 + 1)) as usize);
    }
}

/// Keeps `limit` items, which the groups give in turns, each its own in the order that they are in. The order of
/// the turns and that of what is kept are shuffled. With one group the first items stay as they are.
fn take_turns<T, G: Ord>(items: &mut Vec<T>, limit: usize, seed: u64, group: impl Fn(&T) -> G) {
    let mut groups: BTreeMap<G, VecDeque<T>> = BTreeMap::new();
    for item in std::mem::take(items) {
        groups.entry(group(&item)).or_default().push_back(item);
    }
    let mut groups: Vec<VecDeque<T>> = groups.into_values().collect();
    if let [only] = &mut groups[..] {
        items.extend(only.drain(..).take(limit));
        return;
    }
    let mut seeds = random(seed);
    shuffle(&mut groups, seeds());
    while items.len() < limit && groups.iter().any(|group| !group.is_empty()) {
        let turn = groups.iter_mut().filter_map(VecDeque::pop_front);
        items.extend(turn.take(limit - items.len()));
    }
    shuffle(items, seeds());
}

/// How likely a question is to come next: ten times as likely if it is unknown as if it is known.
fn weight(score: u8) -> f64 {
    1.0 - 0.9 * f64::from(score) / f64::from(FULL)
}

/// Orders items as if each next one were drawn from the rest by its weight, which is above 0. This is the
/// method of Efraimidis and Spirakis.
fn draw<T>(items: &mut Vec<T>, seed: u64, weight: impl Fn(&T) -> f64) {
    let mut random = random(seed);
    let mut drawn: Vec<(f64, T)> = std::mem::take(items)
        .into_iter()
        .map(|item| {
            // Above 0 and at most 1.
            let number = ((random() >> 11) + 1) as f64 / (1_u64 << 53) as f64;
            (-number.ln() / weight(&item), item)
        })
        .collect();
    drawn.sort_by(|a, b| a.0.total_cmp(&b.0));
    items.extend(drawn.into_iter().map(|(_, item)| item));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::continents::Continent;
    use crate::fixtures::{playable_world, tiny_world, unit_world_of};
    use crate::lists::CountryList;

    const fn at(number: u16) -> Thing {
        Thing::Place(PlaceId(number))
    }

    const ALL: [Thing; 4] = [at(0), at(1), at(2), at(3)];

    fn feature(number: u16) -> Thing {
        Thing::Feature(FeatureId(number))
    }

    fn name(w: &World, thing: Thing) -> String {
        match thing {
            Thing::Place(id) => w.places[id.index()].name.clone(),
            Thing::Feature(id) => w.features[id.index()].name.clone(),
        }
    }

    /// Each place has a flag and a capital of its own.
    fn world_of(keys: [&str; 4]) -> World {
        let mut w = tiny_world();
        for ((place, key), flag) in w.places.iter_mut().zip(keys).zip(1..) {
            place.key = key.into();
            place.flag_png = Some(vec![flag]);
        }
        w
    }

    fn world() -> World {
        world_of(["KEN", "TZA", "FRA", "ATA"])
    }

    fn setup(topics: &[Topic]) -> Setup {
        Setup {
            topics: topics.to_vec(),
            list: CountryList::Everything,
            continents: Continent::ALL.to_vec(),
            country: None,
            limit: None,
            gray_out: true,
            famous: false,
            year: None,
            seconds: None,
            lives: Some(1),
            repeat: false,
            pick: Pick::Random,
        }
    }

    fn game(seed: u64) -> Game {
        Game::new(&world(), &setup(&[Topic::Location]), &Progress::default(), seed).unwrap()
    }

    fn on(id: Thing) -> Click {
        Click { on: Some(id), reach: vec![id] }
    }

    fn answer(g: &Game) -> Thing {
        g.question().unwrap().thing
    }

    /// Places that are neither asked now nor found.
    fn others(g: &Game) -> Vec<Thing> {
        ALL.into_iter().filter(|id| *id != answer(g) && g.mark(*id) == Mark::Open).collect()
    }

    #[test]
    fn finding_every_place_wins() {
        let mut g = game(1);
        let w = world();
        let mut asked = vec![];
        for last in [false, false, false, true] {
            let id = answer(&g);
            assert_eq!(g.question().unwrap().prompt, Prompt::Name(name(&w, id)));
            asked.push(id);
            let expected = if last { Verdict::Won } else { Verdict::Found(id) };
            assert_eq!(g.judge(&on(id)), expected);
            assert_eq!((g.found(), g.mark(id)), (asked.len(), Mark::Found));
        }
        asked.sort();
        assert_eq!(asked, ALL);
        assert_eq!((g.found(), g.total(), g.question()), (4, 4, None));
        assert_eq!(g.judge(&on(ALL[0])), Verdict::Ignored);
    }

    #[test]
    fn the_first_mistake_ends_the_game() {
        let mut g = game(1);
        g.judge(&on(answer(&g)));
        let (answer, clicked) = (answer(&g), others(&g)[0]);
        assert_eq!(g.judge(&on(clicked)), Verdict::Lost { clicked: Some(clicked), answer });
        assert_eq!((g.mark(clicked), g.mark(answer)), (Mark::Wrong, Mark::Answer));
        assert_eq!((g.found(), g.question()), (1, None));
        assert_eq!(g.judge(&on(answer)), Verdict::Ignored);
        assert_eq!(g.found(), 1);
    }

    fn with(lives: u32) -> Game {
        let setup = Setup { lives: Some(lives), ..setup(&[Topic::Location]) };
        Game::new(&world(), &setup, &Progress::default(), 1).unwrap()
    }

    #[test]
    fn lives_forgive_mistakes() {
        let mut g = with(2);
        let (missed, clicked) = (answer(&g), others(&g)[0]);
        let verdict = Verdict::Missed { clicked: Some(clicked), answer: missed };
        assert_eq!(g.judge(&on(clicked)), verdict);
        assert_eq!((g.mark(clicked), g.mark(missed)), (Mark::Wrong, Mark::Answer));
        assert_eq!((g.lives(), g.is_paused(), answer(&g)), (Some(1), true, missed));
        assert_eq!(g.judge(&on(missed)), Verdict::Ignored);
        g.go_on();
        assert_eq!((g.mark(clicked), g.mark(missed)), (Mark::Open, Mark::Found));
        assert_ne!(answer(&g), missed);
        assert_eq!((g.found(), g.is_paused()), (0, false));
        let (answer, clicked) = (answer(&g), others(&g)[0]);
        assert_eq!(g.judge(&on(clicked)), Verdict::Lost { clicked: Some(clicked), answer });
        assert_eq!((g.lives(), g.question(), g.reached_end()), (Some(0), None, false));
        g.go_on();
        assert_eq!((g.mark(clicked), g.mark(answer)), (Mark::Wrong, Mark::Answer), "it is over");
    }

    #[test]
    fn the_missed_question_is_known_while_its_mistake_is_shown() {
        let mut g = with(2);
        assert_eq!(g.missed(), None);
        let first = g.question().cloned();
        g.run_out();
        assert_eq!(g.missed(), first.as_ref());
        g.go_on();
        assert_eq!(g.missed(), None);
        let second = g.question().cloned();
        g.run_out();
        assert_eq!((g.question(), g.missed()), (None, second.as_ref()), "it ended the game");
    }

    #[test]
    fn going_on_without_a_mistake_changes_nothing() {
        let mut g = with(2);
        let asked = answer(&g);
        g.go_on();
        assert_eq!((answer(&g), g.mark(asked), g.lives()), (asked, Mark::Open, Some(2)));
    }

    #[test]
    fn a_missed_place_stays_open_without_graying_out() {
        let plain = Setup { gray_out: false, lives: Some(2), ..setup(&[Topic::Location]) };
        let mut g = Game::new(&world(), &plain, &Progress::default(), 1).unwrap();
        let missed = answer(&g);
        g.judge(&on(others(&g)[0]));
        g.go_on();
        assert_eq!(g.mark(missed), Mark::Open);
    }

    #[test]
    fn a_missed_question_is_not_asked_again() {
        let mut g = with(2);
        g.judge(&on(others(&g)[0]));
        g.go_on();
        for last in [false, false, true] {
            let id = answer(&g);
            let expected = if last { Verdict::Won } else { Verdict::Found(id) };
            assert_eq!(g.judge(&on(id)), expected);
        }
        assert_eq!((g.found(), g.total(), g.reached_end()), (3, 4, true));
    }

    #[test]
    fn running_out_of_time_is_a_mistake() {
        let nothing_is_wrong = |g: &Game| ALL.iter().all(|id| g.mark(*id) != Mark::Wrong);
        let mut g = with(1);
        let asked = answer(&g);
        assert_eq!(g.run_out(), Verdict::Lost { clicked: None, answer: asked });
        assert!(nothing_is_wrong(&g) && g.mark(asked) == Mark::Answer);
        assert_eq!(g.run_out(), Verdict::Ignored);
        let mut g = with(2);
        assert_eq!(g.run_out(), Verdict::Missed { clicked: None, answer: asked });
        assert_eq!(g.run_out(), Verdict::Ignored);
        assert_eq!(g.lives(), Some(1));
        assert!(nothing_is_wrong(&g));
    }

    #[test]
    fn a_mistake_on_the_last_question_ends_the_game() {
        for (lives, reached_end) in [(3, true), (1, false)] {
            let mut g = with(lives);
            let clicked = answer(&g);
            for _ in 0..3 {
                g.judge(&on(answer(&g)));
            }
            // Gray places cannot be clicked by mistake, so the time runs out.
            let answer = answer(&g);
            assert_eq!(g.run_out(), Verdict::Lost { clicked: None, answer });
            assert_eq!((g.lives(), g.is_paused()), (Some(lives - 1), false));
            assert_eq!((g.mark(clicked), g.mark(answer)), (Mark::Found, Mark::Answer));
            assert_eq!(g.reached_end(), reached_end, "losing the last life is no end");
        }
        let plain = Setup { gray_out: false, lives: Some(3), ..setup(&[Topic::Location]) };
        let mut g = Game::new(&world(), &plain, &Progress::default(), 1).unwrap();
        let clicked = answer(&g);
        for _ in 0..3 {
            g.judge(&on(answer(&g)));
        }
        let answer = answer(&g);
        assert_eq!(g.judge(&on(clicked)), Verdict::Lost { clicked: Some(clicked), answer });
        assert_eq!((g.mark(clicked), g.mark(answer)), (Mark::Wrong, Mark::Answer));
        assert_eq!((g.lives(), g.reached_end(), g.is_paused()), (Some(2), true, false));
    }

    #[test]
    fn a_game_tells_what_was_answered() {
        let mut g = with(2);
        assert_eq!(g.answered(), None);
        let first = g.question().unwrap().id.clone();
        g.judge(&Click::default());
        assert_eq!(g.answered(), None, "the sea is no answer");
        g.judge(&on(answer(&g)));
        assert_eq!(g.answered(), Some((first.as_str(), true)));
        let second = g.question().unwrap().id.clone();
        g.judge(&on(others(&g)[0]));
        assert_eq!(g.answered(), Some((second.as_str(), false)), "not what was clicked");
        g.go_on();
        let third = g.question().unwrap().id.clone();
        g.run_out();
        assert_eq!(g.answered(), Some((third.as_str(), false)));
    }

    /// A game about mistakes, which were made with everything about these places.
    fn practice(keys: &[&str], topics: &[Topic]) -> Game {
        let mut progress = Progress::default();
        for key in keys {
            topics.iter().for_each(|t| progress.note(&progress::id(*t, None, key), false, 0));
        }
        let setup = Setup { pick: Pick::Mistakes, ..setup(topics) };
        Game::new(&world(), &setup, &progress, 1).unwrap()
    }

    #[test]
    fn a_missed_question_comes_back_when_practising() {
        let mut g = practice(&["KEN", "TZA", "FRA", "ATA"], &Topic::COUNTRIES[..2]);
        assert_eq!(g.total(), 8);
        let missed = g.question().unwrap().id.clone();
        let verdict = g.run_out();
        assert!(matches!(verdict, Verdict::Missed { .. }), "one life, but the game goes on");
        g.go_on();
        let mut before = 0;
        while g.question().unwrap().id != missed {
            assert_eq!(
                g.mark(g.questions.iter().find(|q| q.id == missed).unwrap().thing),
                Mark::Open
            );
            g.judge(&on(answer(&g)));
            before += 1;
        }
        assert!(before >= 3, "came back after {before}");
        while g.question().is_some() {
            g.judge(&on(answer(&g)));
        }
        assert_eq!((g.found(), g.total(), g.reached_end()), (8, 8, true));
    }

    #[test]
    fn the_last_mistake_is_asked_until_it_is_right() {
        let mut g = practice(&["KEN"], &[Topic::Location]);
        for _ in 0..3 {
            assert!(matches!(g.judge(&on(at(1))), Verdict::Missed { .. }));
            g.go_on();
            assert_eq!(answer(&g), at(0));
        }
        assert_eq!(g.judge(&on(at(0))), Verdict::Won);
        assert_eq!(g.mark(at(0)), Mark::Found);
    }

    #[test]
    fn unlimited_lives_last_until_every_question_was_asked() {
        let setup = Setup { lives: None, ..setup(&[Topic::Location]) };
        let mut g = Game::new(&world(), &setup, &Progress::default(), 1).unwrap();
        for _ in 1..g.total() {
            assert!(matches!(g.run_out(), Verdict::Missed { .. }));
            g.go_on();
        }
        assert!(matches!(g.run_out(), Verdict::Lost { .. }));
        assert!(g.reached_end() && g.found() == 0 && g.lives().is_none());
    }

    #[test]
    fn any_game_can_repeat_mistakes_until_all_is_right() {
        for pick in [Pick::Random, Pick::WeakFirst] {
            let setup = Setup { repeat: true, pick, ..setup(&[Topic::Location]) };
            let mut g = Game::new(&world(), &setup, &Progress::default(), 1).unwrap();
            let missed = answer(&g);
            g.run_out();
            g.go_on();
            assert_ne!(answer(&g), missed, "others come first");
            while g.found() + 1 < g.total() {
                let asked = answer(&g);
                assert!(matches!(g.judge(&on(asked)), Verdict::Found(_)));
            }
            assert_eq!(answer(&g), missed);
            for _ in 0..3 {
                assert!(matches!(g.run_out(), Verdict::Missed { .. }));
                g.go_on();
            }
            assert_eq!(g.judge(&on(missed)), Verdict::Won);
            assert_eq!((g.found(), g.total(), g.right_first_time()), (4, 4, 3));
        }
    }

    #[test]
    fn without_mistakes_there_is_nothing_to_practise() {
        let mistakes = Setup { pick: Pick::Mistakes, ..setup(&[Topic::Location]) };
        assert!(Game::new(&world(), &mistakes, &Progress::default(), 1).is_none());
    }

    #[test]
    fn weak_spots_tend_to_come_first() {
        let mut progress = Progress::default();
        for id in ["find-places:KEN", "find-places:TZA", "find-places:FRA"] {
            (0..10).for_each(|_| progress.note(id, true, 0));
        }
        let weak = Setup { pick: Pick::WeakFirst, limit: Some(1), ..setup(&[Topic::Location]) };
        let firsts =
            (0..2000).map(|seed| answer(&Game::new(&world(), &weak, &progress, seed).unwrap()));
        let unknown = firsts.filter(|first| *first == at(3)).count();
        // Ten of thirteen.
        assert!((1470..1610).contains(&unknown), "{unknown} of 2000");
        let all = Setup { limit: None, ..weak };
        assert_eq!(Game::new(&world(), &all, &progress, 1).unwrap().total(), 4, "none is left out");
    }

    #[test]
    fn a_missed_topic_leaves_the_others() {
        let europe = Setup {
            continents: vec![Continent::Europe],
            lives: Some(2),
            ..setup(&Topic::COUNTRIES)
        };
        let mut g = Game::new(&world(), &europe, &Progress::default(), 3).unwrap();
        let france = at(2);
        g.run_out();
        g.go_on();
        assert_eq!(g.mark(france), Mark::Open);
        g.judge(&on(france));
        assert_eq!(g.mark(france), Mark::Open);
        assert_eq!(g.judge(&on(france)), Verdict::Won);
        assert_eq!(g.mark(france), Mark::Found);
    }

    #[test]
    fn the_answer_counts_from_anywhere_within_reach() {
        let mut g = game(1);
        let (asked, reach) = (answer(&g), ALL.to_vec());
        let click = Click { on: Some(others(&g)[0]), reach };
        assert_eq!(g.judge(&click), Verdict::Found(asked));
    }

    #[test]
    fn found_places_and_the_sea_are_ignored() {
        let mut g = game(1);
        let (first, second) = (answer(&g), {
            g.judge(&on(answer(&g)));
            answer(&g)
        });
        g.judge(&on(second));
        let asked = answer(&g);
        for click in [on(first), on(second), Click::default()] {
            assert_eq!(g.judge(&click), Verdict::Ignored);
            assert_eq!(answer(&g), asked);
        }
    }

    #[test]
    fn a_double_click_is_safe_where_places_overlap() {
        let mut g = game(1);
        let a = answer(&g);
        g.judge(&on(a));
        let b = g.questions[3].thing;
        let mut reach = vec![a, b];
        reach.sort();
        let click = Click { on: Some(b), reach };
        assert_eq!(g.judge(&click), Verdict::Ignored);
        let c = answer(&g);
        assert_eq!(g.judge(&on(c)), Verdict::Found(c));
        let asked = answer(&g);
        assert_eq!(g.judge(&click), Verdict::Lost { clicked: Some(b), answer: asked });
    }

    #[test]
    fn only_the_chosen_places_take_part() {
        let europe = Setup { continents: vec![Continent::Europe], ..setup(&[Topic::Location]) };
        let mut g = Game::new(&world(), &europe, &Progress::default(), 7).unwrap();
        assert_eq!((g.mark(at(0)), g.mark(at(2))), (Mark::Outside, Mark::Open));
        assert_eq!(g.judge(&on(at(0))), Verdict::Ignored);
        assert_eq!(g.judge(&on(at(2))), Verdict::Won);
        let nowhere = Setup { continents: vec![], ..europe };
        assert!(Game::new(&world(), &nowhere, &Progress::default(), 7).is_none());
    }

    #[test]
    fn the_order_depends_on_the_seed_alone() {
        let order = |seed| {
            let mut g = game(seed);
            ALL.map(|_| {
                let id = answer(&g);
                g.judge(&on(id));
                id
            })
        };
        assert_eq!(order(5), order(5));
        assert!((0..20).any(|seed| order(seed) != order(0)));
    }

    #[test]
    fn a_place_turns_gray_once_all_its_questions_are_answered() {
        let europe = Setup { continents: vec![Continent::Europe], ..setup(&Topic::COUNTRIES) };
        let mut g = Game::new(&world(), &europe, &Progress::default(), 3).unwrap();
        let france = at(2);
        let mut prompts = vec![];
        for expected in [Mark::Open, Mark::Open, Mark::Found] {
            prompts.push(g.question().unwrap().prompt.clone());
            g.judge(&on(france));
            assert_eq!(g.mark(france), expected);
        }
        let place = &world().places[2];
        let flag = Prompt::Flag(place.flag_png.clone().unwrap());
        let capital = Prompt::Capital(place.facts.capital.clone().unwrap());
        for prompt in [Prompt::Name(place.name.clone()), flag, capital] {
            assert!(prompts.contains(&prompt), "{prompt:?} was not asked");
        }
    }

    #[test]
    fn with_a_limit_every_place_still_takes_part() {
        let two = Setup { limit: Some(2), ..setup(&[Topic::Location]) };
        let mut g = Game::new(&world(), &two, &Progress::default(), 1).unwrap();
        assert_eq!(g.total(), 2);
        assert_eq!(others(&g).len(), 3, "nothing shows which places come up");
        let drawn: Vec<Thing> = g.questions.iter().map(|q| q.thing).collect();
        assert_eq!(g.judge(&on(drawn[0])), Verdict::Found(drawn[0]));
        assert_eq!(g.judge(&on(drawn[1])), Verdict::Won);
        let mut g = Game::new(&world(), &two, &Progress::default(), 1).unwrap();
        let clicked = ALL.into_iter().find(|id| !drawn.contains(id)).unwrap();
        assert_eq!(
            g.judge(&on(clicked)),
            Verdict::Lost { clicked: Some(clicked), answer: drawn[0] }
        );
    }

    #[test]
    fn an_answered_place_with_questions_left_can_be_a_mistake() {
        let mut g =
            Game::new(&world(), &setup(&Topic::COUNTRIES), &Progress::default(), 1).unwrap();
        let clicked = answer(&g);
        g.judge(&on(clicked));
        let answer = answer(&g);
        assert_eq!(g.judge(&on(clicked)), Verdict::Lost { clicked: Some(clicked), answer });
    }

    #[test]
    fn without_graying_out_a_finished_place_is_a_mistake() {
        let plain = Setup { gray_out: false, ..setup(&[Topic::Location]) };
        let mut g = Game::new(&world(), &plain, &Progress::default(), 1).unwrap();
        let clicked = answer(&g);
        assert_eq!(g.judge(&on(clicked)), Verdict::Found(clicked));
        assert_eq!(g.mark(clicked), Mark::Open);
        let answer = answer(&g);
        assert_eq!(g.judge(&on(clicked)), Verdict::Lost { clicked: Some(clicked), answer });
    }

    #[test]
    fn the_same_place_is_not_asked_twice_in_a_row() {
        for limit in [None, Some(4)] {
            for seed in 0..200 {
                let some = Setup { limit, ..setup(&Topic::COUNTRIES) };
                let g = Game::new(&world(), &some, &Progress::default(), seed).unwrap();
                let places: Vec<Thing> = g.questions.iter().map(|q| q.thing).collect();
                let repeats = places.windows(2).filter(|w| w[0] == w[1]).count();
                // Three of four questions may be about one place.
                let most = ALL.map(|id| places.iter().filter(|p| **p == id).count());
                let needed = (most.into_iter().max().unwrap() * 2).saturating_sub(places.len() + 1);
                assert_eq!(repeats, needed, "{places:?}");
            }
        }
    }

    #[test]
    fn with_one_question_each_the_order_stays() {
        let drawn: Vec<_> = [3, 0, 2, 1].map(|i| (at(i), Topic::Location)).into();
        assert_eq!(space_out(drawn.clone()), drawn);
    }

    #[test]
    fn places_that_share_a_capital_are_both_right() {
        let mut w = world();
        for place in &mut w.places[..2] {
            place.facts.capital = Some("Kingston".into());
        }
        let africa = Setup { continents: vec![Continent::Africa], ..setup(&[Topic::Capital]) };
        let mut g = Game::new(&w, &africa, &Progress::default(), 1).unwrap();
        let (asked, other) = (answer(&g), others(&g)[0]);
        assert_eq!(g.judge(&on(other)), Verdict::Found(other));
        assert_eq!(g.mark(asked), Mark::Found, "the question was about this one");
        assert_eq!(answer(&g), other);
    }

    #[test]
    fn flags_that_look_alike_are_both_right() {
        let answers = |w: &World, continents: &[Continent], of: Thing| {
            let setup = Setup { continents: continents.to_vec(), ..setup(&[Topic::Flag]) };
            let g = Game::new(w, &setup, &Progress::default(), 1).unwrap();
            g.questions.iter().find(|q| q.thing == of).unwrap().answers.clone()
        };
        let w = world_of(["ROU", "TCD", "FRA", "REU"]);
        let [romania, chad, france, reunion] = ALL;
        assert_eq!(answers(&w, &Continent::ALL, romania), [romania, chad]);
        assert_eq!(answers(&w, &Continent::ALL, chad), [romania, chad]);
        assert_eq!(answers(&w, &[Continent::Europe], romania), [romania]);
        assert_eq!(answers(&w, &Continent::ALL, france), [france]);
        let mut same = w.clone();
        same.places[3].flag_png = same.places[2].flag_png.clone();
        same.places[3].sovereign = Some(PlaceId(2));
        assert_eq!(answers(&same, &Continent::ALL, france), [france, reunion]);
        let mut copy = w;
        copy.places[3].key = "SHN".into();
        copy.places[3].sovereign = Some(PlaceId(2));
        assert_eq!(answers(&copy, &Continent::ALL, france), [france, reunion], "another file");
    }

    /// Numbers in `playable_world`.
    const LAKE: u16 = 0;
    const WIDE: u16 = 4;
    const NEAR: u16 = 5;
    const FAR: u16 = 6;

    fn nature() -> World {
        let mut w = playable_world();
        for (place, key) in w.places.iter_mut().zip(["KEN", "TZA", "FRA", "ATA"]) {
            place.key = key.into();
        }
        w
    }

    /// The game that asks for a feature first.
    fn asking(w: &World, topics: &[Topic], first: Thing) -> Game {
        let games =
            (0..500).filter_map(|seed| Game::new(w, &setup(topics), &Progress::default(), seed));
        games.into_iter().find(|g| answer(g) == first).unwrap()
    }

    #[test]
    fn a_part_is_right_for_the_whole_but_not_the_reverse() {
        let w = nature();
        let seas = [Topic::Nature(Group::Seas)];
        for part in [NEAR, FAR] {
            let mut g = asking(&w, &seas, feature(WIDE));
            assert_eq!(g.judge(&on(feature(part))), Verdict::Found(feature(part)));
            assert_eq!(g.mark(feature(WIDE)), Mark::Found);
            assert_eq!(g.mark(feature(part)), Mark::Open, "still to be asked");
        }
        let mut g = asking(&w, &seas, feature(FAR));
        let (clicked, answer) = (feature(WIDE), feature(FAR));
        assert_eq!(g.judge(&on(clicked)), Verdict::Lost { clicked: Some(clicked), answer });
    }

    #[test]
    fn a_part_that_takes_no_part_is_right_for_the_whole_too() {
        let mut w = nature();
        w.features[usize::from(NEAR)].kind = Kind::Gulf;
        w.features[usize::from(FAR)].rank = 6;
        let famous = |first| {
            let setup = Setup { famous: true, ..setup(&[Topic::Nature(Group::Seas)]) };
            Game::new(&w, &setup, &Progress::default(), first).unwrap()
        };
        for part in [NEAR, FAR] {
            let mut g = famous(1);
            assert_eq!((g.total(), g.mark(feature(part))), (1, Mark::Outside));
            assert_eq!(g.targets(&w), [WIDE, NEAR, FAR].map(FeatureId));
            assert_eq!(g.judge(&on(feature(part))), Verdict::Won);
            assert!(g.targets(&w).is_empty(), "nothing is asked anymore");
            assert_eq!(g.group(), Some(Group::Seas), "what was asked last");
        }
        let g = Game::new(&w, &setup(&[Topic::Location]), &Progress::default(), 1).unwrap();
        assert!(g.targets(&w).is_empty(), "a country is asked");
        assert_eq!(g.group(), None);
    }

    #[test]
    fn only_the_chosen_groups_and_named_features_take_part() {
        let w = nature();
        let mut g = asking(&w, &[Topic::Nature(Group::Lakes)], feature(LAKE));
        assert_eq!(g.total(), 1, "the pond has no name");
        for other in [at(0), feature(1), feature(2), feature(WIDE)] {
            assert_eq!(g.mark(other), Mark::Outside, "{other:?}");
            assert_eq!(g.judge(&on(other)), Verdict::Ignored);
        }
        let lake = Prompt::Feature { kind: crate::geography::Kind::Lake, name: "Lake Blue".into() };
        assert_eq!(g.question().unwrap().prompt, lake);
        assert_eq!(g.judge(&on(feature(LAKE))), Verdict::Won);
    }

    #[test]
    fn a_click_beside_everything_asked_is_ignored() {
        let w = nature();
        let mut g = asking(&w, &[Topic::Nature(Group::Rivers)], feature(2));
        // On Bigland, far from its river.
        let click = crate::thing::click_feature(&w, [0.9, 0.5], 1000.0, |id| {
            g.mark(Thing::Feature(id)) != Mark::Outside
        });
        assert_eq!(g.judge(&click), Verdict::Ignored);
        assert!(g.question().is_some());
    }

    #[test]
    fn namesakes_are_both_right_and_the_asked_one_turns_gray() {
        let mut w = nature();
        w.features[8].name = w.features[7].name.clone();
        let mut g = asking(&w, &[Topic::Nature(Group::Ranges)], feature(7));
        assert_eq!(g.judge(&on(feature(8))), Verdict::Found(feature(8)));
        assert_eq!([7, 8].map(|i| g.mark(feature(i))), [Mark::Found, Mark::Open]);
    }

    #[test]
    fn countries_and_nature_can_be_mixed() {
        let w = nature();
        let mixed = [Topic::Location, Topic::Capital, Topic::Nature(Group::Seas)];
        for seed in 0..50 {
            let g = Game::new(&w, &setup(&mixed), &Progress::default(), seed).unwrap();
            assert_eq!(g.total(), 4 + 4 + 3);
            assert!(g.questions.windows(2).all(|q| q[0].thing != q[1].thing));
            let seas = g.questions.iter().filter(|q| q.topic.group() == Some(Group::Seas));
            assert_eq!(seas.count(), 3);
        }
    }

    fn old_game(era: crate::history::Era, topic: Topic) -> (World, Game) {
        let setup = Setup { year: Some(era.year), ..setup(&[topic]) };
        let world = era.into_world(crate::fixtures::tiny_world());
        let game = Game::new(&world, &setup, &Progress::default(), 1).unwrap();
        (world, game)
    }

    #[test]
    fn a_game_on_an_old_map_is_won_by_clicking_each_state() {
        let (world, mut game) = old_game(crate::fixtures::tiny_era(), Topic::Location);
        let index = crate::spatial::SpatialIndex::new(&world);
        let click = |p| index.click(&world, p, 100.0, |_| true);
        assert_eq!(game.total(), 2);
        let sea = click([1.1, 1.1]);
        assert_eq!(game.judge(&sea), Verdict::Ignored, "off today's land");
        while let Some(question) = game.question() {
            let Thing::Place(id) = question.thing else { panic!("no state") };
            let verdict = game.judge(&click(world.places[id.index()].shape.label_at));
            assert!(matches!(verdict, Verdict::Found(_) | Verdict::Won), "{verdict:?}");
        }
        assert_eq!(game.found(), 2);
    }

    #[test]
    fn old_states_with_one_name_are_both_right() {
        let mut era = crate::fixtures::tiny_era();
        era.states[1].name = era.states[0].name.clone();
        let (_, game) = old_game(era, Topic::Location);
        assert_eq!(game.question().unwrap().answers.len(), 2);
    }

    #[test]
    fn two_states_with_one_capital_are_both_right() {
        let mut era = crate::fixtures::tiny_era();
        era.states[1].capital = era.states[0].capital.clone();
        let (_, mut game) = old_game(era, Topic::Capital);
        assert_eq!(game.total(), 2);
        let question = game.question().unwrap();
        assert_eq!(question.prompt, Prompt::Capital("Old City".into()));
        let asked = question.thing;
        let other = if asked == at(0) { at(1) } else { at(0) };
        assert_eq!(game.judge(&on(other)), Verdict::Found(other));
        assert_eq!(game.mark(asked), Mark::Found);
    }

    #[test]
    fn states_without_a_known_capital_are_not_right_for_each_other() {
        let (_, mut game) = old_game(crate::fixtures::tiny_era(), Topic::Capital);
        let lost = Verdict::Lost { clicked: Some(at(1)), answer: at(0) };
        assert_eq!((game.total(), game.judge(&on(at(1)))), (1, lost));
    }

    #[test]
    fn a_state_with_its_rulers_flag_is_right_for_it() {
        let (_, mut game) = old_game(crate::fixtures::tiny_era(), Topic::Flag);
        assert_eq!(game.total(), 1, "the colony is not asked for it");
        assert_eq!(game.question().unwrap().prompt, Prompt::Flag(vec![7]));
        assert_eq!(game.judge(&on(at(1))), Verdict::Won);
    }

    fn about_units(country: Option<&str>) -> Setup {
        Setup { country: country.map(Into::into), ..setup(&[Topic::Subdivision]) }
    }

    #[test]
    fn countries_take_turns_when_few_are_asked() {
        let world = unit_world_of(&[("KEN", 100), ("TZA", 3), ("FRA", 3)]);
        // How many questions each country has.
        let shares = |limit, pick, seed| {
            let setup = Setup { limit, pick, ..about_units(None) };
            let game = Game::new(&world, &setup, &Progress::default(), seed).unwrap();
            let mut shares = [0; 3];
            for question in &game.questions {
                let Thing::Place(id) = question.thing else { panic!("a unit") };
                shares[world.parts.as_ref().unwrap().home[id.index()].index()] += 1;
            }
            shares
        };
        for (seed, pick) in (0..20).flat_map(|s| [(s, Pick::Random), (s, Pick::WeakFirst)]) {
            assert_eq!(shares(Some(9), pick, seed), [3, 3, 3]);
            assert_eq!(shares(Some(50), pick, seed), [44, 3, 3]);
            assert_eq!(shares(None, pick, seed), [100, 3, 3]);
        }
        let order_of = |country, limit, seed| {
            let setup = Setup { limit, ..about_units(country) };
            let game = Game::new(&world, &setup, &Progress::default(), seed).unwrap();
            game.questions.iter().map(|q| q.thing).collect::<Vec<_>>()
        };
        let order = |seed| order_of(None, Some(9), seed);
        let (one, all) = (Some("KEN"), order_of(Some("KEN"), None, 1));
        assert_eq!(order_of(one, Some(9), 1), all[..9], "one country takes no turns");
        assert_eq!(order(1), order(1));
        assert_ne!(order(1), order(2));
        // What was taken is shuffled, so that the turns do not show.
        let turns: Vec<_> = order(1).chunks(3).map(<[_]>::to_vec).collect();
        let home = |thing: &Thing| match thing {
            Thing::Place(id) => world.parts.as_ref().unwrap().home[id.index()],
            Thing::Feature(_) => panic!("a unit"),
        };
        assert!(turns.windows(2).any(|w| w[0].iter().map(home).ne(w[1].iter().map(home))));
    }

    #[test]
    fn a_unit_names_its_country_only_if_there_are_several() {
        let world = unit_world_of(&[("KEN", 2), ("FRA", 1)]);
        let prompts = |setup: &Setup| {
            let game = Game::new(&world, setup, &Progress::default(), 1).unwrap();
            let mut prompts: Vec<_> = game.questions.iter().map(|q| q.prompt.clone()).collect();
            prompts.sort_by_key(|prompt| format!("{prompt:?}"));
            prompts
        };
        let unit = |name: &str, country: Option<&str>| Prompt::Unit {
            name: name.into(),
            country: country.map(Into::into),
        };
        let one = [unit("KEN 0", None), unit("KEN 1", None)];
        assert_eq!(prompts(&about_units(Some("KEN"))), one);
        // The names of the countries are those of the fixture.
        let all = [
            unit("FRA 0", Some("Enclavia")),
            unit("KEN 0", Some("Bigland")),
            unit("KEN 1", Some("Bigland")),
        ];
        assert_eq!(prompts(&about_units(None)), all);
        // The map has both countries, even if one question is asked.
        let short = Setup { limit: Some(1), ..about_units(None) };
        let [Prompt::Unit { country, .. }] = &prompts(&short)[..] else { panic!("a unit") };
        assert!(country.is_some());
        assert!(Game::new(&world, &about_units(Some("XXX")), &Progress::default(), 1).is_none());
    }

    #[test]
    fn namesakes_elsewhere_are_wrong() {
        let mut world = unit_world_of(&[("KEN", 1), ("FRA", 1)]);
        world.places.iter_mut().for_each(|p| p.name = "Eastern".into());
        let mut game = Game::new(&world, &about_units(None), &Progress::default(), 1).unwrap();
        let asked = answer(&game);
        let other = if asked == at(0) { at(1) } else { at(0) };
        let question = game.question().unwrap();
        assert_eq!(question.answers, [asked]);
        let key = &world.places[usize::from(asked != at(0))].key;
        assert_eq!(question.id, format!("subdivision:{key}"));
        let lost = Verdict::Lost { clicked: Some(other), answer: asked };
        assert_eq!(game.judge(&on(other)), lost);
    }
}
