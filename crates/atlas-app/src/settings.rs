//! The user's settings.

use std::collections::BTreeMap;

use atlas_core::continents::Continent;
use atlas_core::history::YEARS;
use atlas_core::lists::CountryList;
use atlas_core::project::Projection;
use atlas_core::setup::{Pick, Setup, Topic};
use atlas_core::timing::Score;
use gtk::{gio, glib, prelude::*};

use crate::APP_ID;
use crate::learner::FIRST;

pub const PROJECTION: &str = "projection";
pub const MODE: &str = "mode";
/// Whether Explore shows an old map.
pub const HISTORY: &str = "history";
/// The last year that was chosen on the timeline.
pub const YEAR: &str = "history-year";
pub const LIST: &str = "country-list";
pub const SOUNDS: &str = "game-sounds";
const PLAYED: &str = "played-games";

/// The old map that is shown at first.
const FIRST_YEAR: i32 = 1914;

/// The most that a game can have.
pub const MAX_SECONDS: u32 = 3600;
pub const MAX_LIVES: u32 = 99;

/// The best scores by the key of their game.
type Scores = BTreeMap<String, u32>;
/// Scores and how many milliseconds they took, by the key of their game.
type Times = BTreeMap<String, (u32, u32)>;

/// The schema of what belongs to one player.
const PERSONAL_ID: &str = "io.github.yaroslavpanasiuk.Ecumene.Personal";
/// Where the app and its first player have their settings.
const PATH: &str = "/io/github/yaroslavpanasiuk/Ecumene/";

/// The settings of the app, which all players share.
pub fn open() -> gio::Settings {
    open_in(None)
}

pub(crate) fn open_in(backend: Option<&gio::SettingsBackend>) -> gio::Settings {
    gio::Settings::new_full(&schema(APP_ID), backend, None)
}

/// The games and scores of one player, by the id of their profile.
pub fn open_personal(id: &str) -> gio::Settings {
    open_personal_in(id, None)
}

pub(crate) fn open_personal_in(id: &str, backend: Option<&gio::SettingsBackend>) -> gio::Settings {
    let path = if id == FIRST { PATH.into() } else { format!("{PATH}profiles/{id}/") };
    gio::Settings::new_full(&schema(PERSONAL_ID), backend, Some(&path))
}

/// Uses the installed schema, or the one compiled with the program when run from the repository.
fn schema(id: &str) -> gio::SettingsSchema {
    let installed = gio::SettingsSchemaSource::default().and_then(|s| s.lookup(id, true));
    let schema = installed.or_else(|| {
        let source = gio::SettingsSchemaSource::from_directory(env!("ECUMENE_SCHEMAS"), None, true);
        source.ok()?.lookup(id, false)
    });
    schema.expect("the settings schema is installed or was compiled with the program")
}

pub fn projection(settings: &gio::Settings) -> Projection {
    Projection::from_id(&settings.string(PROJECTION))
}

/// Which countries the map of today shows.
pub fn list(settings: &gio::Settings) -> CountryList {
    CountryList::from_id(&settings.string(LIST))
}

/// What the window is used for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The map of today or of an earlier year.
    Explore,
    /// Games, beside today's map.
    Learn,
}

impl Mode {
    pub const ALL: [Self; 2] = [Self::Explore, Self::Learn];

    /// The name used in settings and actions.
    pub fn id(self) -> &'static str {
        match self {
            Self::Explore => "explore",
            Self::Learn => "learn",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.id() == id)
    }
}

/// Brings settings of earlier versions up to date, once. Old maps were a mode of their own, and before there
/// were modes, the year alone decided which map was shown.
pub fn migrate(settings: &gio::Settings) {
    if settings.user_value(HISTORY).is_some() {
        return;
    }
    let id = settings.string(MODE);
    let was_on = id == "history" || id.is_empty() && known_year(settings.int(YEAR)).is_some();
    set_history(settings, was_on);
    if id == "history" {
        set_mode(settings, Mode::Explore);
    }
}

/// The set of played games begins with the last game of earlier versions, once.
pub fn migrate_personal(personal: &gio::Settings) {
    if personal.user_value(PLAYED).is_none() {
        set_played(personal, last_game(personal).as_slice());
    }
}

pub fn mode(settings: &gio::Settings) -> Mode {
    Mode::from_id(&settings.string(MODE)).unwrap_or(Mode::Explore)
}

