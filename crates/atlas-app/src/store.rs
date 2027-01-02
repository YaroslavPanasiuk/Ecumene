//! Finds and loads world files.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use anyhow::{Context, Result, ensure};
use atlas_core::format::decode;
use atlas_core::geography::FeatureId;
use atlas_core::history::{self, Index};
use atlas_core::lists::CountryList;
use atlas_core::model::{Conflict, ControlArea, Parts, Place, PlaceId, Shape, World};
use atlas_core::project::Projection;
use atlas_core::search::SearchIndex;
use atlas_core::setup::{Catalog, Playable, Setup};
use atlas_core::spatial::{Hit, SpatialIndex};
use atlas_core::subdivisions::{self, Entry, Index as Subdivisions, OUTDATED, State};
use atlas_core::unit_world::{asked_units, frame_box, unit_world};
use gtk::{gio, glib};

use crate::updater::{data_dir, load_best};

/// What games can ask about each map. It needs no world, so that the menu works whatever is shown.
#[derive(Clone, Debug, Default)]
pub struct Catalogs {
    today: Catalog,
    old: Vec<(i32, Catalog)>,
    credits: Vec<String>,
    /// The names of today's countries by key.
    names: HashMap<String, String>,
    /// Both empty while units are not counted.
    countries: Vec<Playable>,
    units: Catalog,
}

impl Catalogs {
    /// Takes today's world with all of its places, and the file with earlier years. There are only games
    /// about today without that file.
    pub fn new(today: &World, history: &[u8]) -> Self {
        let index = if history.is_empty() { Ok(Index::default()) } else { history::index(history) };
        let index = index.unwrap_or_else(|error| {
            glib::g_warning!("ecumene", "there are no games on old maps: {error}");
            Index::default()
        });
        let old = index.years.iter().map(|(year, states)| (*year, Catalog::of_year(*year, states)));
        let names = today.places.iter().map(|p| (p.key.clone(), p.name.clone())).collect();
        Self {
            today: Catalog::new(today),
            old: old.collect(),
            credits: index.credits,
            names,
            ..Self::default()
        }
    }

    /// Adds the units of the countries that today's world names, so that games can ask about them.
    pub fn with_units(mut self, countries: &[Playable]) -> Self {
        let named = countries.iter().filter(|c| self.names.contains_key(&c.key));
        self.countries = named.cloned().collect();
        self.units = Catalog::of_units(&self.countries);
        self
    }

    pub fn has_units(&self) -> bool {
        !self.countries.is_empty()
    }

    /// The countries whose units can be asked, with their names.
    pub fn playable(&self) -> Vec<(&Playable, &str)> {
        self.countries.iter().map(|c| (c, &self.names[&c.key][..])).collect()
    }

    /// Authors of flags on old maps that ask for attribution.
    pub fn credits(&self) -> &[String] {
        &self.credits
    }

    /// What the game is about. It is empty for units while they are not counted.
    pub fn of(&self, setup: &Setup) -> &Catalog {
        if setup.has_units() { &self.units } else { self.of_year(setup.year) }
    }

    /// What is not about units. A year without a map means today.
    pub fn of_year(&self, year: Option<i32>) -> &Catalog {
        self.old.iter().find(|(y, _)| Some(*y) == year).map_or(&self.today, |(_, catalog)| catalog)
    }

    /// What the best score of a game is kept under. There is none for a game about units while these are not
    /// counted, as every game about continents would have the same.
    pub fn key(&self, setup: &Setup) -> Option<String> {
        (!setup.has_units() || self.has_units()).then(|| self.of(setup).key(setup))
    }

    /// The same for a game on its own map, which knows its units before all are counted.
    pub fn key_on(&self, map: &Atlas, setup: &Setup) -> Option<String> {
        self.key(setup).or_else(|| map.suits(setup).then(|| Catalog::new(&map.world).key(setup)))
    }

    /// Whether two setups are the same game. Without keys, only equal ones are.
    pub fn same_game(&self, a: &Setup, b: &Setup) -> bool {
        match (self.key(a), self.key(b)) {
            (Some(_), Some(_)) => self.of(a).same_game(a, b),
            _ => a == b,
        }
    }

    /// The years that have a map.
    pub fn years(&self) -> Vec<i32> {
        self.old.iter().map(|(year, _)| *year).collect()
    }
}

