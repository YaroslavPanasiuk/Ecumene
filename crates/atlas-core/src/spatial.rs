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
    sizes: Vec<f32>,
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
        let sizes = w.places.iter().map(|p| p.shape.main_part_size()).collect();
        Self { parts: RTree::bulk_load(parts), sizes }
    }

    /// The longer side of the place's largest part, in projected units.
    pub fn size(&self, id: PlaceId) -> f32 {
        self.sizes[id.index()]
    }

    /// `slop` is the pointer tolerance in projected units. Places no larger than it win over
    /// everything else, because they are shown as dots and would otherwise be unreachable.
    pub fn hit(&self, w: &World, p: Pt, slop: f32, conflicts: bool) -> Option<Hit> {
        if !p[0].is_finite() || !p[1].is_finite() {
            return None;
        }
        if let Some(id) = self.nearest_dot(w, p, slop) {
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
        Some(match *found.first()? {
            Owner::Control(conflict, area) => Hit::Control { conflict, area, under },
            Owner::Dispute(id) => match w.disputes[id.index()].covers {
                Some(place) => Hit::Place(place),
                None => Hit::Dispute { id, under },
            },
            Owner::Place(id) => Hit::Place(id),
        })
    }

    fn nearest_dot(&self, w: &World, p: Pt, slop: f32) -> Option<PlaceId> {
        let near = AABB::from_corners([p[0] - slop, p[1] - slop], [p[0] + slop, p[1] + slop]);
        let by_part =
            self.parts.locate_in_envelope_intersecting(near).filter_map(|part| match part.data.0 {
                Owner::Place(id) if self.size(id) <= slop => {
                    let nearest = part.geom().nearest_point(&p);
                    Some((distance(p, nearest), id))
                }
                _ => None,
            });
        let by_label = w
            .places
            .iter()
            .filter(|place| self.size(place.id) <= slop)
            .map(|place| (distance(p, place.shape.label_at), place.id));
        by_part
            .chain(by_label)
            .filter(|(d, _)| *d <= slop)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id)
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
    use crate::fixtures::tiny_world;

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
}