pub fn set_mode(settings: &gio::Settings, mode: Mode) {
    warn(settings.set_string(MODE, mode.id()));
}

pub fn set_history(settings: &gio::Settings, is_on: bool) {
    warn(settings.set_boolean(HISTORY, is_on));
}

/// Whether an old map is shown. The switch keeps its state in Learn, where it means nothing.
pub fn is_history(settings: &gio::Settings) -> bool {
    mode(settings) == Mode::Explore && settings.boolean(HISTORY)
}

/// The year of the timeline, whether or not it is shown.
pub fn history_year(settings: &gio::Settings) -> i32 {
    known_year(settings.int(YEAR)).unwrap_or(FIRST_YEAR)
}

/// The year of the map, or nothing for today's.
pub fn year(settings: &gio::Settings) -> Option<i32> {
    is_history(settings).then(|| history_year(settings))
}

/// Nothing for a year without a map.
pub fn known_year(year: i32) -> Option<i32> {
    YEARS.contains(&year).then_some(year)
}

/// A game as it is saved, which may have been changed by hand or by another version.
#[derive(Clone, Debug)]
struct SavedGame {
    topics: Vec<String>,
    list: String,
    continents: Vec<String>,
    /// Empty is none.
    country: String,
    /// 0 is no limit.
    limit: u32,
    gray_out: bool,
    famous: bool,
    /// 0 is today.
    year: i32,
    /// 0 is no limit.
    seconds: u32,
    /// 0 is unlimited.
    lives: u32,
    repeat: bool,
    pick: String,
}

impl SavedGame {
    /// Leaves out what is not known.
    fn setup(&self) -> Setup {
        Setup {
            topics: self.topics.iter().filter_map(|id| Topic::from_id(id)).collect(),
            list: CountryList::from_id(&self.list),
            continents: self.continents.iter().filter_map(|id| Continent::from_id(id)).collect(),
            country: Some(self.country.clone()).filter(|key| !key.is_empty()),
            limit: (self.limit > 0).then_some(self.limit),
            gray_out: self.gray_out,
            famous: self.famous,
            year: known_year(self.year),
            seconds: (self.seconds > 0).then_some(self.seconds.min(MAX_SECONDS)),
            lives: (self.lives > 0).then_some(self.lives.min(MAX_LIVES)),
            repeat: self.repeat,
            pick: Pick::from_id(&self.pick),
        }
    }
}

/// A saved game by the names of its fields.
type Entry = BTreeMap<String, glib::Variant>;

impl SavedGame {
    fn entry(self) -> Entry {
        let fields = [
            ("topics", self.topics.to_variant()),
            ("list", self.list.to_variant()),
            ("continents", self.continents.to_variant()),
            ("country", self.country.to_variant()),
            ("limit", self.limit.to_variant()),
            ("gray-out", self.gray_out.to_variant()),
            ("famous", self.famous.to_variant()),
            ("year", self.year.to_variant()),
            ("seconds", self.seconds.to_variant()),
            ("lives", self.lives.to_variant()),
            ("repeat", self.repeat.to_variant()),
            ("pick", self.pick.to_variant()),
        ];
        fields.into_iter().map(|(name, value)| (name.into(), value)).collect()
    }

    /// Nothing if anything is missing or of another kind. Only the country, which older versions did not save,
    /// may be missing.
    fn from_entry(entry: &Entry) -> Option<Self> {
        fn get<T: glib::variant::FromVariant>(entry: &Entry, name: &str) -> Option<T> {
            entry.get(name)?.get()
        }
        Some(Self {
            topics: get(entry, "topics")?,
            list: get(entry, "list")?,
            continents: get(entry, "continents")?,
            country: entry.get("country").map_or_else(|| Some(String::new()), |v| v.get())?,
            limit: get(entry, "limit")?,
            gray_out: get(entry, "gray-out")?,
            famous: get(entry, "famous")?,
            year: get(entry, "year")?,
            seconds: get(entry, "seconds")?,
            lives: get(entry, "lives")?,
            repeat: get(entry, "repeat")?,
            pick: get(entry, "pick")?,
        })
    }
}

impl From<&Setup> for SavedGame {
    fn from(setup: &Setup) -> Self {
        Self {
            topics: setup.topics.iter().map(|t| t.id().into()).collect(),
            list: setup.list.id().into(),
            continents: setup.continents.iter().map(|c| c.id().into()).collect(),
            country: setup.country.clone().unwrap_or_default(),
            limit: setup.limit.unwrap_or(0),
            gray_out: setup.gray_out,
            famous: setup.famous,
            year: setup.year.unwrap_or(0),
            seconds: setup.seconds.unwrap_or(0),
            lives: setup.lives.unwrap_or(0),
            repeat: setup.repeat,
            pick: setup.pick.id().into(),
        }
    }
}