/// A world with everything needed to look things up in it.
pub struct Atlas {
    pub world: World,
    pub projection: Projection,
    /// Which of today's places it has. Those of an earlier year are all there.
    pub list: CountryList,
    pub index: SpatialIndex,
    pub search: SearchIndex,
    /// The same whatever the year and the list.
    pub catalogs: Catalogs,
    /// Set if its places are units.
    pub countries: Option<Countries>,
}

/// The countries whose units are the places of a world, by their number there.
pub struct Countries {
    pub keys: Vec<String>,
    pub index: SpatialIndex,
    /// What to bring into view, without units that are far away.
    pub frames: Vec<[f32; 4]>,
    /// The keys of all countries that could have been chosen.
    playable: Vec<String>,
}

impl Countries {
    fn new(units: &[Place], parts: &Parts) -> Self {
        let mut near: Vec<Vec<&Shape>> = vec![vec![]; parts.countries.places.len()];
        for ((unit, home), is_far) in units.iter().zip(&parts.home).zip(&parts.far) {
            if !is_far {
                near[home.index()].push(&unit.shape);
            }
        }
        Self {
            keys: parts.countries.places.iter().map(|p| p.key.clone()).collect(),
            index: SpatialIndex::new(&parts.countries),
            frames: near.iter().map(|units| frame_box(units)).collect(),
            playable: vec![],
        }
    }
}

impl Atlas {
    /// Takes a world as it comes from its file, or one of an earlier year or of units.
    fn new(world: World, projection: Projection, list: CountryList, catalogs: Catalogs) -> Self {
        let world = world.into_projection(projection);
        let has_list = world.old.is_none() && world.parts.is_none();
        let world = if has_list { world.showing(list) } else { world };
        let index = SpatialIndex::new(&world);
        let search = SearchIndex::new(&world);
        let countries = world.parts.as_ref().map(|parts| Countries::new(&world.places, parts));
        Self { world, projection, list, index, search, catalogs, countries }
    }

    /// What tells it apart from other maps of the same data.
    pub fn shown(&self) -> (Option<i32>, CountryList, Option<&[String]>) {
        (self.year(), self.list, self.countries.as_ref().map(|c| &c.keys[..]))
    }

    /// What has coasts and borders with others: the countries of units, or else the places.
    pub fn with_coasts(&self) -> (&[Place], &SpatialIndex) {
        match (&self.world.parts, &self.countries) {
            (Some(parts), Some(countries)) => (&parts.countries.places, &countries.index),
            _ => (&self.world.places, &self.index),
        }
    }

    /// The year that it shows, or nothing for today.
    pub fn year(&self) -> Option<i32> {
        self.world.old.as_ref().map(|old| old.year)
    }

    /// Whether its places are today's countries.
    pub fn is_today(&self) -> bool {
        self.year().is_none() && self.countries.is_none()
    }

    /// Takes today's world as it comes from its file.
    pub fn of_today(world: World, projection: Projection, list: CountryList) -> Self {
        let history = std::fs::read(bundled_path(HISTORY)).unwrap_or_default();
        let catalogs = Catalogs::new(&world, &history);
        Self::new(world, projection, list, catalogs)
    }

    /// Whether a game can be played on it as it is.
    pub fn suits(&self, setup: &Setup) -> bool {
        if let Some(countries) = &self.countries {
            return setup.has_units() && countries.keys == chosen(setup, &countries.playable);
        }
        if setup.has_units() {
            return false;
        }
        // Only questions about today's countries depend on their list.
        let has_list = setup.year.is_none() && setup.has_countries();
        self.year() == setup.year && (!has_list || self.list == setup.list)
    }
}

const WORLD: &str = "world.ecu";
const HISTORY: &str = "history.ecu";
const SUBDIVISIONS: &str = "subdivisions.ecu";

