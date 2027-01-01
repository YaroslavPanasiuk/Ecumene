//! Draws borders of old states as exactly as today's wherever they are the same.
//!
//! The source of the old states is coarse, so its outlines miss today's borders by some kilometres.
//! Within each of today's places that leaves slivers of the states next to it, and gaps. They go to
//! whoever has the land beside them, after which the states meet exactly at the border of the place.

use std::collections::{BTreeSet, HashMap};

use geo::algorithm::buffer::{BufferStyle, LineJoin};
use geo::{
    Area, BooleanOps, BoundingRect, Buffer, Euclidean, Length, MultiPolygon, Polygon, Simplify,
};
use rstar::primitives::{GeomWithData, Line};
use rstar::{AABB, RTree};

use crate::history::{join, meet, near};

type Areas = MultiPolygon<f64>;

/// Half the width of the widest sliver, in degrees. In 1989, six sevenths of the length of today's borders
/// have an old one within 15 km, and next to nothing is between 15 and 30 km away.
const HALF_SLIVER: f64 = 0.075;
/// How far apart things may be that touch, in degrees.
const TOUCH: f64 = 0.01;
/// How far apart two edges may be that are the same, in degrees.
const SAME: f64 = 1e-5;
/// How much of a narrow state and a place, taken together, both must have to be the same.
const ALIKE: f64 = 0.25;
/// Half the width of what rounding leaves along edges, in degrees.
const HAIR: f64 = 1e-6;

/// The parts of today's places that border on another place.
pub struct Today {
    parts: Vec<Areas>,
}

/// What a state has of a part, or nobody.
struct Piece {
    state: Option<usize>,
    /// What stays as it is.
    firm: Areas,
    /// What may belong to another.
    loose: Vec<Polygon<f64>>,
}

impl Today {
    pub fn new(places: &[(String, Areas)]) -> Self {
        // Places that border on each other have the same corners there.
        let corner = |c: &geo::Coord| ((c.x * 1e6).round() as i64, (c.y * 1e6).round() as i64);
        let corners = |p: &Polygon<f64>| -> Vec<(i64, i64)> {
            let rings = std::iter::once(p.exterior()).chain(p.interiors());
            rings.flat_map(|ring| ring.0.iter().map(corner)).collect()
        };
        let mut owner: HashMap<(i64, i64), Option<usize>> = HashMap::new();
        for (i, (_, area)) in places.iter().enumerate() {
            for c in area.0.iter().flat_map(corners) {
                let known = owner.entry(c).or_insert(Some(i));
                *known = known.filter(|k| *k == i);
            }
        }
        let borders = |p: &&Polygon<f64>| corners(p).iter().any(|c| owner[c].is_none());
        let parts = places.iter().flat_map(|(_, area)| &area.0).filter(borders);
        Self { parts: parts.map(|p| MultiPolygon(vec![p.clone()])).collect() }
    }

    /// Moves borders to those of today that they miss by little. The states must not overlap.
    pub fn follow(&self, states: &mut [Areas]) {
        let held: Vec<Vec<(usize, Areas)>> = self
            .parts
            .iter()
            .map(|part| {
                let here = states.iter().enumerate().filter(|(_, s)| meet(s, part));
                let here = here.map(|(i, s)| (i, near(part, s).intersection(&near(s, part))));
                here.map(|(i, a)| (i, without_hairs(a))).filter(|(_, a)| !a.0.is_empty()).collect()
            })
            .collect();
        let homes = self.homes(states, &held);
        let lines = held.iter().enumerate().flat_map(|(part, pieces)| {
            pieces.iter().flat_map(move |(state, a)| edges(a, (part, *state)))
        });
        let lines = RTree::bulk_load(lines.collect());
        let mut got: Vec<Vec<Areas>> = vec![vec![]; states.len()];
        let mut parts_of: Vec<Vec<Polygon<f64>>> = vec![vec![]; states.len()];
        for (i, (part, pieces)) in self.parts.iter().zip(&held).enumerate() {
            // Only what comes from across the border can be a sliver, and not an exclave.
            let may_go = |state: usize, sliver: &Polygon<f64>| {
                homes[state] != Home::Unknown
                    && sliver.exterior().lines().any(|l| {
                        let (low, high) = (l.bounding_rect().min(), l.bounding_rect().max());
                        let around = AABB::from_corners(
                            [low.x - TOUCH, low.y - TOUCH],
                            [high.x + TOUCH, high.y + TOUCH],
                        );
                        let mut beside = lines.locate_in_envelope_intersecting(around);
                        beside.any(|e| e.data.0 != i && e.data.1 == state)
                    })
            };
            for (state, _) in pieces {
                parts_of[*state].extend(part.0.iter().cloned());
            }
            match homes.iter().position(|home| *home == Home::Part(i)) {
                Some(state) => got[state].push(part.clone()),
                None => {
                    for (state, area) in divide(part, pieces, may_go) {
                        got[state].push(area);
                    }
                }
            }
        }
        for ((state, mut got), parts) in states.iter_mut().zip(got).zip(parts_of) {
            if parts.is_empty() {
                continue;
            }
            got.push(state.difference(&near(&MultiPolygon(parts), state)));
            *state = without_hairs(join(&got));
        }
    }

