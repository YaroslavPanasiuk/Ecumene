//! Lists of countries, and turning the world into one that has only the places of a list.
//! They are not part of the world file, because files that people already have do not know about them.

use std::collections::HashSet;

use crate::dissolve::dissolve;
use crate::model::{Place, PlaceId, Shape, Status, World};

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
        let all: Vec<_> = polygons.iter().collect();
        *polygons = dissolve(&all);
    }
    for b in others.iter().map(|other| other.bbox) {
        let a = shape.bbox;
        shape.bbox = [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dissolve::signed_area;
    use crate::fixtures::{shape, square, tiny_world};
    use crate::model::{DisputeId, Polygon};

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
}
