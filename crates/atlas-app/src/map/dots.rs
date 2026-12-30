//! Towns, shown as dots once the map is close enough.

use std::ops::Range;

use atlas_core::model::World;

use super::camera::Camera;
use super::mesh::Vertex;
use crate::hover::is_outdated;

#[derive(Default)]
pub struct Dots {
    pub vertices: Vec<Vertex>,
    pub groups: Vec<Group>,
}

/// Palette entries after the reds.
pub const GOVERNMENT: u32 = 8;
pub const CONTESTED: u32 = 9;

/// The towns of one conflict.
pub struct Group {
    pub bbox: [f32; 4],
    /// In pixels per projected unit.
    pub min_scale: f32,
    pub range: Range<u32>,
}

/// Zoom, relative to the whole world, from which towns are shown.
const MIN_ZOOM: f32 = 12.0;
/// Typical distance in pixels that neighbouring dots need between them.
const ROOM: f32 = 18.0;

impl Dots {
    pub fn build(world: &World, now: i64) -> Self {
        let mut dots = Self::default();
        for c in &world.conflicts {
            let old = u32::from(is_outdated(c, now)) * 4;
            let first = dots.vertices.len() as u32;
            let mut bbox = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
            for town in &c.towns {
                let [x, y] = town.at;
                bbox = [bbox[0].min(x), bbox[1].min(y), bbox[2].max(x), bbox[3].max(y)];
                let party = town.party.map(|p| &c.parties[p as usize]);
                let style = match party {
                    None => CONTESTED,
                    Some(p) if p.government => GOVERNMENT,
                    Some(p) => u32::from(p.red_shade) + old,
                };
                dots.vertices.push(Vertex { at: town.at, style });
            }
            let area = (bbox[2] - bbox[0]) * (bbox[3] - bbox[1]);
            let apart = (area / c.towns.len() as f32).sqrt();
            let range = first..dots.vertices.len() as u32;
            dots.groups.push(Group { bbox, min_scale: ROOM / apart, range });
        }
        dots
    }
}

/// Towns to draw, conflict by conflict.
pub fn shown(groups: &[Group], camera: &Camera, size: (f32, f32)) -> Vec<Range<u32>> {
    let [left, top] = camera.to_world((-8.0, -8.0), size);
    let [right, bottom] = camera.to_world((size.0 + 8.0, size.1 + 8.0), size);
    if camera.detail(size) < MIN_ZOOM {
        return vec![];
    }
    let in_view = |b: [f32; 4]| b[0] < right && b[2] > left && b[1] < top && b[3] > bottom;
    let groups = groups.iter().filter(|g| camera.scale >= g.min_scale && in_view(g.bbox));
    groups.map(|g| g.range.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_core::fixtures::tiny_world;
    use atlas_core::model::Town;

    const SIZE: (f32, f32) = (1200.0, 700.0);

    fn at_zoom(zoom: f32) -> Camera {
        let fit = Camera::fit(SIZE, Default::default());
        Camera { center: [0.5, 0.5], scale: fit.scale * zoom, ..fit }
    }

    /// Towns on a grid, `n` by `n`, filling `width`.
    fn world(n: usize, width: f32) -> World {
        let mut w = tiny_world();
        let at = |i: usize| 0.5 + (i as f32 / (n - 1) as f32 - 0.5) * width;
        w.conflicts[0].towns = (0..n * n)
            .map(|i| Town { name: "T".into(), at: [at(i % n), at(i / n)], party: Some(1) })
            .collect();
        w
    }

    #[test]
    fn dots_appear_at_twelve_times_zoom() {
        let dots = Dots::build(&world(3, 0.1), 0);
        assert!(shown(&dots.groups, &at_zoom(11.9), SIZE).is_empty());
        assert_eq!(shown(&dots.groups, &at_zoom(12.1), SIZE), vec![0..9; 1]);
    }

    #[test]
    fn crowded_dots_wait_until_there_is_room() {
        let dots = Dots::build(&world(60, 0.1), 0);
        assert!(shown(&dots.groups, &at_zoom(12.1), SIZE).is_empty());
        let scale = dots.groups[0].min_scale;
        let apart = 0.1 / 59.0 * scale;
        assert!((15.0..20.0).contains(&apart), "{apart} px apart");
    }

    #[test]
    fn dots_out_of_view_are_skipped() {
        let dots = Dots::build(&world(3, 0.1), 0);
        let mut camera = at_zoom(20.0);
        camera.center = [-1.5, 0.0];
        assert!(shown(&dots.groups, &camera, SIZE).is_empty());
    }

    #[test]
    fn colours_follow_the_holder() {
        let mut w = world(2, 0.1);
        w.conflicts[0].parties[1].red_shade = 3;
        for (town, party) in w.conflicts[0].towns.iter_mut().zip([Some(0), Some(1), None, None]) {
            town.party = party;
        }
        let edited = w.conflicts[0].source_edited;
        let styles =
            |now| Dots::build(&w, now).vertices.iter().map(|v| v.style).collect::<Vec<_>>();
        assert_eq!(styles(edited), [GOVERNMENT, 3, CONTESTED, CONTESTED]);
        assert_eq!(styles(edited + 200 * 86_400)[1], 7);
    }
}
