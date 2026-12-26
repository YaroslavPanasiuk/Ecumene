//! What a game can ask, and what the player chose of it.

use crate::continents::Continent;
use crate::lists::CountryList;
use crate::model::{Place, PlaceId, World};

/// What a question shows. The answer is always a place on the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Topic {
    Location,
    Flag,
    Capital,
}

impl Topic {
    pub const ALL: [Self; 3] = [Self::Location, Self::Flag, Self::Capital];

    /// The name used in settings and for scores. The first is from when it was the only one.
    pub fn id(self) -> &'static str {
        match self {
            Self::Location => "find-places",
            Self::Flag => "flag",
            Self::Capital => "capital",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|topic| topic.id() == id)
    }
}

/// What the player chose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    pub topics: Vec<Topic>,
    pub list: CountryList,
    pub continents: Vec<Continent>,
    /// How many questions there are at most, or nothing for all. Never 0.
    pub limit: Option<u32>,
    /// Whether places turn gray once they are done.
    pub gray_out: bool,
}

/// Flags that cannot be told apart fairly.
pub const ALIKE: &[&[&str]] = &[&["ROU", "TCD"], &["IDN", "MCO"]];

/// Territories with the flag of their ruler, but in another file.
const RULERS_FLAG: &[&str] = &["SHN", "UMI"];

#[derive(Clone, Debug)]
struct Entry {
    id: PlaceId,
    lists: Vec<CountryList>,
    continents: Vec<Continent>,
    topics: Vec<Topic>,
}

/// What can be asked about today's places. The menu counts with it and the game asks from it, so that both
/// agree. It is small, so that the menu needs no world.
#[derive(Clone, Debug, Default)]
pub struct Catalog {
    entries: Vec<Entry>,
}

impl Catalog {
    /// Takes today's world, with all places or those of one list.
    pub fn new(world: &World) -> Self {
        let entry = |place: &Place| Entry {
            id: place.id,
            lists: CountryList::ALL.into_iter().filter(|list| list.has(place)).collect(),
            continents: Continent::ALL.into_iter().filter(|c| c.has(&place.key)).collect(),
            topics: Topic::ALL.into_iter().filter(|t| can_ask(world, place, *t)).collect(),
        };
        Self { entries: world.places.iter().map(entry).collect() }
    }

    fn entries<'a>(&'a self, setup: &'a Setup) -> impl Iterator<Item = &'a Entry> {
        self.entries.iter().filter(|e| {
            e.lists.contains(&setup.list)
                && e.continents.iter().any(|c| setup.continents.contains(c))
        })
    }

    /// Every place that takes part, also those that no question is about.
    pub fn places(&self, setup: &Setup) -> Vec<PlaceId> {
        self.entries(setup).map(|e| e.id).collect()
    }

    /// Everything that fits, whatever the limit.
    pub fn questions(&self, setup: &Setup) -> Vec<(PlaceId, Topic)> {
        let asked = |e: &Entry| {
            let topics = e.topics.iter().filter(|t| setup.topics.contains(t));
            topics.map(|t| (e.id, *t)).collect::<Vec<_>>()
        };
        self.entries(setup).flat_map(asked).collect()
    }

    pub fn available(&self, setup: &Setup) -> usize {
        self.questions(setup).len()
    }

    /// How many questions the game has.
    pub fn total(&self, setup: &Setup) -> usize {
        let available = self.available(setup);
        setup.limit.map_or(available, |limit| available.min(limit as usize))
    }

    /// What the best score is kept under. Games that are the same have the same key. Parts are only added
    /// where they matter, so that scores from before there were such choices stay valid.
    pub fn key(&self, setup: &Setup) -> String {
        let is_asked = |e: &&Entry| e.topics.iter().any(|t| setup.topics.contains(t));
        let homes: Vec<Continent> =
            self.entries(setup).filter(is_asked).flat_map(|e| e.continents.clone()).collect();
        let used = setup.continents.iter().filter(|c| homes.contains(c));
        let mut key = format!(
            "{}:{}",
            joined(setup.topics.iter().map(|t| t.id())),
            joined(used.map(|c| c.id()))
        );
        if setup.list != CountryList::Everything {
            key += &format!(":{}", setup.list.id());
        }
        let total = self.total(setup);
        if total < self.available(setup) {
            key += &format!(":limit-{total}");
        }
        if !setup.gray_out {
            key += ":no-gray";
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

/// Whether a flag could be that of either place.
pub(crate) fn same_flag(a: &Place, b: &Place) -> bool {
    let has_rulers = |of: &Place, ruler: &Place| {
        RULERS_FLAG.contains(&of.key.as_str()) && of.sovereign == Some(ruler.id)
    };
    let alike = |keys: &&[&str]| [a, b].iter().all(|p| keys.contains(&p.key.as_str()));
    a.id == b.id
        || (a.flag_png.is_some() && a.flag_png == b.flag_png)
        || has_rulers(a, b)
        || has_rulers(b, a)
        || ALIKE.iter().any(alike)
}

fn can_ask(world: &World, place: &Place, topic: Topic) -> bool {
    match topic {
        Topic::Location => true,
        Topic::Capital => place.facts.capital.is_some(),
        Topic::Flag => {
            let ruler = place.sovereign.map(|id| &world.places[id.index()]);
            place.flag_png.is_some()
                && ruler.is_none_or(|ruler| ruler.flag_png != place.flag_png)
                && !RULERS_FLAG.contains(&place.key.as_str())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::continents::Continent::*;
    use crate::fixtures::tiny_world;
    use crate::model::World;
    use Topic::*;

    fn setup(topics: &[Topic], continents: &[Continent]) -> Setup {
        Setup {
            topics: topics.to_vec(),
            list: CountryList::Everything,
            continents: continents.to_vec(),
            limit: None,
            gray_out: true,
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
        let (kenya, tanzania) = (PlaceId(0), PlaceId(1));
        let expected = [(kenya, Location), (kenya, Flag), (kenya, Capital), (tanzania, Location)];
        assert_eq!(catalog.questions(&setup(&Topic::ALL, &[Africa])), expected);
        let taking_part = catalog.places(&setup(&[Flag], &[Africa]));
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
            asked.iter().filter(|(id, _)| *id == PlaceId(1)).count()
        };
        assert_eq!(flags("REU", 1), 0);
        assert_eq!(flags("MYT", 3), 1);
        assert_eq!([flags("SHN", 3), flags("UMI", 3)], [0, 0], "the same flag in another file");
    }

    #[test]
    fn a_limit_never_adds_questions() {
        let catalog = Catalog::new(&world());
        let total = |limit| catalog.total(&Setup { limit, ..setup(&Topic::ALL, &[Africa]) });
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
    fn continents_without_questions_are_not_in_the_key() {
        let catalog = Catalog::new(&world());
        let key = |continents: &[Continent]| catalog.key(&setup(&[Flag], continents));
        assert_eq!(key(&[Africa, Antarctica]), key(&[Africa]));
    }

    #[test]
    fn topics_are_known_by_their_ids() {
        for topic in Topic::ALL {
            assert_eq!(Topic::from_id(topic.id()), Some(topic));
        }
        assert_eq!(Topic::from_id("anthem"), None);
    }
}
