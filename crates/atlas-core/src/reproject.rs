//! Converts a world from the projection of its file to another.

use std::num::NonZero;
use std::sync::{Mutex, PoisonError};
use std::thread;

use crate::geography::{Feature, Form};
use crate::model::{Polygon, Pt, Shape, World};
use crate::project::{Projection, locate};
use crate::subdivisions::Units;

/// The longest edge left whole, in degrees. Longer ones are split, because a border that is straight
/// in one projection may be curved in another.
const LONGEST: f64 = 1.0;

impl World {
    /// Expects a world as it comes from its file, in Equal Earth.
    pub fn into_projection(self, to: Projection) -> Self {
        self.projected(to, thread::available_parallelism().map_or(1, NonZero::get))
    }

    /// The same on any number of threads, of which this is one.
    fn projected(mut self, to: Projection, threads: usize) -> Self {
        if to == Projection::EqualEarth {
            return self;
        }
        let mut outlines = Vec::new();
        move_points(&mut self, to, &mut outlines);
        // The longest last, as they are taken from the end, so that no thread is left alone with one.
        outlines.sort_by_cached_key(Outline::len);
        let threads = threads.min(outlines.len());
        let outlines = Mutex::new(outlines);
        let work = || {
            while let Some(outline) = take(&outlines) {
                match outline {
                    Outline::Shape(shape) => convert(shape, to),
                    Outline::Feature(feature) => convert_feature(feature, to),
                }
            }
        };
        thread::scope(|scope| {
            (1..threads).for_each(|_| drop(scope.spawn(work)));
            work();
        });
        self
    }
}

/// What one thread projects at a time.
enum Outline<'a> {
    Shape(&'a mut Shape),
    Feature(&'a mut Feature),
}

impl Outline<'_> {
    /// How many points it has, or nearly so.
    fn len(&self) -> usize {
        let of_rings = |polygons: &[Polygon]| -> usize {
            polygons.iter().flat_map(|p| &p.rings).map(Vec::len).sum()
        };
        match self {
            Self::Shape(shape) => shape.lods.iter().map(|lod| of_rings(lod)).sum(),
            Self::Feature(feature) => match &feature.form {
                Form::Name | Form::Point => 1,
                Form::Area(lods) => lods.iter().map(|lod| of_rings(lod)).sum(),
                Form::Line(lods) => lods.iter().flatten().map(Vec::len).sum(),
            },
        }
    }
}

fn take<T>(from: &Mutex<Vec<T>>) -> Option<T> {
    from.lock().unwrap_or_else(PoisonError::into_inner).pop()
}

/// Projects single points at once, and adds everything else to `outlines`.
fn move_points<'a>(world: &'a mut World, to: Projection, outlines: &mut Vec<Outline<'a>>) {
    for place in &mut world.places {
        place.capital_at = place.capital_at.map(|at| point(at, to));
        outlines.push(Outline::Shape(&mut place.shape));
    }
    let disputes = world.disputes.iter_mut().map(|d| &mut d.shape);
    let land = world.old.iter_mut().flat_map(|old| &mut old.land);
    outlines.extend(disputes.chain(land).chain(&mut world.plain).map(Outline::Shape));
    for c in &mut world.conflicts {
        c.towns.iter_mut().for_each(|t| t.at = point(t.at, to));
        outlines.extend(c.areas.iter_mut().flat_map(|a| &mut a.bands).map(Outline::Shape));
    }
    outlines.extend(world.features.iter_mut().map(Outline::Feature));
    if let Some(parts) = &mut world.parts {
        move_points(&mut parts.countries, to, outlines);
    }
}

impl Units {
    /// Expects units as they come from their file, in Equal Earth.
    pub fn into_projection(mut self, to: Projection) -> Self {
        if to == Projection::EqualEarth {
            return self;
        }
        for unit in &mut self.units {
            convert(&mut unit.shape, to);
            unit.capital_at = unit.capital_at.map(|at| point(at, to));
        }
        self
    }
}

fn point(p: Pt, to: Projection) -> Pt {
    let (lon, lat) = locate(p);
    to.project(lon, lat)
}

fn convert(shape: &mut Shape, to: Projection) {
    shape.label_at = point(shape.label_at, to);
    for polygon in shape.lods.iter_mut().flatten() {
        polygon.rings.iter_mut().for_each(|r| *r = ring(r, to));
    }
    let boxes = shape.lods.iter().flatten().map(Polygon::bbox);
    let whole =
        boxes.reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]);
    let [x, y] = shape.label_at;
    shape.bbox = whole.unwrap_or([x, y, x, y]);
}

