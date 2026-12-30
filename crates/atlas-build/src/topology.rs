//! Simplifies shapes so that shared borders stay shared.
//!
//! Rings are split into arcs wherever the set of adjoining areas changes. Each arc is simplified
//! once per level and reused by every area that touches it, so no gaps or overlaps appear.

use std::collections::{BTreeSet, BinaryHeap, HashMap};

use atlas_core::model::{Polygon, Pt, Shape};
use atlas_core::project::project;
use geo::{InteriorPoint, MultiPolygon};
use rstar::{AABB, RTree};

/// Largest triangle dropped at each level, in squared projected units.
const TOLERANCE: [f64; 3] = [1e-5, 2e-7, 1e-9];
/// Coordinates are snapped to this fraction of a degree, about 10 cm.
const GRID: f64 = 1e6;
/// How close, in grid steps, a vertex must be to an edge to count as lying on it.
const ON_EDGE: f64 = 1.5;

pub struct Built {
    pub shapes: Vec<Shape>,
    /// Areas sharing a border, as indices into the input.
    pub neighbours: Vec<Vec<usize>>,
}

type Ring = Vec<u32>;

struct Arc {
    points: Vec<Pt>,
    /// Smallest triangle each point contributes; endpoints are infinite.
    weight: Vec<f64>,
    min_points: usize,
    users: BTreeSet<usize>,
    uses: usize,
}

struct ArcRef {
    arc: usize,
    reversed: bool,
}

pub fn build_shapes(areas: &[MultiPolygon<f64>]) -> Built {
    build_shapes_to(areas, TOLERANCE[2])
}

/// With another tolerance at the finest level of detail.
pub fn build_shapes_to(areas: &[MultiPolygon<f64>], finest: f64) -> Built {
    let tolerance = [TOLERANCE[0], TOLERANCE[1], finest];
    let (vertices, rings) = shared_vertices(areas);
    let points: Vec<Pt> =
        vertices.iter().map(|v| project(v[0] as f64 / GRID, v[1] as f64 / GRID)).collect();
    let junctions = find_junctions(vertices.len(), rings.iter().flatten().flatten());

    let mut arcs: Vec<Arc> = Vec::new();
    let mut known: HashMap<Vec<u32>, usize> = HashMap::new();
    let mut refs: Vec<Vec<Vec<Vec<ArcRef>>>> = Vec::new();
    for (owner, polygons) in rings.iter().enumerate() {
        let mut split_ring = |ring: &Ring| {
            let pieces = split(ring, &junctions);
            let min_points = match pieces.len() {
                1 => 4,
                2 => 3,
                _ => 2,
            };
            pieces
                .into_iter()
                .map(|(ids, reversed)| {
                    let arc = *known.entry(ids).or_insert_with_key(|ids| {
                        arcs.push(Arc::new(ids.iter().map(|i| points[*i as usize]).collect()));
                        arcs.len() - 1
                    });
                    arcs[arc].min_points = arcs[arc].min_points.max(min_points);
                    arcs[arc].users.insert(owner);
                    arcs[arc].uses += 1;
                    ArcRef { arc, reversed }
                })
                .collect::<Vec<_>>()
        };
        refs.push(polygons.iter().map(|p| p.iter().map(&mut split_ring).collect()).collect());
    }

    let mut neighbours = vec![BTreeSet::new(); areas.len()];
    for arc in &arcs {
        for a in &arc.users {
            neighbours[*a].extend(arc.users.iter().filter(|b| *b != a));
        }
    }
    Built {
        shapes: refs.iter().map(|polygons| shape(polygons, &arcs, tolerance)).collect(),
        neighbours: neighbours.into_iter().map(|n| n.into_iter().collect()).collect(),
    }
}

/// The same line at each level of detail.
pub fn simplify_line(points: &[Pt]) -> [Vec<Pt>; 3] {
    let arc = Arc::new(points.to_vec());
    TOLERANCE.map(|tolerance| arc.simplified(tolerance))
}

