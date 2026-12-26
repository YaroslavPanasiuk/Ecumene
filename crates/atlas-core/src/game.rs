//! The rules of the game: what is asked, whether a click answers it, and the score.

use std::collections::HashMap;

use crate::model::{Place, PlaceId, World};
use crate::setup::{Catalog, Setup, Topic, same_flag};
use crate::spatial::Click;

/// What the player is shown.
#[derive(Clone, Debug, PartialEq)]
pub enum Prompt {
    Name(String),
    /// A PNG image.
    Flag(Vec<u8>),
    Capital(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub prompt: Prompt,
    /// What it is about.
    pub place: PlaceId,
    /// Everything that it fits, such as two places with the same capital.
    pub answers: Vec<PlaceId>,
}

/// How a place stands in a game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// A click on it means something, even if it was right before.
    Open,
    /// Has no questions left. Clicks on it are ignored.
    Found,
    /// Takes no part.
    Outside,
    /// Clicked by mistake, which ended the game.
    Wrong,
    /// Should have been clicked instead.
    Answer,
    /// Was right just now, but is still open. The rules do not use it; it is for showing.
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Ignored,
    /// What was clicked.
    Found(PlaceId),
    Won,
    Lost {
        clicked: PlaceId,
        answer: PlaceId,
    },
}

pub struct Game {
    questions: Vec<Question>,
    /// How many are answered, which is also the number of the current one.
    found: usize,
    /// By place number.
    marks: Vec<Mark>,
    /// How many questions each place still has, by its number.
    left: Vec<usize>,
    gray_out: bool,
    lost: bool,
}

impl Game {
    /// Asks each question once. The world must be today's, with the places of the chosen list. The same seed
    /// gives the same order. `None` without questions.
    pub fn new(world: &World, setup: &Setup, seed: u64) -> Option<Self> {
        let catalog = Catalog::new(world);
        let places = catalog.places(setup);
        let mut drawn = catalog.questions(setup);
        shuffle(&mut drawn, seed);
        drawn.truncate(catalog.total(setup));
        if drawn.is_empty() {
            return None;
        }
        let mut marks = vec![Mark::Outside; world.places.len()];
        for id in &places {
            marks[id.index()] = Mark::Open;
        }
        let mut left = vec![0; world.places.len()];
        for (id, _) in &drawn {
            left[id.index()] += 1;
        }
        let ask = |(id, topic)| question(world, &places, id, topic);
        let questions = space_out(drawn).into_iter().map(ask).collect();
        Some(Self { questions, found: 0, marks, left, gray_out: setup.gray_out, lost: false })
    }

    /// `None` once the game is over.
    pub fn question(&self) -> Option<&Question> {
        self.questions.get(self.found).filter(|_| !self.lost)
    }

    pub fn judge(&mut self, click: &Click) -> Verdict {
        let Some(question) = self.question() else { return Verdict::Ignored };
        let answer = question.place;
        let is_right = |id: &PlaceId| question.answers.contains(id);
        let right = click.on.filter(is_right).or(click.reach.iter().copied().find(is_right));
        if let Some(clicked) = right {
            self.left[answer.index()] -= 1;
            if self.gray_out && self.left[answer.index()] == 0 {
                self.marks[answer.index()] = Mark::Found;
            }
            self.found += 1;
            let more = self.question().is_some();
            return if more { Verdict::Found(clicked) } else { Verdict::Won };
        }
        // A gray place can be clicked safely right after it was found, even if others are within reach.
        let last = self.found.checked_sub(1).map(|i| self.questions[i].place);
        let is_done = |id: &PlaceId| self.mark(*id) == Mark::Found && click.reach.contains(id);
        if last.as_ref().is_some_and(is_done) {
            return Verdict::Ignored;
        }
        match click.on {
            Some(clicked) if self.mark(clicked) == Mark::Open => {
                self.marks[clicked.index()] = Mark::Wrong;
                self.marks[answer.index()] = Mark::Answer;
                self.lost = true;
                Verdict::Lost { clicked, answer }
            }
            _ => Verdict::Ignored,
        }
    }

    /// The score.
    pub fn found(&self) -> usize {
        self.found
    }

    pub fn total(&self) -> usize {
        self.questions.len()
    }

    pub fn mark(&self, place: PlaceId) -> Mark {
        self.marks.get(place.index()).copied().unwrap_or(Mark::Outside)
    }
}

