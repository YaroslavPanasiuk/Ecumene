//! Checks the bundled file of subdivisions.

use std::collections::{BTreeSet, HashSet};

use atlas_core::format::decode as decode_world;
use atlas_core::model::{Polygon, Pt};
use atlas_core::project::{Projection, project};
use atlas_core::subdivisions::{Index, State, Unit, Units, decode, index};
use atlas_core::unit_world::{asked_units, far_units, frame_box};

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
        let holds = |u: &&Unit| u.shape.lods[2].iter().any(|polygon| polygon.contains(at));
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

/// The keys of the units of a country that are left out of its view.
fn left_out(units: &[Unit]) -> BTreeSet<&str> {
    let far = units.iter().zip(far_units(units)).filter(|(_, far)| *far);
    far.map(|(unit, _)| unit.key.as_str()).collect()
}

#[test]
fn only_land_that_is_far_away_is_left_out() {
    let bytes = read("subdivisions.ecu");
    let asked = |place: &str| asked_units(place, decode(&bytes, place).unwrap());
    let expected: [(&str, &[&str]); 16] = [
        ("USA", &["US-AK", "US-HI"]),
        ("PRT", &["PT-20", "PT-30"]),
        ("ECU", &["EC-W"]),
        ("MUS", &["MU-AG", "MU-RO"]),
        ("ESP", &["ES-CN"]),
        ("CPV", &[]),
        ("BHS", &[]),
        ("IDN", &[]),
        ("RUS", &[]),
        ("NOR", &[]),
        ("SWE", &[]),
        ("TKM", &[]),
        ("ERI", &[]),
        ("ARE", &[]),
        ("MYS", &[]),
        ("EST", &[]),
    ];
    for (place, far) in expected {
        assert_eq!(left_out(&asked(place)), far.iter().copied().collect(), "{place}");
    }
    // Okinawa may be left out, the main islands may not.
    let japan = asked("JPN");
    assert!(left_out(&japan).is_subset(&BTreeSet::from(["JP-47"])), "{:?}", left_out(&japan));
}

#[test]
fn what_is_joined_by_land_is_left_out_together() {
    for (place, units) in all().1 {
        let units = asked_units(&place, units);
        let far = far_units(&units);
        for (unit, is_far) in units.iter().zip(&far) {
            let same = unit.neighbours.iter().all(|n| far[usize::from(*n)] == *is_far);
            assert!(same, "{}", unit.key);
        }
    }
}

#[test]
fn a_framed_country_shows_what_is_not_far_in_every_projection() {
    for (place, units) in all().1 {
        let far = far_units(&asked_units(&place, units.clone()));
        for to in Projection::ALL {
            let moved = asked_units(&place, units.clone().into_projection(to));
            let near = moved.iter().zip(&far).filter(|(_, far)| !**far);
            let shapes: Vec<_> = near.map(|(unit, _)| &unit.shape).collect();
            let [left, bottom, right, top] = frame_box(&shapes);
            let holds = |at: Pt| at[0] >= left && at[0] <= right && at[1] >= bottom && at[1] <= top;
            for (unit, is_far) in moved.iter().zip(&far) {
                let at = unit.shape.label_at;
                if !is_far {
                    assert!(holds(at), "{} in {to:?}", unit.key);
                } else if place == "USA" {
                    assert!(!holds(at), "{} in {to:?}", unit.key);
                }
            }
        }
    }
}

#[test]
fn russia_is_not_as_wide_as_the_map() {
    let units = decode(&read("subdivisions.ecu"), "RUS").unwrap().units;
    let shapes: Vec<_> = units.iter().map(|u| &u.shape).collect();
    let [left, _, right, _] = frame_box(&shapes);
    let map = project(180.0, 0.0)[0] - project(-180.0, 0.0)[0];
    assert!(right - left < map / 2.0, "{left} to {right}");
}
