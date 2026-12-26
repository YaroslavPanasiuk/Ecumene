//! Checks what games can ask with the bundled world file.

use atlas_core::continents::Continent;
use atlas_core::format::decode;
use atlas_core::lists::CountryList;
use atlas_core::model::World;
use atlas_core::setup::{ALIKE, Catalog, Setup, Topic};

fn world() -> World {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/world.ecu");
    decode(&std::fs::read(path).unwrap()).unwrap()
}

fn setup(topics: &[Topic], list: CountryList, continents: &[Continent]) -> Setup {
    let (topics, continents) = (topics.to_vec(), continents.to_vec());
    Setup { topics, list, continents, limit: None, gray_out: true }
}

#[test]
fn africa_has_the_questions_of_the_design() {
    let catalog = Catalog::new(&world());
    let count = |topics: &[Topic]| {
        catalog.available(&setup(topics, CountryList::Iso, &[Continent::Africa]))
    };
    // Western Sahara has no flag and no capital; Réunion and Saint Helena have their ruler's flag.
    assert_eq!(Topic::ALL.map(|topic| count(&[topic])), [58, 55, 57]);
    assert_eq!(count(&Topic::ALL), 170);
}

#[test]
fn the_menu_counts_what_the_game_asks() {
    let world = world();
    let menu = Catalog::new(&world);
    let mut areas = vec![Continent::ALL.to_vec()];
    areas.extend(Continent::ALL.map(|c| vec![c]));
    let mut topics = vec![Topic::ALL.to_vec()];
    topics.extend(Topic::ALL.map(|t| vec![t]));
    for list in CountryList::ALL {
        let game = Catalog::new(&world.clone().showing(list));
        for area in &areas {
            for topics in &topics {
                let setup = setup(topics, list, area);
                assert_eq!(menu.available(&setup), game.available(&setup), "{setup:?}");
                assert_eq!(menu.places(&setup).len(), game.places(&setup).len(), "{setup:?}");
                assert_eq!(menu.key(&setup), game.key(&setup));
            }
        }
    }
}

#[test]
fn old_records_about_the_whole_world_are_found() {
    let whole = setup(&[Topic::Location], CountryList::UnMembers, &Continent::ALL);
    let expected = "find-places:africa+asia+europe+north-america+oceania+south-america:un-members";
    assert_eq!(Catalog::new(&world()).key(&whole), expected);
}

#[test]
fn flags_that_look_alike_exist() {
    let world = world();
    for key in ALIKE.iter().copied().flatten() {
        let place = world.places.iter().find(|p| p.key == *key);
        assert!(place.is_some_and(|p| p.flag_png.is_some()), "{key}");
    }
}