/// `among` are the places that take part.
fn question(world: &World, among: &[PlaceId], id: PlaceId, topic: Topic) -> Question {
    let place = &world.places[id.index()];
    let fits = |other: &Place| match topic {
        Topic::Location => other.name == place.name,
        Topic::Capital => other.facts.capital == place.facts.capital,
        Topic::Flag => same_flag(place, other),
    };
    let answers = among.iter().copied().filter(|o| fits(&world.places[o.index()])).collect();
    let prompt = match topic {
        Topic::Location => Prompt::Name(place.name.clone()),
        Topic::Capital => Prompt::Capital(place.facts.capital.clone().unwrap_or_default()),
        Topic::Flag => Prompt::Flag(place.flag_png.clone().unwrap_or_default()),
    };
    Question { prompt, place: id, answers }
}

/// Keeps questions about the same place apart where possible, and otherwise their order.
fn space_out(mut rest: Vec<(PlaceId, Topic)>) -> Vec<(PlaceId, Topic)> {
    let mut left: HashMap<PlaceId, usize> = HashMap::new();
    for (id, _) in &rest {
        *left.entry(*id).or_default() += 1;
    }
    let mut out: Vec<(PlaceId, Topic)> = Vec::with_capacity(rest.len());
    while !rest.is_empty() {
        let last = out.last().map(|(id, _)| *id);
        // A place with more than half of the questions has to come now, or some would meet at the end.
        let urgent = |id: PlaceId| left[&id] * 2 > rest.len();
        let allowed = |(id, _): &(PlaceId, Topic)| Some(*id) != last;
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

/// Fisher–Yates, with numbers from SplitMix64.
fn shuffle<T>(items: &mut [T], mut seed: u64) {
    let mut random = || {
        seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (seed ^ (seed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    };
    for i in (1..items.len()).rev() {
        items.swap(i, (random() % (i as u64 + 1)) as usize);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::continents::Continent;
    use crate::fixtures::tiny_world;
    use crate::lists::CountryList;

    const ALL: [PlaceId; 4] = [PlaceId(0), PlaceId(1), PlaceId(2), PlaceId(3)];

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
            limit: None,
            gray_out: true,
        }
    }

    fn game(seed: u64) -> Game {
        Game::new(&world(), &setup(&[Topic::Location]), seed).unwrap()
    }

    fn on(id: PlaceId) -> Click {
        Click { on: Some(id), reach: vec![id] }
    }

    fn answer(g: &Game) -> PlaceId {
        g.question().unwrap().place
    }

    /// Places that are neither asked now nor found.
    fn others(g: &Game) -> Vec<PlaceId> {
        ALL.into_iter().filter(|id| *id != answer(g) && g.mark(*id) == Mark::Open).collect()
    }

    #[test]
    fn finding_every_place_wins() {
        let mut g = game(1);
        let w = world();
        let mut asked = vec![];
        for last in [false, false, false, true] {
            let id = answer(&g);
            assert_eq!(
                g.question().unwrap().prompt,
                Prompt::Name(w.places[id.index()].name.clone())
            );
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
        assert_eq!(g.judge(&on(clicked)), Verdict::Lost { clicked, answer });
        assert_eq!((g.mark(clicked), g.mark(answer)), (Mark::Wrong, Mark::Answer));
        assert_eq!((g.found(), g.question()), (1, None));
        assert_eq!(g.judge(&on(answer)), Verdict::Ignored);
        assert_eq!(g.found(), 1);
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
        let b = g.questions[3].place;
        let mut reach = vec![a, b];
        reach.sort();
        let click = Click { on: Some(b), reach };
        assert_eq!(g.judge(&click), Verdict::Ignored);
        let c = answer(&g);
        assert_eq!(g.judge(&on(c)), Verdict::Found(c));
        let asked = answer(&g);
        assert_eq!(g.judge(&click), Verdict::Lost { clicked: b, answer: asked });
    }

    #[test]
    fn only_the_chosen_places_take_part() {
        let europe = Setup { continents: vec![Continent::Europe], ..setup(&[Topic::Location]) };
        let mut g = Game::new(&world(), &europe, 7).unwrap();
        assert_eq!((g.mark(PlaceId(0)), g.mark(PlaceId(2))), (Mark::Outside, Mark::Open));
        assert_eq!(g.judge(&on(PlaceId(0))), Verdict::Ignored);
        assert_eq!(g.judge(&on(PlaceId(2))), Verdict::Won);
        let nowhere = Setup { continents: vec![], ..europe };
        assert!(Game::new(&world(), &nowhere, 7).is_none());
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
        let europe = Setup { continents: vec![Continent::Europe], ..setup(&Topic::ALL) };
        let mut g = Game::new(&world(), &europe, 3).unwrap();
        let france = PlaceId(2);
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
        let mut g = Game::new(&world(), &two, 1).unwrap();
        assert_eq!(g.total(), 2);
        assert_eq!(others(&g).len(), 3, "nothing shows which places come up");
        let drawn: Vec<PlaceId> = g.questions.iter().map(|q| q.place).collect();
        assert_eq!(g.judge(&on(drawn[0])), Verdict::Found(drawn[0]));
        assert_eq!(g.judge(&on(drawn[1])), Verdict::Won);
        let mut g = Game::new(&world(), &two, 1).unwrap();
        let clicked = ALL.into_iter().find(|id| !drawn.contains(id)).unwrap();
        assert_eq!(g.judge(&on(clicked)), Verdict::Lost { clicked, answer: drawn[0] });
    }

    #[test]
    fn an_answered_place_with_questions_left_can_be_a_mistake() {
        let mut g = Game::new(&world(), &setup(&Topic::ALL), 1).unwrap();
        let clicked = answer(&g);
        g.judge(&on(clicked));
        let answer = answer(&g);
        assert_eq!(g.judge(&on(clicked)), Verdict::Lost { clicked, answer });
    }

    #[test]
    fn without_graying_out_a_finished_place_is_a_mistake() {
        let plain = Setup { gray_out: false, ..setup(&[Topic::Location]) };
        let mut g = Game::new(&world(), &plain, 1).unwrap();
        let clicked = answer(&g);
        assert_eq!(g.judge(&on(clicked)), Verdict::Found(clicked));
        assert_eq!(g.mark(clicked), Mark::Open);
        let answer = answer(&g);
        assert_eq!(g.judge(&on(clicked)), Verdict::Lost { clicked, answer });
    }

    #[test]
    fn the_same_place_is_not_asked_twice_in_a_row() {
        for limit in [None, Some(4)] {
            for seed in 0..200 {
                let some = Setup { limit, ..setup(&Topic::ALL) };
                let g = Game::new(&world(), &some, seed).unwrap();
                let places: Vec<PlaceId> = g.questions.iter().map(|q| q.place).collect();
                let repeats = places.windows(2).filter(|w| w[0] == w[1]).count();
                // Three of four questions may be about one place.
                let most = ALL.map(|id| places.iter().filter(|p| **p == id).count());
                let needed = (most.into_iter().max().unwrap() * 2).saturating_sub(places.len() + 1);
                assert_eq!(repeats, needed, "{places:?}");
            }
        }
    }

    #[test]
    fn places_that_share_a_capital_are_both_right() {
        let mut w = world();
        for place in &mut w.places[..2] {
            place.facts.capital = Some("Kingston".into());
        }
        let africa = Setup { continents: vec![Continent::Africa], ..setup(&[Topic::Capital]) };
        let mut g = Game::new(&w, &africa, 1).unwrap();
        let (asked, other) = (answer(&g), others(&g)[0]);
        assert_eq!(g.judge(&on(other)), Verdict::Found(other));
        assert_eq!(g.mark(asked), Mark::Found, "the question was about this one");
        assert_eq!(answer(&g), other);
    }

    #[test]
    fn flags_that_look_alike_are_both_right() {
        let answers = |w: &World, continents: &[Continent], of: PlaceId| {
            let setup = Setup { continents: continents.to_vec(), ..setup(&[Topic::Flag]) };
            let g = Game::new(w, &setup, 1).unwrap();
            g.questions.iter().find(|q| q.place == of).unwrap().answers.clone()
        };
        let w = world_of(["ROU", "TCD", "FRA", "REU"]);
        let [romania, chad, france, reunion] = ALL;
        assert_eq!(answers(&w, &Continent::ALL, romania), [romania, chad]);
        assert_eq!(answers(&w, &Continent::ALL, chad), [romania, chad]);
        assert_eq!(answers(&w, &[Continent::Europe], romania), [romania]);
        assert_eq!(answers(&w, &Continent::ALL, france), [france]);
        let mut same = w.clone();
        same.places[3].flag_png = same.places[2].flag_png.clone();
        same.places[3].sovereign = Some(france);
        assert_eq!(answers(&same, &Continent::ALL, france), [france, reunion]);
        let mut copy = w;
        copy.places[3].key = "SHN".into();
        copy.places[3].sovereign = Some(france);
        assert_eq!(answers(&copy, &Continent::ALL, france), [france, reunion], "another file");
    }
}
