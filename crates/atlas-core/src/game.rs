//! The rules of the game: what is asked, whether a click answers it, and the score.

use crate::continents::Continent;
use crate::lists::CountryList;
use crate::model::{PlaceId, World};
use crate::spatial::Click;

/// What is asked. Each has scores of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    FindPlaces,
}

impl Mode {
    /// The name that scores are kept under.
    pub fn id(self) -> &'static str {
        match self {
            Self::FindPlaces => "find-places",
        }
    }
}

/// What the player is shown.
#[derive(Clone, Debug, PartialEq)]
pub enum Prompt {
    Name(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub prompt: Prompt,
    pub answer: PlaceId,
}

/// How a place stands in a game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Open,
    Found,
    /// Takes no part.
    Outside,
    /// Clicked by mistake, which ended the game.
    Wrong,
    /// Should have been clicked instead.
    Answer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Ignored,
    Found,
    Won,
    Lost { clicked: PlaceId, answer: PlaceId },
}

pub struct Game {
    questions: Vec<Question>,
    /// How many are answered, which is also the number of the current one.
    found: usize,
    /// By place number.
    marks: Vec<Mark>,
    lost: bool,
}

impl Game {
    /// Asks for each place once. The same seed gives the same order. `None` without places.
    pub fn new(world: &World, places: &[PlaceId], seed: u64) -> Option<Self> {
        if places.is_empty() {
            return None;
        }
        let mut marks = vec![Mark::Outside; world.places.len()];
        for id in places {
            marks[id.index()] = Mark::Open;
        }
        let mut order = places.to_vec();
        shuffle(&mut order, seed);
        let ask = |answer: PlaceId| {
            let prompt = Prompt::Name(world.places[answer.index()].name.clone());
            Question { prompt, answer }
        };
        let questions = order.into_iter().map(ask).collect();
        Some(Self { questions, found: 0, marks, lost: false })
    }

    /// `None` once the game is over.
    pub fn question(&self) -> Option<&Question> {
        self.questions.get(self.found).filter(|_| !self.lost)
    }

    pub fn judge(&mut self, click: &Click) -> Verdict {
        let Some(answer) = self.question().map(|q| q.answer) else { return Verdict::Ignored };
        if click.reach.contains(&answer) {
            self.marks[answer.index()] = Mark::Found;
            self.found += 1;
            return if self.question().is_some() { Verdict::Found } else { Verdict::Won };
        }
        // The second half of a double-click is not a guess, even if other places are within reach.
        let last = self.found.checked_sub(1).map(|i| self.questions[i].answer);
        if last.is_some_and(|last| click.reach.contains(&last)) {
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

/// What the best score is kept under. Later options add further parts, but only when they are used, so
/// that scores from before stay valid.
pub fn score_key(mode: Mode, chosen: &[Continent], list: CountryList) -> String {
    let mut ids: Vec<_> = chosen.iter().map(|c| c.id()).collect();
    ids.sort_unstable();
    ids.dedup();
    let key = format!("{}:{}", mode.id(), ids.join("+"));
    // Scores from before there were lists are about everything.
    if list == CountryList::Everything { key } else { format!("{key}:{}", list.id()) }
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
    use crate::fixtures::tiny_world;

    const ALL: [PlaceId; 4] = [PlaceId(0), PlaceId(1), PlaceId(2), PlaceId(3)];

    fn game(seed: u64) -> Game {
        Game::new(&tiny_world(), &ALL, seed).unwrap()
    }

    fn on(id: PlaceId) -> Click {
        Click { on: Some(id), reach: vec![id] }
    }

    fn answer(g: &Game) -> PlaceId {
        g.question().unwrap().answer
    }

    /// Places that are neither asked now nor found.
    fn others(g: &Game) -> Vec<PlaceId> {
        ALL.into_iter().filter(|id| *id != answer(g) && g.mark(*id) == Mark::Open).collect()
    }

    #[test]
    fn finding_every_place_wins() {
        let mut g = game(1);
        let w = tiny_world();
        let mut asked = vec![];
        for expected in [Verdict::Found, Verdict::Found, Verdict::Found, Verdict::Won] {
            let id = answer(&g);
            assert_eq!(
                g.question().unwrap().prompt,
                Prompt::Name(w.places[id.index()].name.clone())
            );
            asked.push(id);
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
        let reach = ALL.to_vec();
        assert_eq!(g.judge(&Click { on: Some(others(&g)[0]), reach }), Verdict::Found);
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
        let b = g.questions[3].answer;
        let mut reach = vec![a, b];
        reach.sort();
        let click = Click { on: Some(b), reach };
        assert_eq!(g.judge(&click), Verdict::Ignored);
        let c = answer(&g);
        assert_eq!(g.judge(&on(c)), Verdict::Found);
        let asked = answer(&g);
        assert_eq!(g.judge(&click), Verdict::Lost { clicked: b, answer: asked });
    }

    #[test]
    fn only_the_given_places_take_part() {
        let mut g = Game::new(&tiny_world(), &[PlaceId(1)], 7).unwrap();
        assert_eq!((g.mark(PlaceId(0)), g.mark(PlaceId(1))), (Mark::Outside, Mark::Open));
        assert_eq!(g.judge(&on(PlaceId(0))), Verdict::Ignored);
        assert_eq!(g.judge(&on(PlaceId(1))), Verdict::Won);
        assert!(Game::new(&tiny_world(), &[], 7).is_none());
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
    fn a_score_is_kept_per_mode_and_set_of_continents() {
        use Continent::*;
        let key =
            |chosen: &[Continent]| score_key(Mode::FindPlaces, chosen, CountryList::Everything);
        assert_eq!(key(&[Europe, Asia, Europe]), "find-places:asia+europe");
        assert_eq!(key(&[Asia, Europe]), "find-places:asia+europe");
        assert_ne!(key(&[Asia]), key(&[Europe]));
        let keys = CountryList::ALL.map(|list| score_key(Mode::FindPlaces, &[Asia], list));
        assert_eq!(keys[0], "find-places:asia:iso-3166");
        assert_eq!(keys[4], "find-places:asia", "scores from before there were lists stay");
        assert_eq!(std::collections::HashSet::from(keys).len(), 5);
    }
}
