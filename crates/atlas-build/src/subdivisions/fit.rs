//! Cuts subdivisions to the shape that their country has on the map.

use anyhow::{Result, ensure};
use geo::{
    Area, BooleanOps, BoundingRect, ChamberlainDuquetteArea, Intersects, LineString, MultiPolygon,
    Polygon, Rect, unary_union,
};
use rstar::RTree;
use rstar::primitives::{GeomWithData, Line};

use super::osm::Unit;

/// Land that no unit has is shared in cells of this many degrees.
const CELL: f64 = 0.02;
/// The most cells along one side of a piece.
const MOST_CELLS: f64 = 100.0;
/// Smaller pieces, in square degrees, are only rounding.
const NOTHING: f64 = 1e-9;
/// Degrees within which a unit counts as touching a piece.
const TOUCHES: f64 = 1e-6;

#[derive(Clone, Debug)]
pub struct Fitted {
    /// In the order of the units. Together they are the country, without overlaps.
    pub geoms: Vec<MultiPolygon<f64>>,
    /// The share of the country that no unit had at first.
    pub gaps: f64,
    /// The share that several units had.
    pub overlaps: f64,
}

type Edge = GeomWithData<Line<[f64; 2]>, usize>;

/// In km². The library adds holes to a polygon if they run the other way, as they should, so each ring is
/// measured alone.
pub fn size(area: &MultiPolygon<f64>) -> f64 {
    let ring = |ring: &LineString<f64>| {
        Polygon::new(ring.clone(), vec![]).chamberlain_duquette_unsigned_area() / 1e6
    };
    let part = |p: &Polygon<f64>| ring(p.exterior()) - p.interiors().iter().map(ring).sum::<f64>();
    area.0.iter().map(part).sum()
}

fn rings(area: &MultiPolygon<f64>) -> impl Iterator<Item = &LineString<f64>> {
    area.0.iter().flat_map(|p| std::iter::once(p.exterior()).chain(p.interiors()))
}

pub fn fit(country: &MultiPolygon<f64>, units: &[Unit]) -> Result<Fitted> {
    let mut geoms: Vec<MultiPolygon<f64>> =
        units.iter().map(|unit| unit.geom.intersection(country)).collect();
    for (unit, geom) in units.iter().zip(&geoms) {
        ensure!(geom.unsigned_area() > NOTHING, "{} is outside its country", unit.code);
    }
    let all = size(country);
    let before: f64 = geoms.iter().map(size).sum();
    let covered = unary_union(&geoms);
    let left = country.difference(&covered);
    let gaps = size(&left) / all;
    let overlaps = (before - size(&covered)).max(0.0) / all;
    separate(&mut geoms);
    fill(&mut geoms, left);
    Ok(Fitted { geoms, gaps, overlaps })
}

/// Where units overlap, the smaller one keeps the land.
fn separate(geoms: &mut [MultiPolygon<f64>]) {
    let sizes: Vec<f64> = geoms.iter().map(size).collect();
    let boxes: Vec<Option<Rect<f64>>> = geoms.iter().map(|g| g.bounding_rect()).collect();
    let mut order: Vec<usize> = (0..geoms.len()).collect();
    order.sort_by(|a, b| sizes[*a].total_cmp(&sizes[*b]));
    for (n, &big) in order.iter().enumerate() {
        let near =
            |small: &&usize| boxes[big].zip(boxes[**small]).is_some_and(|(a, b)| a.intersects(&b));
        let smaller: Vec<_> = order[..n].iter().filter(near).map(|i| &geoms[*i]).collect();
        if !smaller.is_empty() {
            geoms[big] = geoms[big].difference(&unary_union(smaller));
        }
    }
}

/// Gives the land that is left to the units beside it, or else to the nearest.
fn fill(geoms: &mut [MultiPolygon<f64>], left: MultiPolygon<f64>) {
    let edges = geoms.iter().enumerate().flat_map(|(i, geom)| {
        rings(geom)
            .flat_map(|ring| ring.lines())
            .map(move |l| Edge::new(Line::new([l.start.x, l.start.y], [l.end.x, l.end.y]), i))
    });
    let edges = RTree::bulk_load(edges.collect());
    let mut found: Vec<Vec<MultiPolygon<f64>>> = vec![vec![]; geoms.len()];
    for piece in left.0.into_iter().filter(|p| p.unsigned_area() > NOTHING) {
        let beside = beside(&piece, &edges);
        let parts = if beside.len() > 1 { cells(piece) } else { vec![MultiPolygon(vec![piece])] };
        for part in parts {
            if let Some(unit) = nearest(&part, &edges) {
                found[unit].push(part);
            }
        }
    }
    for (geom, parts) in geoms.iter_mut().zip(found) {
        if !parts.is_empty() {
            *geom = unary_union(std::iter::once(&*geom).chain(&parts));
        }
    }
}