/// What was chosen for the last game, if there was one.
pub fn last_game(settings: &gio::Settings) -> Option<Setup> {
    settings.user_value("game-topics").map(|_| game(settings))
}

/// What was chosen for the last game, or what is chosen at first.
pub fn game(settings: &gio::Settings) -> Setup {
    let ids = |key| settings.strv(key).iter().map(|id| id.to_string()).collect();
    let saved = SavedGame {
        topics: ids("game-topics"),
        list: settings.string("game-list").into(),
        continents: ids("game-continents"),
        country: settings.string("game-country").into(),
        limit: settings.uint("game-limit"),
        gray_out: settings.boolean("game-gray-out"),
        famous: settings.boolean("game-famous"),
        year: settings.int("game-year"),
        seconds: settings.uint("game-seconds"),
        lives: settings.uint("game-lives"),
        repeat: settings.boolean("game-repeat"),
        pick: settings.string("game-pick").into(),
    };
    saved.setup()
}

pub fn set_game(settings: &gio::Settings, setup: &Setup) {
    let saved = SavedGame::from(setup);
    warn(settings.set_strv("game-topics", saved.topics));
    warn(settings.set_string("game-list", &saved.list));
    warn(settings.set_strv("game-continents", saved.continents));
    warn(settings.set_string("game-country", &saved.country));
    warn(settings.set_uint("game-limit", saved.limit));
    warn(settings.set_boolean("game-gray-out", saved.gray_out));
    warn(settings.set_boolean("game-famous", saved.famous));
    warn(settings.set_int("game-year", saved.year));
    warn(settings.set_uint("game-seconds", saved.seconds));
    warn(settings.set_uint("game-lives", saved.lives));
    warn(settings.set_boolean("game-repeat", saved.repeat));
    warn(settings.set_string("game-pick", &saved.pick));
}

/// What was ticked in all tabs of the menu of games when a game was last started there, and the year of its map.
pub fn menu(settings: &gio::Settings) -> (Vec<Topic>, Option<i32>) {
    let topics = settings.strv("menu-topics");
    let topics = topics.iter().filter_map(|id| Topic::from_id(id)).collect();
    (topics, known_year(settings.int("menu-year")))
}

pub fn set_menu(settings: &gio::Settings, topics: &[Topic], year: Option<i32>) {
    let topics: Vec<&str> = topics.iter().map(|topic| topic.id()).collect();
    warn(settings.set_strv("menu-topics", topics));
    warn(settings.set_int("menu-year", year.unwrap_or(0)));
}

/// The games that were played, the last one first.
pub fn played(settings: &gio::Settings) -> Vec<Setup> {
    let entries: Vec<Entry> = settings.value(PLAYED).get().unwrap_or_default();
    let games = entries.iter().filter_map(SavedGame::from_entry).map(|saved| saved.setup());
    games.filter(|setup| !setup.topics.is_empty()).collect()
}

pub fn set_played(settings: &gio::Settings, played: &[Setup]) {
    let entries: Vec<Entry> = played.iter().map(|setup| SavedGame::from(setup).entry()).collect();
    warn(settings.set_value(PLAYED, &entries.to_variant()));
}

/// The best score under a key from a `Catalog`, or 0 points.
pub fn best(settings: &gio::Settings, key: &str) -> Score {
    known(&scores(settings), &times(settings), key)
}

/// Remembers a score if it is the best so far.
pub fn record(settings: &gio::Settings, key: &str, score: Score) {
    let (mut scores, mut times) = (scores(settings), times(settings));
    if raise(&mut scores, &mut times, key, score) {
        warn(settings.set_value("best-scores", &scores.to_variant()));
        warn(settings.set_value("best-times", &times.to_variant()));
    }
}

fn scores(settings: &gio::Settings) -> Scores {
    settings.value("best-scores").get().unwrap_or_default()
}

fn times(settings: &gio::Settings) -> Times {
    settings.value("best-times").get().unwrap_or_default()
}

