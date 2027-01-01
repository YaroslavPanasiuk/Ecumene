//! Makes one area of several that adjoin.

use std::collections::{HashMap, HashSet};

use crate::model::{Polygon, Pt};

/// A point that can be compared exactly. Neighbours have the same points along their border.
type Key = [u32; 2];

fn key(p: Pt) -> Key {
    p.map(|x| (x + 0.0).to_bits()) // Makes -0 the same as 0.
}

fn edges(ring: &[Pt]) -> impl Iterator<Item = (Pt, Pt)> {
    ring.iter().copied().zip(ring.iter().copied().cycle().skip(1))
}

/// Positive if the ring goes counterclockwise.
pub(crate) fn signed_area(ring: &[Pt]) -> f64 {
    let Some(o) = ring.first() else { return 0.0 };
    let from = |p: Pt| [f64::from(p[0]) - f64::from(o[0]), f64::from(p[1]) - f64::from(o[1])];
    let cross = |(a, b): (Pt, Pt)| {
        let (a, b) = (from(a), from(b));
        a[0] * b[1] - a[1] * b[0]
    };
    edges(ring).map(cross).sum::<f64>() / 2.0
}

/// One area from several that adjoin: lines that two of them share go away. Those that touch no other
/// stay apart. Shared lines must have the same points on both sides.
pub fn dissolve(polygons: &[&Polygon]) -> Vec<Polygon> {
    let mut polygons: Vec<Polygon> = polygons.iter().map(|p| (*p).clone()).collect();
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
    // One line goes with one line back, so that what is left still closes where land overlaps.
    let edges: Vec<(Pt, Pt)> = touching.iter().flat_map(all).collect();
    let mut back: HashMap<(Key, Key), usize> = HashMap::new();
    for (a, b) in &edges {
        *back.entry((key(*b), key(*a))).or_default() += 1;
    }
    let is_left = |(a, b): &(Pt, Pt)| match back.get_mut(&(key(*a), key(*b))) {
        Some(n) if *n > 0 => {
            *n -= 1;
            false
        }
        _ => true,
    };
    let left = edges.into_iter().filter(is_left).collect();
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
    use crate::fixtures::square;

    fn one(ring: Vec<Pt>) -> Polygon {
        Polygon { rings: vec![ring] }
    }

    fn area(polygons: &[Polygon]) -> f64 {
        let rings = polygons.iter().flat_map(|p| p.rings.iter().enumerate());
        rings.map(|(i, r)| signed_area(r).abs() * if i == 0 { 1.0 } else { -1.0 }).sum()
    }

    #[test]
    fn areas_that_adjoin_become_one() {
        let (left, right) = (one(square(0.0, 0.0, 1.0, 1.0)), one(square(1.0, 0.0, 2.0, 1.0)));
        let out = dissolve(&[&left, &right]);
        assert_eq!((out.len(), out[0].rings.len()), (1, 1));
        assert_eq!(area(&out), 2.0);

        // Four around an empty middle, with a corner wherever another one has one.
        let bottom = [[0.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 1.0], [0.0, 1.0]];
        let east = [[2.0, 0.0], [3.0, 0.0], [3.0, 2.0], [2.0, 2.0], [2.0, 1.0]];
        let top = [[3.0, 2.0], [3.0, 3.0], [1.0, 3.0], [1.0, 2.0], [2.0, 2.0]];
        let west = [[1.0, 3.0], [0.0, 3.0], [0.0, 1.0], [1.0, 1.0], [1.0, 2.0]];
        let mut four = [bottom, east, top, west].map(|ring| one(ring.to_vec()));
        four[1].rings[0].reverse(); // Which way a ring goes does not matter.
        let out = dissolve(&four.each_ref());
        assert_eq!((out.len(), out[0].rings.len()), (1, 2));
        assert_eq!(out[0].rings[1].len(), 4);
        assert_eq!(area(&out), 8.0);

        let far = one(square(5.0, 0.0, 6.0, 1.0));
        assert_eq!(dissolve(&[&left, &far]), [left, far]);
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
        let out = dissolve(&[&both[0], &both[1], &island]);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0], island);
        assert_eq!((out[1].rings[0].len(), out[1].rings[1].len()), (6, 4));
        assert!((area(&out[1..]) - 1.96).abs() < 1e-6, "{}", area(&out[1..]));
    }

    #[test]
    fn land_that_overlaps_keeps_its_rings_whole() {
        // The second covers the first once more, as slivers in the data do.
        let (left, right) = (one(square(0.0, 0.0, 1.0, 1.0)), one(square(1.0, 0.0, 2.0, 1.0)));
        let out = dissolve(&[&left, &left, &right]);
        assert_eq!(area(&out), 3.0, "only one of the two lines goes with the one from the right");
    }
}