/// Snaps coordinates to the grid and adds a vertex wherever another area's corner touches an edge.
fn shared_vertices(areas: &[MultiPolygon<f64>]) -> (Vec<[i64; 2]>, Vec<Vec<Vec<Ring>>>) {
    let mut vertices: Vec<[i64; 2]> = Vec::new();
    let mut ids: HashMap<[i64; 2], u32> = HashMap::new();
    let mut rings: Vec<Vec<Vec<Ring>>> = areas
        .iter()
        .map(|area| {
            let read = |line: &geo::LineString<f64>| {
                let mut ring: Ring = line
                    .0
                    .iter()
                    .map(|c| {
                        let v = [(c.x * GRID).round() as i64, (c.y * GRID).round() as i64];
                        *ids.entry(v).or_insert_with(|| {
                            vertices.push(v);
                            vertices.len() as u32 - 1
                        })
                    })
                    .collect();
                tidy(&mut ring);
                ring
            };
            let mut read = read;
            area.0
                .iter()
                .map(|p| {
                    std::iter::once(p.exterior()).chain(p.interiors()).map(&mut read).collect()
                })
                .map(|p: Vec<Ring>| drop_empty(p))
                .filter(|p| !p.is_empty())
                .collect()
        })
        .collect();

    let tree = RTree::bulk_load(vertices.clone());
    for ring in rings.iter_mut().flatten().flatten() {
        let mut out = Vec::with_capacity(ring.len());
        for (i, &a) in ring.iter().enumerate() {
            let b = ring[(i + 1) % ring.len()];
            out.push(a);
            out.extend(on_edge(vertices[a as usize], vertices[b as usize], &tree).map(|v| ids[&v]));
        }
        tidy(&mut out);
        *ring = out;
    }
    for polygons in &mut rings {
        *polygons = std::mem::take(polygons).into_iter().map(drop_empty).collect();
        polygons.retain(|p| !p.is_empty());
    }
    (vertices, rings)
}

fn on_edge(a: [i64; 2], b: [i64; 2], tree: &RTree<[i64; 2]>) -> impl Iterator<Item = [i64; 2]> {
    let (dx, dy) = ((b[0] - a[0]) as f64, (b[1] - a[1]) as f64);
    let len2 = dx * dx + dy * dy;
    let around = AABB::from_corners(
        [a[0].min(b[0]) - 2, a[1].min(b[1]) - 2],
        [a[0].max(b[0]) + 2, a[1].max(b[1]) + 2],
    );
    let mut on: Vec<(f64, [i64; 2])> = tree
        .locate_in_envelope(around)
        .filter(|v| **v != a && **v != b)
        .filter_map(|v| {
            let (px, py) = ((v[0] - a[0]) as f64, (v[1] - a[1]) as f64);
            let t = (px * dx + py * dy) / len2;
            let off = (px * dy - py * dx).abs() / len2.sqrt();
            (t > 0.0 && t < 1.0 && off <= ON_EDGE).then_some((t, *v))
        })
        .collect();
    on.sort_by(|x, y| x.0.total_cmp(&y.0));
    on.into_iter().map(|(_, v)| v)
}

/// Removes repeated points, including the closing one, and zero-width spikes.
fn tidy(ring: &mut Ring) {
    let mut out: Ring = Vec::with_capacity(ring.len());
    for &v in ring.iter() {
        if out.last() == Some(&v) {
            continue;
        }
        if out.len() >= 2 && out[out.len() - 2] == v {
            out.pop();
            continue;
        }
        out.push(v);
    }
    while out.len() > 1 {
        let n = out.len();
        if out[0] == out[n - 1] {
            out.pop();
        } else if n > 2 && out[0] == out[n - 2] {
            out.truncate(n - 2);
        } else if n > 2 && out[1] == out[n - 1] {
            out.remove(0);
            out.pop();
        } else {
            break;
        }
    }
    *ring = out;
}

fn drop_empty(mut polygon: Vec<Ring>) -> Vec<Ring> {
    if polygon.first().is_none_or(|outer| outer.len() < 3) {
        return vec![];
    }
    polygon.retain(|r| r.len() >= 3);
    polygon
}

/// A vertex is a junction when rings pass through it in different ways.
fn find_junctions<'a>(vertices: usize, rings: impl Iterator<Item = &'a Ring>) -> Vec<bool> {
    let mut seen: Vec<Option<(u32, u32)>> = vec![None; vertices];
    let mut junction = vec![false; vertices];
    for ring in rings {
        for (i, &v) in ring.iter().enumerate() {
            let (a, b) = (ring[(i + ring.len() - 1) % ring.len()], ring[(i + 1) % ring.len()]);
            let pair = (a.min(b), a.max(b));
            match seen[v as usize] {
                None => seen[v as usize] = Some(pair),
                Some(p) if p != pair => junction[v as usize] = true,
                Some(_) => {}
            }
        }
    }
    junction
}

