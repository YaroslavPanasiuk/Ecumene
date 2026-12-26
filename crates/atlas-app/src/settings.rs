//! The user's settings.

use std::collections::BTreeMap;

use atlas_core::continents::Continent;
use atlas_core::history::YEARS;
use atlas_core::lists::CountryList;
use atlas_core::project::Projection;
use gtk::{gio, glib, prelude::*};

use crate::APP_ID;

pub const YEAR: &str = "history-year";
pub const LIST: &str = "country-list";

/// Uses the installed schema, or the one compiled with the program when run from the repository.
pub fn open() -> gio::Settings {
    let installed = gio::SettingsSchemaSource::default().and_then(|s| s.lookup(APP_ID, true));
    let schema = installed.or_else(|| {
        let source = gio::SettingsSchemaSource::from_directory(env!("ECUMENE_SCHEMAS"), None, true);
        source.ok()?.lookup(APP_ID, false)
    });
    let schema = schema.expect("the settings schema is installed or was compiled with the program");
    gio::Settings::new_full(&schema, None::<&gio::SettingsBackend>, None)
}

pub fn projection(settings: &gio::Settings) -> Projection {
    Projection::from_id(&settings.string("projection"))
}

/// Which countries the map of today shows.
pub fn list(settings: &gio::Settings) -> CountryList {
    CountryList::from_id(&settings.string(LIST))
}

/// The year of the map, or nothing for today's.
pub fn year(settings: &gio::Settings) -> Option<i32> {
    known_year(settings.int(YEAR))
}

/// Anything but a year with a map means today.
pub fn known_year(year: i32) -> Option<i32> {
    YEARS.contains(&year).then_some(year)
}

/// Goes back to today's map.
pub fn forget_year(settings: &gio::Settings) {
    warn(settings.set_int(YEAR, 0));
}

/// The continents chosen for the last game.
pub fn continents(settings: &gio::Settings) -> Vec<Continent> {
    let ids = settings.strv("game-continents");
    known(&ids.iter().map(|id| id.as_str()).collect::<Vec<_>>())
}

fn known(ids: &[&str]) -> Vec<Continent> {
    ids.iter().filter_map(|id| Continent::from_id(id)).collect()
}

pub fn set_continents(settings: &gio::Settings, chosen: &[Continent]) {
    let ids: Vec<&str> = chosen.iter().map(|c| c.id()).collect();
    warn(settings.set_strv("game-continents", ids));
}

/// The best score under a key from `score_key`, or 0.
pub fn best(settings: &gio::Settings, key: &str) -> u32 {
    scores(settings).get(key).copied().unwrap_or(0)
}

/// Remembers a score if it is the best so far.
pub fn record(settings: &gio::Settings, key: &str, score: u32) {
    let mut scores = scores(settings);
    if raise(&mut scores, key, score) {
        warn(settings.set_value("best-scores", &scores.to_variant()));
    }
}

fn scores(settings: &gio::Settings) -> BTreeMap<String, u32> {
    settings.value("best-scores").get().unwrap_or_default()
}

fn raise(scores: &mut BTreeMap<String, u32>, key: &str, score: u32) -> bool {
    let higher = score > scores.get(key).copied().unwrap_or(0);
    if higher {
        scores.insert(key.into(), score);
    }
    higher
}

fn warn(result: Result<(), glib::BoolError>) {
    if let Err(error) = result {
        glib::g_warning!("ecumene", "cannot save settings: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn an_unknown_year_is_today() {
        assert_eq!(known_year(0), None);
        assert_eq!(known_year(1700), None);
        assert_eq!(known_year(-1250), Some(-1250));
    }

    #[test]
    fn scores_only_ever_rise() {
        let mut scores = BTreeMap::new();
        assert!(raise(&mut scores, "find-places:asia", 5));
        assert!(!raise(&mut scores, "find-places:asia", 5));
        assert!(!raise(&mut scores, "find-places:asia", 3));
        assert!(raise(&mut scores, "find-places:europe", 1));
        assert!(raise(&mut scores, "find-places:asia", 6));
        let expected = [("find-places:asia".to_string(), 6), ("find-places:europe".into(), 1)];
        assert_eq!(scores, BTreeMap::from(expected));
        assert!(!raise(&mut scores, "find-places:africa", 0), "nothing to remember");
    }

    #[test]
    fn unknown_continents_are_left_out() {
        assert_eq!(known(&["asia", "atlantis", "europe"]), [Continent::Asia, Continent::Europe]);
    }
}
