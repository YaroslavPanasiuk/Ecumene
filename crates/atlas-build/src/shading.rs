//! Estimates areas of control from who holds which town.

use atlas_core::model::{ControlArea, Party, Polygon, Pt, Shape};
use contour::ContourBuilder;
use geo::{Area, BooleanOps, BoundingRect, LineString, MultiPolygon, Simplify};
use rstar::RTree;
use rstar::primitives::GeomWithData;

pub const EARTH_KM: f64 = 6371.0;
/// Fine enough to follow villages, and coarser than what the sources really know.
const CELL_KM: f64 = 5.0;
/// Small territories get at least this many cells along their longer side.
const MIN_CELLS: f64 = 200.0;
const MAX_CELLS: f64 = 1000.0;
/// Width of the blur, in cells.
const SIGMA: f64 = 1.5;
/// Where the three bands of a soft edge lie, outermost first.
const LEVELS: [f64; 3] = [0.35, 0.5, 0.65];
/// How far outlines may stray at each level of detail, in projected units.
const DETAIL: [f64; 3] = [2e-3, 4e-4, 5e-5];

/// Gives land to the holder of the nearest town within `max_km`. Towns and land are projected, and
/// `land` has one outline per level of detail. Land held by a government is left out.
pub fn shade(
    towns: &[(Pt, Option<u8>)],
    land: &[Vec<Polygon>; 3],
    parties: &[Party],
    max_km: f64,
) -> Vec<ControlArea> {
    let land = land.each_ref().map(|polygons| to_geo(polygons));
    let Some(bounds) = land[2].bounding_rect() else { return vec![] };
    let longest = bounds.width().max(bounds.height());
    let step = (CELL_KM / EARTH_KM).min(longest / MIN_CELLS).max(longest / MAX_CELLS);
    // Room for the blur to fade out.
    let margin = 6.0;
    let origin = [bounds.min().x - margin * step, bounds.min().y - margin * step];
    let size = |length: f64| (length / step + 2.0 * margin).ceil() as usize;
    let (width, height) = (size(bounds.width()), size(bounds.height()));

    let towns: RTree<_> = RTree::bulk_load(
        towns.iter().map(|(at, party)| GeomWithData::new(at.map(f64::from), *party)).collect(),
    );
    let reach = (max_km / EARTH_KM).powi(2);
    let cells: Vec<Option<Option<u8>>> = (0..width * height)
        .map(|i| {
            let at = |origin: f64, cell: usize| origin + (cell as f64 + 0.5) * step;
            let middle = [at(origin[0], i % width), at(origin[1], i / width)];
            let (town, distance) = towns.nearest_neighbor_iter_with_distance_2(middle).next()?;
            (distance <= reach).then_some(town.data)
        })
        .collect();

    let shaded = (0..parties.len() as u8)
        .filter(|p| !parties[*p as usize].government)
        .map(Some)
        .chain([None]);
    shaded
        .filter_map(|party| {
            if !cells.contains(&Some(party)) {
                return None;
            }
            let field = cells.iter().map(|c| f64::from(u8::from(*c == Some(party)))).collect();
            let field = blur(field, width);
            let contours = ContourBuilder::new(width, height, true)
                .x_origin(origin[0])
                .y_origin(origin[1])
                .x_step(step)
                .y_step(step)
                .contours(&field, &LEVELS)
                .ok()?;
            let bands = [0, 1, 2].map(|i| band(contours[i].geometry(), &land));
            (!bands[0].lods[2].is_empty()).then_some(ControlArea { party, bands })
        })
        .collect()
}

/// Blurs across, then down.
fn blur(field: Vec<f64>, width: usize) -> Vec<f64> {
    let reach = (SIGMA * 3.0).ceil() as isize;
    let weights: Vec<f64> =
        (-reach..=reach).map(|d| (-((d * d) as f64) / (2.0 * SIGMA * SIGMA)).exp()).collect();
    let total: f64 = weights.iter().sum();
    let height = field.len() / width;
    let pass = |field: Vec<f64>, dx: isize, dy: isize| {
        let value = |x: isize, y: isize| {
            let inside = x >= 0 && y >= 0 && x < width as isize && y < height as isize;
            if inside { field[y as usize * width + x as usize] } else { 0.0 }
        };
        (0..field.len())
            .map(|i| {
                let (x, y) = ((i % width) as isize, (i / width) as isize);
                let near = weights.iter().zip(-reach..=reach);
                near.map(|(w, d)| w * value(x + d * dx, y + d * dy)).sum::<f64>() / total
            })
            .collect::<Vec<f64>>()
    };
    let across = pass(field, 1, 0);
    pass(across, 0, 1)
}

/// Clips an outline to the land at each level of detail, so that both end at the same border.
fn band(outline: &MultiPolygon<f64>, land: &[MultiPolygon<f64>; 3]) -> Shape {
    let lods =
        [0, 1, 2].map(|lod| from_geo(&outline.simplify(DETAIL[lod]).intersection(&land[lod])));
    let mut bbox = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for p in lods.iter().flatten().flat_map(|p| &p.rings[0]) {
        bbox = [bbox[0].min(p[0]), bbox[1].min(p[1]), bbox[2].max(p[0]), bbox[3].max(p[1])];
    }
    // Areas carry no labels.
    let label_at = [(bbox[0] + bbox[2]) / 2.0, (bbox[1] + bbox[3]) / 2.0];
    Shape { lods, bbox, label_at, main: None }
}