/// Points along a ring, close enough together to meet every neighbour.
fn along(ring: &LineString<f64>) -> impl Iterator<Item = [f64; 2]> {
    ring.lines().flat_map(|l| {
        let (dx, dy) = (l.end.x - l.start.x, l.end.y - l.start.y);
        let steps = (dx.hypot(dy) / (CELL / 4.0)).ceil().clamp(1.0, 1000.0) as usize;
        (0..steps).map(move |i| {
            let t = (i as f64 + 0.5) / steps as f64;
            [l.start.x + dx * t, l.start.y + dy * t]
        })
    })
}

/// The same point on the other side of the date line.
fn across_date_line(at: [f64; 2]) -> [f64; 2] {
    [at[0] - 360.0f64.copysign(at[0]), at[1]]
}

/// The units that touch a piece.
fn beside(piece: &Polygon<f64>, edges: &RTree<Edge>) -> Vec<usize> {
    let mut units = Vec::new();
    for at in std::iter::once(piece.exterior()).chain(piece.interiors()).flat_map(along) {
        for point in [at, across_date_line(at)] {
            for edge in edges.locate_within_distance(point, TOUCHES * TOUCHES) {
                if !units.contains(&edge.data) {
                    units.push(edge.data);
                }
            }
        }
    }
    units
}

/// The unit that most of the outline touches, or the nearest one if none does.
fn nearest(part: &MultiPolygon<f64>, edges: &RTree<Edge>) -> Option<usize> {
    let mut touched: Vec<(usize, f64)> = Vec::new();
    let mut closest: Option<(usize, f64)> = None;
    for ring in rings(part) {
        for at in along(ring) {
            let near = edges.nearest_neighbor_iter_with_distance_2(at).next();
            // What is near may be on the other side of the date line.
            let across = edges.nearest_neighbor_iter_with_distance_2(across_date_line(at)).next();
            for (edge, distance2) in near.into_iter().chain(across) {
                if closest.is_none_or(|(_, best)| distance2 < best) {
                    closest = Some((edge.data, distance2));
                }
                if distance2 <= TOUCHES * TOUCHES {
                    match touched.iter_mut().find(|(unit, _)| *unit == edge.data) {
                        Some((_, count)) => *count += 1.0,
                        None => touched.push((edge.data, 1.0)),
                    }
                }
            }
        }
    }
    let most = touched.into_iter().max_by(|a, b| a.1.total_cmp(&b.1));
    most.or(closest).map(|(unit, _)| unit)
}

/// Cuts a piece along a grid.
fn cells(piece: Polygon<f64>) -> Vec<MultiPolygon<f64>> {
    let Some(bounds) = piece.bounding_rect() else { return vec![] };
    let (min, max) = (bounds.min(), bounds.max());
    let slices = |area: &MultiPolygon<f64>, across: bool| {
        let (from, to) = if across { (min.x, max.x) } else { (min.y, max.y) };
        let count = ((to - from) / CELL).ceil().clamp(1.0, MOST_CELLS);
        let step = (to - from) / count;
        let cut = |i: usize| {
            // The outer slices reach past the piece, so that rounding loses nothing.
            let low = if i == 0 { from - 1.0 } else { from + step * i as f64 };
            let high =
                if i as f64 + 1.0 == count { to + 1.0 } else { from + step * (i + 1) as f64 };
            let slice = if across {
                Rect::new((low, min.y - 1.0), (high, max.y + 1.0))
            } else {
                Rect::new((min.x - 1.0, low), (max.x + 1.0, high))
            };
            area.intersection(&slice.to_polygon())
        };
        (0..count as usize).map(cut).filter(|a| !a.0.is_empty()).collect::<Vec<_>>()
    };
    let columns = slices(&MultiPolygon(vec![piece]), true);
    columns.iter().flat_map(|column| slices(column, false)).collect()
}