    /// Where states are at home that are themselves as narrow as a sliver.
    fn homes(&self, states: &[Areas], held: &[Vec<(usize, Areas)>]) -> Vec<Home> {
        let home = |(i, state): (usize, &Areas)| {
            if is_wide(state) {
                return Home::Wide;
            }
            let here = held.iter().enumerate().flat_map(|(part, pieces)| {
                pieces.iter().filter(|(s, _)| *s == i).map(move |(_, a)| (part, a.unsigned_area()))
            });
            let alike = here.map(|(part, common)| {
                let both = self.parts[part].unsigned_area() + state.unsigned_area() - common;
                (part, common / both)
            });
            let best = alike.max_by(|a, b| a.1.total_cmp(&b.1));
            best.filter(|(_, alike)| *alike > ALIKE).map_or(Home::Unknown, |(p, _)| Home::Part(p))
        };
        states.iter().enumerate().map(home).collect()
    }
}

#[derive(PartialEq)]
enum Home {
    /// Too wide to be taken for a sliver.
    Wide,
    /// The part of today that it is.
    Part(usize),
    Unknown,
}

type Edge<T> = GeomWithData<Line<[f64; 2]>, T>;

fn edges<T: Copy>(area: &Areas, data: T) -> Vec<Edge<T>> {
    let rings = area.0.iter().flat_map(|p| std::iter::once(p.exterior()).chain(p.interiors()));
    let line = |l: geo::Line| Line::new([l.start.x, l.start.y], [l.end.x, l.end.y]);
    rings.flat_map(|r| r.lines()).map(|l| GeomWithData::new(line(l), data)).collect()
}

fn is_wide(area: &Areas) -> bool {
    !grow(area, -HALF_SLIVER).0.is_empty()
}

/// Without what is no wider than rounding makes it.
pub fn without_hairs(mut area: Areas) -> Areas {
    area.0.retain(|p| half_width(p) > HAIR);
    area
}

/// Of a strip. Anything else has less than it seems.
fn half_width(p: &Polygon<f64>) -> f64 {
    p.unsigned_area() / Euclidean.length(p.exterior())
}

/// Who has which land of a part, once the slivers have gone to those beside them.
fn divide(
    part: &Areas,
    held: &[(usize, Areas)],
    may_go: impl Fn(usize, &Polygon<f64>) -> bool,
) -> Vec<(usize, Areas)> {
    let taken = held.iter().flat_map(|(_, a)| a.0.iter().cloned()).collect();
    let free = without_hairs(part.difference(&MultiPolygon(taken)));
    let mut all: Vec<(Option<usize>, Areas)> =
        held.iter().map(|(s, a)| (Some(*s), a.clone())).collect();
    all.push((None, free));
    all.sort_by(|a, b| b.1.unsigned_area().total_cmp(&a.1.unsigned_area()));
    if all[0].0.is_none() && all[1..].iter().all(|(_, a)| !is_wide(a)) {
        return held.to_vec();
    }
    let wide: Vec<bool> = all.iter().enumerate().map(|(i, (_, a))| i == 0 || is_wide(a)).collect();
    let alone = wide.iter().filter(|w| **w).count() == 1;
    // Slivers that hang on to wide land only count along the border.
    let inside = (!alone).then(|| grow(part, -2.0 * HALF_SLIVER));
    let mut pieces: Vec<Piece> = Vec::new();
    for ((state, area), wide) in all.into_iter().zip(wide) {
        let thin = match &inside {
            _ if !wide => area.clone(),
            None => MultiPolygon(vec![]),
            Some(inside) => {
                let core = grow(&grow(&area, -HALF_SLIVER), HALF_SLIVER * 1.5);
                let thin = area.difference(&core);
                // Gaps can be anywhere.
                if state.is_some() { thin.difference(inside) } else { thin }
            }
        };
        let goes =
            |p: &Polygon<f64>| half_width(p) < HALF_SLIVER && state.is_none_or(|s| may_go(s, p));
        let (loose, stays): (Vec<_>, Vec<_>) = without_hairs(thin).0.into_iter().partition(goes);
        // Hairs beside a sliver would touch it more than anything else does, and so keep it.
        let firm = match () {
            _ if !wide => MultiPolygon(stays),
            _ if loose.is_empty() => area,
            _ => without_hairs(area.difference(&MultiPolygon(loose.clone()))),
        };
        pieces.push(Piece { state, firm, loose });
    }
    settle(part, &mut pieces);
    if let [Piece { state: Some(state), .. }] = &pieces[..] {
        return vec![(*state, part.clone())];
    }
    pieces.into_iter().filter_map(|p| Some((p.state?, p.firm))).collect()
}