/// A time only counts with the score that it was made with, as versions of the app from before there were
/// times raise only the score.
fn known(scores: &Scores, times: &Times, key: &str) -> Score {
    let points = scores.get(key).copied().unwrap_or(0);
    let time = times.get(key).filter(|(made_with, _)| *made_with == points);
    Score { points, millis: time.map(|(_, millis)| *millis) }
}

fn raise(scores: &mut Scores, times: &mut Times, key: &str, score: Score) -> bool {
    let is_better = score.beats(known(scores, times, key));
    if is_better {
        scores.insert(key.into(), score.points);
        match score.millis {
            Some(millis) => times.insert(key.into(), (score.points, millis)),
            None => times.remove(key),
        };
    }
    is_better
}

fn warn(result: Result<(), glib::BoolError>) {
    if let Err(error) = result {
        glib::g_warning!("ecumene", "cannot save settings: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_core::geography::Group;

    #[test]
    fn every_projection_and_list_can_be_saved() {
        let schema = include_str!("../data/io.github.yaroslavpanasiuk.Ecumene.gschema.xml");
        let choices: Vec<_> = schema
            .lines()
            .filter_map(|l| l.trim().strip_prefix("<choice value=\"")?.strip_suffix("\"/>"))
            .collect();
        let mut expected = CountryList::ALL.map(CountryList::id).to_vec();
        expected.extend(Projection::ALL.map(Projection::id));
        assert_eq!(choices, expected);
        let usual = format!("<default>'{}'</default>", CountryList::default().id());
        assert!(schema.contains(&usual));
    }

    fn in_memory() -> gio::Settings {
        open_in(Some(&gio::memory_settings_backend_new()))
    }

    fn personal_in_memory() -> gio::Settings {
        open_personal_in("main", Some(&gio::memory_settings_backend_new()))
    }

    #[test]
    fn the_first_profile_keeps_old_progress() {
        let backend = gio::memory_settings_backend_new();
        let path = "/io/github/yaroslavpanasiuk/Ecumene/";
        let old = gio::Settings::new_full(&schema(PERSONAL_ID), Some(&backend), Some(path));
        let scores = Scores::from([("flag:asia".into(), 7)]);
        old.set_value("best-scores", &scores.to_variant()).unwrap();
        assert_eq!(best(&open_personal_in("main", Some(&backend)), "flag:asia").points, 7);
    }

    #[test]
    fn profiles_have_separate_scores() {
        let backend = gio::memory_settings_backend_new();
        let (first, other) =
            (open_personal_in("main", Some(&backend)), open_personal_in("a", Some(&backend)));
        record(&first, "flag:asia", points(7, None));
        assert_eq!(best(&other, "flag:asia").points, 0);
        record(&other, "flag:asia", points(3, None));
        assert_eq!(best(&first, "flag:asia").points, 7);
        assert_eq!(best(&other, "flag:asia").points, 3);
    }

    #[test]
    fn history_from_before_becomes_a_switch() {
        for (id, year, expected, is_on) in [
            ("", 0, Mode::Explore, false),
            ("", 1914, Mode::Explore, true),
            ("", 1700, Mode::Explore, false),
            ("explore", 1914, Mode::Explore, false),
            ("history", 0, Mode::Explore, true),
            ("learn", 1914, Mode::Learn, false),
            ("nonsense", 0, Mode::Explore, false),
        ] {
            let settings = in_memory();
            settings.set_string(MODE, id).unwrap();
            settings.set_int(YEAR, year).unwrap();
            migrate(&settings);
            let found = (mode(&settings), settings.boolean(HISTORY));
            assert_eq!(found, (expected, is_on), "{id} {year}");
        }
    }

    #[test]
    fn migrating_twice_changes_nothing() {
        let settings = in_memory();
        settings.set_int(YEAR, 1914).unwrap();
        migrate(&settings);
        set_history(&settings, false);
        migrate(&settings);
        assert!(!is_history(&settings));
    }

    #[test]
    fn history_waits_while_learning() {
        let settings = in_memory();
        set_history(&settings, true);
        set_mode(&settings, Mode::Learn);
        assert_eq!(year(&settings), None);
        set_mode(&settings, Mode::Explore);
        assert_eq!(year(&settings), Some(1914));
    }

    #[test]
    fn an_unknown_year_is_today() {
        assert_eq!(known_year(0), None);
        assert_eq!(known_year(1700), None);
        assert_eq!(known_year(-1250), Some(-1250));
    }

    fn points(points: u32, millis: Option<u32>) -> Score {
        Score { points, millis }
    }

    #[test]
    fn scores_only_ever_rise() {
        let (mut scores, mut times) = (BTreeMap::new(), BTreeMap::new());
        let mut raise = |key, score| raise(&mut scores, &mut times, key, points(score, None));
        assert!(raise("find-places:asia", 5));
        assert!(!raise("find-places:asia", 5));
        assert!(!raise("find-places:asia", 3));
        assert!(raise("find-places:europe", 1));
        assert!(raise("find-places:asia", 6));
        assert!(!raise("find-places:africa", 0), "nothing to remember");
        let expected = [("find-places:asia".to_string(), 6), ("find-places:europe".into(), 1)];
        assert_eq!(scores, BTreeMap::from(expected));
        assert!(times.is_empty());
    }

    #[test]
    fn a_shorter_time_is_a_better_record() {
        let (mut scores, mut times) = (BTreeMap::new(), BTreeMap::new());
        for (score, is_better) in [
            (points(5, None), true),
            (points(5, Some(9000)), true),
            (points(5, Some(9500)), false),
            (points(5, Some(8000)), true),
            (points(6, Some(20000)), true),
        ] {
            assert_eq!(raise(&mut scores, &mut times, "flag:asia", score), is_better, "{score:?}");
        }
        assert_eq!(known(&scores, &times, "flag:asia"), points(6, Some(20000)));
        assert_eq!(known(&scores, &times, "flag:africa"), Score::default());
    }

    #[test]
    fn a_time_counts_only_with_its_score() {
        // An older version of the app has raised the score.
        let mut scores = BTreeMap::from([("flag:asia".to_string(), 7)]);
        let mut times = BTreeMap::from([("flag:asia".to_string(), (5, 8000))]);
        assert_eq!(known(&scores, &times, "flag:asia"), points(7, None));
        assert!(raise(&mut scores, &mut times, "flag:asia", points(7, Some(60000))));
        assert_eq!(known(&scores, &times, "flag:asia"), points(7, Some(60000)));
    }

    fn about_a_country(key: &str) -> Setup {
        let topics = vec![Topic::Subdivision];
        Setup { topics, country: Some(key.into()), ..atlas_core::ready::Ready::World.setup() }
    }

    #[test]
    fn a_game_about_a_country_survives_saving() {
        let settings = personal_in_memory();
        let japan = about_a_country("JPN");
        set_game(&settings, &japan);
        assert_eq!(game(&settings), japan);
        set_played(&settings, std::slice::from_ref(&japan));
        assert_eq!(played(&settings), [japan]);
        set_game(&settings, &atlas_core::ready::Ready::World.setup());
        assert_eq!(game(&settings).country, None, "none is saved over it");
    }

    #[test]
    fn the_choices_of_the_menu_survive_saving() {
        let settings = personal_in_memory();
        assert_eq!(menu(&settings), (vec![Topic::Location], None), "at first");
        let topics = vec![Topic::Flag, Topic::Nature(Group::Rivers)];
        set_menu(&settings, &topics, Some(1914));
        assert_eq!(menu(&settings), (topics, Some(1914)));
        set_menu(&settings, &[], None);
        assert_eq!(menu(&settings), (vec![], None));
    }

    #[test]
    fn games_from_before_have_no_country() {
        let settings = personal_in_memory();
        let mut entry = SavedGame::from(&atlas_core::ready::Ready::World.setup()).entry();
        entry.remove("country");
        settings.set_value(PLAYED, &[entry].to_variant()).unwrap();
        assert_eq!(played(&settings), [atlas_core::ready::Ready::World.setup()]);
    }

    #[test]
    fn the_last_game_is_known_once_there_was_one() {
        let settings = personal_in_memory();
        assert_eq!(last_game(&settings), None);
        let usual = game(&settings);
        set_game(&settings, &usual);
        assert_eq!(last_game(&settings), Some(usual), "also if it was the usual one");
    }

    #[test]
    fn the_last_game_begins_the_set() {
        let settings = personal_in_memory();
        migrate_personal(&settings);
        assert_eq!(played(&settings), []);
        let last = game(&settings);
        set_game(&settings, &last);
        migrate_personal(&settings);
        assert_eq!(played(&settings), [], "only once");

        let settings = personal_in_memory();
        set_game(&settings, &last);
        migrate_personal(&settings);
        assert_eq!(played(&settings), [last]);
        set_played(&settings, &[]);
        migrate_personal(&settings);
        assert_eq!(played(&settings), [], "it was removed");
    }

    /// Unlike the usual game in everything.
    fn unusual() -> Setup {
        Setup {
            topics: vec![Topic::Flag, Topic::Nature(Group::Rivers)],
            list: CountryList::UnMembers,
            continents: vec![Continent::Asia, Continent::Europe],
            country: None,
            limit: Some(20),
            gray_out: false,
            famous: false,
            year: Some(-500),
            seconds: Some(10),
            lives: None,
            repeat: true,
            pick: Pick::WeakFirst,
        }
    }

    #[test]
    fn played_games_survive_saving() {
        let settings = personal_in_memory();
        let usual = game(&settings);
        let games = [unusual(), usual.clone(), Setup { lives: Some(3), ..usual }];
        set_played(&settings, &games);
        assert_eq!(played(&settings), games);
    }

    #[test]
    fn a_damaged_entry_is_skipped() {
        let settings = personal_in_memory();
        let entry = || SavedGame::from(&unusual()).entry();
        let mut nothing = entry();
        nothing.insert("topics".into(), ["dance".to_string()].to_variant());
        let mut wrong = entry();
        wrong.insert("limit".into(), "many".to_variant());
        let mut missing = entry();
        missing.remove("pick");
        let entries = vec![entry(), nothing, wrong, missing, entry()];
        settings.set_value(PLAYED, &entries.to_variant()).unwrap();
        assert_eq!(played(&settings), [unusual(), unusual()]);
    }

    #[test]
    fn a_game_survives_saving() {
        let setup = Setup {
            topics: vec![Topic::Flag, Topic::Capital, Topic::Nature(Group::Rivers)],
            list: CountryList::UnMembers,
            continents: vec![Continent::Asia, Continent::Europe],
            country: None,
            limit: None,
            gray_out: false,
            famous: false,
            year: Some(-500),
            seconds: None,
            lives: Some(3),
            repeat: false,
            pick: Pick::WeakFirst,
        };
        for (limit, seconds) in [(None, Some(10)), (Some(25), None)] {
            let setup = Setup { limit, seconds, ..setup.clone() };
            assert_eq!(SavedGame::from(&setup).setup(), setup);
        }
        let endless = Setup { lives: None, repeat: true, ..setup.clone() };
        assert_eq!(SavedGame::from(&endless).setup(), endless);
        assert_eq!(SavedGame::from(&setup).limit, 0);
        let mut saved = SavedGame::from(&setup);
        saved.topics.push("anthem".into());
        saved.continents.push("atlantis".into());
        assert_eq!(saved.setup(), setup, "what is not known is left out");
        saved.year = 1900;
        assert_eq!(saved.setup().year, None, "there is no such map");
        for (lives, expected) in [(0, None), (1, Some(1)), (99, Some(99)), (500, Some(99))] {
            saved.lives = lives;
            assert_eq!(saved.setup().lives, expected);
        }
        saved.seconds = 9999;
        assert_eq!(saved.setup().seconds, Some(3600));
    }

    #[test]
    fn the_first_game_can_start_at_once() {
        let schema = include_str!("../data/io.github.yaroslavpanasiuk.Ecumene.gschema.xml");
        let default = |key: &str| {
            let after = schema.split_once(&format!("name=\"{key}\"")).unwrap().1;
            let text = after.split_once("<default>").unwrap().1.split_once("</default>").unwrap().0;
            text.trim_matches(['[', ']']).replace(['\'', ' '], "")
        };
        let ids = |text: String| text.split(',').map(String::from).collect();
        let first = SavedGame {
            topics: ids(default("game-topics")),
            list: default("game-list"),
            continents: ids(default("game-continents")),
            country: default("game-country"),
            limit: default("game-limit").parse().unwrap(),
            gray_out: default("game-gray-out").parse().unwrap(),
            famous: default("game-famous").parse().unwrap(),
            year: default("game-year").parse().unwrap(),
            seconds: default("game-seconds").parse().unwrap(),
            lives: default("game-lives").parse().unwrap(),
            repeat: default("game-repeat").parse().unwrap(),
            pick: default("game-pick"),
        };
        let expected = Setup {
            topics: vec![Topic::Location],
            list: CountryList::Iso,
            continents: Continent::ALL.to_vec(),
            country: None,
            limit: None,
            gray_out: true,
            famous: true,
            year: None,
            seconds: None,
            lives: Some(1),
            repeat: false,
            pick: Pick::Random,
        };
        assert_eq!(first.setup(), expected);
    }
}