/// Cuts a ring into arcs, each in a canonical direction, with whether the ring runs the other way.
fn split(ring: &Ring, junction: &[bool]) -> Vec<(Vec<u32>, bool)> {
    let start = ring.iter().position(|v| junction[*v as usize]);
    let least = || (0..ring.len()).min_by_key(|i| ring[*i]).unwrap_or(0);
    let start = start.unwrap_or_else(least);
    let mut pieces = Vec::new();
    let mut piece = vec![ring[start]];
    for i in 1..=ring.len() {
        let v = ring[(start + i) % ring.len()];
        piece.push(v);
        if junction[v as usize] || i == ring.len() {
            pieces.push(std::mem::replace(&mut piece, vec![v]));
        }
    }
    let canonical = |mut p: Vec<u32>| {
        let reversed = p.iter().rev().lt(p.iter());
        if reversed {
            p.reverse();
        }
        (p, reversed)
    };
    pieces.into_iter().map(canonical).collect()
}

impl Arc {
    fn new(points: Vec<Pt>) -> Self {
        let weight = weights(&points);
        Self { points, weight, min_points: 2, users: BTreeSet::new(), uses: 0 }
    }

    fn simplified(&self, tolerance: f64) -> Vec<Pt> {
        let min = self.min_points.min(self.points.len());
        let mut limit = tolerance;
        if self.weight.iter().filter(|w| **w >= limit).count() < min {
            let mut sorted = self.weight.clone();
            sorted.sort_by(|a, b| b.total_cmp(a));
            limit = sorted[min - 1];
        }
        self.points
            .iter()
            .zip(&self.weight)
            .filter(|(_, w)| **w >= limit)
            .map(|(p, _)| *p)
            .collect()
    }
}

#[derive(PartialEq)]
struct Candidate(f64, usize);

