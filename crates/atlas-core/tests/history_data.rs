//! Checks the bundled file with the states of earlier years.

use std::collections::HashMap;

use atlas_core::continents::Continent::{self, *};
use atlas_core::format;
use atlas_core::history::{YEARS, YEARS_WITH_CONTINENTS, decode, index};
use atlas_core::spatial::{Areas, Hit, SpatialIndex};

const ALL: Areas = Areas { conflicts: true, disputes: true };
const HISTORY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/history.ecu");
const TODAY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/world.ecu");

#[test]
fn the_file_is_complete() {
    let bytes = std::fs::read(HISTORY).unwrap();
    assert!(bytes.len() < 5_000_000, "{} bytes", bytes.len());
    for year in YEARS {
        let era = decode(&bytes, year).unwrap();
        assert!(!era.states.is_empty(), "nothing in {year}");
        for s in &era.states {
            let texts = [&s.name, &s.article, &s.description];
            assert!(texts.iter().all(|t| !t.trim().is_empty()), "{} in {year}: {texts:?}", s.name);
            let then = s.from <= year && s.to.is_none_or(|to| year <= to);
            assert!(then, "{} in {year}: {} to {:?}", s.name, s.from, s.to);
        }
    }
}

/// On a map from before the year in which their description lets them begin.
const EARLY: [&str; 3] = ["Khmer Empire", "Sunda Kingdom", "Tangier International Zone"];

#[test]
fn dates_agree_with_the_descriptions() {
    let bytes = std::fs::read(HISTORY).unwrap();
    let mut known: HashMap<(String, String), (i32, Option<i32>)> = HashMap::new();
    let mut wrong = Vec::new();
    for year in YEARS {
        for s in decode(&bytes, year).unwrap().states {
            let dates = (s.from, s.to);
            let before = *known.entry((s.name.clone(), s.article)).or_insert(dates);
            if before != dates && !EARLY.contains(&s.name.as_str()) {
                wrong.push(format!("{} in {year}: {dates:?} after {before:?}", s.name));
            }
        }
    }
    let expected = [
        (1914, "United Kingdom", 1801, Some(1922)),
        (1914, "Belgian Congo", 1908, Some(1960)),
        (1914, "Qajar Dynasty", 1789, Some(1925)),
        (1914, "Rattanakosin Kingdom", 1782, Some(1932)),
        (1914, "Austria-Hungary", 1867, Some(1918)),
        (1914, "Tibet", 1912, Some(1951)),
        (1938, "French Third Republic", 1870, Some(1940)),
        (1938, "Second Spanish Republic", 1931, Some(1939)),
        (1938, "Kingdom of Iraq", 1932, Some(1958)),
        (1938, "Principality of Monaco", 1815, None),
    ];
    for (year, name, from, to) in expected {
        let era = decode(&bytes, year).unwrap();
        match era.states.iter().find(|s| s.name == name) {
            Some(s) if (s.from, s.to) == (from, to) => {}
            Some(s) => wrong.push(format!("{name} in {year}: {} to {:?}", s.from, s.to)),
            None => wrong.push(format!("no {name} in {year}")),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn names_are_on_land() {
    let bytes = std::fs::read(HISTORY).unwrap();
    let mut wrong = Vec::new();
    for year in YEARS {
        let today = format::decode(&std::fs::read(TODAY).unwrap()).unwrap();
        let world = decode(&bytes, year).unwrap().into_world(today);
        let index = SpatialIndex::new(&world);
        for p in &world.places {
            let hit = index.hit(&world, p.shape.label_at, 0.0, ALL);
            if hit != Some(Hit::Place(p.id)) {
                wrong.push(format!("{} in {year}: {hit:?}", p.name));
            }
        }
    }
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn the_index_fits_the_maps() {
    let bytes = std::fs::read(HISTORY).unwrap();
    let index = index(&bytes).unwrap();
    assert_eq!(index.iter().map(|(year, _)| *year).collect::<Vec<_>>(), YEARS);
    let counts: Vec<usize> = index.iter().map(|(_, states)| states.len()).collect();
    assert_eq!(counts, [8, 44, 36, 36, 64, 76, 121, 128, 115, 127, 139, 106, 84, 95, 178]);
    for (year, homes) in index {
        let states = decode(&bytes, year).unwrap().states;
        assert!(states.iter().map(|s| &s.continents).eq(&homes), "{year}");
        for s in states {
            let has_one = !s.continents.is_empty();
            assert_eq!(has_one, YEARS_WITH_CONTINENTS.contains(&year), "{} in {year}", s.name);
        }
    }
}

#[test]
fn states_are_in_the_right_continents() {
    let era = decode(&std::fs::read(HISTORY).unwrap(), 1914).unwrap();
    let expected: [(&str, &[Continent]); 3] = [
        ("Russian Empire", &[Asia, Europe]),
        ("Ottoman Empire", &[Asia]),
        ("Ethiopian Empire", &[Africa]),
    ];
    for (name, continents) in expected {
        let state = era.states.iter().find(|s| s.name == name);
        assert_eq!(state.map(|s| &s.continents[..]), Some(continents), "{name}");
    }
}
