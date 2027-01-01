//! What a game can ask, and what the player chose of it.

use crate::continents::Continent;
use crate::geography::{FAMOUS_RANK, Feature, FeatureId, Group};
use crate::history::{Known, YEARS_WITH_CONTINENTS};
use crate::lists::CountryList;
use crate::model::{Place, PlaceId, World};
use crate::progress::{self, Progress};
use crate::ready::Ready;
use crate::thing::Thing;

/// What a question shows. The answer is always something on the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Topic {
    Location,
    Flag,
    Capital,
    /// The name of a natural place.
    Nature(Group),
    /// The name of a first-level subdivision. It is asked alone.
    Subdivision,
}

impl Topic {
    /// Those about countries.
    pub const COUNTRIES: [Self; 3] = [Self::Location, Self::Flag, Self::Capital];

    /// The name used in settings and for scores. The first is from when it was the only one.
    pub fn id(self) -> &'static str {
        match self {
            Self::Location => "find-places",
            Self::Flag => "flag",
            Self::Capital => "capital",
            Self::Nature(group) => group.id(),
            Self::Subdivision => "subdivision",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        let mut named = Self::COUNTRIES.into_iter().chain([Self::Subdivision]);
        let named = named.find(|topic| topic.id() == id);
        named.or_else(|| Group::from_id(id).map(Self::Nature))
    }

    /// Nothing for topics about countries and subdivisions.
    pub fn group(self) -> Option<Group> {
        match self {
            Self::Nature(group) => Some(group),
            _ => None,
        }
    }
}

/// Which questions come, and in what order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pick {
    #[default]
    Random,
    /// The less the player knows something, the sooner it tends to come.
    WeakFirst,
    /// Only what was missed and is not learnt yet, until each is answered rightly. Lives mean nothing.
    Mistakes,
}

impl Pick {
    pub const ALL: [Self; 3] = [Self::Random, Self::WeakFirst, Self::Mistakes];

    /// The name used in settings and for scores.
    pub fn id(self) -> &'static str {
        match self {
            Self::Random => "random",
            Self::WeakFirst => "weak-first",
            Self::Mistakes => "mistakes",
        }
    }

    /// Anything unknown is random.
    pub fn from_id(id: &str) -> Self {
        Self::ALL.into_iter().find(|pick| pick.id() == id).unwrap_or_default()
    }
}

/// What the player chose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    pub topics: Vec<Topic>,
    pub list: CountryList,
    pub continents: Vec<Continent>,
    /// One country by its key, whose subdivisions are asked instead of those of the continents.
    pub country: Option<String>,
    /// How many questions there are at most, or nothing for all. Never 0.
    pub limit: Option<u32>,
    /// Whether places turn gray once they are done.
    pub gray_out: bool,
    /// Whether only famous natural places are asked. It says nothing about countries.
    pub famous: bool,
    /// The year of an old map, or nothing for today's. The list and `famous` say nothing about old states, and
    /// neither do topics that their map does not have.
    pub year: Option<i32>,
    /// How long each question may take, or nothing for any time. Never 0.
    pub seconds: Option<u32>,
    /// How many mistakes end the game, or nothing if none do. Never 0. It says nothing about games that repeat.
    pub lives: Option<u32>,
    /// Whether missed questions come back until each is answered rightly, also if `pick` does not say so.
    pub repeat: bool,
    pub pick: Pick,
}

impl Setup {
    /// Whether it matters on the chosen map where something is.
    pub fn has_continents(&self) -> bool {
        self.year.is_none_or(|year| YEARS_WITH_CONTINENTS.contains(&year))
    }

    /// Whether anything is asked about countries.
    pub fn has_countries(&self) -> bool {
        self.topics.iter().any(|t| Topic::COUNTRIES.contains(t))
    }

    /// Whether it is about subdivisions, and so about nothing else.
    pub fn has_units(&self) -> bool {
        self.topics.contains(&Topic::Subdivision)
    }

    /// Whether missed questions come back until each is answered rightly.
    pub fn repeats(&self) -> bool {
        self.repeat || self.pick == Pick::Mistakes
    }

    /// Whether there is more to say about lives than that the first mistake ends the game.
    pub fn has_lives(&self) -> bool {
        self.lives != Some(1) && !self.repeats()
    }

    /// Whether there is a best score. Every game that repeats would have a full one.
    pub fn has_score(&self) -> bool {
        !self.repeats()
    }

    /// How many questions the limit leaves of those there are.
    pub fn limited(&self, available: usize) -> usize {
        self.limit.map_or(available, |limit| available.min(limit as usize))
    }
}

/// Flags that cannot be told apart fairly.
pub const ALIKE: &[&[&str]] = &[&["ROU", "TCD"], &["IDN", "MCO"]];

/// The same for states of an earlier year, by name.
pub const ALIKE_OLD: &[(i32, &[&str])] = &[
    // Plain red.
    (
        1815,
        &[
            "House of Khalifa",
            "Omani Slave Coast",
            "Sharifian Empire",
            "Sultanate of Kedah",
            "Sultanate of Oman",
        ],
    ),
    (1880, &["Sharifian Empire", "Sultanate of Oman"]),
    // Plain yellow.
    (1880, &["Nguyễn Dynasty", "Sultanate of Brunei"]),
    (1880, &["Republic of Colombia", "Republic of Ecuador"]),
    (1989, &["Principality of Monaco", "Republic of Indonesia"]),
];