/// Whether the parts are the country, no more and no less, up to a share of its area.
/// In square degrees, as the size on the globe differs if only one side of a long border has more points.
pub fn is_exact(country: &MultiPolygon<f64>, fitted: &Fitted, tolerance: f64) -> bool {
    let all = country.unsigned_area();
    let parts: f64 = fitted.geoms.iter().map(|g| g.unsigned_area()).sum();
    let together = unary_union(&fitted.geoms).unsigned_area();
    (parts - all).abs() <= all * tolerance && (together - all).abs() <= all * tolerance
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area([x0, y0, x1, y1]: [f64; 4]) -> MultiPolygon<f64> {
        MultiPolygon(vec![Rect::new((x0, y0), (x1, y1)).to_polygon()])
    }

    fn units(corners: &[[f64; 4]]) -> Vec<Unit> {
        let unit = |(i, c): (usize, &[f64; 4])| Unit {
            code: format!("AA-{}", i + 1),
            name: String::new(),
            local: String::new(),
            qid: String::new(),
            geom: area(*c),
        };
        corners.iter().enumerate().map(unit).collect()
    }

    #[test]
    fn a_long_border_with_more_points_on_one_side_is_exact() {
        let country = area([0.0, 60.0, 40.0, 80.0]);
        let part = |points: &[(f64, f64)]| {
            MultiPolygon(vec![Polygon::new(LineString::from(points.to_vec()), vec![])])
        };
        let below = part(&[(0.0, 60.0), (40.0, 60.0), (40.0, 80.0)]);
        let above = part(&[(0.0, 60.0), (20.0, 70.0), (40.0, 80.0), (0.0, 80.0)]);
        let fitted = Fitted { geoms: vec![below, above.clone()], gaps: 0.0, overlaps: 0.0 };
        assert!(is_exact(&country, &fitted, 1e-4));
        assert!(!is_exact(&country, &Fitted { geoms: vec![above], ..fitted }, 1e-4));
    }

    fn is_near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn units_are_cut_at_the_coast() {
        let country = area([0.0, 0.0, 2.0, 1.0]);
        let fitted =
            fit(&country, &units(&[[-1.0, -1.0, 1.0, 2.0], [1.0, -1.0, 3.0, 2.0]])).unwrap();
        assert!(is_exact(&country, &fitted, 1e-6));
        assert!(is_near(fitted.geoms[0].unsigned_area(), 1.0));
        assert!(fitted.gaps < 1e-6 && fitted.overlaps < 1e-6);
    }

    #[test]
    fn a_unit_inside_another_is_no_overlap() {
        let country = area([0.0, 0.0, 3.0, 3.0]);
        let mut units = units(&[[0.0, 0.0, 3.0, 3.0], [1.0, 1.0, 2.0, 2.0]]);
        units[0].geom = units[0].geom.difference(&units[1].geom);
        let fitted = fit(&country, &units).unwrap();
        assert!(is_near(size(&fitted.geoms[0]) / size(&country), 8.0 / 9.0));
        assert!(fitted.gaps < 1e-6 && fitted.overlaps < 1e-6, "{}", fitted.overlaps);
        assert!(is_exact(&country, &fitted, 1e-6));
    }

    #[test]
    fn a_strip_is_shared_by_the_units_beside_it() {
        let country = area([0.0, 0.0, 2.1, 3.0]);
        let fitted = fit(&country, &units(&[[0.0, 0.0, 2.0, 1.0], [0.0, 1.0, 2.0, 3.0]])).unwrap();
        assert!(is_exact(&country, &fitted, 1e-6));
        assert!((fitted.geoms[0].unsigned_area() - 2.1).abs() < 0.01);
        assert!(is_near(fitted.gaps, 0.3 / 6.3), "{}", fitted.gaps);
    }

    #[test]
    fn an_island_without_a_unit_goes_to_the_nearest() {
        let island = area([3.0, 0.0, 3.5, 0.5]);
        let country = unary_union([&area([0.0, 0.0, 2.0, 1.0]), &island]);
        let fitted = fit(&country, &units(&[[0.0, 0.0, 1.0, 1.0], [1.0, 0.0, 2.0, 1.0]])).unwrap();
        assert!(is_exact(&country, &fitted, 1e-6));
        assert!(is_near(fitted.geoms[1].unsigned_area(), 1.25));
        assert_eq!(fitted.geoms[1].0.len(), 2, "it is not cut into pieces");
    }

    #[test]
    fn where_units_overlap_the_smaller_keeps_the_land() {
        let country = area([0.0, 0.0, 3.0, 1.0]);
        let fitted = fit(&country, &units(&[[0.0, 0.0, 2.5, 1.0], [2.0, 0.0, 3.0, 1.0]])).unwrap();
        assert!(is_exact(&country, &fitted, 1e-6));
        assert!(is_near(fitted.geoms[1].unsigned_area(), 1.0));
        assert!(is_near(fitted.overlaps, 0.5 / 3.0), "{}", fitted.overlaps);
        assert!(fitted.gaps < 1e-6);
    }

    #[test]
    fn land_on_both_sides_of_the_date_line_stays_apart() {
        let halves = [[175.0, 0.0, 180.0, 1.0], [-180.0, 0.0, -175.0, 1.0]];
        let country = MultiPolygon(halves.iter().flat_map(|c| area(*c).0).collect());
        // Neither reaches the line, so that a strip is left on both sides of it.
        let fitted =
            fit(&country, &units(&[[174.0, -1.0, 179.9, 2.0], [-179.9, -1.0, -174.0, 2.0]]));
        let fitted = fitted.unwrap();
        assert!(is_exact(&country, &fitted, 1e-6));
        for (geom, half) in fitted.geoms.iter().zip(halves) {
            assert!(is_near(size(geom) / size(&area(half)), 1.0), "{}", size(geom));
            assert_eq!(geom.bounding_rect(), area(half).bounding_rect());
        }
    }

    #[test]
    fn an_island_goes_to_the_nearest_unit_across_the_date_line() {
        let island = area([-179.5, 0.0, -179.0, 0.5]);
        let sides = [[178.0, 0.0, 180.0, 1.0], [-170.0, 0.0, -168.0, 1.0]];
        let country = sides.iter().flat_map(|c| area(*c).0).chain(island.0.clone()).collect();
        let fitted = fit(&MultiPolygon(country), &units(&sides)).unwrap();
        assert_eq!(fitted.geoms[0].0.len(), 2);
        assert_eq!(fitted.geoms[1].0.len(), 1);
    }

    #[test]
    fn a_strip_touching_across_the_date_line_is_shared_and_counted() {
        let east = area([179.0, 0.0, 180.0, 1.0]);
        let west = area([-179.0, 0.0, -178.0, 1.0]);
        let strip = area([-180.0, 0.0, -179.0, 1.0]);
        let country = unary_union([&east, &unary_union([&west, &strip])]);
        let fitted = fit(&country, &units(&[[179.0, 0.0, 180.0, 1.0], [-179.0, 0.0, -178.0, 1.0]]));
        let fitted = fitted.unwrap();
        assert!(is_exact(&country, &fitted, 1e-6));
        assert!(!fitted.geoms[0].0.is_empty() && !fitted.geoms[1].0.is_empty());
        // The strip touches both units across ±180°, so both get part of it.
        assert!(fitted.geoms[0].unsigned_area() > 1.1, "{}", fitted.geoms[0].unsigned_area());
        assert!(fitted.geoms[1].unsigned_area() > 1.1, "{}", fitted.geoms[1].unsigned_area());
    }

    #[test]
    fn a_unit_outside_the_country_is_an_error() {
        let country = area([0.0, 0.0, 1.0, 1.0]);
        let error = fit(&country, &units(&[[0.0, 0.0, 1.0, 1.0], [5.0, 0.0, 6.0, 1.0]]));
        assert!(error.unwrap_err().to_string().contains("AA-2"));
    }

    #[test]
    fn exact_means_no_gap_and_no_overlap() {
        let country = area([0.0, 0.0, 2.0, 1.0]);
        let fitted = |corners: &[[f64; 4]]| Fitted {
            geoms: corners.iter().map(|c| area(*c)).collect(),
            gaps: 0.0,
            overlaps: 0.0,
        };
        assert!(!is_exact(&country, &fitted(&[[0.0, 0.0, 1.9, 1.0]]), 1e-6));
        assert!(!is_exact(&country, &fitted(&[[0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 1.0, 1.0]]), 1e-6));
    }
}
