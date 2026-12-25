//! Checks the bundled world file.

use std::collections::HashSet;

use atlas_core::format::decode;
use atlas_core::model::*;
use atlas_core::project::project;
use atlas_core::spatial::{Hit, SpatialIndex};

fn world() -> World {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/world.ecu");
    decode(&std::fs::read(path).unwrap()).unwrap()
}

/// All 249 ISO 3166-1 codes, which include every UN member and observer, and the partly
/// recognised states.
#[test]
fn every_required_place_exists() {
    let w = world();
    let keys: HashSet<&str> = w.places.iter().map(|p| p.key.as_str()).collect();
    let missing: Vec<_> =
        include_str!("required.txt").split_whitespace().filter(|k| !keys.contains(k)).collect();
    assert!(missing.is_empty(), "missing {missing:?}");
    let count = |s: Status| w.places.iter().filter(|p| p.status == s).count();
    assert_eq!((count(Status::UnMember), count(Status::UnObserver)), (193, 2));
}

#[test]
fn everything_has_a_shape_at_every_level_and_can_be_clicked() {
    let w = world();
    let index = SpatialIndex::new(&w);
    for p in &w.places {
        assert!(p.shape.lods.iter().all(|l| !l.is_empty()), "{} has no shape", p.name);
        let id = Some(p.id);
        let ok = match index.hit(&w, p.shape.label_at, 0.0, true) {
            Some(Hit::Place(hit)) => hit == p.id,
            Some(Hit::Dispute { under, .. } | Hit::Control { under, .. }) => under == id,
            None => false,
        };
        assert!(ok, "{} is not found at its own label", p.name);
    }
    for d in &w.disputes {
        assert!(d.shape.lods.iter().all(|l| !l.is_empty()), "{} has no shape", d.name);
        let ok = match index.hit(&w, d.shape.label_at, 0.0, false) {
            Some(Hit::Dispute { id, .. }) => id == d.id,
            Some(Hit::Place(hit)) => d.covers == Some(hit),
            _ => false,
        };
        assert!(ok, "{} is not found at its own label", d.name);
    }
}

#[test]
fn contested_cities_are_where_the_design_says() {
    let w = world();
    let index = SpatialIndex::new(&w);
    let place_at = |lon, lat| {
        let under = match index.hit(&w, project(lon, lat), 0.0, false) {
            Some(Hit::Place(id)) => Some(id),
            Some(Hit::Dispute { under, .. }) => under,
            _ => None,
        };
        under.map(|id| w.places[id.index()].key.as_str())
    };
    for (city, lon, lat, key) in [
        ("Simferopol", 34.10, 44.95, "UKR"),
        ("Donetsk", 37.80, 48.00, "UKR"),
        ("Pristina", 21.16, 42.66, "KOS"),
        ("Hargeisa", 44.06, 9.56, "SOL"),
        ("Mogadishu", 45.34, 2.05, "SOM"),
        ("Sukhumi", 41.02, 43.01, "ABK"),
        ("Tiraspol", 29.60, 46.84, "TRN"),
        ("Ramallah", 35.20, 31.90, "PSE"),
        ("Gaza", 34.45, 31.50, "PSE"),
        ("Laayoune", -13.20, 27.15, "ESH"),
        ("Taipei", 121.55, 25.04, "TWN"),
        ("Cayenne", -52.32, 4.92, "GUF"),
        ("Maseru", 27.50, -29.32, "LSO"),
    ] {
        assert_eq!(place_at(lon, lat), Some(key), "{city}");
    }
}

#[test]
fn every_un_member_has_the_essentials() {
    for p in world().places.iter().filter(|p| p.status == Status::UnMember) {
        let f = &p.facts;
        assert!(f.capital.is_some(), "{} has no capital", p.name);
        assert!(f.population.is_some_and(|n| n > 5_000), "{} has no population", p.name);
        assert!(f.area_km2.is_some_and(|a| a > 1.0), "{} has no area", p.name);
        assert!(p.flag_png.is_some(), "{} has no flag", p.name);
    }
}

#[test]
fn stays_small() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/world.ecu");
    assert!(std::fs::metadata(path).unwrap().len() < 15_000_000);
}