/// Gives what is loose to the firm land that it touches most, and drops those who have nothing then.
fn settle(part: &Areas, pieces: &mut Vec<Piece>) {
    let mut loose: Vec<(usize, Polygon<f64>)> = Vec::new();
    for (i, piece) in pieces.iter_mut().enumerate() {
        loose.extend(std::mem::take(&mut piece.loose).into_iter().map(|p| (i, p)));
    }
    let mut got: Vec<Vec<Polygon<f64>>> = vec![vec![]; pieces.len()];
    let firm = pieces.iter().enumerate().flat_map(|(i, p)| edges(&p.firm, i));
    let mut firm = RTree::bulk_load(firm.collect());
    // A sliver may touch only other slivers at first.
    while !loose.is_empty() {
        let mut new: Vec<(usize, Polygon<f64>)> = Vec::new();
        loose.retain(|(from, sliver)| {
            let mut shared = vec![0.0; pieces.len()];
            for l in
                sliver.exterior().lines().chain(sliver.interiors().iter().flat_map(|r| r.lines()))
            {
                let middle = [(l.start.x + l.end.x) / 2.0, (l.start.y + l.end.y) / 2.0];
                let beside: BTreeSet<usize> =
                    firm.locate_within_distance(middle, SAME * SAME).map(|e| e.data).collect();
                // No state loses land to nobody.
                let may = |i: &usize| pieces[*i].state.is_some() || pieces[*from].state.is_none();
                for i in beside.into_iter().filter(may) {
                    shared[i] += (l.end.x - l.start.x).hypot(l.end.y - l.start.y);
                }
            }
            let most = (0..shared.len()).max_by(|a, b| shared[*a].total_cmp(&shared[*b]));
            let most = most.filter(|i| shared[*i] > 0.0);
            new.extend(most.map(|i| (i, sliver.clone())));
            most.is_none()
        });
        if new.is_empty() {
            // Nobody is beside them.
            new = std::mem::take(&mut loose);
        }
        for (i, sliver) in new {
            let area = MultiPolygon(vec![sliver]);
            edges(&area, i).into_iter().for_each(|e| firm.insert(e));
            got[i].extend(area);
        }
    }
    let got: Vec<Areas> = got.into_iter().map(MultiPolygon).collect();
    let all: Vec<Areas> = (pieces.iter().zip(&got).enumerate())
        .map(|(i, (piece, new))| {
            if new.0.is_empty() {
                return piece.firm.clone();
            }
            // Rounding would leave a seam, so what is new has to overlap a little, but not with others.
            let wider = new.buffer_with_style(style(SAME)).intersection(part);
            let others = pieces.iter().zip(&got).enumerate().filter(|(j, _)| *j != i);
            let others = others.flat_map(|(_, (p, g))| [&p.firm, g]).flat_map(|a| near(a, &wider));
            let wider = wider.difference(&others.collect::<Areas>());
            without_hairs(join([&piece.firm, new, &wider]))
        })
        .collect();
    for (piece, all) in pieces.iter_mut().zip(all) {
        piece.firm = all;
    }
    pieces.retain(|p| !p.firm.0.is_empty());
}

/// An area with a strip around it, or without one along its edge if `by` is negative. Off by up to a tenth
/// of the strip, which makes it a lot quicker.
pub fn grow(area: &Areas, by: f64) -> Areas {
    // Simplifying can make an outline cross itself, and then a whole country may vanish.
    let simple = area.simplify(by.abs() / 20.0).union(&MultiPolygon(vec![]));
    simple.buffer_with_style(style(by))
}

fn style(by: f64) -> BufferStyle<f64> {
    BufferStyle::new(by).line_join(LineJoin::Round(0.5))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(points: Vec<(f64, f64)>) -> Areas {
        MultiPolygon(vec![Polygon::new(points.into(), vec![])])
    }

    #[test]
    fn a_country_whose_outline_crosses_itself_does_not_vanish() {
        let looped = vec![(0.0, 5.0), (-1.0, 4.8), (-1.0, 5.2), (0.0, 4.9), (0.0, 4.0)];
        let square = vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        let left = grow(&area([square, looped].concat()), -HALF_SLIVER).unsigned_area();
        assert!((97.0..97.1).contains(&left), "{left}");
    }

    #[test]
    fn empty_land_stays_empty() {
        let part = area(vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]);
        let held = vec![(0, area(vec![(0.0, 0.0), (6.0, 0.0), (6.0, 10.0), (0.0, 10.0)]))];
        let got = divide(&part, &held, |_, _| true);
        assert_eq!(got.len(), 1);
        assert!((got[0].1.unsigned_area() - 60.0).abs() < 1e-6);
    }

    #[test]
    fn hairs_are_not_land() {
        let hair = area(vec![(0.0, 0.0), (9.0, 0.0), (9.0, 1e-7), (0.0, 1e-7)]);
        assert!(without_hairs(hair).0.is_empty());
        let islet = area(vec![(0.0, 0.0), (1e-4, 0.0), (1e-4, 1e-4), (0.0, 1e-4)]);
        assert_eq!(without_hairs(islet).0.len(), 1);
    }
}
