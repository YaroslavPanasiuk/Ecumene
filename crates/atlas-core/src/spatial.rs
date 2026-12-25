//! Finds what lies under a point.

use rstar::{
    AABB, RTree,
    primitives::{GeomWithData, Rectangle},
};

use crate::model::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Place(PlaceId),
    Dispute { id: DisputeId, under: Option<PlaceId> },
    Control { conflict: ConflictId, area: usize, under: Option<PlaceId> },
}

/// Places smaller than this on screen are drawn as dots.
pub const DOT_THRESHOLD_PX: f32 = 6.0;

// Ordered by which wins when several cover a point.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Owner {
    Control(ConflictId, usize),
    Dispute(DisputeId),
    Place(PlaceId),
}

type Part = GeomWithData<Rectangle<Pt>, (Owner, usize)>;

pub struct SpatialIndex {
    parts: RTree<Part>,
    place_sizes: Vec<f32>,
    dispute_sizes: Vec<f32>,
}

const FINEST: usize = 2;

impl SpatialIndex {
    pub fn new(w: &World) -> Self {
        let mut parts = Vec::new();
        let mut add = |owner, shape: &Shape| {
            for (i, polygon) in shape.lods[FINEST].iter().enumerate() {
                let b = polygon.bbox();
                let rect = Rectangle::from_corners([b[0], b[1]], [b[2], b[3]]);
                parts.push(Part::new(rect, (owner, i)));
            }
        };
        for p in &w.places {
            add(Owner::Place(p.id), &p.shape);
        }
        for d in &w.disputes {
            add(Owner::Dispute(d.id), &d.shape);
        }
        for c in &w.conflicts {
            for (i, area) in c.areas.iter().enumerate() {
                add(Owner::Control(c.id, i), &area.bands[0]);
            }
        }
        Self {
            parts: RTree::bulk_load(parts),
            place_sizes: w.places.iter().map(|p| p.shape.main_part_size()).collect(),
            dispute_sizes: w.disputes.iter().map(|d| d.shape.main_part_size()).collect(),
        }
    }

    /// The longer side of the place's largest part, in projected units.
    pub fn size(&self, id: PlaceId) -> f32 {
        self.place_sizes[id.index()]
    }

    /// Whether a place is so small that it is shown as a dot. `slop` is as for `hit`.
    pub fn is_dot(&self, id: PlaceId, slop: f32) -> bool {
        self.size(id) <= slop
    }

    /// The same for a dispute. One about a whole place is shown by that place.
    pub fn is_dispute_dot(&self, d: &Dispute, slop: f32) -> bool {
        d.covers.is_none() && self.dispute_sizes[d.id.index()] <= slop
    }

    /// `slop` is the pointer tolerance in projected units. Places and disputes no larger than it win over
    /// everything else, because they are shown as dots and would otherwise be unreachable.
    pub fn hit(&self, w: &World, p: Pt, slop: f32, conflicts: bool) -> Option<Hit> {
        if !p[0].is_finite() || !p[1].is_finite() {
            return None;
        }
        let dot = self.nearest_dot(w, p, slop);
        if let Some(Owner::Place(id)) = dot {
            return Some(Hit::Place(id));
        }
        let mut found: Vec<Owner> = self
            .parts
            .locate_all_at_point(p)
            .map(|part| part.data)
            .filter(|(owner, i)| {
                (conflicts || !matches!(owner, Owner::Control(..)))
                    && polygon_of(w, *owner, *i).contains(p)
            })
            .map(|(owner, _)| owner)
            .collect();
        found.sort_unstable();
        let under = found.iter().find_map(|o| match o {
            Owner::Place(id) => Some(*id),
            _ => None,
        });
        if let Some(Owner::Dispute(id)) = dot {
            return Some(Hit::Dispute { id, under });
        }
        Some(match *found.first()? {
            Owner::Control(conflict, area) => Hit::Control { conflict, area, under },
            Owner::Dispute(id) => match w.disputes[id.index()].covers {
                Some(place) => Hit::Place(place),
                None => Hit::Dispute { id, under },
            },
            Owner::Place(id) => Hit::Place(id),
        })
    }

