//! Lists of countries, and turning the world into one that has only the places of a list.
//! They are not part of the world file, because files that people already have do not know about them.

use std::collections::{HashMap, HashSet};

use crate::model::{Place, PlaceId, Polygon, Pt, Shape, Status, World};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CountryList {
    /// Every place with a code in ISO 3166-1.
    #[default]
    Iso,
    UnMembers,
    /// UN members and observers.
    UnStates,
    /// Also partly recognised and unrecognised ones.
    States,
    Everything,
}

/// The places with an ISO code that are neither members nor observers of the UN.
const ISO_OTHERS: &[&str] = &[
    "ABW", "AIA", "ALA", "ASM", "ATA", "ATF", "BES", "BLM", "BMU", "BVT", "CCK", "COK", "CUW",
    "CXR", "CYM", "ESH", "FLK", "FRO", "GGY", "GIB", "GLP", "GRL", "GUF", "GUM", "HKG", "HMD",
    "IMN", "IOT", "JEY", "MAC", "MAF", "MNP", "MSR", "MTQ", "MYT", "NCL", "NFK", "NIU", "PCN",
    "PRI", "PYF", "REU", "SGS", "SHN", "SJM", "SPM", "SXM", "TCA", "TKL", "TWN", "UMI", "VGB",
    "VIR", "WLF",
];

impl CountryList {
    pub const ALL: [Self; 5] =
        [Self::Iso, Self::UnMembers, Self::UnStates, Self::States, Self::Everything];

    /// The name used in settings.
    pub fn id(self) -> &'static str {
        match self {
            Self::Iso => "iso-3166",
            Self::UnMembers => "un-members",
            Self::UnStates => "un-states",
            Self::States => "states",
            Self::Everything => "everything",
        }
    }

    /// Anything unknown means the usual list.
    pub fn from_id(id: &str) -> Self {
        Self::ALL.into_iter().find(|list| list.id() == id).unwrap_or_default()
    }

    pub fn has(self, place: &Place) -> bool {
        let in_un = matches!(place.status, Status::UnMember | Status::UnObserver);
        match self {
            Self::Iso => in_un || ISO_OTHERS.contains(&place.key.as_str()),
            Self::UnMembers => place.status == Status::UnMember,
            Self::UnStates => in_un,
            Self::States => {
                in_un || matches!(place.status, Status::PartlyRecognised | Status::Unrecognised)
            }
            Self::Everything => true,
        }
    }
}

impl World {
    /// Today's world with only the places of a list. Others join the place that they belong to, or
    /// become plain land. Places are numbered anew.
    pub fn showing(mut self, list: CountryList) -> Self {
        if list == CountryList::Everything {
            return self;
        }
        let on_list: Vec<bool> = self.places.iter().map(|p| list.has(p)).collect();
        let owner = |from: &Place| {
            let mut at = from;
            // No chain is longer than this, unless it goes in circles.
            for _ in 0..self.places.len() {
                if on_list[at.id.index()] {
                    return Some(at.id);
                }
                at = &self.places[at.sovereign?.index()];
            }
            None
        };
        let owners: Vec<Option<PlaceId>> = self.places.iter().map(owner).collect();
        let mut numbers = vec![None; on_list.len()];
        let listed = (0..on_list.len()).filter(|i| on_list[*i]);
        for (new, old) in listed.enumerate() {
            numbers[old] = Some(PlaceId(new as u16));
        }
        let number = |old: PlaceId| numbers[owners[old.index()]?.index()];
        let renumber = |ids: &mut Vec<PlaceId>| {
            let mut seen = HashSet::new();
            *ids = ids.iter().filter_map(|id| number(*id)).filter(|id| seen.insert(*id)).collect();
        };

        let (kept, others): (Vec<_>, Vec<_>) =
            self.places.drain(..).partition(|p| on_list[p.id.index()]);
        self.places = kept;
        let mut joining: Vec<Vec<Shape>> = vec![vec![]; self.places.len()];
        for other in others {
            match number(other.id) {
                Some(id) => {
                    self.places[id.index()].neighbours.extend(other.neighbours);
                    joining[id.index()].push(other.shape);
                }
                None => self.plain.push(other.shape),
            }
        }
        for ((place, joining), id) in self.places.iter_mut().zip(joining).zip(0..) {
            place.id = PlaceId(id);
            place.sovereign = place.sovereign.and_then(number);
            renumber(&mut place.neighbours);
            place.neighbours.retain(|n| *n != place.id);
            if !joining.is_empty() {
                join(&mut place.shape, &joining);
            }
        }
        for dispute in &mut self.disputes {
            renumber(&mut dispute.places);
            // Without its place, the dispute has to be shown and clicked itself.
            let covers = dispute.covers.filter(|id| on_list[id.index()]);
            dispute.covers = covers.and_then(number);
        }
        self.conflicts.iter_mut().for_each(|c| renumber(&mut c.places));
        self
    }
}