/// Territories with the flag of their ruler, but in another file.
const RULERS_FLAG: &[&str] = &["SHN", "UMI"];

#[derive(Clone, Debug)]
struct Entry {
    thing: Thing,
    /// Stays the same in newer data.
    key: String,
    /// Those that a country is in. Natural places need none.
    lists: Vec<CountryList>,
    continents: Vec<Continent>,
    topics: Vec<Topic>,
    /// Always so for countries and units.
    is_famous: bool,
    /// The key of the country of a unit. Nothing for all else.
    country: Option<String>,
}

impl Entry {
    fn unit(thing: Thing, key: &str, country: &str) -> Self {
        Self {
            thing,
            key: key.into(),
            lists: vec![],
            continents: continents_of(country),
            topics: vec![Topic::Subdivision],
            is_famous: true,
            country: Some(country.into()),
        }
    }
}

/// A country whose units can be played. `units` are their keys.
#[derive(Clone, Debug)]
pub struct Playable {
    pub key: String,
    pub is_checked: bool,
    pub units: Vec<String>,
}

/// What can be asked about one map. The menu counts with it and the game asks from it, so that both
/// agree. It is small, so that the menu needs no world.
#[derive(Clone, Debug, Default)]
pub struct Catalog {
    /// Nothing for today.
    year: Option<i32>,
    entries: Vec<Entry>,
}

impl Catalog {
    /// What can be asked about the states of an earlier year, in order.
    pub fn of_year(year: i32, states: &[Known]) -> Self {
        let has_continents = YEARS_WITH_CONTINENTS.contains(&year);
        let topics = |known: &Known| {
            let has = |topic: &Topic| match topic {
                Topic::Location => true,
                Topic::Flag => known.flag,
                Topic::Capital => known.capital,
                Topic::Nature(_) | Topic::Subdivision => false,
            };
            Topic::COUNTRIES.into_iter().filter(has).collect()
        };
        let entry = |(i, known): (usize, &Known)| Entry {
            thing: Thing::Place(PlaceId(i as u16)),
            key: known.name.clone(),
            lists: CountryList::ALL.to_vec(),
            // Where a state is does not matter in the other years, so it is everywhere.
            continents: if has_continents {
                known.continents.clone()
            } else {
                Continent::ALL.to_vec()
            },
            topics: topics(known),
            is_famous: true,
            country: None,
        };
        Self { year: Some(year), entries: states.iter().enumerate().map(entry).collect() }
    }

    /// What can be asked about subdivisions, with each unit numbered in the order given.
    pub fn of_units(countries: &[Playable]) -> Self {
        let units = countries.iter().flat_map(|c| c.units.iter().map(move |unit| (c, unit)));
        let entry = |(i, (country, unit)): (usize, (&Playable, &String))| {
            Entry::unit(Thing::Place(PlaceId(i as u16)), unit, &country.key)
        };
        Self { year: None, entries: units.enumerate().map(entry).collect() }
    }

    /// Takes the world of an earlier year, or today's with all places or those of one list, or one of units.
    pub fn new(world: &World) -> Self {
        if let Some(old) = &world.old {
            let known = |p: &Place| Known {
                name: p.key.clone(),
                continents: p.past.as_ref().map(|p| p.continents.clone()).unwrap_or_default(),
                capital: can_ask(world, p, Topic::Capital),
                flag: can_ask(world, p, Topic::Flag),
            };
            let states: Vec<Known> = world.places.iter().map(known).collect();
            return Self::of_year(old.year, &states);
        }
        if let Some(parts) = &world.parts {
            let entry = |(place, home): (&Place, &PlaceId)| {
                let country = &parts.countries.places[home.index()].key;
                Entry::unit(Thing::Place(place.id), &place.key, country)
            };
            let entries = world.places.iter().zip(&parts.home).map(entry).collect();
            return Self { year: None, entries };
        }
        let entry = |place: &Place| Entry {
            thing: Thing::Place(place.id),
            key: place.key.clone(),
            lists: CountryList::ALL.into_iter().filter(|list| list.has(place)).collect(),
            continents: continents_of(&place.key),
            topics: Topic::COUNTRIES.into_iter().filter(|t| can_ask(world, place, *t)).collect(),
            is_famous: true,
            country: None,
        };
        let natural = |(i, f): (usize, &Feature)| {
            Some(Entry {
                thing: Thing::Feature(FeatureId(i as u16)),
                key: f.key.clone(),
                lists: vec![],
                continents: f.play.as_ref().filter(|_| !f.name.is_empty())?.continents.clone(),
                topics: vec![Topic::Nature(f.kind.group())],
                is_famous: f.rank <= FAMOUS_RANK,
                country: None,
            })
        };
        let nature = world.features.iter().enumerate().filter_map(natural);
        Self { year: None, entries: world.places.iter().map(entry).chain(nature).collect() }
    }

    /// The topics about countries that have a question on this map, in the order of `Topic::COUNTRIES`.
    pub fn topics(&self) -> Vec<Topic> {
        let has = |topic: &Topic| self.entries.iter().any(|e| e.topics.contains(topic));
        Topic::COUNTRIES.into_iter().filter(has).collect()
    }