    fn nearest_dot(&self, w: &World, p: Pt, slop: f32) -> Option<Owner> {
        let near = AABB::from_corners([p[0] - slop, p[1] - slop], [p[0] + slop, p[1] + slop]);
        let is_dot = |owner: &Owner| match owner {
            Owner::Place(id) => self.is_dot(*id, slop),
            Owner::Dispute(id) => self.is_dispute_dot(&w.disputes[id.index()], slop),
            Owner::Control(..) => false,
        };
        let by_part = self
            .parts
            .locate_in_envelope_intersecting(near)
            .filter(|part| is_dot(&part.data.0))
            .map(|part| (distance(p, part.geom().nearest_point(&p)), part.data.0));
        let places = w.places.iter().map(|x| (x.shape.label_at, Owner::Place(x.id)));
        let disputes = w.disputes.iter().map(|x| (x.shape.label_at, Owner::Dispute(x.id)));
        let by_label = places
            .chain(disputes)
            .filter(|(_, owner)| is_dot(owner))
            .map(|(at, owner)| (distance(p, at), owner));
        by_part
            .chain(by_label)
            .filter(|(d, _)| *d <= slop)
            .min_by(|a, b| {
                let size = |owner| match owner {
                    Owner::Place(id) => self.place_sizes[id.index()],
                    Owner::Dispute(id) => self.dispute_sizes[id.index()],
                    Owner::Control(..) => f32::MAX,
                };
                // Where several overlap, the smallest is the hardest to reach otherwise.
                a.0.total_cmp(&b.0).then(size(a.1).total_cmp(&size(b.1)))
            })
            .map(|(_, owner)| owner)
    }
}

fn distance(a: Pt, b: Pt) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn polygon_of(w: &World, owner: Owner, i: usize) -> &Polygon {
    let shape = match owner {
        Owner::Place(id) => &w.places[id.index()].shape,
        Owner::Dispute(id) => &w.disputes[id.index()].shape,
        Owner::Control(id, area) => &w.conflicts[id.index()].areas[area].bands[0],
    };
    &shape.lods[FINEST][i]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{shape, square, tiny_world};

    fn hit(p: Pt, slop: f32, conflicts: bool) -> Option<Hit> {
        let w = tiny_world();
        SpatialIndex::new(&w).hit(&w, p, slop, conflicts)
    }

    #[test]
    fn enclave_beats_surrounding_country() {
        assert_eq!(hit([0.5, 0.5], 0.0, true), Some(Hit::Place(PlaceId(1))));
        assert_eq!(hit([0.8, 0.8], 0.0, true), Some(Hit::Place(PlaceId(0))));
    }

    #[test]
    fn conflict_then_dispute_then_place() {
        let under = Some(PlaceId(0));
        let control = Hit::Control { conflict: ConflictId(0), area: 0, under };
        let dispute = Hit::Dispute { id: DisputeId(0), under };
        assert_eq!(hit([0.25, 0.5], 0.0, true), Some(control));
        assert_eq!(hit([0.25, 0.5], 0.0, false), Some(dispute));
        assert_eq!(hit([0.1, 0.5], 0.0, true), Some(dispute));
    }

    #[test]
    fn dispute_over_a_whole_place_yields_the_place() {
        let mut w = tiny_world();
        w.disputes[0].covers = Some(PlaceId(0));
        let hit = SpatialIndex::new(&w).hit(&w, [0.1, 0.5], 0.0, true);
        assert_eq!(hit, Some(Hit::Place(PlaceId(0))));
    }

    #[test]
    fn tiny_place_hit_with_slop() {
        let dot = Some(Hit::Place(PlaceId(2)));
        assert_eq!(hit([-1.005, 0.0], 0.01, true), dot);
        assert_eq!(hit([-1.005, 0.0], 0.001, true), None);
        assert_eq!(hit([-0.99995, 0.00005], 0.0, true), dot);
    }

    #[test]
    fn slop_does_not_widen_ordinary_places() {
        assert_eq!(hit([1.005, 0.5], 0.01, true), None);
    }

    #[test]
    fn both_halves_of_split_country() {
        assert_eq!(hit([-2.6, 0.0], 0.0, true), Some(Hit::Place(PlaceId(3))));
        assert_eq!(hit([2.6, 0.0], 0.0, true), Some(Hit::Place(PlaceId(3))));
    }

    #[test]
    fn ocean_is_none() {
        assert_eq!(hit([1.5, 0.5], 0.0, true), None);
        assert_eq!(hit([0.0, 0.0 - 0.5], 0.0, true), None);
    }

    #[test]
    fn minute_disputes_are_reachable_too() {
        let mut w = tiny_world();
        let outline = square(0.5, -0.8, 0.5001, -0.7999);
        w.disputes[0].shape = shape(vec![Polygon { rings: vec![outline] }]);
        let find = |w: &World, slop| SpatialIndex::new(w).hit(w, [0.505, -0.8], slop, true);
        let dispute = Some(Hit::Dispute { id: DisputeId(0), under: None });
        assert_eq!(find(&w, 0.01), dispute);
        assert_eq!(find(&w, 0.001), None);
        w.disputes[0].covers = Some(PlaceId(2));
        assert_eq!(find(&w, 0.01), None, "its place has a dot instead");
    }
}
