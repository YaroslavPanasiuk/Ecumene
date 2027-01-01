//! Checks the bundled file of subdivisions.

use std::collections::HashSet;

use atlas_core::format::decode as decode_world;
use atlas_core::project::{Projection, project};
use atlas_core::subdivisions::{Index, State, Units, decode, index};

fn read(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/../../assets/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// The index, and every country that has units.
fn all() -> (Index, Vec<(String, Units)>) {
    let bytes = read("subdivisions.ecu");
    let index = index(&bytes).unwrap();
    let with_units = index.entries.iter().filter(|e| e.units > 0);
    let units = with_units.map(|e| (e.place.clone(), decode(&bytes, &e.place).unwrap())).collect();
    (index, units)
}

#[test]
fn every_place_of_the_map_is_there_once() {
    let world = decode_world(&read("world.ecu")).unwrap();
    let mut places: Vec<&str> = world.places.iter().map(|p| p.key.as_str()).collect();
    places.sort_unstable();
    let index = index(&read("subdivisions.ecu")).unwrap();
    let mut entries: Vec<&str> = index.entries.iter().map(|e| e.place.as_str()).collect();
    entries.sort_unstable();
    assert_eq!(entries, places);
    for e in &index.entries {
        let has_units = matches!(e.state, State::Checked | State::Unchecked);
        assert_eq!(has_units, e.units > 0, "{}", e.place);
    }
}

#[test]
fn it_is_not_too_large() {
    assert!(read("subdivisions.ecu").len() <= 10_000_000);
}

#[test]
fn it_says_where_it_comes_from() {
    let index = index(&read("subdivisions.ecu")).unwrap();
    assert!(index.credits.iter().any(|c| c.contains("© OpenStreetMap contributors")));
    assert!(index.credits.iter().any(|c| c.contains("Open Database License")));
}

#[test]
fn keys_and_names_are_unique() {
    let (index, countries) = all();
    let mut keys = HashSet::new();
    for (place, units) in &countries {
        let entry = index.entries.iter().find(|e| e.place == *place).unwrap();
        assert_eq!(entry.units as usize, units.units.len(), "{place}");
        let mut names = HashSet::new();
        for unit in &units.units {
            assert!(keys.insert(unit.key.clone()), "{} is there twice", unit.key);
            assert!(!unit.name.is_empty(), "{} has no name", unit.key);
            assert!(names.insert(unit.name.clone()), "{place} has {} twice", unit.name);
        }
    }
}

/// A city, where it is, and the country and the unit that it is in.
type City = (&'static str, f64, f64, &'static str, &'static str);

const CITIES: [City; 12] = [
    ("Simferopol", 34.10, 44.95, "UKR", "UA-43"),
    ("Sevastopol", 33.52, 44.60, "UKR", "UA-40"),
    ("Sukhumi", 41.02, 43.00, "GEO", "GE-AB"),
    ("Tiraspol", 29.63, 46.84, "MDA", "MD-SN"),
    ("Kyrenia", 33.32, 35.33, "CYP", "CY-06"),
    ("Hargeisa", 44.06, 9.56, "SOM", "SO-WO"),
    ("Oslo", 10.75, 59.91, "NOR", "NO-03"),
    ("Ho Chi Minh City", 106.70, 10.78, "VNM", "VN-SG"),
    // The centres of Anadyr and Ajaccio are outside the simple coast of the map. These are just inland.
    ("Anadyr", 177.45, 64.73, "RUS", "RU-CHU"),
    ("Palikir", 158.16, 6.92, "FSM", "FM-PNI"),
    ("Honolulu", -157.85, 21.32, "USA", "US-HI"),
    ("Ajaccio", 8.75, 41.94, "FRA", "FR-20R"),
];

#[test]
fn places_are_in_the_units_that_most_states_recognise() {
    let bytes = read("subdivisions.ecu");
    for (city, lon, lat, place, key) in CITIES {
        let at = project(lon, lat);
        let units = decode(&bytes, place).unwrap().units;
        let holds = |u: &&atlas_core::subdivisions::Unit| {
            u.shape.lods[2].iter().any(|polygon| polygon.contains(at))
        };
        let found: Vec<&str> = units.iter().filter(holds).map(|u| u.key.as_str()).collect();
        assert_eq!(found, [key], "{city}");
    }
}

#[test]
fn places_are_found_in_every_projection() {
    let bytes = read("subdivisions.ecu");
    for (city, lon, lat, place, key) in CITIES {
        for to in Projection::ALL {
            let units = decode(&bytes, place).unwrap().into_projection(to);
            let at =
                units.at(to.project(lon, lat)).map(|i| units.units[usize::from(i)].key.as_str());
            assert_eq!(at, Some(key), "{city} in {to:?}");
        }
    }
}