    /// The setup without what means nothing on this map.
    pub fn effective(&self, setup: &Setup) -> Setup {
        let mut setup = setup.clone();
        if setup.has_units() {
            setup.topics = vec![Topic::Subdivision];
            setup.year = None;
            setup.list = CountryList::Everything;
            setup.famous = true;
            if setup.country.is_some() {
                setup.continents = Continent::ALL.to_vec();
            }
            setup.continents.retain(|c| Continent::offered(true).contains(c));
        } else {
            setup.country = None;
        }
        if setup.year.is_some() {
            let on_map = self.topics();
            if on_map == [Topic::Location] {
                setup.topics = on_map;
            } else {
                setup.topics.retain(|topic| on_map.contains(topic));
            }
            setup.list = CountryList::Everything;
            setup.famous = true;
        }
        if !setup.has_continents() {
            setup.continents = Continent::ALL.to_vec();
        }
        setup
    }

    fn entries(&self, setup: &Setup) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(move |e| {
            let is_chosen = match e.thing {
                Thing::Place(_) if e.country.is_some() => {
                    setup.has_units() && (setup.country.is_none() || setup.country == e.country)
                }
                Thing::Place(_) => setup.has_countries() && e.lists.contains(&setup.list),
                Thing::Feature(_) => {
                    e.topics.iter().any(|t| setup.topics.contains(t))
                        && (e.is_famous || !setup.famous)
                }
            };
            is_chosen && e.continents.iter().any(|c| setup.continents.contains(c))
        })
    }

    /// Everything that takes part, also places that no question is about.
    pub fn things(&self, setup: &Setup) -> Vec<Thing> {
        let setup = &self.effective(setup);
        self.entries(setup).map(|e| e.thing).collect()
    }

    /// Everything that fits, whatever the limit and whatever the player knows.
    pub fn questions(&self, setup: &Setup) -> Vec<(Thing, Topic)> {
        self.questions_where(setup, |_, _| true)
    }

    /// What the game chooses from: all questions, or only those that were mistakes.
    pub fn asked(&self, setup: &Setup, progress: &Progress) -> Vec<(Thing, Topic)> {
        let is_mistake = |e: &Entry, t| progress.is_mistake(&progress::id(t, self.year, &e.key));
        self.questions_where(setup, |e, t| setup.pick != Pick::Mistakes || is_mistake(e, t))
    }

    fn questions_where(
        &self,
        setup: &Setup,
        fits: impl Fn(&Entry, Topic) -> bool,
    ) -> Vec<(Thing, Topic)> {
        let setup = &self.effective(setup);
        let asked = |e: &Entry| {
            let topics = e.topics.iter().filter(|t| setup.topics.contains(t) && fits(e, **t));
            topics.map(|t| (e.thing, *t)).collect::<Vec<_>>()
        };
        self.entries(setup).flat_map(asked).collect()
    }

    pub fn available(&self, setup: &Setup) -> usize {
        self.questions(setup).len()
    }

    /// How many questions the game has, unless it is about mistakes.
    pub fn total(&self, setup: &Setup) -> usize {
        setup.limited(self.available(setup))
    }

    /// Whether two setups ask the same in the same way. Unlike for best scores, choices that mean nothing in a
    /// game that repeats make no difference.
    pub fn same_game(&self, a: &Setup, b: &Setup) -> bool {
        let key = |setup: &Setup| {
            let mut setup = setup.clone();
            if setup.repeats() {
                setup.lives = Some(1);
            }
            setup.repeat &= setup.pick != Pick::Mistakes;
            self.key(&setup)
        };
        self.effective(a).year == self.effective(b).year && key(a) == key(b)
    }

    /// Whether this is one of the games that are always offered.
    pub fn is_ready_made(&self, setup: &Setup) -> bool {
        Ready::ALL.iter().any(|ready| self.same_game(setup, &ready.setup()))
    }

    /// What the best score is kept under. Games that are the same have the same key. Parts are only added
    /// where they matter, so that scores from before there were such choices stay valid.
    pub fn key(&self, setup: &Setup) -> String {
        let setup = &self.effective(setup);
        let is_asked = |e: &&Entry| e.topics.iter().any(|t| setup.topics.contains(t));
        let asked: Vec<&Entry> = self.entries(setup).filter(is_asked).collect();
        let homes: Vec<Continent> = asked.iter().flat_map(|e| e.continents.clone()).collect();
        let has_nature = setup.topics.iter().any(|t| t.group().is_some());
        // Seas are in several continents, so that others may ask for the same ones. All that add nothing
        // are named, and not only those that were chosen.
        let adds_nothing = |c: Continent| {
            let alone = Setup { continents: vec![c], ..setup.clone() };
            let things: Vec<Thing> = asked.iter().map(|e| e.thing).collect();
            self.entries(&alone).filter(is_asked).all(|e| things.contains(&e.thing))
        };
        let used = Continent::ALL.into_iter().filter(|c| homes.contains(c));
        let used =
            used.filter(|c| setup.continents.contains(c) || (has_nature && adds_nothing(*c)));
        let mut key = joined(setup.topics.iter().map(|t| t.id()));
        if let Some(year) = setup.year {
            key += &format!("@{year}");
        }
        if let Some(country) = &setup.country {
            key += &format!(":{country}");
        } else if setup.has_continents() {
            key += &format!(":{}", joined(used.map(|c| c.id())));
        }
        let famous = Setup { famous: true, ..setup.clone() };
        if self.available(&famous) < self.available(setup) {
            key += ":all-ranks";
        }
        if setup.has_countries() && setup.list != CountryList::Everything {
            key += &format!(":{}", setup.list.id());
        }
        let total = self.total(setup);
        if total < self.available(setup) {
            key += &format!(":limit-{total}");
        }
        if !setup.gray_out {
            key += ":no-gray";
        }
        if let Some(seconds) = setup.seconds {
            key += &format!(":time-{seconds}");
        }
        match setup.lives {
            None => key += ":lives-unlimited",
            Some(lives) if lives > 1 => key += &format!(":lives-{lives}"),
            Some(_) => {}
        }
        if setup.pick != Pick::Random {
            key += &format!(":{}", setup.pick.id());
        }
        if setup.repeat {
            key += ":repeat";
        }
        key
    }
}

