//! Checks the bundled file of subdivisions.

use std::collections::{BTreeSet, HashSet};

use atlas_core::format::decode as decode_world;
use atlas_core::model::{Polygon, Pt};
use atlas_core::project::{Projection, project};
use atlas_core::subdivisions::{Index, State, Units, decode, index};
use atlas_core::unit_world::{asked_units, frame_box};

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

const CITIES: [City; 11] = [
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

fn area(polygons: &[Polygon]) -> f64 {
    let ring = |r: &Vec<Pt>| {
        let at = |p: Pt| [f64::from(p[0] - r[0][0]), f64::from(p[1] - r[0][1])];
        let next = r.iter().cycle().skip(1);
        let cross = r.iter().zip(next).map(|(a, b)| {
            let (a, b) = (at(*a), at(*b));
            a[0] * b[1] - a[1] * b[0]
        });
        cross.sum::<f64>().abs() / 2.0
    };
    let land = |p: &Polygon| ring(&p.rings[0]) - p.rings[1..].iter().map(ring).sum::<f64>();
    polygons.iter().map(land).sum()
}

#[test]
fn slovenia_has_twelve_regions() {
    let units = decode(&read("subdivisions.ecu"), "SVN").unwrap();
    assert_eq!(units.units.len(), 212);
    let regions = asked_units("SVN", units.clone());
    assert_eq!(regions.len(), 12);
    assert!(regions.iter().all(|r| r.key.starts_with("SVN/")));
    for lod in 0..3 {
        for region in &regions {
            let mut segments = HashSet::new();
            for ring in region.shape.lods[lod].iter().flat_map(|p| &p.rings) {
                for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                    let (a, b) = (a.map(f32::to_bits), b.map(f32::to_bits));
                    let segment = (a.min(b), a.max(b));
                    assert!(segments.insert(segment), "{} at {lod}", region.key);
                }
            }
        }
        let whole: f64 = units.units.iter().map(|u| area(&u.shape.lods[lod])).sum();
        let joined: f64 = regions.iter().map(|r| area(&r.shape.lods[lod])).sum();
        assert!((joined / whole - 1.0).abs() < 1e-3, "{joined} and not {whole} at {lod}");
    }
    for region in &regions {
        assert!(!region.neighbours.is_empty(), "{}", region.key);
        for n in &region.neighbours {
            assert_ne!(region.color, regions[usize::from(*n)].color, "{}", region.key);
        }
    }
}

#[test]
fn countries_are_framed_without_what_is_far_away() {
    let bytes = read("subdivisions.ecu");
    let framed = |place: &str| {
        let units = decode(&bytes, place).unwrap().units;
        let shapes: Vec<_> = units.iter().map(|u| &u.shape).collect();
        (frame_box(&shapes), units)
    };
    let far: [(&str, &[&str]); 7] = [
        ("CPV", &[]),
        ("BHS", &[]),
        ("FJI", &[]),
        ("IDN", &[]),
        ("USA", &["US-AK", "US-HI"]),
        ("PRT", &["PT-20", "PT-30"]),
        ("ECU", &["EC-W"]),
    ];
    for (place, far) in far {
        let ([left, bottom, right, top], units) = framed(place);
        let is_out = |at: Pt| at[0] < left || at[0] > right || at[1] < bottom || at[1] > top;
        let out = units.iter().filter(|u| is_out(u.shape.label_at));
        let out: BTreeSet<&str> = out.map(|u| u.key.as_str()).collect();
        assert_eq!(out, far.iter().copied().collect(), "{place}");
    }
    let ([left, _, right, _], _) = framed("RUS");
    let map = project(180.0, 0.0)[0] - project(-180.0, 0.0)[0];
    assert!(right - left < map / 2.0, "{left} to {right}");
}