/// Adds land to a place, which keeps its label and its main part.
fn join(shape: &mut Shape, others: &[Shape]) {
    shape.main = Some(shape.main_part());
    for (lod, polygons) in shape.lods.iter_mut().enumerate() {
        polygons.extend(others.iter().flat_map(|other| other.lods[lod].iter().cloned()));
        *polygons = without_inner_borders(std::mem::take(polygons));
    }
    for b in others.iter().map(|other| other.bbox) {
        let a = shape.bbox;
        shape.bbox = [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])];
    }
}

/// A point that can be compared exactly. Neighbours have the same points along their border.
type Key = [u32; 2];

fn key(p: Pt) -> Key {
    p.map(|x| (x + 0.0).to_bits()) // Makes -0 the same as 0.
}

fn edges(ring: &[Pt]) -> impl Iterator<Item = (Pt, Pt)> {
    ring.iter().copied().zip(ring.iter().copied().cycle().skip(1))
}

/// Positive if the ring goes counterclockwise.
fn signed_area(ring: &[Pt]) -> f64 {
    let Some(o) = ring.first() else { return 0.0 };
    let from = |p: Pt| [f64::from(p[0]) - f64::from(o[0]), f64::from(p[1]) - f64::from(o[1])];
    let cross = |(a, b): (Pt, Pt)| {
        let (a, b) = (from(a), from(b));
        a[0] * b[1] - a[1] * b[0]
    };
    edges(ring).map(cross).sum::<f64>() / 2.0
}

/// Merges polygons that share a border. All others stay as they are.
fn without_inner_borders(mut polygons: Vec<Polygon>) -> Vec<Polygon> {
    // With land always on the left, a shared edge goes once each way.
    for polygon in &mut polygons {
        for (i, ring) in polygon.rings.iter_mut().enumerate() {
            if (signed_area(ring) > 0.0) != (i == 0) {
                ring.reverse();
            }
        }
    }
    let all = |polygon: &Polygon| -> Vec<(Pt, Pt)> {
        polygon.rings.iter().flat_map(|ring| edges(ring)).collect()
    };
    let known: HashSet<(Key, Key)> =
        polygons.iter().flat_map(all).map(|(a, b)| (key(a), key(b))).collect();
    let is_inner = |(a, b): &(Pt, Pt)| known.contains(&(key(*b), key(*a)));
    let (touching, mut out): (Vec<_>, Vec<_>) =
        polygons.into_iter().partition(|p| all(p).iter().any(is_inner));
    if touching.is_empty() {
        return out;
    }
    let left = touching.iter().flat_map(all).filter(|edge| !is_inner(edge)).collect();
    let (outer, holes): (Vec<_>, Vec<_>) =
        rings(left).into_iter().partition(|ring| signed_area(ring) > 0.0);
    let mut merged: Vec<Polygon> =
        outer.into_iter().map(|ring| Polygon { rings: vec![ring] }).collect();
    for hole in holes {
        let around = merged.iter_mut().filter(|p| {
            let outline = &p.rings[..1];
            // One corner may lie on the outline.
            let inside = hole.iter().filter(|at| contains(outline, **at)).count();
            inside * 2 > hole.len()
        });
        let size = |p: &Polygon| signed_area(&p.rings[0]);
        if let Some(polygon) = around.min_by(|a, b| size(a).total_cmp(&size(b))) {
            polygon.rings.push(hole);
        }
    }
    out.extend(merged);
    out
}

fn contains(outline: &[Vec<Pt>], at: Pt) -> bool {
    Polygon { rings: outline.to_vec() }.contains(at)
}