fn joined<'a>(ids: impl Iterator<Item = &'a str>) -> String {
    let mut ids: Vec<&str> = ids.collect();
    ids.sort_unstable();
    ids.dedup();
    ids.join("+")
}

/// Those that the place with this key is in.
fn continents_of(key: &str) -> Vec<Continent> {
    Continent::ALL.into_iter().filter(|c| c.has(key)).collect()
}

/// Whether a flag could be that of either place of a world.
pub(crate) fn same_flag(world: &World, a: &Place, b: &Place) -> bool {
    let has_rulers = |of: &Place, ruler: &Place| {
        RULERS_FLAG.contains(&of.key.as_str()) && of.sovereign == Some(ruler.id)
    };
    let alike = |keys: &&[&str]| [a, b].iter().all(|p| keys.contains(&p.key.as_str()));
    // The key of an old state is its name.
    let are_alike = match &world.old {
        Some(old) => ALIKE_OLD.iter().any(|(year, names)| *year == old.year && alike(names)),
        None => ALIKE.iter().any(alike),
    };
    a.id == b.id
        || (a.flag().is_some() && a.flag() == b.flag())
        || has_rulers(a, b)
        || has_rulers(b, a)
        || are_alike
}

/// Whether there is a question about a place of today or of an earlier year.
pub(crate) fn can_ask(world: &World, place: &Place, topic: Topic) -> bool {
    match topic {
        Topic::Nature(_) | Topic::Subdivision => false,
        Topic::Location => true,
        Topic::Capital => place.capital().is_some(),
        Topic::Flag => {
            let ruler = place.sovereign.map(|id| &world.places[id.index()]);
            place.flag().is_some()
                && ruler.is_none_or(|ruler| ruler.flag() != place.flag())
                && !RULERS_FLAG.contains(&place.key.as_str())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::continents::Continent::*;
    use crate::fixtures::{playable_world, tiny_era, tiny_world, unit_world_of};
    use crate::geography::Group;
    use crate::history::Era;
    use crate::model::PlaceId;
    use crate::model::World;
    use Topic::*;

    fn setup(topics: &[Topic], continents: &[Continent]) -> Setup {
        Setup {
            topics: topics.to_vec(),
            list: CountryList::Everything,
            continents: continents.to_vec(),
            country: None,
            limit: None,
            gray_out: true,
            famous: true,
            year: None,
            seconds: None,
            lives: Some(1),
            repeat: false,
            pick: Pick::Random,
        }
    }

    /// Kenya, Tanzania without a flag or capital, France, and Antarctica without a flag.
    fn world() -> World {
        let mut w = tiny_world();
        for (place, key) in w.places.iter_mut().zip(["KEN", "TZA", "FRA", "ATA"]) {
            place.key = key.into();
        }
        w.places[0].flag_png = Some(vec![1]);
        w.places[2].flag_png = Some(vec![2]);
        w.places[1].facts.capital = None;
        w
    }

    #[test]
    fn places_without_a_flag_or_capital_are_not_asked_for_it() {
        let catalog = Catalog::new(&world());
        let (kenya, tanzania) = (Thing::Place(PlaceId(0)), Thing::Place(PlaceId(1)));
        let expected = [(kenya, Location), (kenya, Flag), (kenya, Capital), (tanzania, Location)];
        assert_eq!(catalog.questions(&setup(&Topic::COUNTRIES, &[Africa])), expected);
        let taking_part = catalog.things(&setup(&[Flag], &[Africa]));
        assert_eq!(taking_part, [kenya, tanzania], "a place can be a mistake without a question");
    }

    #[test]
    fn a_territory_with_its_rulers_flag_is_not_asked_for_it() {
        let flags = |key: &str, flag: u8| {
            let mut w = world();
            w.places[1].key = key.into();
            w.places[1].sovereign = Some(PlaceId(0));
            w.places[1].flag_png = Some(vec![flag]);
            let asked = Catalog::new(&w).questions(&setup(&[Flag], &Continent::ALL));
            asked.iter().filter(|(id, _)| *id == Thing::Place(PlaceId(1))).count()
        };
        assert_eq!(flags("REU", 1), 0);
        assert_eq!(flags("MYT", 3), 1);
        assert_eq!([flags("SHN", 3), flags("UMI", 3)], [0, 0], "the same flag in another file");
    }

    #[test]
    fn a_limit_never_adds_questions() {
        let catalog = Catalog::new(&world());
        let total = |limit| catalog.total(&Setup { limit, ..setup(&Topic::COUNTRIES, &[Africa]) });
        assert_eq!([None, Some(3), Some(4), Some(500)].map(total), [4, 3, 4, 4]);
    }

    #[test]
    fn keys_tell_games_apart() {
        let catalog = Catalog::new(&world());
        let key = |setup: Setup| catalog.key(&setup);
        let africa = || setup(&[Location], &[Africa]);
        assert_eq!(key(africa()), "find-places:africa");
        let both = "find-places:africa+europe";
        assert_eq!(key(setup(&[Location], &[Europe, Africa, Europe])), both);
        let all = "capital+find-places+flag:africa";
        assert_eq!(key(setup(&[Location, Flag, Capital], &[Africa])), all);
        assert_eq!(key(setup(&[Flag, Capital, Location, Flag], &[Africa])), all);
        let list = CountryList::Iso;
        assert_eq!(key(Setup { list, ..africa() }), "find-places:africa:iso-3166");
        assert_eq!(key(Setup { limit: Some(2), ..africa() }), "find-places:africa");
        assert_eq!(key(Setup { limit: Some(1), ..africa() }), "find-places:africa:limit-1");
        assert_eq!(key(Setup { gray_out: false, ..africa() }), "find-places:africa:no-gray");
        let everything = Setup { list, limit: Some(1), gray_out: false, ..africa() };
        assert_eq!(key(everything), "find-places:africa:iso-3166:limit-1:no-gray");
    }

    #[test]
    fn time_and_lives_have_records_of_their_own() {
        let catalog = Catalog::new(&world());
        let key = |seconds, lives, gray_out| {
            catalog.key(&Setup {
                seconds,
                lives: Some(lives),
                gray_out,
                ..setup(&[Location], &[Africa])
            })
        };
        assert_eq!(key(None, 1, true), "find-places:africa");
        assert_eq!(key(Some(10), 1, true), "find-places:africa:time-10");
        assert_eq!(key(None, 3, true), "find-places:africa:lives-3");
        assert_eq!(key(Some(10), 3, false), "find-places:africa:no-gray:time-10:lives-3");
    }

    #[test]
    fn weak_spots_first_has_records_of_its_own() {
        let catalog = Catalog::new(&world());
        let key = |pick| catalog.key(&Setup { pick, ..setup(&[Location], &[Africa]) });
        assert_eq!(key(Pick::Random), "find-places:africa");
        assert_eq!(key(Pick::WeakFirst), "find-places:africa:weak-first");
        assert!(!Setup { pick: Pick::Mistakes, ..setup(&[Location], &[Africa]) }.has_score());
    }

    #[test]
    fn unlimited_lives_have_scores_of_their_own() {
        let catalog = Catalog::new(&world());
        let of = |lives| catalog.key(&Setup { lives, ..setup(&[Location], &Continent::ALL) });
        assert!(!of(Some(1)).contains("lives"), "as before");
        assert!(of(Some(99)).ends_with(":lives-99"));
        assert!(of(None).ends_with(":lives-unlimited"));
    }

    #[test]
    fn games_that_repeat_have_no_score_and_no_lives() {
        let usual = setup(&[Location], &[Africa]);
        let repeat = Setup { repeat: true, lives: Some(3), ..usual.clone() };
        let mistakes = Setup { pick: Pick::Mistakes, ..usual.clone() };
        for s in [&repeat, &mistakes] {
            assert!(s.repeats() && !s.has_score() && !s.has_lives());
        }
        assert!(usual.has_score() && !usual.has_lives());
        assert!(Setup { lives: None, ..usual }.has_lives());
        assert!(Catalog::new(&world()).key(&repeat).ends_with(":repeat"));
    }

    #[test]
    fn picks_are_known_by_their_ids() {
        assert_eq!(Pick::ALL.map(|pick| Pick::from_id(pick.id())), Pick::ALL);
        assert_eq!(Pick::from_id("reverse"), Pick::Random);
    }

    #[test]
    fn only_mistakes_that_fit_the_choices_are_asked() {
        let mut progress = Progress::default();
        for (id, is_right) in [
            ("flag:KEN", false),
            ("find-places:FRA", false),
            ("capital:KEN", true),
            ("find-places@1914:KEN", false),
        ] {
            progress.note(id, is_right, 0);
        }
        let mut w = world();
        let asked = |w: &World, pick, continents: &[Continent]| {
            let setup = Setup { pick, ..setup(&Topic::COUNTRIES, continents) };
            Catalog::new(w).asked(&setup, &progress)
        };
        let kenya = (Thing::Place(PlaceId(0)), Flag);
        let france = (Thing::Place(PlaceId(2)), Location);
        assert_eq!(asked(&w, Pick::Mistakes, &Continent::ALL), [kenya, france]);
        assert_eq!(asked(&w, Pick::Mistakes, &[Africa]), [kenya]);
        assert_eq!(asked(&w, Pick::Mistakes, &[Antarctica]), []);
        assert_eq!(asked(&w, Pick::WeakFirst, &[Africa]).len(), 4);
        // Newer data or another list of countries numbers places differently.
        w.places.remove(1);
        w.places.iter_mut().zip(0..).for_each(|(p, i)| p.id = PlaceId(i));
        let france = (Thing::Place(PlaceId(1)), Location);
        assert_eq!(asked(&w, Pick::Mistakes, &[Europe]), [france]);
    }

    #[test]
    fn the_menu_knows_mistakes_on_old_maps() {
        let mut progress = Progress::default();
        progress.note("find-places@1914:Oldland Colony", false, 0);
        let mistakes = Setup { pick: Pick::Mistakes, ..old(1914, &Continent::ALL) };
        for catalog in old_catalogs(1914) {
            let expected = [(Thing::Place(PlaceId(1)), Location)];
            assert_eq!(catalog.asked(&mistakes, &progress), expected);
        }
        for catalog in old_catalogs(1815) {
            let other = Setup { year: Some(1815), ..mistakes.clone() };
            assert_eq!(catalog.asked(&other, &progress), [], "another year");
        }
    }

    #[test]
    fn continents_without_questions_are_not_in_the_key() {
        let catalog = Catalog::new(&world());
        let key = |continents: &[Continent]| catalog.key(&setup(&[Flag], continents));
        assert_eq!(key(&[Africa, Antarctica]), key(&[Africa]));
    }

    /// Kenya with two units and France with three, as the menu knows them and as their world has them.
    fn unit_catalogs() -> [Catalog; 2] {
        let playable = |key: &str, count: u16| Playable {
            key: key.into(),
            is_checked: true,
            units: (0..count).map(|n| format!("{key}-{n}")).collect(),
        };
        let countries = [playable("KEN", 2), playable("FRA", 3)];
        [Catalog::of_units(&countries), Catalog::new(&unit_world_of(&[("KEN", 2), ("FRA", 3)]))]
    }

    fn about_units(country: Option<&str>, continents: &[Continent]) -> Setup {
        Setup { country: country.map(Into::into), ..setup(&[Subdivision], continents) }
    }

    #[test]
    fn units_are_asked_by_country_or_continent() {
        for catalog in unit_catalogs() {
            let count = |country, continents: &[Continent]| {
                catalog.available(&about_units(country, continents))
            };
            assert_eq!(
                [count(Some("KEN"), &Continent::ALL), count(Some("KEN"), &[Europe])],
                [2, 2]
            );
            assert_eq!(count(Some("KEN"), &[]), 2, "whatever the continents");
            assert_eq!(count(None, &[Europe]), 3);
            assert_eq!(count(None, &Continent::ALL), 5);
            assert_eq!(count(Some("XXX"), &Continent::ALL), 0);
            assert_eq!(catalog.things(&about_units(Some("KEN"), &[])).len(), 2);
            // Nothing else that was chosen means anything.
            let stale = Setup {
                topics: vec![Location, Nature(Group::Lakes), Subdivision],
                year: Some(1279),
                list: CountryList::UnMembers,
                famous: false,
                ..about_units(None, &[Europe])
            };
            assert_eq!(catalog.effective(&stale), about_units(None, &[Europe]));
            assert!(catalog.same_game(&stale, &about_units(None, &[Europe])));
            let places = |setup| catalog.effective(&setup).continents;
            assert_eq!(places(about_units(None, &[Antarctica])), [], "nothing is there");
            assert_eq!(places(about_units(None, &Continent::ALL)), Continent::offered(true));
            assert_eq!(places(about_units(Some("KEN"), &[])), Continent::offered(true));
            assert_eq!(catalog.available(&setup(&[Location], &Continent::ALL)), 0, "only units");
        }
        let countries = Catalog::new(&world());
        assert_eq!(countries.available(&about_units(None, &Continent::ALL)), 0);
        let stale = Setup { country: Some("KEN".into()), ..setup(&[Location], &[Africa]) };
        assert_eq!(countries.effective(&stale), setup(&[Location], &[Africa]));
    }

    #[test]
    fn keys_of_games_about_units() {
        for catalog in unit_catalogs() {
            let key = |setup: Setup| catalog.key(&setup);
            let kenya = || about_units(Some("KEN"), &Continent::ALL);
            assert_eq!(key(kenya()), "subdivision:KEN");
            assert_eq!(key(about_units(None, &[Europe])), "subdivision:europe");
            let both = "subdivision:africa+europe";
            assert_eq!(key(about_units(None, &Continent::ALL)), both);
            let more = Setup { limit: Some(1), lives: Some(3), ..kenya() };
            assert_eq!(key(more), "subdivision:KEN:limit-1:lives-3");
            let mixed = Setup { topics: vec![Location, Subdivision], ..kenya() };
            assert_eq!(key(mixed), "subdivision:KEN");
        }
    }

    #[test]
    fn mistakes_about_units_are_known() {
        let playable = Playable {
            key: "FRA".into(),
            is_checked: false,
            units: ["FR-ARA", "FR-BRE"].map(String::from).to_vec(),
        };
        let mut world = unit_world_of(&[("FRA", 2)]);
        world.places.iter_mut().zip(&playable.units).for_each(|(p, key)| p.key = key.clone());
        let mut progress = Progress::default();
        progress.note("subdivision:FR-BRE", false, 0);
        let mistakes = Setup { pick: Pick::Mistakes, ..about_units(None, &Continent::ALL) };
        for catalog in [Catalog::of_units(&[playable]), Catalog::new(&world)] {
            let expected = [(Thing::Place(PlaceId(1)), Subdivision)];
            assert_eq!(catalog.asked(&mistakes, &progress), expected);
        }
    }

    #[test]
    fn topics_are_known_by_their_ids() {
        assert_eq!(Topic::from_id("subdivision"), Some(Subdivision));
        assert!(!Topic::COUNTRIES.contains(&Subdivision) && Subdivision.group().is_none());
        for topic in Topic::COUNTRIES.into_iter().chain(Group::ALL.map(Nature)) {
            assert_eq!(Topic::from_id(topic.id()), Some(topic));
        }
        assert_eq!(Topic::from_id("anthem"), None);
    }

    /// As `world`, with two lakes in North America, one of them not famous.
    fn wild_world() -> World {
        let mut w = playable_world();
        for (place, key) in w.places.iter_mut().zip(["KEN", "TZA", "FRA", "ATA"]) {
            place.key = key.into();
        }
        w.features[1].name = "Small Pond".into();
        w.features[1].rank = 4;
        for lake in &mut w.features[..2] {
            lake.play.as_mut().unwrap().continents = vec![NorthAmerica];
        }
        w
    }

    #[test]
    fn only_famous_features_are_asked_unless_all_are_wanted() {
        let catalog = Catalog::new(&wild_world());
        let count = |famous| {
            let lakes = setup(&[Nature(Group::Lakes)], &[NorthAmerica]);
            catalog.available(&Setup { famous, ..lakes })
        };
        assert_eq!([true, false].map(count), [1, 2]);
        assert_eq!(catalog.available(&setup(&[Nature(Group::Lakes)], &[Africa])), 0);
    }

    #[test]
    fn countries_take_part_only_if_they_are_asked() {
        let catalog = Catalog::new(&wild_world());
        let count = |topics: &[Topic]| catalog.things(&setup(topics, &Continent::ALL)).len();
        assert_eq!(count(&[Nature(Group::Seas)]), 3);
        assert_eq!(count(&[Nature(Group::Seas), Flag]), 7);
        assert_eq!(count(&[]), 0);
    }

    #[test]
    fn features_that_games_know_nothing_about_are_left_out() {
        let mut w = wild_world();
        w.features[4].play = None;
        let seas = setup(&[Nature(Group::Seas)], &[Africa]);
        assert_eq!(Catalog::new(&w).available(&seas), 2);
    }

    #[test]
    fn keys_of_nature_games() {
        let catalog = Catalog::new(&wild_world());
        let lakes = || setup(&[Nature(Group::Lakes)], &[NorthAmerica]);
        let key = |setup: Setup| catalog.key(&setup);
        assert_eq!(key(lakes()), "lakes:north-america");
        assert_eq!(key(Setup { famous: false, ..lakes() }), "lakes:north-america:all-ranks");
        assert_eq!(key(Setup { list: CountryList::Iso, ..lakes() }), "lakes:north-america");
        let seas = setup(&[Nature(Group::Seas)], &[Africa]);
        assert_eq!(key(Setup { famous: false, ..seas }), "seas:africa", "all are famous");
        let list = CountryList::Iso;
        let mixed = setup(&[Nature(Group::Seas), Location], &[Africa]);
        assert_eq!(key(Setup { list, ..mixed.clone() }), "find-places+seas:africa:iso-3166");
        let everything = Setup {
            list,
            topics: vec![Location, Nature(Group::Lakes)],
            continents: vec![Africa, NorthAmerica],
            country: None,
            limit: Some(1),
            gray_out: false,
            famous: false,
            year: None,
            seconds: None,
            lives: Some(1),
            repeat: false,
            pick: Pick::Random,
        };
        let expected = "find-places+lakes:africa+north-america:all-ranks:iso-3166:limit-1:no-gray";
        assert_eq!(key(everything), expected);
        let countries = Setup { famous: false, ..setup(&[Location], &[Africa]) };
        assert_eq!(key(countries), "find-places:africa", "it says nothing about countries");
    }

    #[test]
    fn equal_games_about_nature_have_one_key() {
        let mut w = wild_world();
        // A sea that touches three continents, of which one has a sea of its own.
        for (sea, continents) in
            [(4, vec![Africa, Asia, Europe]), (5, vec![Europe]), (6, vec![Oceania])]
        {
            w.features[sea].play.as_mut().unwrap().continents = continents;
        }
        let catalog = Catalog::new(&w);
        let seas = |on: &[Continent]| setup(&[Nature(Group::Seas)], on);
        let key = |on: &[Continent]| catalog.key(&seas(on));
        assert_eq!(key(&[Africa]), key(&[Asia]));
        assert_eq!(key(&[Africa]), key(&[Asia, Africa]));
        assert_eq!(key(&[Europe]), key(&[Asia, Europe]));
        assert_eq!(key(&[Europe]), key(&[Europe, SouthAmerica]));
        assert_ne!(key(&[Africa]), key(&[Europe]), "one more sea");
        assert_ne!(key(&[Oceania]), key(&[Oceania, Asia]));
    }

    fn old(year: i32, continents: &[Continent]) -> Setup {
        Setup { year: Some(year), ..setup(&[Location], continents) }
    }

    fn catalogs(era: Era) -> [Catalog; 2] {
        let index = Catalog::of_year(era.year, &era.known());
        [Catalog::new(&era.into_world(tiny_world())), index]
    }

    /// The states of `tiny_era` in another year, from the world and from the index of the file.
    fn old_catalogs(year: i32) -> [Catalog; 2] {
        catalogs(Era { year, ..tiny_era() })
    }

    /// The same, with nothing known but where they are.
    fn bare_catalogs(year: i32) -> [Catalog; 2] {
        let mut era = Era { year, ..tiny_era() };
        for state in &mut era.states {
            (state.capital, state.flag_png) = (None, None);
        }
        catalogs(era)
    }

    #[test]
    fn the_index_of_old_states_says_the_same_as_their_map() {
        let sets: [&[Topic]; 6] =
            [&[], &[Location], &[Flag], &[Capital], &[Flag, Capital], &Topic::COUNTRIES];
        for [map, index] in [-500, 1914].into_iter().flat_map(|y| {
            let mut undated = Era { year: y, ..tiny_era() };
            undated.states[0].flag_undated = true;
            [old_catalogs(y), bare_catalogs(y), catalogs(undated)]
        }) {
            assert_eq!(map.topics(), index.topics());
            for (topics, continent) in sets.iter().flat_map(|t| Continent::ALL.map(|c| (t, c))) {
                for year in [-500, 1914] {
                    let setup = Setup { topics: topics.to_vec(), ..old(year, &[continent]) };
                    assert_eq!(map.things(&setup), index.things(&setup));
                    assert_eq!(map.available(&setup), index.available(&setup));
                    assert_eq!(map.total(&setup), index.total(&setup));
                    assert_eq!(map.key(&setup), index.key(&setup));
                }
            }
        }
    }

    #[test]
    fn continents_only_matter_for_recent_old_maps() {
        let count = |year, continents: &[Continent]| {
            old_catalogs(year).map(|c| c.available(&old(year, continents)))
        };
        assert_eq!(count(1914, &[Asia]), [1, 1]);
        assert_eq!(count(1914, &[Europe, Africa, Asia]), [2, 2], "each once");
        assert_eq!(count(1914, &[Oceania]), [0, 0]);
        assert_eq!(count(1279, &[Oceania]), [2, 2]);
        assert_eq!(count(-500, &[]), [2, 2]);
    }

    #[test]
    fn a_colony_with_its_rulers_flag_is_not_asked_for_it() {
        let (state, colony) = (Thing::Place(PlaceId(0)), Thing::Place(PlaceId(1)));
        let all = Setup { topics: Topic::COUNTRIES.to_vec(), ..old(1914, &Continent::ALL) };
        for catalog in old_catalogs(1914) {
            assert_eq!(catalog.topics(), Topic::COUNTRIES);
            let expected = [(state, Location), (state, Flag), (state, Capital), (colony, Location)];
            assert_eq!(catalog.questions(&all), expected);
        }
    }

    #[test]
    fn a_map_without_facts_only_asks_for_locations() {
        for catalog in bare_catalogs(1914) {
            assert_eq!(catalog.topics(), [Location]);
            let setup = Setup {
                topics: vec![Flag, Nature(Group::Lakes)],
                list: CountryList::UnMembers,
                ..old(1914, &[Europe])
            };
            assert_eq!(catalog.questions(&setup), [(Thing::Place(PlaceId(0)), Location)]);
            assert_eq!(catalog.key(&setup), "find-places@1914:europe");
        }
    }

    #[test]
    fn what_a_map_does_not_have_is_not_asked() {
        let mut era = tiny_era();
        era.states.iter_mut().for_each(|s| s.flag_png = None);
        let [_, catalog] = catalogs(era);
        assert_eq!(catalog.topics(), [Location, Capital]);
        let of = |topics: &[Topic]| {
            let setup = Setup { topics: topics.to_vec(), ..old(1914, &Continent::ALL) };
            catalog.effective(&setup).topics
        };
        assert_eq!(of(&[Flag, Capital]), [Capital]);
        assert_eq!(of(&[Flag, Nature(Group::Lakes)]), [], "there is something else to choose");
    }

    #[test]
    fn keys_of_old_maps() {
        let key = |setup: &Setup| bare_catalogs(setup.year.unwrap())[1].key(setup);
        assert_eq!(key(&old(1914, &Continent::ALL)), "find-places@1914:africa+asia+europe");
        assert_eq!(key(&old(1914, &[Asia, Africa])), "find-places@1914:africa+asia");
        assert_eq!(key(&old(-500, &[Asia])), "find-places@-500");
        for topics in [vec![Flag], vec![Location, Flag]] {
            assert_eq!(key(&Setup { topics, ..old(-500, &[]) }), "find-places@-500");
        }
        let short = Setup { limit: Some(1), gray_out: false, ..old(-500, &[]) };
        assert_eq!(key(&short), "find-places@-500:limit-1:no-gray");
        let short = Setup { limit: Some(2), famous: false, ..old(1914, &[Europe]) };
        assert_eq!(key(&short), "find-places@1914:europe");
    }

    #[test]
    fn keys_of_flags_and_capitals_on_old_maps() {
        let key = |year, topics: &[Topic], continents: &[Continent]| {
            let mut era = Era { year, ..tiny_era() };
            era.states[0].continents = vec![Africa];
            let setup = Setup { topics: topics.to_vec(), ..old(year, continents) };
            catalogs(era).map(|c| c.key(&setup))
        };
        assert_eq!(key(800, &[Capital], &[]), ["capital@800"; 2]);
        assert_eq!(key(1492, &[Location, Capital], &[]), ["capital+find-places@1492"; 2]);
        assert_eq!(key(1914, &[Flag], &Continent::ALL), ["flag@1914:africa"; 2]);
    }
}