/// Where a packaged file lives, or the repository's copy when run from there. Tests always take the latter,
/// because packages run them before anything is installed.
fn bundled_path(name: &str) -> PathBuf {
    let dir = if cfg!(test) { None } else { option_env!("ECUMENE_DATADIR") };
    PathBuf::from(dir.unwrap_or(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets"))).join(name)
}

/// Whether there are maps of earlier years.
pub fn has_history() -> bool {
    bundled_path(HISTORY).is_file()
}

/// The file with the subdivisions of today's countries.
pub fn subdivisions() -> Result<Vec<u8>> {
    let path = bundled_path(SUBDIVISIONS);
    std::fs::read(&path).with_context(|| path.display().to_string())
}

/// The data that came with the app, or nothing if the file is missing.
pub fn bundled() -> Vec<u8> {
    std::fs::read(bundled_path(WORLD)).unwrap_or_default()
}

/// Fills in what games need to know about features from the file that came with the app, if the data is from
/// before games asked about them.
pub fn with_play(mut world: World, bundled: &[u8]) -> World {
    if world.features.iter().all(|f| f.play.is_some()) {
        return world;
    }
    let Ok(app) = decode(bundled) else { return world };
    let numbers: HashMap<String, FeatureId> =
        world.features.iter().zip(0..).map(|(f, i)| (f.key.clone(), FeatureId(i))).collect();
    let own: Vec<String> = app.features.iter().map(|f| f.key.clone()).collect();
    for feature in app.features {
        let Some(id) = numbers.get(&feature.key) else { continue };
        let mut play = feature.play;
        if let Some(play) = &mut play {
            // Features may be numbered differently.
            let whole = play.part_of.and_then(|whole| numbers.get(&own[whole.index()]));
            play.part_of = whole.copied();
        }
        world.features[id.index()].play = play;
    }
    world
}

/// Today's world with all of its places, from the newest data on this computer.
fn today() -> Result<World> {
    // Downloaded data still works if the packaged file is missing.
    let bundled = bundled();
    let world = load_best(&data_dir(), &bundled)
        .with_context(|| bundled_path(WORLD).display().to_string())?;
    Ok(with_play(world, &bundled))
}

/// The newest data on this computer, or an earlier year on the land of that data.
pub fn load(projection: Projection, list: CountryList, year: Option<i32>) -> Result<Atlas> {
    let world = today()?;
    if let Some(year) = year {
        let path = bundled_path(HISTORY);
        let bytes = std::fs::read(&path).with_context(|| path.display().to_string())?;
        return old_atlas(&bytes, year, world, projection, list)
            .with_context(|| path.display().to_string());
    }
    Ok(Atlas::of_today(world, projection, list))
}

/// Those whose units can be played.
fn playable_entries(index: &Subdivisions) -> impl Iterator<Item = &Entry> {
    let with_units =
        index.entries.iter().filter(|e| matches!(e.state, State::Checked | State::Unchecked));
    with_units.filter(|e| !OUTDATED.contains(&&e.place[..]))
}

/// Keeps only the keys, and lets each country go before the next one is unpacked.
fn count_playable() -> Result<Vec<Playable>> {
    let bytes = subdivisions()?;
    let path = || bundled_path(SUBDIVISIONS).display().to_string();
    let index = subdivisions::index(&bytes).with_context(path)?;
    let count = |entry: &Entry| {
        let units = subdivisions::decode(&bytes, &entry.place).with_context(path)?;
        // The keys of the places of a world of units.
        let units = asked_units(&entry.place, units).into_iter().map(|unit| unit.key).collect();
        let is_checked = entry.state == State::Checked;
        Ok(Playable { key: entry.place.clone(), is_checked, units })
    };
    playable_entries(&index).map(count).collect()
}

#[cfg(test)]
pub fn bundled_playable() -> Vec<Playable> {
    count_playable().unwrap()
}

/// Counted once in the life of the app, on a worker. Nothing if the file cannot be read.
pub async fn playable() -> Option<&'static [Playable]> {
    static COUNTED: OnceLock<Option<Vec<Playable>>> = OnceLock::new();
    // A second caller waits for the first one.
    let count = || {
        let counted = COUNTED.get_or_init(|| {
            let counted = count_playable().inspect_err(|error| {
                glib::g_warning!("ecumene", "cannot count subdivisions: {error:#}");
            });
            counted.ok()
        });
        counted.as_deref()
    };
    gio::spawn_blocking(count).await.unwrap_or_else(|_| {
        glib::g_critical!("ecumene", "counting subdivisions failed unexpectedly");
        None
    })
}

/// The countries whose units a game is about, out of all that can be played. One by its key is named even if it
/// cannot be.
fn chosen(setup: &Setup, playable: &[String]) -> Vec<String> {
    match &setup.country {
        Some(country) => vec![country.clone()],
        None => {
            let is_in = |key: &&String| setup.continents.iter().any(|c| c.has(key));
            playable.iter().filter(is_in).cloned().collect()
        }
    }
}

/// The map that a game is played on.
pub fn load_game(projection: Projection, setup: &Setup) -> Result<Atlas> {
    if setup.has_units() {
        return units_atlas(today()?, projection, |playable| chosen(setup, playable));
    }
    load(projection, setup.list, setup.year)
}

/// A world of the units of these countries, or of all that can be played.
#[cfg(test)]
pub fn load_units(projection: Projection, countries: Option<&[String]>) -> Result<Atlas> {
    units_atlas(today()?, projection, |playable| countries.unwrap_or(playable).to_vec())
}

/// `choose` takes the keys of all countries that can be played, and gives those to load.
fn units_atlas(
    today: World,
    projection: Projection,
    choose: impl FnOnce(&[String]) -> Vec<String>,
) -> Result<Atlas> {
    let bytes = subdivisions()?;
    let path = || bundled_path(SUBDIVISIONS).display().to_string();
    let index = subdivisions::index(&bytes).with_context(path)?;
    // Downloaded data may not have all countries.
    let has = |key: &str| today.places.iter().any(|place| place.key == key);
    let playable = playable_entries(&index).map(|e| e.place.clone()).filter(|key| has(key));
    let playable: Vec<String> = playable.collect();
    let mut chosen = Vec::new();
    for key in choose(&playable) {
        ensure!(playable.contains(&key), "{key} has no subdivisions to play");
        let units = subdivisions::decode(&bytes, &key).with_context(path)?;
        chosen.push((key, units));
    }
    ensure!(!chosen.is_empty(), "no country with subdivisions was chosen");
    let history = std::fs::read(bundled_path(HISTORY)).unwrap_or_default();
    let catalogs = Catalogs::new(&today, &history);
    let world = unit_world(today, chosen);
    // No list leaves any of these countries out.
    let mut atlas = Atlas::new(world, projection, CountryList::Everything, catalogs);
    if let Some(countries) = &mut atlas.countries {
        countries.playable = playable;
    }
    Ok(atlas)
}

fn old_atlas(
    bytes: &[u8],
    year: i32,
    today: World,
    projection: Projection,
    list: CountryList,
) -> Result<Atlas> {
    let catalogs = Catalogs::new(&today, bytes);
    Ok(Atlas::new(old_world(bytes, year, today)?, projection, list, catalogs))
}

/// Turns today's world into that of an earlier year.
fn old_world(bytes: &[u8], year: i32, today: World) -> Result<World> {
    Ok(history::decode(bytes, year)?.into_world(today))
}

/// What was selected, by names that stay the same in worlds where everything is numbered differently.
#[derive(Clone, Debug)]
pub enum Known {
    Place(String),
    Dispute {
        key: String,
        under: Option<String>,
    },
    /// `holder` is the name of a party, or nothing where land is contested.
    Control {
        conflict: String,
        holder: Option<String>,
        under: Option<String>,
    },
}

fn holder(c: &Conflict, area: &ControlArea) -> Option<String> {
    area.party.map(|p| c.parties[p as usize].name.clone())
}

impl Known {
    pub fn new(hit: Hit, world: &World) -> Self {
        let place = |id: PlaceId| world.places[id.index()].key.clone();
        match hit {
            Hit::Place(id) => Self::Place(place(id)),
            Hit::Dispute { id, under } => {
                let key = world.disputes[id.index()].key.clone();
                Self::Dispute { key, under: under.map(place) }
            }
            Hit::Control { conflict, area, under } => {
                let c = &world.conflicts[conflict.index()];
                let holder = holder(c, &c.areas[area]);
                Self::Control { conflict: c.key.clone(), holder, under: under.map(place) }
            }
        }
    }

    pub fn find(&self, world: &World) -> Option<Hit> {
        let place = |key: &String| world.places.iter().find(|p| p.key == *key).map(|p| p.id);
        Some(match self {
            Self::Place(key) => Hit::Place(place(key)?),
            Self::Dispute { key, under } => {
                let id = world.disputes.iter().find(|d| d.key == *key)?.id;
                Hit::Dispute { id, under: under.as_ref().and_then(place) }
            }
            Self::Control { conflict, holder: held_by, under } => {
                let c = world.conflicts.iter().find(|c| c.key == *conflict)?;
                let area = c.areas.iter().position(|a| holder(c, a) == *held_by)?;
                Hit::Control { conflict: c.id, area, under: under.as_ref().and_then(place) }
            }
        })
    }
}

/// Finds a state in the map of another year. States with the same name can be different ones, which then
/// have different articles.
pub fn same_state(id: PlaceId, old: &World, new: &World) -> Option<PlaceId> {
    let known = &old.places[id.index()];
    let article = &known.past.as_ref()?.article;
    let is_same = |place: &Place| {
        place.name == known.name && place.past.as_ref().is_some_and(|past| past.article == *article)
    };
    new.places.iter().position(is_same).map(|at| PlaceId(at as u16))
}

/// Finds what was selected in a newer world.
pub fn same_in(hit: Hit, old: &World, new: &World) -> Option<Hit> {
    Known::new(hit, old).find(new)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use atlas_core::continents::Continent;
    use atlas_core::fixtures::{playable_world, tiny_era, tiny_world};
    use atlas_core::format::encode as encode_world;
    use atlas_core::geography::Group;
    use atlas_core::history::encode;
    use atlas_core::model::{ConflictId, DisputeId, Status};
    use atlas_core::search::Found;
    use atlas_core::setup::{Pick, Setup, Topic};
    use atlas_core::spatial::Areas;
    use atlas_core::unit_world::asked_units;

    #[test]
    fn an_old_atlas_keeps_the_version_of_its_land() {
        let world = old_world(&encode(&[tiny_era()], &[]), 1914, tiny_world()).unwrap();
        let atlas = Atlas::of_today(world, Projection::Mercator, CountryList::Iso);
        assert_eq!(atlas.world.data_version, tiny_world().data_version);
        assert_eq!((atlas.year(), atlas.world.places.len()), (Some(1914), 2));
        let found = atlas.search.find("oldland col", 5);
        assert_eq!(found, [Found::Place(PlaceId(1))], "search finds its states");
        assert!(atlas.search.find("bigland", 5).is_empty(), "and no countries of today");
        let today = Atlas::of_today(tiny_world(), Projection::Mercator, CountryList::Iso);
        assert_eq!(today.year(), None);
    }

    #[test]
    fn a_state_goes_on_with_its_name_and_article() {
        let old = old_world(&encode(&[tiny_era()], &[]), 1914, tiny_world()).unwrap();
        let id = PlaceId(1);
        let renamed = |name: &str, article: &str| {
            let mut new = old.clone();
            new.places.reverse(); // Another year has another order.
            new.places[0].name = name.into();
            new.places[0].past.as_mut().unwrap().article = article.into();
            new
        };
        let name = old.places[id.index()].name.clone();
        let article = old.places[id.index()].past.as_ref().unwrap().article.clone();
        assert_eq!(same_state(id, &old, &renamed(&name, &article)), Some(PlaceId(0)));
        assert_eq!(same_state(id, &old, &renamed(&name, "Another")), None);
        assert_eq!(same_state(id, &old, &renamed("Another", &article)), None);
        let today = tiny_world();
        assert_eq!(same_state(id, &old, &today), None);
        assert_eq!(same_state(id, &today, &today), None);
    }

    #[test]
    fn outlines_for_games_are_taken_from_the_app() {
        let app = playable_world();
        let mut data = playable_world();
        data.features.iter_mut().for_each(|f| f.play = None);
        data.features.reverse();
        data.features[0].key = "new".into();
        let filled = with_play(data.clone(), &encode_world(&app));
        assert_eq!(filled.features[0].play, None, "the app does not know it");
        assert_eq!(filled.validate(), Ok(()));
        let by_key = |w: &World, key: &str| w.features.iter().position(|f| f.key == key).unwrap();
        let near = filled.features[by_key(&filled, "near")].play.clone().unwrap();
        let own = app.features[5].play.clone().unwrap();
        assert_eq!((near.outline, near.continents), (own.outline, own.continents));
        assert_eq!(near.part_of, Some(FeatureId(by_key(&filled, "wide") as u16)), "renumbered");
        assert_eq!(with_play(data.clone(), b"broken"), data);
        assert_eq!(with_play(app.clone(), b"broken"), app, "it has its own");
    }

    fn setup(list: CountryList, topics: &[Topic], year: Option<i32>) -> Setup {
        Setup {
            topics: topics.to_vec(),
            list,
            continents: vec![Continent::Europe],
            country: None,
            limit: None,
            gray_out: true,
            famous: true,
            year,
            seconds: None,
            lives: Some(1),
            repeat: false,
            pick: Pick::Random,
        }
    }

    #[test]
    fn a_game_needs_the_map_of_its_year_and_list() {
        let list = CountryList::UnMembers;
        let today = Atlas::of_today(tiny_world(), Projection::Mercator, list);
        let places = |list, year| setup(list, &[Topic::Location], year);
        assert!(today.suits(&places(list, None)));
        assert!(!today.suits(&places(CountryList::Iso, None)));
        assert!(!today.suits(&places(list, Some(1914))));
        let lakes = [Topic::Nature(Group::Lakes)];
        assert!(today.suits(&setup(CountryList::Iso, &lakes, None)), "asks about no country");
        let bytes = encode(&[tiny_era()], &[]);
        let old = old_atlas(&bytes, 1914, tiny_world(), Projection::Mercator, list).unwrap();
        assert!(!old.suits(&places(list, None)), "an old map");
        assert!(!old.suits(&setup(list, &lakes, None)));
        assert!(!old.suits(&places(list, Some(1815))));
        assert!(old.suits(&places(list, Some(1914))));
        assert!(old.suits(&places(CountryList::Iso, Some(1914))), "old maps have no list");
    }

    #[test]
    fn games_know_what_every_map_can_ask() {
        let mut early = tiny_era();
        early.year = -500;
        early.states.truncate(1);
        let credits = ["Flag of Oldland, 1914: Ann, CC BY 4.0".to_string()];
        let catalogs = Catalogs::new(&tiny_world(), &encode(&[early, tiny_era()], &credits));
        assert_eq!(catalogs.credits(), credits);
        let count = |year| {
            let setup = setup(CountryList::Everything, &[Topic::Location], year);
            catalogs.of(&setup).available(&setup)
        };
        assert_eq!([Some(-500), Some(1914)].map(count), [1, 1], "one of two is in Europe");
        assert_eq!(catalogs.years(), [-500, 1914]);
        let today = Catalogs::new(&tiny_world(), b"damaged");
        assert!(today.years().is_empty() && today.credits().is_empty());
    }

    #[test]
    fn the_catalog_is_of_today_and_has_every_list() {
        let mut world = tiny_world();
        world.places[3].key = "KOS".into();
        world.places[3].status = Status::PartlyRecognised;
        let count = |atlas: &Atlas, list| {
            atlas.catalogs.of_year(None).available(&Setup {
                topics: vec![Topic::Location],
                list,
                continents: vec![Continent::Europe],
                country: None,
                limit: None,
                gray_out: true,
                famous: true,
                year: None,
                seconds: None,
                lives: Some(1),
                repeat: false,
                pick: Pick::Random,
            })
        };
        let list = CountryList::UnMembers;
        let bytes = encode(&[tiny_era()], &[]);
        let old = old_atlas(&bytes, 1914, world.clone(), Projection::Mercator, list).unwrap();
        let today = Atlas::of_today(world, Projection::Mercator, list);
        for atlas in [today, old] {
            assert_eq!(
                [CountryList::UnMembers, CountryList::States].map(|l| count(&atlas, l)),
                [0, 1]
            );
        }
    }

    #[test]
    fn a_list_applies_to_today_only() {
        let mut world = tiny_world();
        world.places[3].status = Status::Unrecognised;
        let year = old_world(&encode(&[tiny_era()], &[]), 1914, world.clone()).unwrap();
        let atlas = |world, list| Atlas::of_today(world, Projection::Mercator, list);
        let old = atlas(year, CountryList::UnMembers).world;
        assert_eq!((old.places.len(), old.plain.len()), (2, 0));
        let today = atlas(world, CountryList::UnMembers);
        assert_eq!((today.world.places.len(), today.world.plain.len()), (3, 1));
        assert!(today.search.find("splitland", 5).is_empty());
        let at = today.world.plain[0].main_part();
        let middle = [(at[0] + at[2]) / 2.0, (at[1] + at[3]) / 2.0];
        assert_eq!(today.index.hit(&today.world, middle, 0.0, Areas::ALL), None);
    }

    #[test]
    fn all_units_can_be_loaded() {
        let bytes = subdivisions().unwrap();
        let index = subdivisions::index(&bytes).unwrap();
        let with_units = index.entries.iter().filter(|e| e.units > 0).map(|e| &e.place[..]);
        let expected: Vec<&str> = with_units.filter(|key| !OUTDATED.contains(key)).collect();
        assert_eq!(expected.len(), 173);
        let units = |key| asked_units(key, subdivisions::decode(&bytes, key).unwrap()).len();
        let count: usize = expected.iter().map(|key| units(key)).sum();

        let atlas = load_units(Projection::EqualEarth, None).unwrap();
        let countries = atlas.countries.as_ref().unwrap();
        let mut keys: Vec<&str> = countries.keys.iter().map(|key| &key[..]).collect();
        assert_eq!((countries.frames.len(), atlas.world.places.len()), (expected.len(), count));
        keys.sort_unstable();
        let mut expected = expected;
        expected.sort_unstable();
        assert_eq!(keys, expected);
        assert!(!keys.contains(&"CAF") && !keys.contains(&"COG"));
    }

    #[test]
    fn every_unit_is_counted() {
        let countries = count_playable().unwrap();
        assert_eq!(countries.len(), 173);
        let slovenia = countries.iter().find(|c| c.key == "SVN").unwrap();
        assert_eq!(slovenia.units.len(), 12);
        let catalogs = Catalogs::new(&today().unwrap(), &[]);
        assert!(!catalogs.has_units() && catalogs.playable().is_empty());
        let world = Setup {
            continents: Continent::ALL.to_vec(),
            ..setup(CountryList::Iso, &[Topic::Subdivision], None)
        };
        assert_eq!(catalogs.of(&world).available(&world), 0, "not counted yet");
        let catalogs = catalogs.with_units(&countries);
        assert!(catalogs.has_units());
        let named = catalogs.playable();
        assert_eq!(named.len(), countries.len());
        assert!(named.iter().any(|(c, name)| c.key == "JPN" && *name == "Japan"));

        let atlas = load_units(Projection::EqualEarth, None).unwrap();
        assert_eq!(catalogs.of(&world).available(&world), atlas.world.places.len());
        let counted: HashSet<&str> =
            countries.iter().flat_map(|c| &c.units).map(|key| &key[..]).collect();
        let loaded: HashSet<&str> = atlas.world.places.iter().map(|p| &p.key[..]).collect();
        assert_eq!(counted, loaded);
    }

    #[test]
    fn units_of_chosen_countries_are_loaded() {
        let load = |keys: &[&str]| {
            let keys: Vec<String> = keys.iter().map(|key| key.to_string()).collect();
            load_units(Projection::Mercator, Some(&keys))
        };
        for key in ["CAF", "VAT", "XXX"] {
            assert!(load(&["JPN", key]).is_err(), "{key}");
        }
        let atlas = load(&["USA"]).unwrap();
        assert_eq!(atlas.world.places.len(), 51);
        let [left, _, right, _] = atlas.countries.as_ref().unwrap().frames[0];
        let at =
            |key: &str| atlas.world.places.iter().find(|p| p.key == key).unwrap().shape.label_at;
        assert!((left..right).contains(&at("US-KS")[0]));
        assert!(!(left..right).contains(&at("US-HI")[0]), "it is far");
        let today = Atlas::of_today(today().unwrap(), Projection::Mercator, atlas.list);
        assert_ne!(atlas.shown(), today.shown());
        assert_ne!(atlas.shown(), load(&["JPN"]).unwrap().shown());
    }

    fn units(country: Option<&str>, continents: &[Continent]) -> Setup {
        let country = country.map(String::from);
        let continents = continents.to_vec();
        Setup { country, continents, ..setup(CountryList::Iso, &[Topic::Subdivision], None) }
    }

    #[test]
    fn a_game_about_units_needs_a_map_of_its_countries() {
        use Continent::*;
        let map = Projection::EqualEarth;
        let load = |setup: &Setup| load_game(map, setup).unwrap();
        let slovenia = load(&units(Some("SVN"), &[Europe]));
        assert_eq!(slovenia.countries.as_ref().unwrap().keys, ["SVN"]);
        // A saved game may say more that means nothing.
        let stale = Setup { year: Some(1914), famous: false, ..units(Some("SVN"), &[Asia]) };
        assert!(slovenia.suits(&units(Some("SVN"), &[Europe])) && slovenia.suits(&stale));
        assert!(!slovenia.suits(&units(Some("JPN"), &[Europe])));
        assert!(!slovenia.suits(&units(None, &[Europe])));

        let south = load(&units(None, &[SouthAmerica, Antarctica]));
        assert!(south.countries.as_ref().unwrap().keys.iter().all(|key| SouthAmerica.has(key)));
        assert!(south.suits(&units(None, &[SouthAmerica])), "nothing is asked in Antarctica");
        assert!(!south.suits(&units(None, &[SouthAmerica, Oceania])));
        assert!(!south.suits(&units(Some("BRA"), &[SouthAmerica])), "one of several");

        let countries = setup(CountryList::Everything, &[Topic::Location], None);
        let lakes = setup(CountryList::Everything, &[Topic::Nature(Group::Lakes)], None);
        for atlas in [&slovenia, &south] {
            assert!(!atlas.suits(&countries) && !atlas.suits(&lakes));
        }
        let today = load(&countries);
        assert!(today.suits(&countries) && today.countries.is_none());
        assert!(!today.suits(&units(Some("SVN"), &[Europe])));
        assert!(load_game(map, &units(None, &[Antarctica])).is_err(), "there is nothing to ask");
    }

    #[test]
    fn a_chosen_country_has_to_be_on_todays_map() {
        let mut world = today().unwrap();
        world.places.iter_mut().find(|p| p.key == "SVN").unwrap().key = "XXX".into();
        let load = |setup: &Setup| {
            units_atlas(world.clone(), Projection::EqualEarth, |all| chosen(setup, all))
        };
        assert!(load(&units(Some("SVN"), &[])).is_err());
        assert!(load(&units(Some("JPN"), &[])).is_ok());
        let europe = load(&units(None, &[Continent::Europe])).unwrap();
        let keys = europe.countries.unwrap().keys;
        assert!(keys.iter().any(|key| key == "HRV") && !keys.iter().any(|key| key == "SVN"));
    }

    #[test]
    fn a_game_about_units_needs_no_count_for_its_key() {
        let all = Catalogs::new(&today().unwrap(), &[]).with_units(&count_playable().unwrap());
        let several = units(None, &[Continent::Oceania, Continent::Antarctica]);
        for (setup, key) in [
            (units(Some("UKR"), &[]), "subdivision:UKR"),
            (several.clone(), "subdivision:oceania"),
            (Setup { limit: Some(5), ..several }, "subdivision:oceania:limit-5"),
        ] {
            let atlas = load_game(Projection::EqualEarth, &setup).unwrap();
            assert_eq!(atlas.catalogs.key(&setup), None);
            assert_eq!(atlas.catalogs.key_on(&atlas, &setup).as_deref(), Some(key));
            assert_eq!(all.key(&setup).as_deref(), Some(key), "the same once they are counted");
            assert_eq!(all.key_on(&atlas, &setup).as_deref(), Some(key));
        }
    }

    #[test]
    fn a_damaged_history_file_is_an_error_and_not_a_panic() {
        let bytes = encode(&[tiny_era()], &[]);
        for damaged in [&bytes[..0], &bytes[..bytes.len() / 2], b"something else"] {
            assert!(old_world(damaged, 1914, tiny_world()).is_err());
        }
        assert!(old_world(&bytes, 800, tiny_world()).is_err(), "a year that is not there");
    }

    #[test]
    fn a_selection_that_a_game_does_not_have_is_found_afterwards() {
        let mut world = tiny_world();
        world.places[1].status = Status::Unrecognised;
        let atlas = |list| Atlas::of_today(world.clone(), Projection::Mercator, list).world;
        let (map, game) = (atlas(CountryList::Everything), atlas(CountryList::UnMembers));
        let [gone, moved] = [1, 2].map(|id| Known::new(Hit::Place(PlaceId(id)), &map));
        assert_eq!([gone.find(&game), moved.find(&game)], [None, Some(Hit::Place(PlaceId(1)))]);
        assert_eq!(gone.find(&map), Some(Hit::Place(PlaceId(1))));
        assert_eq!(moved.find(&map), Some(Hit::Place(PlaceId(2))));
    }

    #[test]
    fn a_selection_is_found_again_by_key() {
        let old = tiny_world();
        let mut new = tiny_world();
        new.places.reverse();
        new.places.iter_mut().zip(0..).for_each(|(p, i)| p.id = PlaceId(i));
        let last = PlaceId(new.places.len() as u16 - 1);
        assert_eq!(same_in(Hit::Place(PlaceId(0)), &old, &new), Some(Hit::Place(last)));
        let dispute = Hit::Dispute { id: DisputeId(0), under: Some(PlaceId(0)) };
        let expected = Hit::Dispute { id: DisputeId(0), under: Some(last) };
        assert_eq!(same_in(dispute, &old, &new), Some(expected));
        let area = Hit::Control { conflict: ConflictId(0), area: 0, under: None };
        assert_eq!(same_in(area, &old, &new), Some(area));
        new.conflicts[0].areas.clear();
        assert_eq!(same_in(area, &old, &new), None, "that party holds nothing any more");
        new.places.pop();
        assert_eq!(same_in(Hit::Place(PlaceId(0)), &old, &new), None);
    }
}
