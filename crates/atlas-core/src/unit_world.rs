//! A world whose places are the subdivisions of chosen countries.

use std::collections::{BTreeSet, HashMap};

use crate::dissolve::dissolve;
use crate::model::*;
use crate::subdivisions::{Unit, Units};

/// A view that holds most of a country grows at most by this factor for one more unit.
const GROWTH: f32 = 1.3;

/// Takes today's world as it comes from its file, and the units of the chosen countries by key.
pub fn unit_world(today: World, chosen: Vec<(String, Units)>) -> World {
    let World { data_version, built, credits, places: mut all, features, .. } = today;
    let mut countries: Vec<Place> = Vec::new();
    let mut numbers: HashMap<PlaceId, PlaceId> = HashMap::new();
    let mut places: Vec<Place> = Vec::new();
    let mut home = Vec::new();
    for (key, units) in chosen {
        let Some(country) = all.iter().find(|p| p.key == key) else { continue };
        let id = PlaceId(countries.len() as u16);
        numbers.insert(country.id, id);
        countries.push(country.clone());
        let first = places.len() as u16;
        for unit in asked_units(&key, units) {
            home.push(id);
            places.push(place(PlaceId(places.len() as u16), first, unit));
        }
    }
    all.retain(|p| !numbers.contains_key(&p.id));
    let plain: Vec<Shape> = all.into_iter().map(|p| p.shape).collect();
    for (country, id) in countries.iter_mut().zip(0..) {
        country.id = PlaceId(id);
        country.sovereign = country.sovereign.and_then(|s| numbers.get(&s).copied());
        country.neighbours =
            country.neighbours.iter().filter_map(|n| numbers.get(n)).copied().collect();
    }
    let countries = World {
        data_version: data_version.clone(),
        built,
        credits: credits.clone(),
        places: countries,
        plain: plain.clone(),
        ..World::default()
    };
    let parts = Some(Parts { countries: Box::new(countries), home });
    World { data_version, built, credits, places, features, plain, parts, ..World::default() }
}

/// `first` is the number of the first unit of the same country, from which neighbours are counted.
fn place(id: PlaceId, first: u16, unit: Unit) -> Place {
    Place {
        id,
        key: unit.key,
        qid: unit.qid,
        name: unit.name,
        aliases: vec![],
        status: Status::Special,
        sovereign: None,
        recognition: None,
        facts: Facts { capital: unit.capital, ..Facts::default() },
        neighbours: unit.neighbours.iter().map(|n| PlaceId(first + n)).collect(),
        flag_png: None,
        shape: unit.shape,
        capital_at: unit.capital_at,
        past: None,
        color: unit.color,
    }
}

/// The units that a game asks: the quiz set if there is one, or else the units.
pub fn asked_units(country: &str, units: Units) -> Vec<Unit> {
    let Units { units, quiz } = units;
    if quiz.is_empty() {
        return units;
    }
    let mut region_of = vec![0; units.len()];
    for (region, (_, members)) in quiz.iter().enumerate() {
        for member in members {
            region_of[usize::from(*member)] = region as u16;
        }
    }
    let mut regions: Vec<Unit> = Vec::new();
    for (i, (name, members)) in (0..).zip(quiz) {
        let members: Vec<&Unit> = members.iter().map(|m| &units[usize::from(*m)]).collect();
        let around = members.iter().flat_map(|u| &u.neighbours);
        let around: BTreeSet<u16> = around.map(|n| region_of[usize::from(*n)]).collect();
        let neighbours: Vec<u16> = around.into_iter().filter(|n| *n != i).collect();
        let is_free = |color: &u8| {
            let mut before = neighbours.iter().filter_map(|n| regions.get(usize::from(*n)));
            before.all(|region| region.color != *color)
        };
        let color = (0..FILL_COLORS).find(is_free).unwrap_or(0);
        regions.push(Unit {
            key: format!("{country}/{name}"),
            name,
            local_name: None,
            kind: "region".into(),
            qid: String::new(),
            capital: None,
            capital_at: None,
            population: None,
            area_km2: None,
            neighbours,
            shape: joined(&members),
            color,
        });
    }
    regions
}

/// The area of several units, labelled where the largest of them is.
fn joined(members: &[&Unit]) -> Shape {
    let lods = [0, 1, 2].map(|lod| {
        let polygons: Vec<&Polygon> = members.iter().flat_map(|u| &u.shape.lods[lod]).collect();
        dissolve(&polygons)
    });
    let largest = members.iter().max_by(|a, b| a.shape.land_size().total_cmp(&b.shape.land_size()));
    let label_at = largest.map_or([0.0; 2], |u| u.shape.label_at);
    let bbox = members.iter().map(|u| u.shape.bbox).reduce(union);
    Shape { lods, bbox: bbox.unwrap_or_default(), label_at, main: None }
}

