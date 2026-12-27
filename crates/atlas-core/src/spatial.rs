//! Finds what lies under a point.

use rstar::{
    AABB, RTree,
    primitives::{GeomWithData, Rectangle},
};

use crate::model::*;
use crate::thing::Thing;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Place(PlaceId),
    Dispute { id: DisputeId, under: Option<PlaceId> },
    Control { conflict: ConflictId, area: usize, under: Option<PlaceId> },
}

/// Which areas are shown over the places, and so can be hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Areas {
    pub conflicts: bool,
    pub disputes: bool,
}

impl Areas {
    pub const ALL: Self = Self { conflicts: true, disputes: true };
}

/// Places smaller than this on screen are drawn as dots.
pub const DOT_THRESHOLD_PX: f32 = 6.0;

/// How far from a small place a click in a game still counts as on it.
pub const REACH_PX: f32 = 14.0;
/// Places smaller than this on screen are small in that sense.
pub const SMALL_PX: f32 = 28.0;

/// What a click in a game may mean.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Click {
    /// What it is on most of all.
    pub on: Option<Thing>,
    /// Everything that it could be meant for, in order.
    pub reach: Vec<Thing>,
}

// Ordered by which wins when several cover a point.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Owner {
    Control(ConflictId, usize),
    Dispute(DisputeId),
    Place(PlaceId),
}

type Part = GeomWithData<Rectangle<Pt>, (Owner, usize)>;
type LandPart = GeomWithData<Rectangle<Pt>, (usize, usize)>;

pub struct SpatialIndex {
    parts: RTree<Part>,
    place_sizes: Vec<f32>,
    land_sizes: Vec<f32>,
    dispute_sizes: Vec<f32>,
    /// For a world of an earlier year, the parts of its land: which shape, and which polygon of it.
    land: RTree<LandPart>,
}

const FINEST: usize = 2;

