//! Checks the continents against the bundled world file.

use atlas_core::continents::{Continent, places_in, view_box};
use atlas_core::format::decode;
use atlas_core::model::*;
use atlas_core::project::Projection;

fn world() -> World {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/world.ecu");
    decode(&std::fs::read(path).unwrap()).unwrap()
}

fn homes(key: &str) -> usize {
    Continent::ALL.iter().filter(|c| c.has(key)).count()
}

#[test]
fn every_place_has_a_continent_and_every_code_a_place() {
    let w = world();
    let lost: Vec<_> = w.places.iter().filter(|p| homes(&p.key) == 0).map(|p| &p.name).collect();
    assert!(lost.is_empty(), "without a continent: {lost:?}");
    for c in Continent::ALL {
        for key in c.keys() {
            assert!(w.places.iter().any(|p| p.key == *key), "{key} is not in the world");
            assert_eq!(c.keys().iter().filter(|k| *k == key).count(), 1, "{key} is repeated");
        }
    }
}

#[test]
fn continents_have_the_places_of_the_design() {
    use Continent::*;
    let w = world();
    let count = |chosen: &[Continent]| places_in(&w, chosen).len();
    let each = [Africa, Antarctica, Asia, Europe, NorthAmerica, Oceania, SouthAmerica];
    assert_eq!(each.map(|c| count(&[c])), [60, 4, 61, 64, 45, 31, 15]);
    assert_eq!(count(&Continent::ALL), 266);
    assert_eq!(count(&[Europe, Asia]), 113, "shared places count once");
    assert_eq!(count(&[]), 0);
}

#[test]
fn only_the_places_of_the_design_are_in_two_continents() {
    let w = world();
    let mut shared: Vec<&str> =
        w.places.iter().map(|p| p.key.as_str()).filter(|k| homes(k) > 1).collect();
    shared.sort_unstable();
    let expected = "ABK ARM AZE CYN CYP EGY ESB GEO IDN KAZ OSS RUS TUR WSB";
    assert_eq!(shared.join(" "), expected);
}

#[test]
fn ids_round_trip() {
    assert_eq!(Continent::ALL.map(|c| Continent::from_id(c.id())), Continent::ALL.map(Some));
    assert_eq!(Continent::from_id("atlantis"), None);
}

#[test]
fn russia_does_not_shrink_europe() {
    let w = world();
    let b = view_box(&w, &[Continent::Europe]);
    assert!(b[2] - b[0] < Projection::EqualEarth.extent()[0], "half of the globe's width");
    for key in ["ISL", "UKR"] {
        let [x, y] = w.places.iter().find(|p| p.key == key).unwrap().shape.label_at;
        assert!(b[0] < x && x < b[2] && b[1] < y && y < b[3], "{key} is out of view");
    }
}

#[test]
fn a_box_around_nothing_but_shared_places_shows_those() {
    let mut w = world();
    w.places.retain(|p| p.key == "RUS");
    assert_eq!(view_box(&w, &[Continent::Europe]), w.places[0].shape.main_part());
}

#[test]
fn old_states_are_seen_where_they_are() {
    let bytes = include_bytes!("../../../assets/history.ecu");
    let of = |year| atlas_core::history::decode(bytes, year).unwrap().into_world(world());
    let width = |b: [f32; 4]| b[2] - b[0];
    let old = of(1914);
    let africa = view_box(&old, &[Continent::Africa]);
    assert!(width(africa) < width(view_box(&old, &Continent::ALL)) / 2.0);
    for (name, is_seen) in [("Union of South Africa", true), ("Brazilian Republic", false)] {
        let [x, y] = old.places.iter().find(|p| p.name == name).unwrap().shape.label_at;
        let inside = africa[0] < x && x < africa[2] && africa[1] < y && y < africa[3];
        assert_eq!(inside, is_seen, "{name}");
    }
    let early = of(1279);
    let everything = view_box(&early, &Continent::ALL);
    for p in &early.places {
        let b = p.shape.main_part();
        assert!(everything[0] <= b[0] && b[2] <= everything[2], "{}", p.name);
    }
}
