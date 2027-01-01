//! Checks what games can ask with the bundled world file.

use atlas_core::continents::Continent;
use atlas_core::format::decode;
use atlas_core::game::Game;
use atlas_core::geography::{Feature, FeatureId, Form, Group};
use atlas_core::lists::CountryList;
use atlas_core::model::{Pt, World};
use atlas_core::progress::Progress;
use atlas_core::ready::Ready;
use atlas_core::setup::{ALIKE, Catalog, Pick, Setup, Topic};
use atlas_core::thing::{Thing, click_feature};

fn world() -> World {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/world.ecu");
    decode(&std::fs::read(path).unwrap()).unwrap()
}

fn setup(topics: &[Topic], list: CountryList, continents: &[Continent]) -> Setup {
    let (topics, continents) = (topics.to_vec(), continents.to_vec());
    Setup {
        topics,
        list,
        continents,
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

#[test]
fn africa_has_the_questions_of_the_design() {
    let catalog = Catalog::new(&world());
    let count = |topics: &[Topic]| {
        catalog.available(&setup(topics, CountryList::Iso, &[Continent::Africa]))
    };
    // Western Sahara has no flag and no capital; Réunion and Saint Helena have their ruler's flag.
    assert_eq!(Topic::COUNTRIES.map(|topic| count(&[topic])), [58, 55, 57]);
    assert_eq!(count(&Topic::COUNTRIES), 170);
}

#[test]
fn the_menu_counts_what_the_game_asks() {
    let world = world();
    let menu = Catalog::new(&world);
    let mut areas = vec![Continent::ALL.to_vec()];
    areas.extend(Continent::ALL.map(|c| vec![c]));
    let mut topics = vec![Topic::COUNTRIES.to_vec()];
    topics.extend(Topic::COUNTRIES.map(|t| vec![t]));
    topics.extend(Group::ALL.map(|g| vec![Topic::Nature(g)]));
    topics.push(vec![Topic::Capital, Topic::Nature(Group::Rivers)]);
    for list in CountryList::ALL {
        let game = Catalog::new(&world.clone().showing(list));
        for area in &areas {
            for topics in &topics {
                for famous in [true, false] {
                    let setup = Setup { famous, ..setup(topics, list, area) };
                    assert_eq!(menu.available(&setup), game.available(&setup), "{setup:?}");
                    assert_eq!(menu.things(&setup).len(), game.things(&setup).len(), "{setup:?}");
                    assert_eq!(menu.key(&setup), game.key(&setup));
                }
            }
        }
    }
}

#[test]
fn nature_has_the_questions_of_the_design() {
    let catalog = Catalog::new(&world());
    let count = |famous| {
        Group::ALL.map(|group| {
            let topics = [Topic::Nature(group)];
            let setup = setup(&topics, CountryList::Iso, &Continent::ALL);
            catalog.available(&Setup { famous, ..setup })
        })
    };
    assert_eq!(count(true), [50, 18, 6, 82, 77, 50, 75, 17, 32]);
    assert_eq!(count(false), [69, 90, 33, 324, 338, 276, 219, 57, 51]);
}

#[test]
fn the_white_nile_is_right_for_the_nile_but_not_the_reverse() {
    let w = world();
    let river = |name: &str| {
        let is_it = |f: &Feature| f.kind.group() == Group::Rivers && f.name == name;
        Thing::Feature(FeatureId(w.features.iter().position(is_it).unwrap() as u16))
    };
    let setup = setup(&[Topic::Nature(Group::Rivers)], CountryList::Iso, &[Continent::Africa]);
    let answers = |name: &str| {
        let mut games =
            (0..).map(|seed| Game::new(&w, &setup, &Progress::default(), seed).unwrap());
        let game = games.find(|game| game.question().unwrap().thing == river(name)).unwrap();
        game.question().unwrap().answers.clone()
    };
    let nile = answers("Nile");
    for part in ["Nile", "White Nile", "Blue Nile", "Abay", "Mountain Nile", "Victoria Nile"] {
        assert!(nile.contains(&river(part)), "{part}");
    }
    assert!(!answers("White Nile").contains(&river("Nile")));
}

/// Every named feature can be answered with a click on it, whatever is around.
#[test]
fn every_natural_place_can_be_clicked() {
    let w = world();
    for (i, f) in w.features.iter().enumerate().filter(|(_, f)| !f.name.is_empty()) {
        let mut points = vec![f.label_at];
        match &f.form {
            Form::Line(lods) => points.extend(lods[2].iter().map(|line| line[line.len() / 2])),
            _ => points.extend(f.areas(2).iter().map(|area| area.rings[0][0])),
        }
        let among = |id: FeatureId| {
            let other = &w.features[id.index()];
            !other.name.is_empty() && other.kind.group() == f.kind.group()
        };
        let thing = Thing::Feature(FeatureId(i as u16));
        let is_hit = |p: &Pt| click_feature(&w, *p, 4000.0, among).reach.contains(&thing);
        assert!(points.iter().any(is_hit), "{}", f.name);
    }
}

#[test]
fn old_records_about_the_whole_world_are_found() {
    let whole = setup(&[Topic::Location], CountryList::UnMembers, &Continent::ALL);
    let expected = "find-places:africa+asia+europe+north-america+oceania+south-america:un-members";
    assert_eq!(Catalog::new(&world()).key(&whole), expected);
}

#[test]
fn ready_games_have_the_scores_of_earlier_ones() {
    let world = world();
    let catalog = Catalog::new(&world);
    // What the form chooses before anything was changed there.
    let first = setup(&[Topic::Location], CountryList::Iso, &Continent::ALL);
    assert_eq!(catalog.key(&Ready::World.setup()), catalog.key(&first));
    let europe = Setup { continents: vec![Continent::Europe], ..Ready::World.setup() };
    assert_eq!(catalog.key(&europe), "find-places:europe:iso-3166");
    let shown = world.clone().showing(CountryList::Iso);
    for ready in [Ready::World, Ready::Flags, Ready::Capitals] {
        let setup = ready.setup();
        let game = Game::new(&shown, &setup, &Progress::default(), 1).unwrap();
        assert!(catalog.available(&setup) > 40, "{ready:?}");
        assert_eq!(game.total(), catalog.available(&setup), "{ready:?}");
    }
}

#[test]
fn flags_that_look_alike_exist() {
    let world = world();
    for key in ALIKE.iter().copied().flatten() {
        let place = world.places.iter().find(|p| p.key == *key);
        assert!(place.is_some_and(|p| p.flag_png.is_some()), "{key}");
    }
}

#[test]
fn choices_that_mean_nothing_make_no_other_game() {
    let catalog = Catalog::new(&world());
    let europe = Setup { continents: vec![Continent::Europe], ..Ready::Flags.setup() };
    let limited = Setup { limit: Some(100_000), ..europe.clone() };
    assert!(catalog.same_game(&europe, &limited), "all are asked anyway");
    let repeat = |lives| Setup { repeat: true, lives, ..europe.clone() };
    assert!(catalog.same_game(&repeat(Some(1)), &repeat(None)), "lives mean nothing there");
    let mistakes = |repeat| Setup { pick: Pick::Mistakes, repeat, ..europe.clone() };
    assert!(catalog.same_game(&mistakes(false), &mistakes(true)), "they always repeat");
    for other in [
        Setup { lives: Some(3), ..europe.clone() },
        Setup { seconds: Some(10), ..europe.clone() },
        Setup { gray_out: false, ..europe.clone() },
        Setup { list: CountryList::UnMembers, ..europe.clone() },
        Setup { year: Some(1914), ..europe.clone() },
    ] {
        assert!(!catalog.same_game(&europe, &other), "{other:?}");
    }
    assert!(catalog.is_ready_made(&Ready::Flags.setup()) && !catalog.is_ready_made(&europe));
}