impl SpatialIndex {
    pub fn new(w: &World) -> Self {
        let mut parts = Vec::new();
        let mut add = |owner, shape: &Shape| {
            for (i, polygon) in shape.lods[FINEST].iter().enumerate() {
                parts.push(Part::new(rectangle(polygon), (owner, i)));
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
        let land = w.old.iter().flat_map(|old| old.land.iter().enumerate());
        let land = land.flat_map(|(s, shape)| {
            let polygons = shape.lods[FINEST].iter().enumerate();
            polygons.map(move |(i, polygon)| LandPart::new(rectangle(polygon), (s, i)))
        });
        Self {
            land: RTree::bulk_load(land.collect()),
            parts: RTree::bulk_load(parts),
            place_sizes: w.places.iter().map(|p| p.shape.main_part_size()).collect(),
            land_sizes: w.places.iter().map(|p| p.shape.land_size()).collect(),
            dispute_sizes: w.disputes.iter().map(|d| d.shape.main_part_size()).collect(),
        }
    }

    /// Whether states count here. Only those of earlier years reach past the coast.
    fn is_land(&self, w: &World, p: Pt) -> bool {
        let Some(old) = &w.old else { return true };
        let mut parts = self.land.locate_all_at_point(p).map(|part| part.data);
        parts.any(|(s, i)| old.land[s].lods[FINEST][i].contains(p))
    }

    /// The longer side of the place's largest part, in projected units.
    pub fn size(&self, id: PlaceId) -> f32 {
        self.place_sizes[id.index()]
    }

    /// The side of a square as large as all land of the place together, in projected units.
    pub fn land_size(&self, id: PlaceId) -> f32 {
        self.land_sizes[id.index()]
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
    pub fn hit(&self, w: &World, p: Pt, slop: f32, areas: Areas) -> Option<Hit> {
        if !p[0].is_finite() || !p[1].is_finite() {
            return None;
        }
        let dot = self.nearest_dot(w, p, slop, areas.disputes);
        if let Some(Owner::Place(id)) = dot {
            return Some(Hit::Place(id));
        }
        if !self.is_land(w, p) {
            return None;
        }
        let mut found: Vec<Owner> = self
            .parts
            .locate_all_at_point(p)
            .map(|part| part.data)
            .filter(|(owner, i)| {
                (areas.conflicts || !matches!(owner, Owner::Control(..)))
                    && (areas.disputes || !matches!(owner, Owner::Dispute(_)))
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

    /// What a click in a game reaches, among the places that take part. Disputes and conflicts do not.
    /// `scale` is in pixels per projected unit.
    pub fn click(&self, w: &World, p: Pt, scale: f32, among: impl Fn(PlaceId) -> bool) -> Click {
        if !p[0].is_finite() || !p[1].is_finite() {
            return Click::default();
        }
        let reach = REACH_PX / scale;
        let is_small = |id: PlaceId| self.size(id) * scale < SMALL_PX;
        let near = AABB::from_corners([p[0] - reach, p[1] - reach], [p[0] + reach, p[1] + reach]);
        let parts = self.parts.locate_in_envelope_intersecting(near).filter_map(|part| {
            let (Owner::Place(id), i) = part.data else { return None };
            let polygon = &w.places[id.index()].shape.lods[FINEST][i];
            among(id).then(|| (id, outline_distance(polygon, p)))
        });
        let dots = w
            .places
            .iter()
            .filter(|x| self.is_dot(x.id, DOT_THRESHOLD_PX / scale) && among(x.id))
            .map(|x| (x.id, distance(p, x.shape.label_at)));
        let is_land = self.is_land(w, p);
        let found: Vec<(PlaceId, f32)> = parts
            .chain(dots)
            .filter(|(id, d)| (*d == 0.0 && is_land) || (is_small(*id) && *d <= reach))
            .collect();
        let nearest = |of: &dyn Fn(PlaceId, f32) -> bool| {
            let of = found.iter().filter(|(id, d)| of(*id, *d));
            let by_size = |a: PlaceId, b: PlaceId| self.size(a).total_cmp(&self.size(b));
            of.min_by(|a, b| a.1.total_cmp(&b.1).then(by_size(a.0, b.0))).map(|(id, _)| *id)
        };
        let dot = DOT_THRESHOLD_PX / scale;
        let under = found.iter().filter(|(_, d)| *d == 0.0).map(|(id, _)| *id);
        // A dot wins right where it is drawn, and otherwise the land under the pointer. Of several large
        // places there, the last one is drawn on top.
        let on = nearest(&|id, d| self.is_dot(id, dot) && d <= dot)
            .or_else(|| nearest(&|id, d| is_small(id) && d == 0.0))
            .or_else(|| under.max())
            .or_else(|| nearest(&|_, _| true));
        let mut reach: Vec<PlaceId> = found.into_iter().map(|(id, _)| id).collect();
        reach.sort_unstable();
        reach.dedup();
        Click { on: on.map(Thing::Place), reach: reach.into_iter().map(Thing::Place).collect() }
    }

    fn nearest_dot(&self, w: &World, p: Pt, slop: f32, disputes: bool) -> Option<Owner> {
        let near = AABB::from_corners([p[0] - slop, p[1] - slop], [p[0] + slop, p[1] + slop]);
        let is_dot = |owner: &Owner| match owner {
            Owner::Place(id) => self.is_dot(*id, slop),
            Owner::Dispute(id) => disputes && self.is_dispute_dot(&w.disputes[id.index()], slop),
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

fn rectangle(polygon: &Polygon) -> Rectangle<Pt> {
    let b = polygon.bbox();
    Rectangle::from_corners([b[0], b[1]], [b[2], b[3]])
}

pub(crate) fn distance(a: Pt, b: Pt) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// How far a point is from the line between two others.
pub(crate) fn segment_distance(p: Pt, a: Pt, b: Pt) -> f32 {
    let (along, to) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let length = along[0] * along[0] + along[1] * along[1];
    let t = if length > 0.0 { (to[0] * along[0] + to[1] * along[1]) / length } else { 0.0 };
    let t = t.clamp(0.0, 1.0);
    distance(p, [a[0] + along[0] * t, a[1] + along[1] * t])
}

/// How far a point is from a polygon, which is 0 inside it.
pub(crate) fn outline_distance(polygon: &Polygon, p: Pt) -> f32 {
    if polygon.contains(p) {
        return 0.0;
    }
    let edges = polygon.rings.iter().flat_map(|r| r.iter().zip(r.iter().cycle().skip(1)));
    edges.map(|(a, b)| segment_distance(p, *a, *b)).fold(f32::MAX, f32::min)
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
    use crate::fixtures::{shape, square, tiny_era, tiny_world};

    fn hit(p: Pt, slop: f32, conflicts: bool) -> Option<Hit> {
        let w = tiny_world();
        SpatialIndex::new(&w).hit(&w, p, slop, Areas { conflicts, disputes: true })
    }

    #[test]
    fn all_land_counts_for_the_size_of_a_country() {
        let w = tiny_world();
        let index = SpatialIndex::new(&w);
        let sizes = [0, 1, 3].map(|i| index.land_size(PlaceId(i)));
        // A square with a hole, a small one, and a country in two parts.
        for (size, area) in sizes.into_iter().zip([0.96f32, 0.04, 0.02]) {
            assert!((size - area.sqrt()).abs() < 1e-3, "{size} for {area}");
        }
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
        let hit = SpatialIndex::new(&w).hit(&w, [0.1, 0.5], 0.0, Areas::ALL);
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
        let find = |w: &World, slop| SpatialIndex::new(w).hit(w, [0.505, -0.8], slop, Areas::ALL);
        let dispute = Some(Hit::Dispute { id: DisputeId(0), under: None });
        assert_eq!(find(&w, 0.01), dispute);
        assert_eq!(find(&w, 0.001), None);
        w.disputes[0].covers = Some(PlaceId(2));
        assert_eq!(find(&w, 0.01), None, "its place has a dot instead");
    }

    fn click(p: Pt, scale: f32) -> (Option<u16>, Vec<u16>) {
        click_among(p, scale, |_| true)
    }

    fn click_among(p: Pt, scale: f32, among: fn(PlaceId) -> bool) -> (Option<u16>, Vec<u16>) {
        let w = tiny_world();
        let c = SpatialIndex::new(&w).click(&w, p, scale, among);
        let number = |thing: &Thing| match thing {
            Thing::Place(id) => id.0,
            Thing::Feature(id) => panic!("{id:?} is no place"),
        };
        (c.on.as_ref().map(number), c.reach.iter().map(number).collect())
    }

    #[test]
    fn a_small_place_can_be_clicked_from_beside_it() {
        assert_eq!(click([0.5, 0.5], 100.0), (Some(1), vec![1]), "inside");
        assert_eq!(click_among([0.7, 0.5], 100.0, |id| id.0 == 1), (Some(1), vec![1]), "10 px off");
        assert_eq!(click([0.76, 0.5], 100.0), (Some(0), vec![0]), "16 px away");
        assert_eq!(click([0.65, 0.5], 200.0), (Some(0), vec![0]), "no longer small");
    }

    #[test]
    fn the_land_under_the_pointer_wins_over_a_neighbour() {
        assert_eq!(click([0.7, 0.5], 100.0), (Some(0), vec![0, 1]), "but both are within reach");
    }

    #[test]
    fn a_dot_wins_over_the_land_around_it_from_close_by() {
        // Enclavia is 4 px wide and drawn as a dot.
        assert_eq!(click([0.75, 0.5], 20.0).0, Some(1), "5 px from its middle");
        assert_eq!(click([0.95, 0.5], 20.0), (Some(0), vec![0, 1]), "9 px from its middle");
    }

    #[test]
    fn a_dot_can_be_clicked_from_the_sea() {
        assert_eq!(click([-1.13, 0.0], 100.0), (Some(2), vec![2]));
        assert_eq!(click([-1.15, 0.0], 100.0), (None, vec![]));
    }

    #[test]
    fn a_game_click_sees_only_the_places_it_may() {
        assert_eq!(click([0.25, 0.5], 1000.0), (Some(0), vec![0]), "disputed and held land");
        assert_eq!(click_among([0.5, 0.5], 100.0, |id| id.0 != 1), (None, vec![]));
        assert_eq!(click([f32::NAN, 0.0], 100.0), (None, vec![]));
    }

    #[test]
    fn distance_is_to_the_outline_and_not_to_its_box() {
        let triangle = Polygon { rings: vec![vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]] };
        assert_eq!(outline_distance(&triangle, [0.2, 0.2]), 0.0);
        assert!((outline_distance(&triangle, [1.0, 1.0]) - 0.5f32.sqrt()).abs() < 1e-6);
        assert!((outline_distance(&triangle, [-3.0, -4.0]) - 5.0).abs() < 1e-6, "a corner");
    }

    #[test]
    fn hidden_disputes_are_not_hit() {
        let mut w = tiny_world();
        let hidden = Areas { conflicts: false, disputes: false };
        let bigland = Some(Hit::Place(PlaceId(0)));
        assert_eq!(SpatialIndex::new(&w).hit(&w, [0.1, 0.5], 0.0, hidden), bigland);
        w.disputes[0].shape =
            shape(vec![Polygon { rings: vec![square(1.5, 0.5, 1.5001, 0.5001)] }]);
        let index = SpatialIndex::new(&w);
        assert!(index.hit(&w, [1.505, 0.5], 0.01, Areas::ALL).is_some(), "shown as a dot");
        assert_eq!(index.hit(&w, [1.505, 0.5], 0.01, hidden), None);
    }

    fn old_world() -> World {
        tiny_era().into_world(tiny_world())
    }

    #[test]
    fn old_states_are_hit_only_on_land() {
        let w = old_world();
        let index = SpatialIndex::new(&w);
        let hit = |p| index.hit(&w, p, 0.0, Areas::ALL);
        assert_eq!(hit([0.8, 0.8]), Some(Hit::Place(PlaceId(0))));
        assert_eq!(hit([1.1, 0.8]), None, "past the coast");
        assert_eq!(hit([0.2, 0.8]), None, "land without a state");
        let click = |p| index.click(&w, p, 1000.0, |_| true);
        assert_eq!(click([0.8, 0.8]).on, Some(Thing::Place(PlaceId(0))));
        assert_eq!(click([1.1, 0.8]), Click::default());
    }

    #[test]
    fn a_minute_old_state_is_reachable_without_land_under_it() {
        let mut era = tiny_era();
        let outline = square(1.5, 0.5, 1.5001, 0.5001);
        era.states[1].shape = shape(vec![Polygon { rings: vec![outline] }]);
        let w = era.into_world(tiny_world());
        let index = SpatialIndex::new(&w);
        let dot = Some(PlaceId(1));
        assert_eq!(index.hit(&w, [1.505, 0.5], 0.01, Areas::ALL), dot.map(Hit::Place));
        assert_eq!(index.click(&w, [1.505, 0.5], 1000.0, |_| true).on, dot.map(Thing::Place));
    }
}