/// Puts edges together to rings.
fn rings(edges: Vec<(Pt, Pt)>) -> Vec<Vec<Pt>> {
    let mut from: HashMap<Key, Vec<usize>> = HashMap::new();
    for (i, (a, _)) in edges.iter().enumerate() {
        from.entry(key(*a)).or_default().push(i);
    }
    let mut used = vec![false; edges.len()];
    let mut out = Vec::new();
    for first in 0..edges.len() {
        let mut ring = Vec::new();
        let mut next = Some(first).filter(|i| !used[*i]);
        while let Some(i) = next {
            used[i] = true;
            let (a, b) = edges[i];
            ring.push(a);
            // Where rings touch, the sharpest turn to the left stays on the same land.
            let turn = |j: usize| {
                let (c, d) = edges[j];
                let ahead = [f64::from(b[0] - a[0]), f64::from(b[1] - a[1])];
                let then = [f64::from(d[0] - c[0]), f64::from(d[1] - c[1])];
                let cross = ahead[0] * then[1] - ahead[1] * then[0];
                cross.atan2(ahead[0] * then[0] + ahead[1] * then[1])
            };
            let ways = from.get(&key(b)).into_iter().flatten().copied().filter(|j| !used[*j]);
            next = ways.max_by(|x, y| turn(*x).total_cmp(&turn(*y)));
        }
        if ring.len() >= 3 {
            out.push(ring);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{shape, square, tiny_world};
    use crate::model::DisputeId;

    /// Enclavia belongs to Bigland, and Splitland to nobody.
    fn world() -> World {
        let mut w = tiny_world();
        w.places[1].status = Status::Dependency;
        w.places[1].sovereign = Some(PlaceId(0));
        w.places[2].neighbours = vec![PlaceId(1), PlaceId(3)];
        w.places[3].status = Status::PartlyRecognised;
        w
    }

    fn area(polygons: &[Polygon]) -> f64 {
        let rings = polygons.iter().flat_map(|p| p.rings.iter().enumerate());
        rings.map(|(i, r)| signed_area(r).abs() * if i == 0 { 1.0 } else { -1.0 }).sum()
    }

    #[test]
    fn every_list_can_be_saved() {
        for list in CountryList::ALL {
            assert_eq!(CountryList::from_id(list.id()), list);
        }
        assert_eq!(CountryList::from_id("atlantis"), CountryList::Iso);
    }

    #[test]
    fn everything_is_the_world_as_it_was() {
        assert_eq!(world().showing(CountryList::Everything), world());
    }

    #[test]
    fn a_territory_joins_its_owner() {
        let w = world().showing(CountryList::UnMembers);
        assert_eq!(w.validate(), Ok(()));
        let names: Vec<_> = w.places.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Bigland", "Dotland"]);
        for lod in &w.places[0].shape.lods {
            assert_eq!((lod.len(), lod[0].rings.len()), (1, 1), "the hole is filled");
            assert!((area(lod) - 1.0).abs() < 1e-6);
        }
        assert_eq!(w.places[0].neighbours, [], "it is not its own neighbour");
        assert_eq!(w.places[1].neighbours, [PlaceId(0)], "neighbours are those of the owner");
    }

    #[test]
    fn a_place_without_an_owner_becomes_plain_land() {
        let w = world().showing(CountryList::UnMembers);
        assert_eq!(w.plain, [tiny_world().places[3].shape.clone()]);
        let w = world().showing(CountryList::States);
        assert_eq!((w.places.len(), w.plain.len()), (3, 0));
    }

    #[test]
    fn owners_that_go_in_circles_are_harmless() {
        let mut w = world();
        w.places[3].sovereign = Some(PlaceId(3));
        assert_eq!(w.showing(CountryList::UnMembers).plain.len(), 1);
    }

    #[test]
    fn disputes_and_conflicts_follow() {
        let mut w = world();
        w.disputes[0].places = vec![PlaceId(3), PlaceId(1), PlaceId(0)];
        w.disputes[0].covers = Some(PlaceId(1));
        let mut other = w.disputes[0].clone();
        (other.id, other.covers) = (DisputeId(1), Some(PlaceId(2)));
        w.disputes.push(other);
        w.conflicts[0].places = vec![PlaceId(2), PlaceId(3)];
        let w = w.showing(CountryList::UnMembers);
        assert_eq!(w.validate(), Ok(()));
        assert_eq!(w.disputes[0].places, [PlaceId(0)]);
        assert_eq!(w.disputes[0].covers, None, "it answers for itself, not for all of Bigland");
        assert_eq!(w.disputes[1].covers, Some(PlaceId(1)));
        assert_eq!(w.conflicts[0].places, [PlaceId(1)]);
    }

    #[test]
    fn a_large_territory_does_not_become_the_main_part() {
        let mut home = shape(vec![Polygon { rings: vec![square(0.0, 0.0, 0.1, 0.1)] }]);
        let label = home.label_at;
        let far = shape(vec![Polygon { rings: vec![square(1.0, 1.0, 2.0, 2.0)] }]);
        join(&mut home, &[far]);
        assert_eq!(home.main_part(), [0.0, 0.0, 0.1, 0.1]);
        assert_eq!((home.bbox, home.label_at), ([0.0, 0.0, 2.0, 2.0], label));
    }

    #[test]
    fn land_beside_each_other_becomes_one() {
        // Around a lake, of which each has a part. The second goes the other way round.
        let left = vec![
            [0.0, 0.0],
            [1.0, 0.0],
            [1.0, 0.4],
            [0.8, 0.5],
            [1.0, 0.6],
            [1.0, 1.0],
            [0.0, 1.0],
        ];
        let mut right = vec![
            [1.0, 0.0],
            [2.0, 0.0],
            [2.0, 1.0],
            [1.0, 1.0],
            [1.0, 0.6],
            [1.2, 0.5],
            [1.0, 0.4],
        ];
        right.reverse();
        let island = Polygon { rings: vec![square(5.0, 5.0, 6.0, 6.0)] };
        let both = [left, right].map(|ring| Polygon { rings: vec![ring] });
        let out = without_inner_borders([both.to_vec(), vec![island.clone()]].concat());
        assert_eq!(out.len(), 2);
        assert_eq!(out[0], island);
        assert_eq!((out[1].rings[0].len(), out[1].rings[1].len()), (6, 4));
        assert!((area(&out[1..]) - 1.96).abs() < 1e-6, "{}", area(&out[1..]));
    }
}