fn union(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

/// What to bring into view for a country: its main land, and what is not so far from it that the rest would
/// become small.
pub fn frame_box(units: &[&Shape]) -> [f32; 4] {
    let mut rest: Vec<&Shape> = units.to_vec();
    // From the unit in the midst of the others. The largest may be the one far away, as Alaska is.
    let apart = |from: &Shape| {
        let to = |other: &&Shape| {
            let (a, b) = (from.label_at, other.label_at);
            (a[0] - b[0]).hypot(a[1] - b[1])
        };
        units.iter().map(to).sum::<f32>()
    };
    let summed: Vec<f32> = units.iter().map(|u| apart(u)).collect();
    let middle = (0..summed.len()).min_by(|a, b| summed[*a].total_cmp(&summed[*b]));
    let Some(middle) = middle else { return [0.0; 4] };
    let mut view = rest.swap_remove(middle).main_part();
    let longer = |b: [f32; 4]| (b[2] - b[0]).max(b[3] - b[1]);
    let enough = (units.len() * 5).div_ceil(6);
    let mut taken = 1;
    loop {
        let gap = |shape: &&Shape| {
            let b = shape.main_part();
            let x = (b[0] - view[2]).max(view[0] - b[2]).max(0.0);
            let y = (b[1] - view[3]).max(view[1] - b[3]).max(0.0);
            x.hypot(y)
        };
        let gaps = rest.iter().map(gap).enumerate();
        let Some((nearest, _)) = gaps.min_by(|a, b| a.1.total_cmp(&b.1)) else { return view };
        let wider = union(view, rest.swap_remove(nearest).main_part());
        if taken >= enough && longer(wider) > GROWTH * longer(view) {
            return view;
        }
        view = wider;
        taken += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{shape, square, tiny_units, tiny_world};

    /// Bigland, Enclavia and Dotland, of which the first two are chosen. Atlantis is not there.
    fn world() -> World {
        let mut today = tiny_world();
        today.places.truncate(3);
        let chosen = [("BIGLAND", 0.0), ("ATLANTIS", 2.0), ("ENCLAVIA", 1.0)];
        let chosen = chosen.map(|(key, x)| (key.to_string(), tiny_units(key, x)));
        unit_world(today, chosen.to_vec())
    }

    #[test]
    fn units_are_places_and_the_rest_is_plain() {
        let w = world();
        assert_eq!(w.validate(), Ok(()));
        let parts = w.parts.as_ref().unwrap();
        assert_eq!(parts.countries.validate(), Ok(()));
        assert_eq!((w.places.len(), parts.countries.places.len()), (4, 2));
        assert_eq!(parts.home, [PlaceId(0), PlaceId(0), PlaceId(1), PlaceId(1)]);
        let dot = tiny_world().places[2].shape.clone();
        assert_eq!(w.plain, [dot]);
        assert_eq!(parts.countries.plain, w.plain);
        for places in [&w.places, &parts.countries.places] {
            assert!(places.iter().enumerate().all(|(i, p)| p.id.index() == i));
        }
        let last = &w.places[3];
        assert_eq!((last.key.as_str(), last.name.as_str()), ("ENCLAVIA-1", "ENCLAVIA 1"));
        assert_eq!(last.capital(), Some("ENCLAVIA 1 City"));
        assert_eq!(last.capital_at, Some(last.shape.label_at));
        assert_eq!((last.color, last.status), (1, Status::Special));
        assert_eq!(last.neighbours, [PlaceId(2)]);
        assert_eq!(parts.countries.places[1].neighbours, [PlaceId(0)]);
        assert_eq!(w.features, tiny_world().features);
        assert!(w.disputes.is_empty() && w.conflicts.is_empty() && w.old.is_none());
    }

    #[test]
    fn a_quiz_set_is_asked_instead_of_its_units() {
        let mut units = tiny_units("AAA", 0.0);
        // Wider to the west, so that it is the larger one.
        let wide = Polygon { rings: vec![square(-1.0, 0.0, 0.5, 0.5)] };
        units.units[0].shape = shape(vec![wide]);
        let mut third = tiny_units("BBB", 1.0).units.remove(0);
        third.neighbours = vec![1];
        units.units[1].neighbours.push(2);
        units.units.push(third);
        assert_eq!(asked_units("AAA", units.clone()), units.units);
        units.quiz = vec![("West".into(), vec![0, 1]), ("East".into(), vec![2])];
        let asked = asked_units("AAA", units.clone());
        let [west, east] = &asked[..] else { panic!("two") };
        assert_eq!((west.key.as_str(), west.name.as_str()), ("AAA/West", "West"));
        assert_eq!((&west.capital, west.capital_at), (&None, None));
        assert_eq!(west.shape.lods[0].len(), 1);
        assert_eq!(west.shape.bbox, [-1.0, 0.0, 1.0, 0.5]);
        assert_eq!(west.shape.label_at, units.units[0].shape.label_at);
        assert_eq!((&west.neighbours, &east.neighbours), (&vec![1], &vec![0]));
        assert_eq!((west.color, east.color), (0, 1));
    }

    #[test]
    fn a_large_unit_far_away_is_not_in_the_frame() {
        let one = |x0, y0, x1, y1| shape(vec![Polygon { rings: vec![square(x0, y0, x1, y1)] }]);
        let mut units: Vec<Shape> =
            (0..6).map(|i| one(0.1 * i as f32, 0.0, 0.1 * (i + 1) as f32, 0.1)).collect();
        units.insert(0, one(3.0, 0.0, 4.0, 1.0));
        let shapes: Vec<&Shape> = units.iter().collect();
        let [left, _, right, _] = frame_box(&shapes);
        assert_eq!((left, right), (0.0, 0.6));
        assert_eq!(frame_box(&shapes[..1]), [3.0, 0.0, 4.0, 1.0]);
        assert_eq!(frame_box(&[]), [0.0; 4]);
    }
}