fn convert_feature(f: &mut Feature, to: Projection) {
    let outline = f.play.iter_mut().flat_map(|play| &mut play.outline);
    for r in outline.flatten().flat_map(|p| &mut p.rings) {
        *r = ring(r, to);
    }
    f.label_at = point(f.label_at, to);
    let mut drawn: Vec<Pt> = Vec::new();
    match &mut f.form {
        // The corners stand for the whole box, which is only used to bring it into view.
        Form::Name | Form::Point => {
            let [left, bottom, right, top] = f.bbox;
            let corners = [[left, bottom], [right, bottom], [right, top], [left, top]];
            drawn.extend(corners.map(|p| point(p, to)));
        }
        Form::Area(lods) => {
            for r in lods.iter_mut().flatten().flat_map(|p| &mut p.rings) {
                *r = ring(r, to);
                drawn.extend(&*r);
            }
        }
        Form::Line(lods) => {
            for l in lods.iter_mut().flatten() {
                *l = line(l, to);
                drawn.extend(&*l);
            }
        }
    }
    let [x, y] = f.label_at;
    f.bbox = drawn.iter().fold([x, y, x, y], |b, p| {
        [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
    });
}

fn ring(points: &[Pt], to: Projection) -> Vec<Pt> {
    split(points, true, to)
}

fn line(points: &[Pt], to: Projection) -> Vec<Pt> {
    split(points, false, to)
}

/// Projects points and splits the long edges between them.
fn split(points: &[Pt], closed: bool, to: Projection) -> Vec<Pt> {
    let corners: Vec<(f64, f64)> = points.iter().map(|p| locate(*p)).collect();
    let mut out = Vec::with_capacity(points.len());
    for (i, a) in corners.iter().enumerate() {
        let b = &corners[(i + 1) % corners.len()];
        out.push(to.project(a.0, a.1));
        if !closed && i + 1 == corners.len() {
            break;
        }
        let length = (b.0 - a.0).abs().max((b.1 - a.1).abs());
        // The little less keeps rounding from adding a part.
        let parts = (length / LONGEST - 1e-3).ceil() as usize;
        // Always counted from the same end, so that neighbours get the same points.
        let forward = a <= b;
        let (from, end) = if forward { (a, b) } else { (b, a) };
        for k in 1..parts {
            let k = if forward { k } else { parts - k };
            let t = k as f64 / parts as f64;
            out.push(to.project(from.0 + (end.0 - from.0) * t, from.1 + (end.1 - from.1) * t));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{playable_world, shape, tiny_era, tiny_units, tiny_world};
    use crate::geography::Form;
    use crate::project::project;
    use crate::unit_world::unit_world;

    fn near(a: Pt, b: Pt) -> bool {
        (a[0] - b[0]).abs() < 1e-5 && (a[1] - b[1]).abs() < 1e-5
    }

    #[test]
    fn the_projection_of_the_file_changes_nothing() {
        assert_eq!(tiny_world().into_projection(Projection::EqualEarth), tiny_world());
    }

    #[test]
    fn long_edges_are_split_and_curve() {
        let corners = [project(0.0, 60.0), project(90.0, 60.0), project(45.0, 0.0)];
        let out = ring(&corners, Projection::WinkelTripel);
        assert_eq!(out.len(), 90 + 60 + 60);
        for (lon, p) in out[..=90].iter().enumerate() {
            let want = Projection::WinkelTripel.project(lon as f64, 60.0);
            assert!(near(*p, want), "{lon}: {p:?} and not {want:?}");
        }
    }

    #[test]
    fn neighbours_share_the_points_of_a_split_edge() {
        let (a, b) = (project(-120.0, 49.0), project(-95.0, 48.3));
        let there = ring(&[a, b, project(-110.0, 60.0)], Projection::WinkelTripel);
        let back = ring(&[b, a, project(-110.0, 40.0)], Projection::WinkelTripel);
        let mut back = back[..=25].to_vec();
        back.reverse();
        assert_eq!(there[..=25], back[..]);
    }

    #[test]
    fn the_edge_of_the_globe_stays_there() {
        for to in Projection::ALL {
            for lat in -90..=90 {
                for lon in [-180.0, 180.0] {
                    let want = to.project(lon, lat.into());
                    let got = point(project(lon, lat.into()), to);
                    // Near the poles a rounding error in the file is worth more.
                    let off = (got[0] - want[0]).abs().max((got[1] - want[1]).abs());
                    assert!(off < 2e-3, "{to:?} {lon},{lat}: {got:?} and not {want:?}");
                }
            }
        }
    }

    #[test]
    fn everything_about_a_shape_moves() {
        let w = tiny_world().into_projection(Projection::Mercator);
        assert_eq!(w.validate(), Ok(()));
        let to = |p| point(p, Projection::Mercator);
        assert_eq!(w.conflicts[0].towns[0].at, to([0.25, 0.5]));
        assert_eq!(w.places[0].capital_at, Some(to([0.5, 0.5])));
        assert_eq!(w.disputes[0].shape.label_at, to([0.15, 0.5]));
        let shapes = w.places.iter().map(|p| &p.shape);
        for s in shapes.chain(&w.conflicts[0].areas[0].bands) {
            let again = shape(s.lods[2].clone());
            assert_eq!(s.bbox, again.bbox);
        }
    }

    #[test]
    fn a_world_of_units_moves_with_its_projection() {
        let mut today = tiny_world();
        today.places.truncate(3);
        let chosen = vec![("BIGLAND".to_string(), tiny_units("AA", 0.0))];
        let old = unit_world(today, chosen);
        let moved = old.clone().into_projection(Projection::Mercator);
        let is_moved = |new: &Shape, old: &Shape| {
            let (lon, lat) = locate(old.label_at);
            let want = Projection::Mercator.project(lon, lat);
            (new.label_at[0] - want[0]).abs() < 1e-4 && (new.label_at[1] - want[1]).abs() < 1e-4
        };
        let (new_parts, old_parts) = (moved.parts.unwrap(), old.parts.unwrap());
        assert!(is_moved(&moved.places[1].shape, &old.places[1].shape));
        let capital = point(old.places[1].capital_at.unwrap(), Projection::Mercator);
        assert_eq!(moved.places[1].capital_at, Some(capital));
        let (new, was) = (&new_parts.countries, &old_parts.countries);
        assert!(is_moved(&new.places[0].shape, &was.places[0].shape));
        assert!(is_moved(&moved.plain[1], &old.plain[1]));
    }

    #[test]
    fn any_number_of_threads_gives_the_same() {
        let units = || {
            let chosen = [("BIGLAND", 0.0), ("ENCLAVIA", 1.0)];
            unit_world(tiny_world(), chosen.map(|(key, x)| (key.into(), tiny_units(key, x))).into())
        };
        let worlds = [tiny_world(), playable_world(), tiny_era().into_world(tiny_world()), units()];
        for (world, to) in worlds.iter().flat_map(|w| Projection::ALL.map(|to| (w, to))) {
            let alone = world.clone().projected(to, 1);
            assert_eq!(alone.validate(), Ok(()));
            for threads in [2, 3, 100] {
                assert!(world.clone().projected(to, threads) == alone, "{to:?} on {threads}");
            }
        }
    }

    #[test]
    fn the_capital_of_an_old_state_moves() {
        let w = crate::fixtures::tiny_era().into_world(tiny_world());
        let before = w.places[0].capital_at.unwrap();
        let after = w.into_projection(Projection::Mercator).places[0].capital_at;
        assert_eq!(after, Some(point(before, Projection::Mercator)));
    }

    #[test]
    fn features_move_and_lines_stay_open() {
        let mut w = tiny_world();
        let far = vec![project(0.0, 60.0), project(90.0, 60.0)];
        w.features[2].form = Form::Line([far.clone(), far.clone(), far].map(|l| vec![l]));
        let w = w.into_projection(Projection::Mercator);
        let to = |p| point(p, Projection::Mercator);
        assert_eq!(w.features[3].label_at, to([0.9, 0.9]));
        assert_eq!(w.features[3].bbox[..2], to([0.9, 0.9]));
        let Form::Area(lake) = &w.features[0].form else { panic!() };
        assert_eq!(lake[1][0].rings[0][0], to([0.7, 0.7]));
        assert_eq!(w.features[0].bbox, lake[2][0].bbox());
        let Form::Line(river) = &w.features[2].form else { panic!() };
        let line = &river[0][0];
        assert_eq!(line.len(), 91);
        assert!(near(line[0], Projection::Mercator.project(0.0, 60.0)));
        assert!(near(line[90], Projection::Mercator.project(90.0, 60.0)));
        assert!(near([w.features[2].bbox[2], 0.0], [line[90][0], 0.0]));
    }

    #[test]
    fn outlines_of_features_move() {
        let mut w = crate::fixtures::playable_world();
        let far = vec![project(0.0, 60.0), project(90.0, 60.0), project(45.0, 0.0)];
        w.features[4].play.as_mut().unwrap().outline[0][0].rings[0] = far;
        let w = w.into_projection(Projection::Mercator);
        let [wide, near] = [4, 5].map(|i| w.features[i].play.as_ref().unwrap());
        assert_eq!(wide.outline[0][0].rings[0].len(), 90 + 60 + 60);
        let corner = point([-0.5, 0.0], Projection::Mercator);
        assert_eq!(near.outline[2][0].rings[0][0], corner);
    }

    #[test]
    fn a_shape_without_parts_is_harmless() {
        let mut s = Shape { label_at: [0.5, 0.5], ..Shape::default() };
        convert(&mut s, Projection::Robinson);
        assert!(s.is_sound());
    }

    #[test]
    fn the_land_under_old_states_moves() {
        let old = tiny_era().into_world(tiny_world()).into_projection(Projection::Mercator);
        let today = tiny_world().into_projection(Projection::Mercator);
        let shapes: Vec<Shape> = today.places.into_iter().map(|p| p.shape).collect();
        assert_eq!(old.old.unwrap().land, shapes);
    }
}
