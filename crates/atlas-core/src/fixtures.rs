//! A small invented world for tests.

use crate::continents::Continent;
use crate::geography::*;
use crate::history::{Era, State};
use crate::model::*;
use crate::subdivisions::{Unit, Units};
use crate::unit_world::unit_world;

pub fn square(x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<Pt> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

pub fn shape(polygons: Vec<Polygon>) -> Shape {
    let mut bbox = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for p in polygons.iter().flat_map(|p| p.rings.iter().flatten()) {
        bbox = [bbox[0].min(p[0]), bbox[1].min(p[1]), bbox[2].max(p[0]), bbox[3].max(p[1])];
    }
    let label_at = [(bbox[0] + bbox[2]) / 2.0, (bbox[1] + bbox[3]) / 2.0];
    Shape { lods: [polygons.clone(), polygons.clone(), polygons], bbox, label_at, main: None }
}

fn one(rings: Vec<Vec<Pt>>) -> Shape {
    shape(vec![Polygon { rings }])
}

pub fn place(id: u16, name: &str, shape: Shape) -> Place {
    Place {
        id: PlaceId(id),
        key: name.to_uppercase(),
        qid: format!("Q{id}"),
        name: name.into(),
        aliases: vec![],
        status: Status::UnMember,
        sovereign: None,
        recognition: None,
        facts: Facts {
            capital: Some(format!("{name} City")),
            population: Some(900_000),
            ..Facts::default()
        },
        neighbours: vec![],
        flag_png: None,
        capital_at: Some(shape.label_at),
        past: None,
        shape,
        color: (id % 6) as u8,
    }
}

/// Two units side by side, each a square of side 0.5, of which the first starts at `x`.
pub fn tiny_units(country: &str, x: f32) -> Units {
    let unit = |n: u16| {
        let left = x + 0.5 * f32::from(n);
        let shape = one(vec![square(left, 0.0, left + 0.5, 0.5)]);
        Unit {
            key: format!("{country}-{n}"),
            name: format!("{country} {n}"),
            local_name: None,
            kind: "province".into(),
            qid: format!("Q{n}"),
            capital: Some(format!("{country} {n} City")),
            capital_at: Some(shape.label_at),
            population: None,
            area_km2: None,
            neighbours: vec![1 - n],
            shape,
            color: n as u8,
        }
    };
    Units { units: vec![unit(0), unit(1)], quiz: vec![] }
}

/// A world of units: so many for each country, which are called as `KEN 0` with the key `KEN-0`.
pub fn unit_world_of(countries: &[(&str, u16)]) -> World {
    let mut today = tiny_world();
    for (place, (key, _)) in today.places.iter_mut().zip(countries) {
        place.key = (*key).into();
    }
    let units = |&(key, count): &(&str, u16)| {
        let unit = |n: u16| {
            let mut unit = tiny_units(key, 0.0).units.remove(0);
            (unit.key, unit.name) = (format!("{key}-{n}"), format!("{key} {n}"));
            unit.neighbours = vec![];
            unit
        };
        (key.to_string(), Units { units: (0..count).map(unit).collect(), quiz: vec![] })
    };
    unit_world(today, countries.iter().map(units).collect())
}

/// A named and an unnamed lake in Bigland, a river in two parts, and a peak.
fn features() -> Vec<Feature> {
    let feature = |key: &str, name: &str, kind, bbox: [f32; 4], form| Feature {
        key: key.into(),
        name: name.into(),
        aliases: vec![],
        kind,
        rank: 0,
        label_at: [(bbox[0] + bbox[2]) / 2.0, (bbox[1] + bbox[3]) / 2.0],
        bbox,
        fact: None,
        form,
        play: None,
    };
    let lake = |x0, y0, x1, y1| {
        let polygons = vec![Polygon { rings: vec![square(x0, y0, x1, y1)] }];
        Form::Area([polygons.clone(), polygons.clone(), polygons])
    };
    let river = vec![vec![[0.1, 0.1], [0.2, 0.15], [0.3, 0.1]], vec![[0.4, 0.1], [0.5, 0.1]]];
    let mut blue =
        feature("blue", "Lake Blue", Kind::Lake, [0.7, 0.7, 0.8, 0.8], lake(0.7, 0.7, 0.8, 0.8));
    blue.fact = Some(Fact::AreaKm2(59_947));
    let pond = feature("pond", "", Kind::Lake, [0.7, 0.2, 0.75, 0.25], lake(0.7, 0.2, 0.75, 0.25));
    let mut long = feature(
        "long",
        "Long River",
        Kind::River,
        [0.1, 0.1, 0.5, 0.15],
        Form::Line([river.clone(), river.clone(), river]),
    );
    long.aliases = vec!["Dovha".into()];
    long.fact = Some(Fact::LengthKm(6_400));
    let mut high = feature("high", "Mount High", Kind::Peak, [0.9, 0.9, 0.9, 0.9], Form::Point);
    high.fact = Some(Fact::HeightM(8_849));
    vec![blue, pond, long, high]
}

/// Bigland has a hole filled by Enclavia. Dotland is minute. Splitland sits on both map edges.
/// Greyzone covers x 0..0.3 of Bigland; Redwar's rebels hold x 0.2..0.35, overlapping it.
pub fn tiny_world() -> World {
    let mut big =
        place(0, "Bigland", one(vec![square(0.0, 0.0, 1.0, 1.0), square(0.4, 0.4, 0.6, 0.6)]));
    let mut enclave = place(1, "Enclavia", one(vec![square(0.4, 0.4, 0.6, 0.6)]));
    big.neighbours = vec![PlaceId(1)];
    enclave.neighbours = vec![PlaceId(0)];
    let dot = place(2, "Dotland", one(vec![square(-1.0, 0.0, -0.9999, 0.0001)]));
    let split = place(
        3,
        "Splitland",
        shape(vec![
            Polygon { rings: vec![square(-2.65, -0.05, -2.55, 0.05)] },
            Polygon { rings: vec![square(2.55, -0.05, 2.65, 0.05)] },
        ]),
    );
    let rebels = one(vec![square(0.2, 0.0, 0.35, 1.0)]);
    World {
        data_version: "2026-12-01".into(),
        built: 1_796_083_200,
        credits: vec!["Flag of Bigland: Ann, CC BY 4.0".into()],
        places: vec![big, enclave, dot, split],
        disputes: vec![Dispute {
            id: DisputeId(0),
            key: "GREYZONE".into(),
            name: "Greyzone".into(),
            claimants: vec!["Bigland".into(), "Splitland".into()],
            controller: "Bigland".into(),
            summary: "Claimed by both.".into(),
            places: vec![PlaceId(0)],
            covers: None,
            shape: one(vec![square(0.0, 0.0, 0.3, 1.0)]),
        }],
        conflicts: vec![Conflict {
            id: ConflictId(0),
            key: "redwar".into(),
            name: "Redwar".into(),
            places: vec![PlaceId(0)],
            parties: vec![
                Party { name: "Government".into(), government: true, red_shade: 0 },
                Party { name: "Rebels".into(), government: false, red_shade: 0 },
            ],
            areas: vec![ControlArea {
                party: Some(1),
                bands: [rebels.clone(), rebels.clone(), rebels],
            }],
            towns: vec![Town { name: "Redtown".into(), at: [0.25, 0.5], party: Some(1) }],
            source_url: "https://example.org/redwar".into(),
            source_edited: 1_796_083_200,
        }],
        features: features(),
        old: None,
        plain: vec![],
        parts: None,
    }
}

/// `tiny_world` as games see it. To the west of Bigland, Wide Sea has the part Near Sea, which has the part
/// Far Sea. In Bigland, Little Range lies within Great Range. All is in Africa.
pub fn playable_world() -> World {
    let mut w = tiny_world();
    let area = |key: &str, name: &str, kind, [x0, y0, x1, y1]: [f32; 4]| {
        let polygons = vec![Polygon { rings: vec![square(x0, y0, x1, y1)] }];
        let feature = Feature {
            key: key.into(),
            name: name.into(),
            aliases: vec![],
            kind,
            rank: 0,
            label_at: [(x0 + x1) / 2.0, (y0 + y1) / 2.0],
            bbox: [x0, y0, x1, y1],
            fact: None,
            form: Form::Name,
            play: None,
        };
        (feature, [polygons.clone(), polygons.clone(), polygons])
    };
    let added = [
        area("wide", "Wide Sea", Kind::Sea, [-0.8, 0.0, -0.5, 1.0]),
        area("near", "Near Sea", Kind::Sea, [-0.5, 0.0, -0.2, 1.0]),
        area("far", "Far Sea", Kind::Sea, [-0.2, 0.0, -0.1, 1.0]),
        area("great", "Great Range", Kind::Range, [0.1, 0.6, 0.4, 0.9]),
        area("little", "Little Range", Kind::Range, [0.2, 0.7, 0.3, 0.8]),
    ];
    let play = |outline| Play { outline, continents: vec![Continent::Africa], part_of: None };
    for feature in &mut w.features {
        feature.play = Some(play(Default::default()));
    }
    for (mut feature, outline) in added {
        feature.play = Some(play(outline));
        w.features.push(feature);
    }
    for (part, whole) in [(5, 4), (6, 5)] {
        w.features[part].play.as_mut().unwrap().part_of = Some(FeatureId(whole));
    }
    w
}

/// Over `tiny_world`: Oldland has the right half of Bigland and reaches past its coast. Its colony has the
/// left part of Splitland, and its flag.
pub fn tiny_era() -> Era {
    let state = |name: &str, shape| State {
        name: name.into(),
        qid: "Q1".into(),
        article: name.into(),
        from: 1801,
        to: Some(1922),
        ruler: None,
        description: format!("{name} was a state."),
        neighbours: vec![],
        shape,
        color: 2,
        continents: vec![Continent::Europe],
        capital: None,
        capital_at: None,
        flag_png: Some(vec![7]),
        flag_undated: false,
    };
    let mut old = state("Oldland", one(vec![square(0.5, -0.2, 1.2, 1.2)]));
    old.capital = Some("Old City".into());
    old.capital_at = Some([0.9, 0.5]);
    let mut colony = state("Oldland Colony", one(vec![square(-2.7, -0.1, -2.5, 0.1)]));
    colony.ruler = Some(PlaceId(0));
    colony.continents = vec![Continent::Africa, Continent::Asia];
    Era { year: 1914, states: vec![old, colony] }
}
