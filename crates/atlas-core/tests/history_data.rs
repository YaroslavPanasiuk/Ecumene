//! Checks the bundled file with the states of earlier years.

use std::collections::HashMap;

use atlas_core::continents::Continent::{self, *};
use atlas_core::format;
use atlas_core::game::Game;
use atlas_core::history::{YEARS, YEARS_WITH_CONTINENTS, decode, index};
use atlas_core::lists::CountryList;
use atlas_core::progress::Progress;
use atlas_core::setup::{ALIKE_OLD, Catalog, Pick, Setup, Topic};
use atlas_core::spatial::{Areas, Hit, SpatialIndex};

const ALL: Areas = Areas { conflicts: true, disputes: true };
const HISTORY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/history.ecu");
const TODAY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/world.ecu");

#[test]
fn the_file_is_complete() {
    let bytes = std::fs::read(HISTORY).unwrap();
    assert!(bytes.len() < 8_000_000, "{} bytes", bytes.len());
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

/// The app follows a state from year to year by both.
#[test]
fn no_two_states_of_a_year_have_the_same_name_and_article() {
    let bytes = std::fs::read(HISTORY).unwrap();
    for era in YEARS.map(|year| decode(&bytes, year).unwrap()) {
        let mut seen = std::collections::HashSet::new();
        for state in &era.states {
            assert!(seen.insert((&state.name, &state.article)), "{} {}", era.year, state.name);
        }
    }
}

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
    assert_eq!(index.years.iter().map(|(year, _)| *year).collect::<Vec<_>>(), YEARS);
    let counts: Vec<usize> = index.years.iter().map(|(_, states)| states.len()).collect();
    assert_eq!(counts, [8, 44, 36, 36, 64, 76, 121, 128, 115, 127, 139, 106, 84, 95, 177]);
    for (year, known) in index.years {
        let era = decode(&bytes, year).unwrap();
        assert_eq!(era.known(), known, "{year}");
        for s in era.states {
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

/// The years that are checked so far, with some capitals that must be right.
const CAPITALS: [(i32, &[(&str, &str)]); 12] = [
    (
        -1250,
        &[("Hittites", "Hattusa"), ("Assyria", "Assur"), ("New Kingdom of Egypt", "Pi-Ramesses")],
    ),
    (-500, &[("Roman Republic", "Rome"), ("Macedonian Empire", "Aigai"), ("Qi", "Linzi")]),
    (
        -323,
        &[
            ("Macedonian Empire", "Pella"),
            ("Nanda Empire", "Pataliputra"),
            ("Carthage", "Carthage"),
        ],
    ),
    (117, &[("Roman Empire", "Rome"), ("Han Dynasty", "Luoyang"), ("Kingdom of Kush", "Meroë")]),
    (
        800,
        &[
            ("Abbasid Caliphate", "Baghdad"),
            ("Tang Dynasty", "Chang'an"),
            ("Republic of Venice", "Malamocco"),
            ("Heian Japan", "Heian-kyō"),
        ],
    ),
    (
        1279,
        &[
            ("Mongol Empire", "Khanbaliq"),
            ("Kingdom of Jerusalem", "Acre"),
            ("Khmer Empire", "Yasodharapura"),
            ("Kamakura Shogunate", "Kamakura"),
        ],
    ),
    (
        1492,
        &[
            ("Ottoman Empire", "Constantinople"),
            ("Ming Dynasty", "Beijing"),
            ("Kingdom of France", "Paris"),
            ("Inca Empire", "Cusco"),
            ("Joseon", "Hanseong"),
        ],
    ),
    (
        1815,
        &[
            ("Ottoman Empire", "Constantinople"),
            ("Russian Empire", "Saint Petersburg"),
            ("Portuguese Empire", "Rio de Janeiro"),
            ("Kingdom of Portugal", "Lisbon"),
        ],
    ),
    (
        1880,
        &[
            ("Ottoman Empire", "Constantinople"),
            ("British Raj", "Calcutta"),
            ("Ethiopian Empire", "Debre Tabor"),
            // Until 30 October, then Tegucigalpa.
            ("Honduras", "Comayagua"),
        ],
    ),
    (
        1914,
        &[
            ("Ottoman Empire", "Constantinople"),
            ("Russian Empire", "Saint Petersburg"),
            ("Republic of China", "Beijing"),
            ("Brazilian Republic", "Rio de Janeiro"),
            ("Kingdom of Italy", "Rome"),
        ],
    ),
    (
        1938,
        &[
            // Until October, then Chongqing.
            ("Republic of China", "Wuhan"),
            ("Dominion of New Zealand", "Wellington"),
            ("Dominican Republic", "Ciudad Trujillo"),
            ("Republic of Lithuania", "Kaunas"),
        ],
    ),
    (
        1989,
        &[
            ("Federal Republic of Germany", "Bonn"),
            ("Federal Republic of Nigeria", "Lagos"),
            ("Tanzania", "Dar es Salaam"),
            ("Union of Soviet Socialist Republics", "Moscow"),
        ],
    ),
];
const YEARS_WITH_FLAGS: [i32; 5] = [1815, 1880, 1914, 1938, 1989];

#[test]
fn years_have_their_topics() {
    let index = index(&std::fs::read(HISTORY).unwrap()).unwrap();
    for (year, known) in index.years {
        let has_capitals = CAPITALS.iter().any(|(y, _)| *y == year);
        let has_flags = YEARS_WITH_FLAGS.contains(&year);
        let expected =
            [(Topic::Location, true), (Topic::Flag, has_flags), (Topic::Capital, has_capitals)];
        let expected: Vec<Topic> =
            expected.iter().filter(|(_, has)| *has).map(|(t, _)| *t).collect();
        assert_eq!(Catalog::of_year(year, &known).topics(), expected, "{year}");
    }
}

#[test]
fn capitals_are_those_of_the_year() {
    let bytes = std::fs::read(HISTORY).unwrap();
    for (year, capitals) in CAPITALS {
        let era = decode(&bytes, year).unwrap();
        for (name, capital) in capitals {
            let state = era.states.iter().find(|s| s.name == *name).expect(name);
            assert_eq!(state.capital.as_deref(), Some(*capital), "{name} in {year}");
        }
    }
}

#[test]
fn unclear_capitals_are_left_out() {
    let era = decode(&std::fs::read(HISTORY).unwrap(), -500).unwrap();
    // It moved between four cities, and two halves had one each.
    for name in ["Achaemenid Empire", "Janapada of Avanti"] {
        let state = era.states.iter().find(|s| s.name == name).expect(name);
        assert_eq!(state.capital, None, "{name}");
    }
}

#[test]
fn british_lands_accept_the_british_flag() {
    let bytes = std::fs::read(HISTORY).unwrap();
    for year in [1914, 1938] {
        let era = decode(&bytes, year).unwrap();
        let flag = |name: &str| &era.states.iter().find(|s| s.name == name).expect(name).flag_png;
        assert!(flag("British Empire").is_some());
        assert_eq!(flag("British Raj"), flag("British Empire"), "{year}");
    }
}

#[test]
fn flags_are_pictures_of_a_useful_size() {
    let bytes = std::fs::read(HISTORY).unwrap();
    for year in YEARS {
        let flags = decode(&bytes, year).unwrap().states.into_iter();
        for (name, png) in flags.filter_map(|s| Some((s.name, s.flag_png?))) {
            assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"), "{name} in {year}");
            let width = u32::from_be_bytes(png[16..20].try_into().unwrap());
            assert!(width >= 100, "{name} in {year} is {width} wide");
        }
    }
}

#[test]
fn the_menu_counts_what_a_game_on_an_old_map_asks() {
    let bytes = std::fs::read(HISTORY).unwrap();
    let mut areas = vec![Continent::ALL.to_vec()];
    areas.extend(Continent::ALL.map(|c| vec![c]));
    let mut topics = vec![Topic::COUNTRIES.to_vec()];
    topics.extend(Topic::COUNTRIES.map(|t| vec![t]));
    let today = format::decode(&std::fs::read(TODAY).unwrap()).unwrap();
    for (year, known) in index(&bytes).unwrap().years {
        let menu = Catalog::of_year(year, &known);
        let world = decode(&bytes, year).unwrap().into_world(today.clone());
        let game = Catalog::new(&world);
        for (continents, topics) in areas.iter().flat_map(|a| topics.iter().map(move |t| (a, t))) {
            let setup = Setup {
                topics: topics.clone(),
                continents: continents.clone(),
                country: None,
                year: Some(year),
                list: CountryList::Iso,
                limit: None,
                gray_out: true,
                famous: true,
                seconds: None,
                lives: Some(1),
                repeat: false,
                pick: Pick::Random,
            };
            assert_eq!(menu.available(&setup), game.available(&setup), "{setup:?}");
            assert_eq!(menu.things(&setup).len(), game.things(&setup).len(), "{setup:?}");
            let asked =
                Game::new(&world, &setup, &Progress::default(), 0).map_or(0, |game| game.total());
            assert_eq!(menu.available(&setup), asked, "{setup:?}");
        }
    }
}

#[test]
fn flags_of_old_states_that_look_alike_exist() {
    let bytes = std::fs::read(HISTORY).unwrap();
    let eras: Vec<_> = YEARS.iter().map(|year| decode(&bytes, *year).unwrap()).collect();
    for (year, names) in ALIKE_OLD {
        let era = eras.iter().find(|era| era.year == *year).unwrap();
        for name in *names {
            let has_flag = era.states.iter().any(|s| s.name == *name && s.flag().is_some());
            assert!(has_flag, "{name} in {year}");
        }
    }
}

#[test]
fn undated_flags_are_marked() {
    let bytes = std::fs::read(HISTORY).unwrap();
    let of = |year, name: &str| {
        let states = decode(&bytes, year).unwrap().states;
        let state = states.into_iter().find(|s| s.name == name).expect(name);
        (state.flag_png.is_some(), state.flag_undated)
    };
    assert_eq!(of(1815, "Maratha Empire"), (true, true));
    assert_eq!(of(1880, "German Empire"), (true, false));
    // Those of its article are from 1889.
    assert_eq!(of(1815, "Qing Dynasty"), (false, false));
}

/// The star on the map needs them.
#[test]
fn every_capital_is_somewhere() {
    let bytes = std::fs::read(HISTORY).unwrap();
    for year in YEARS {
        for s in decode(&bytes, year).unwrap().states {
            assert_eq!(s.capital.is_some(), s.capital_at.is_some(), "{} in {year}", s.name);
        }
    }
}
