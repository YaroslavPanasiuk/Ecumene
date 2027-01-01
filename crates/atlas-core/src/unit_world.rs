//! A world whose places are the subdivisions of chosen countries.

use std::collections::{BTreeSet, HashMap};

use crate::dissolve::dissolve;
use crate::model::*;
use crate::subdivisions::{Unit, Units};

// Once most of a country's units are in view, other land is far if it is all of these: it would make the view
// much longer, it is well apart, and it is a small part of the country.
/// The factor by which the longer side of the view would have to grow.
const GROWTH: f32 = 1.3;
/// The gap to the view, as a share of its longer side.
const GAP: f32 = 0.1;
/// The share of all the land of the country that it would have to stay below.
const LAND: f32 = 0.25;
/// How much of a country's units are most of it: three quarters. Until then the view grows as much as it takes.
const MOST: f32 = 0.75;

/// Takes today's world as it comes from its file, and the units of the chosen countries by key.
pub fn unit_world(today: World, chosen: Vec<(String, Units)>) -> World {
    let World { data_version, built, credits, places: mut all, features, .. } = today;
    let mut countries: Vec<Place> = Vec::new();
    let mut numbers: HashMap<PlaceId, PlaceId> = HashMap::new();
    let mut places: Vec<Place> = Vec::new();
    let mut home = Vec::new();
    let mut far = Vec::new();
    for (key, units) in chosen {
        let Some(country) = all.iter().find(|p| p.key == key) else { continue };
        let id = PlaceId(countries.len() as u16);
        numbers.insert(country.id, id);
        countries.push(country.clone());
        let first = places.len() as u16;
        let units = asked_units(&key, units);
        // Decided here, in the projection of the file, so that it is the same in every other one.
        far.extend(far_units(&units));
        for unit in units {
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
    let parts = Some(Parts { countries: Box::new(countries), home, far });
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
        // With all six around it, a region has to share one.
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

/// The units of a country that are left out when it is brought into view, as the rest would become small.
/// Nothing that is joined by land to what is in view is left out.
pub fn far_units(units: &[Unit]) -> Vec<bool> {
    let mains: Vec<[f32; 4]> = units.iter().map(|u| u.shape.main_part()).collect();
    let mut rest: Vec<(Vec<usize>, [f32; 4])> = joined_by_land(units)
        .into_iter()
        .filter_map(|group| {
            let around = group.iter().map(|i| mains[*i]).reduce(union)?;
            Some((group, around))
        })
        .collect();
    // How far the middle of a group is from all units together.
    let apart = |[left, bottom, right, top]: [f32; 4]| {
        let (x, y) = ((left + right) / 2.0, (bottom + top) / 2.0);
        let to = |u: &Unit| (u.shape.label_at[0] - x).hypot(u.shape.label_at[1] - y);
        units.iter().map(to).sum::<f32>()
    };
    // The one with the most units, and of several the most central.
    let first = (0..rest.len()).min_by(|a, b| {
        let (a, b) = (&rest[*a], &rest[*b]);
        b.0.len().cmp(&a.0.len()).then_with(|| apart(a.1).total_cmp(&apart(b.1)))
    });
    // `land_size` is the side of a square.
    let lands: Vec<f32> = units.iter().map(|u| u.shape.land_size().powi(2)).collect();
    let all: f32 = lands.iter().sum();
    let mut far = vec![false; units.len()];
    let Some(first) = first else { return far };
    let (first, mut view) = rest.swap_remove(first);
    let mut taken = first.len();
    let longer = |b: [f32; 4]| (b[2] - b[0]).max(b[3] - b[1]);
    loop {
        let gap = |b: [f32; 4]| {
            let x = (b[0] - view[2]).max(view[0] - b[2]).max(0.0);
            let y = (b[1] - view[3]).max(view[1] - b[3]).max(0.0);
            x.hypot(y)
        };
        let gaps = rest.iter().map(|(_, around)| gap(*around)).enumerate();
        let Some((nearest, _)) = gaps.min_by(|a, b| a.1.total_cmp(&b.1)) else { break };
        let (group, around) = rest.swap_remove(nearest);
        let wider = union(view, around);
        let is_far = taken as f32 >= MOST * units.len() as f32
            && longer(wider) > GROWTH * longer(view)
            && gap(around) >= GAP * longer(view)
            && group.iter().map(|i| lands[*i]).sum::<f32>() < LAND * all;
        if is_far {
            group.into_iter().for_each(|i| far[i] = true);
        } else {
            view = wider;
            taken += group.len();
        }
    }
    far
}

/// The units in groups that their neighbours connect.
fn joined_by_land(units: &[Unit]) -> Vec<Vec<usize>> {
    let mut seen = vec![false; units.len()];
    let mut groups = Vec::new();
    for first in 0..units.len() {
        if std::mem::replace(&mut seen[first], true) {
            continue;
        }
        let mut group = vec![first];
        let mut next = 0;
        while next < group.len() {
            for n in units[group[next]].neighbours.iter().map(|n| usize::from(*n)) {
                if !std::mem::replace(&mut seen[n], true) {
                    group.push(n);
                }
            }
            next += 1;
        }
        groups.push(group);
    }
    groups
}

/// What to bring into view for units: their main parts and where their names stand, which may be on another
/// island. Callers leave out the far ones.
pub fn frame_box(units: &[&Shape]) -> [f32; 4] {
    let held = |shape: &&Shape| {
        let [x, y] = shape.label_at;
        union(shape.main_part(), [x, y, x, y])
    };
    units.iter().map(held).reduce(union).unwrap_or_default()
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
        assert_eq!(parts.far, [false; 4]);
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

    /// Squares of side 0.1 at the given corners, each joined to those named.
    fn islands(at: &[([f32; 2], &[u16])]) -> Vec<Unit> {
        let unit = |([x, y], neighbours): &([f32; 2], &[u16])| {
            let mut unit = tiny_units("AAA", 0.0).units.remove(0);
            let ring = square(*x, *y, *x + 0.1, *y + 0.1);
            unit.shape = shape(vec![Polygon { rings: vec![ring] }]);
            unit.neighbours = neighbours.to_vec();
            unit
        };
        at.iter().map(unit).collect()
    }

    #[test]
    fn land_of_its_own_far_away_is_left_out() {
        // The first is alone, and the most units are joined at the other end.
        let units = islands(&[
            ([3.0, 0.0], &[]),
            ([0.0, 0.0], &[2]),
            ([0.1, 0.0], &[1, 3]),
            ([0.2, 0.0], &[2]),
            ([0.35, 0.0], &[]),
        ]);
        assert_eq!(far_units(&units), [true, false, false, false, false]);
        // With one joined to the next all the way, nothing is left out.
        let joined = islands(&[
            ([3.0, 0.0], &[3]),
            ([0.0, 0.0], &[2]),
            ([0.1, 0.0], &[1, 3]),
            ([0.2, 0.0], &[2, 0]),
        ]);
        assert_eq!(far_units(&joined), [false; 4]);
        // Of islands that are each alone, one in the midst of the others is where it starts.
        let alone = [3.0, 0.0, 0.15, 0.3, 0.45].map(|x| ([x, 0.0], &[][..]));
        assert_eq!(far_units(&islands(&alone)), [true, false, false, false, false]);
        assert_eq!(far_units(&[]), [false; 0]);
    }

    /// Six units joined in two rows of three, and the given islands.
    fn with_main_land(others: &[([f32; 2], &[u16])]) -> Vec<bool> {
        let rows: [&[u16]; 6] = [&[1, 3], &[0, 2], &[1], &[0, 4], &[3, 5], &[4]];
        let main = (0..).zip(rows).map(|(i, n)| ([0.1 * (i % 3) as f32, 0.0], n));
        let units = islands(&main.chain(others.iter().copied()).collect::<Vec<_>>());
        far_units(&units).split_off(6)
    }

    #[test]
    fn land_is_far_only_if_it_is_small_apart_and_widens_the_view() {
        assert_eq!(with_main_land(&[([0.35, 0.0], &[])]), [true]);
        assert_eq!(with_main_land(&[([0.32, 0.0], &[])]), [false], "it is close");
        assert_eq!(with_main_land(&[([0.1, 0.17], &[])]), [false], "the view grows little");
        // Two units of eight are a quarter of the land.
        assert_eq!(with_main_land(&[([0.35, 0.0], &[7]), ([0.45, 0.0], &[6])]), [false; 2]);
        // The nearer one is left out, and the next is still looked at.
        assert_eq!(with_main_land(&[([-0.18, 0.0], &[]), ([0.1, 0.27], &[])]), [true, false]);
    }

    #[test]
    fn a_frame_holds_the_shapes_given() {
        let units = islands(&[([0.0, 0.0], &[]), ([3.0, 0.0], &[])]);
        assert_eq!(frame_box(&[&units[0].shape, &units[1].shape]), [0.0, 0.0, 3.1, 0.1]);
        assert_eq!(frame_box(&[]), [0.0; 4]);
        let mut named_elsewhere = units[0].shape.clone();
        named_elsewhere.label_at = [0.05, 0.2];
        assert_eq!(frame_box(&[&named_elsewhere]), [0.0, 0.0, 0.1, 0.2]);
    }
}