impl Eq for Candidate {}
impl Ord for Candidate {
    // Reversed, so the heap yields the smallest triangle first.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        other.0.total_cmp(&self.0).then(other.1.cmp(&self.1))
    }
}
impl PartialOrd for Candidate {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Visvalingam's algorithm: the triangle size at which each point would be removed.
fn weights(points: &[Pt]) -> Vec<f64> {
    let n = points.len();
    let mut weight = vec![f64::INFINITY; n];
    if n < 3 {
        return weight;
    }
    let mut prev: Vec<usize> = (0..n).map(|i| i.saturating_sub(1)).collect();
    let mut next: Vec<usize> = (0..n).map(|i| (i + 1).min(n - 1)).collect();
    let size = |a: usize, b: usize, c: usize| triangle(points[a], points[b], points[c]);
    let mut current: Vec<f64> = vec![f64::INFINITY; n];
    let mut heap = BinaryHeap::new();
    for (i, area) in current.iter_mut().enumerate().take(n - 1).skip(1) {
        *area = size(i - 1, i, i + 1);
        heap.push(Candidate(*area, i));
    }
    let mut removed = 0.0f64;
    while let Some(Candidate(area, i)) = heap.pop() {
        if weight[i].is_finite() || area != current[i] {
            continue;
        }
        removed = removed.max(area);
        weight[i] = removed;
        let (a, b) = (prev[i], next[i]);
        next[a] = b;
        prev[b] = a;
        for j in [a, b] {
            if j != 0 && j != n - 1 {
                current[j] = size(prev[j], j, next[j]);
                heap.push(Candidate(current[j], j));
            }
        }
    }
    weight
}

fn triangle(a: Pt, b: Pt, c: Pt) -> f64 {
    let [ax, ay, bx, by, cx, cy] = [a[0], a[1], b[0], b[1], c[0], c[1]].map(f64::from);
    ((bx - ax) * (cy - ay) - (cx - ax) * (by - ay)).abs() / 2.0
}

fn ring_area(ring: &[Pt]) -> f64 {
    let next = ring.iter().cycle().skip(1);
    let cross = |(a, b): (&Pt, &Pt)| a[0] as f64 * b[1] as f64 - b[0] as f64 * a[1] as f64;
    ring.iter().zip(next).map(cross).sum::<f64>().abs() / 2.0
}

fn join(ring: &[ArcRef], arcs: &[Arc], tolerance: f64) -> Vec<Pt> {
    let mut out = Vec::new();
    for r in ring {
        let mut points = arcs[r.arc].simplified(tolerance);
        if r.reversed {
            points.reverse();
        }
        points.pop(); // The next arc starts here.
        out.extend(points);
    }
    out
}

fn shape(polygons: &[Vec<Vec<ArcRef>>], arcs: &[Arc], tolerance: [f64; 3]) -> Shape {
    let shared = |ring: &[ArcRef]| ring.iter().any(|r| arcs[r.arc].uses > 1);
    let sizes: Vec<f64> = polygons.iter().map(|p| ring_area(&join(&p[0], arcs, 0.0))).collect();
    let mut order: Vec<usize> = (0..polygons.len()).collect();
    order.sort_by(|a, b| sizes[*b].total_cmp(&sizes[*a]));

    let level = |lod: usize| {
        let tolerance = tolerance[lod];
        let speck = |size: f64, ring: &[ArcRef]| lod < 2 && size < tolerance && !shared(ring);
        let mut out = Vec::new();
        for (rank, &i) in order.iter().enumerate() {
            if rank > 0 && speck(sizes[i], &polygons[i][0]) {
                continue;
            }
            let rings = polygons[i]
                .iter()
                .enumerate()
                .map(|(n, ring)| (n, ring, join(ring, arcs, tolerance)))
                .filter(|(n, ring, points)| *n == 0 || !speck(ring_area(points), ring))
                .map(|(_, _, points)| points)
                .collect();
            out.push(Polygon { rings });
        }
        out
    };
    let lods = [level(0), level(1), level(2)];
    let bbox =
        lods[2].iter().map(Polygon::bbox).fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |a, b| {
            [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
        });
    let label_at = match (lods[1].first(), lods[2].first()) {
        (Some(coarse), Some(fine)) => label_point(coarse, fine),
        _ => [0.0, 0.0],
    };
    Shape { lods, bbox, label_at, main: None }
}

/// The point furthest from any edge, found on successively finer grids.
fn label_point(coarse: &Polygon, fine: &Polygon) -> Pt {
    const STEPS: usize = 16;
    let mut b = coarse.bbox();
    let mut best = (f32::MIN, [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]);
    for _ in 0..3 {
        let (w, h) = ((b[2] - b[0]) / STEPS as f32, (b[3] - b[1]) / STEPS as f32);
        for i in 0..STEPS * STEPS {
            let p = [b[0] + ((i % STEPS) as f32 + 0.5) * w, b[1] + ((i / STEPS) as f32 + 0.5) * h];
            let distance = edge_distance(coarse, p);
            let depth = if coarse.contains(p) { distance } else { -distance };
            if depth > best.0 {
                best = (depth, p);
            }
        }
        let p = best.1;
        b = [p[0] - w, p[1] - h, p[0] + w, p[1] + h];
    }
    if fine.contains(best.1) {
        return best.1;
    }
    let line = |r: &Vec<Pt>| {
        geo::LineString::from(r.iter().map(|p| (p[0] as f64, p[1] as f64)).collect::<Vec<_>>())
    };
    let mut rings = fine.rings.iter().map(line);
    let outer = rings.next().unwrap_or(geo::LineString(vec![]));
    match geo::Polygon::new(outer, rings.collect()).interior_point() {
        Some(p) => [p.x() as f32, p.y() as f32],
        None => best.1,
    }
}

fn edge_distance(polygon: &Polygon, p: Pt) -> f32 {
    let mut best = f32::MAX;
    for ring in &polygon.rings {
        for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let len2 = (dx * dx + dy * dy).max(f32::MIN_POSITIVE);
            let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0);
            let (ex, ey) = (p[0] - a[0] - t * dx, p[1] - a[1] - t * dy);
            best = best.min(ex * ex + ey * ey);
        }
    }
    best.sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::natural_earth::polygon;

    fn area(rings: Vec<Vec<[f64; 2]>>) -> MultiPolygon<f64> {
        let closed = rings
            .into_iter()
            .map(|mut r| {
                r.push(r[0]);
                r
            })
            .collect();
        MultiPolygon(vec![polygon(closed)])
    }

    /// A box whose right-hand or left-hand side is a wiggly shared border at x = 10.
    fn wiggly(left: bool) -> MultiPolygon<f64> {
        let mut border: Vec<[f64; 2]> =
            (0..=200).map(|i| [10.0 + (i as f64 * 1.7).sin() * 0.05, i as f64 / 10.0]).collect();
        if left {
            border.extend([[0.0, 20.0], [0.0, 0.0]]);
        } else {
            border.extend([[20.0, 20.0], [20.0, 0.0]]);
        }
        area(vec![border])
    }

    fn points(polygons: &[Polygon]) -> Vec<Pt> {
        polygons.iter().flat_map(|p| p.rings.iter().flatten().copied()).collect()
    }

    #[test]
    fn only_the_finest_level_takes_another_tolerance() {
        let wave = |i: i32| (f64::from(i) * 0.01, (f64::from(i) * 0.8).sin() * 0.02);
        let points: Vec<_> = (0..1000).map(wave).chain([(10.0, 5.0), (0.0, 5.0)]).collect();
        let area = MultiPolygon(vec![geo::Polygon::new(points.into(), vec![])]);
        let points =
            |built: Built| built.shapes[0].lods.each_ref().map(|lod| lod[0].rings[0].len());
        let fine = points(build_shapes(std::slice::from_ref(&area)));
        let coarse = points(build_shapes_to(&[area], 1e-8));
        assert_eq!(fine[..2], coarse[..2]);
        assert!(coarse[2] < fine[2] && coarse[2] > coarse[1], "{fine:?} {coarse:?}");
    }

    #[test]
    fn neighbours_share_an_identical_border_at_every_level() {
        let built = build_shapes(&[wiggly(true), wiggly(false)]);
        assert_eq!(built.neighbours, vec![vec![1], vec![0]]);
        let near = |p: &Pt| (p[0] - project(10.0, 10.0)[0]).abs() < 0.02;
        for lod in 0..3 {
            let side = |i: usize| {
                let mut s: Vec<Pt> =
                    points(&built.shapes[i].lods[lod]).into_iter().filter(near).collect();
                s.sort_by(|a, b| a[1].total_cmp(&b[1]));
                s
            };
            assert_eq!(side(0), side(1), "level {lod}");
        }
        let count = |lod: usize| points(&built.shapes[0].lods[lod]).len();
        assert!(count(0) < count(2), "coarse level has fewer points");
    }

    #[test]
    fn touching_only_at_a_corner_is_not_neighbouring() {
        let a = area(vec![vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]]);
        let b = area(vec![vec![[1.0, 1.0], [2.0, 1.0], [2.0, 2.0], [1.0, 2.0]]]);
        assert_eq!(build_shapes(&[a, b]).neighbours, vec![vec![], Vec::<usize>::new()]);
    }

    #[test]
    fn a_vertex_on_the_neighbours_edge_still_counts_as_shared() {
        let a = area(vec![vec![[0.0, 0.0], [1.0, 0.0], [1.0, 2.0], [0.0, 2.0]]]);
        let b = area(vec![vec![[1.0, 0.5], [2.0, 0.5], [2.0, 1.5], [1.0, 1.5]]]);
        assert_eq!(build_shapes(&[a, b]).neighbours, vec![vec![1], vec![0]]);
    }

    #[test]
    fn minute_places_survive_at_every_level() {
        let s = 1e-4;
        let dot = area(vec![vec![[5.0, 5.0], [5.0 + s, 5.0], [5.0 + s, 5.0 + s], [5.0, 5.0 + s]]]);
        let built = build_shapes(&[dot]);
        for lod in &built.shapes[0].lods {
            assert!(lod[0].rings[0].len() >= 3);
        }
    }

    #[test]
    fn enclave_fills_its_hole_exactly() {
        let ring: Vec<[f64; 2]> = (0..60)
            .map(|i| (i as f64 * 6f64.to_radians()).sin_cos())
            .map(|(s, c)| [5.0 + c, 5.0 + s])
            .collect();
        let host =
            area(vec![vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], ring.clone()]);
        let built = build_shapes(&[host, area(vec![ring])]);
        for lod in 0..3 {
            let sorted = |mut r: Vec<Pt>| {
                r.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
                r
            };
            let hole = sorted(built.shapes[0].lods[lod][0].rings[1].clone());
            assert_eq!(hole, sorted(built.shapes[1].lods[lod][0].rings[0].clone()), "level {lod}");
        }
    }

    #[test]
    fn specks_vanish_from_coarse_levels_but_not_the_finest() {
        let speck = |x: f64| vec![[x, 0.0], [x + 0.02, 0.0], [x + 0.02, 0.02], [x, 0.02], [x, 0.0]];
        let main = vec![[0.0, 0.0], [9.0, 0.0], [9.0, 9.0], [0.0, 9.0], [0.0, 0.0]];
        let country = MultiPolygon(vec![polygon(vec![main]), polygon(vec![speck(20.0)])]);
        let shape = &build_shapes(&[country]).shapes[0];
        assert_eq!((shape.lods[0].len(), shape.lods[2].len()), (1, 2));
    }

    #[test]
    fn label_point_is_inside_a_crescent() {
        let arc = |r: f64, rev: bool| {
            let mut v: Vec<[f64; 2]> = (0..=30)
                .map(|i| (i as f64 * 6.0).to_radians())
                .map(|a| [r * a.cos(), r * a.sin()])
                .collect();
            if rev {
                v.reverse();
            }
            v
        };
        let crescent = area(vec![[arc(10.0, false), arc(8.0, true)].concat()]);
        let shape = &build_shapes(&[crescent]).shapes[0];
        assert!(shape.lods[2][0].contains(shape.label_at));
    }
}