fn to_geo(polygons: &[Polygon]) -> MultiPolygon<f64> {
    let ring = |r: &Vec<Pt>| {
        LineString::from(r.iter().map(|p| (f64::from(p[0]), f64::from(p[1]))).collect::<Vec<_>>())
    };
    let polygon =
        |p: &Polygon| geo::Polygon::new(ring(&p.rings[0]), p.rings[1..].iter().map(ring).collect());
    MultiPolygon(polygons.iter().map(polygon).collect())
}

fn from_geo(shape: &MultiPolygon<f64>) -> Vec<Polygon> {
    let ring = |r: &LineString<f64>| {
        let mut points: Vec<Pt> = r.coords().map(|c| [c.x as f32, c.y as f32]).collect();
        points.pop(); // Rings are closed implicitly.
        points.dedup();
        points
    };
    let polygon = |p: &geo::Polygon<f64>| Polygon {
        rings: std::iter::once(p.exterior())
            .chain(p.interiors())
            .map(ring)
            .filter(|r| r.len() >= 3)
            .collect(),
    };
    shape.iter().map(polygon).filter(|p| !p.rings.is_empty()).collect()
}

/// The projection keeps areas true.
pub fn area_km2(shape: &Shape) -> f64 {
    to_geo(&shape.lods[2]).unsigned_area() * EARTH_KM * EARTH_KM
}

#[cfg(test)]
mod tests {
    use super::*;

    const KM: f32 = 1.0 / 6371.0;

    /// A square country, 1000 km wide.
    fn land() -> [Vec<Polygon>; 3] {
        let s = 1000.0 * KM;
        let square = vec![Polygon { rings: vec![vec![[0.0, 0.0], [s, 0.0], [s, s], [0.0, s]]] }];
        [square.clone(), square.clone(), square]
    }

    fn parties() -> Vec<Party> {
        let party = |name: &str, government| Party { name: name.into(), government, red_shade: 0 };
        vec![party("Government", true), party("Rebels", false)]
    }

    fn town(x: f32, y: f32, party: Option<u8>) -> (Pt, Option<u8>) {
        ([x * KM, y * KM], party)
    }

    fn km2(shape: &Shape) -> f64 {
        area_km2(shape)
    }

    #[test]
    fn two_towns_split_the_land_between_them() {
        let towns = [town(250.0, 500.0, Some(0)), town(750.0, 500.0, Some(1))];
        let areas = shade(&towns, &land(), &parties(), 2000.0);
        assert_eq!(areas.len(), 1, "government land is not shaded");
        assert_eq!(areas[0].party, Some(1));
        let held = km2(&areas[0].bands[1]);
        assert!((480_000.0..520_000.0).contains(&held), "{held}");
        assert!(areas[0].bands[1].bbox[0] > 480.0 * KM);
    }

    #[test]
    fn a_lone_town_claims_only_what_is_near() {
        let areas = shade(&[town(500.0, 500.0, Some(1))], &land(), &parties(), 60.0);
        let held = km2(&areas[0].bands[1]);
        let circle = std::f64::consts::PI * 60.0 * 60.0;
        assert!((held / circle - 1.0).abs() < 0.1, "{held} against {circle}");
    }

    #[test]
    fn bands_nest_and_stay_inside() {
        let areas = shade(&[town(10.0, 500.0, Some(1))], &land(), &parties(), 100.0);
        let [outer, middle, inner] = &areas[0].bands;
        assert!(km2(outer) > km2(middle) && km2(middle) > km2(inner));
        for band in &areas[0].bands {
            let b = band.bbox;
            assert!(b[0] >= -1e-6 && b[1] >= -1e-6 && b[2] <= 1000.1 * KM && b[3] <= 1000.1 * KM);
        }
        for p in inner.lods[2].iter().flat_map(|p| &p.rings[0]) {
            let near_coast = p[0] < 1.0 * KM;
            assert!(near_coast || outer.lods[2].iter().any(|o| o.contains(*p)), "{p:?}");
        }
    }

    #[test]
    fn contested_land_is_kept_apart() {
        let towns = [town(200.0, 500.0, Some(1)), town(800.0, 500.0, None)];
        let areas = shade(&towns, &land(), &parties(), 100.0);
        let held: Vec<_> = areas.iter().map(|a| a.party).collect();
        assert_eq!(held, [Some(1), None]);
    }

    #[test]
    fn nothing_to_shade() {
        assert_eq!(shade(&[], &land(), &parties(), 60.0), []);
        assert_eq!(shade(&[town(500.0, 500.0, Some(0))], &land(), &parties(), 60.0), []);
        assert_eq!(
            shade(&[town(1.0, 1.0, Some(1))], &[vec![], vec![], vec![]], &parties(), 60.0),
            []
        );
    }
}
