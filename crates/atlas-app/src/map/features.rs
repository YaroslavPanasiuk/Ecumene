//! Names and markers of geographical features.

use std::collections::HashMap;

use atlas_core::game::Mark;
use atlas_core::geography::{Fact, Feature, FeatureId, Form, Kind, Layer, MAX_RANK};
use atlas_core::model::World;
use atlas_core::thing::Thing;
use gtk::{gdk, gsk, pango, prelude::*};

use super::Look;
use super::colors::Rgb;
use super::labels::{LabelCand, Rect, overlap};
use super::render::{Scene, dot, text_layout};
use crate::hover::fact;
use crate::layers::Layers;

/// Half the size of a marker with its outline.
const MARKER: f32 = 5.0;
/// From the middle of a marker to its name.
const GAP: f32 = 7.0;

/// The text of each feature that has been named, laid out once.
pub type Layouts = HashMap<FeatureId, pango::Layout>;

pub struct Name {
    pub id: FeatureId,
    pub cand: LabelCand,
    pub layout: pango::Layout,
    pub ink: gdk::RGBA,
}

/// Draws the markers in view, and returns every name that could be shown.
pub fn draw_markers(scene: &Scene, cached: &mut Layouts, snapshot: &gtk::Snapshot) -> Vec<Name> {
    let world = &scene.atlas.world;
    let zoom = scene.camera.detail(scene.size);
    let feature = |id: FeatureId| &world.features[id.index()];
    let on_screen = |id: FeatureId| scene.camera.to_screen(feature(id).label_at, scene.size);
    let ids = candidates(world, &scene.layers, zoom, scene.spotlight);
    let (points, others): (Vec<_>, Vec<_>) =
        ids.into_iter().partition(|id| matches!(feature(*id).form, Form::Point));

    let mut layout = |id: FeatureId| {
        let layout = cached.entry(id).or_insert_with(|| layout(scene.widget, feature(id)));
        let (w, h) = layout.pixel_size();
        (layout.clone(), (w as f32 + 4.0, h as f32))
    };
    let name = |id: FeatureId, places: Vec<Rect>, layout: pango::Layout| {
        let bright = scene.spotlight == Some(id);
        let kind = feature(id).kind;
        let ink = match kind.layer() {
            _ if bright => scene.theme.accent.alpha(1.0),
            Layer::Seas | Layer::Lakes | Layer::Rivers => scene.theme.river.alpha(1.0),
            _ if matches!(feature(id).form, Form::Point) => scene.theme.text.alpha(1.0),
            _ => scene.theme.text.alpha(0.75),
        };
        let priority = priority(feature(id).rank, bright);
        Name { id, cand: LabelCand { places, priority }, layout, ink }
    };

    let mut names = Vec::new();
    let (width, height) = scene.size;
    let points: Vec<FeatureId> = points
        .into_iter()
        .filter(|id| {
            let (x, y) = on_screen(*id);
            x > -MARKER && y > -MARKER && x < width + MARKER && y < height + MARKER
        })
        .collect();
    // The spotlight comes before every rank.
    let rank = |id: FeatureId| (scene.spotlight != Some(id)).then_some(feature(id).rank);
    let markers: Vec<_> = points.iter().map(|id| (on_screen(*id), rank(*id))).collect();
    let kept = keep_markers(&markers);
    let places = |kept: &[usize]| kept.iter().map(|k| markers[*k].0).collect::<Vec<_>>();
    for (n, &i) in kept.iter().enumerate() {
        let (id, at) = (points[i], markers[i].0);
        let bright = scene.spotlight == Some(id);
        let ink = if bright { scene.theme.accent } else { scene.theme.text };
        marker(scene, snapshot, feature(id).kind, at, ink);
        let (greater, lesser) = (places(&kept[..n]), places(&kept[n + 1..]));
        let (layout, size) = layout(id);
        names.push(name(id, beside_marker(at, size, &greater, &lesser), layout));
    }
    // After those with markers, which have fewer places to go.
    for id in others {
        let (x, y) = on_screen(id);
        let (layout, (w, h)) = layout(id);
        let rect = [x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0];
        names.push(name(id, vec![rect], layout));
    }
    names
}

/// The features with a marker that a game shows. Those that matter most come last, over the others.
fn game_markers(world: &World, look: &Look) -> Vec<FeatureId> {
    let ids = (0..world.features.len()).map(|i| FeatureId(i as u16)).zip(&world.features);
    let points = ids.filter(|(id, f)| matches!(f.form, Form::Point) && look.shows(*id, f));
    let mut ids: Vec<FeatureId> = points.map(|(id, _)| id).collect();
    ids.sort_by_key(|id| match look.mark(Thing::Feature(*id)) {
        Mark::Outside | Mark::Found => 0,
        Mark::Open => 1,
        Mark::Right | Mark::Wrong | Mark::Answer => 2,
    });
    ids
}

/// Draws the markers of a game, without names. `bright` has a ring around it.
pub fn draw_game_markers(
    scene: &Scene,
    look: &Look,
    bright: Option<FeatureId>,
    snapshot: &gtk::Snapshot,
) {
    let world = &scene.atlas.world;
    let (width, height) = scene.size;
    for id in game_markers(world, look) {
        let f = &world.features[id.index()];
        let (x, y) = scene.camera.to_screen(f.label_at, scene.size);
        if x < -MARKER || y < -MARKER || x > width + MARKER || y > height + MARKER {
            continue;
        }
        if bright == Some(id) {
            dot(snapshot, (x, y), MARKER + 4.0, scene.theme.accent.alpha(1.0));
            dot(snapshot, (x, y), MARKER + 1.5, scene.theme.border.alpha(1.0));
        }
        let ink =
            scene.theme.feature_mark(look.mark(Thing::Feature(id))).unwrap_or(scene.theme.text);
        marker(scene, snapshot, f.kind, (x, y), ink);
    }
}

/// The features that may be named at a zoom, the greatest first.
fn candidates(
    world: &World,
    layers: &Layers,
    zoom: f32,
    spotlight: Option<FeatureId>,
) -> Vec<FeatureId> {
    let ids = (0..world.features.len()).map(|i| FeatureId(i as u16));
    let mut found: Vec<(FeatureId, &Feature)> = ids
        .zip(&world.features)
        .filter(|(id, f)| spotlight == Some(*id) || !f.name.is_empty() && layers.shows(f, zoom))
        .collect();
    let size = |f: &Feature| (f.bbox[2] - f.bbox[0]) * (f.bbox[3] - f.bbox[1]);
    found.sort_by(|(_, a), (_, b)| a.rank.cmp(&b.rank).then(size(b).total_cmp(&size(a))));
    found.into_iter().map(|(id, _)| id).collect()
}

/// Names of subdivisions have the priorities below this one.
const UNITS: u32 = 10_000;

/// The priority of a subdivision's name by its width on the screen.
pub fn unit_priority(width: f32) -> u32 {
    (width as u32).min(UNITS - 1)
}

fn priority(rank: u8, spotlight: bool) -> u32 {
    if spotlight { u32::MAX } else { UNITS + u32::from(MAX_RANK.saturating_sub(rank)) }
}

/// The priority of a country's name by the width of the country on the screen.
pub fn country_priority(width: f32) -> u32 {
    // Above every feature, and below the spotlight.
    ((width * 10.0) as u32).saturating_add(UNITS + u32::from(MAX_RANK) + 1).min(u32::MAX - 1)
}

/// The markers that are not covered by one with a lower rank.
fn keep_markers<R: Ord + Copy>(markers: &[((f32, f32), R)]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..markers.len()).collect();
    order.sort_by_key(|i| markers[*i].1);
    let mut kept: Vec<usize> = Vec::new();
    for i in order {
        let own = around(markers[i].0);
        if kept.iter().all(|k| !overlap(&own, &around(markers[*k].0))) {
            kept.push(i);
        }
    }
    kept
}

fn around((x, y): (f32, f32)) -> Rect {
    [x - MARKER, y - MARKER, x + MARKER, y + MARKER]
}

/// Places for a name to the right and left of its marker, the best first. They keep clear of the
/// greater markers, and of the lesser ones if possible.
fn beside_marker(
    (x, y): (f32, f32),
    (w, h): (f32, f32),
    greater: &[(f32, f32)],
    lesser: &[(f32, f32)],
) -> Vec<Rect> {
    let clear = |rect: &Rect, of: &[(f32, f32)]| of.iter().all(|at| !overlap(rect, &around(*at)));
    let sides = [x + GAP, x - GAP - w].map(|left| [left, y - h / 2.0, left + w, y + h / 2.0]);
    let mut free: Vec<Rect> = sides.into_iter().filter(|rect| clear(rect, greater)).collect();
    free.sort_by_key(|rect| !clear(rect, lesser));
    free
}

fn layout(widget: &gtk::Widget, feature: &Feature) -> pango::Layout {
    let attrs = pango::AttrList::new();
    attrs.insert(pango::AttrFloat::new_scale(0.85));
    let mut text = feature.name.clone();
    match feature.fact {
        Some(height @ Fact::HeightM(_)) => text = format!("{text}\n{}", fact(height)),
        _ if matches!(feature.form, Form::Point) => {}
        _ => attrs.insert(pango::AttrInt::new_style(pango::Style::Italic)),
    }
    text_layout(widget, &text, &attrs)
}

/// A triangle for a peak and a diamond for any other point.
fn marker(scene: &Scene, snapshot: &gtk::Snapshot, kind: Kind, at: (f32, f32), ink: Rgb) {
    let corners: &[(f32, f32)] = match kind {
        Kind::Peak => &[(0.0, -4.5), (4.5, 3.5), (-4.5, 3.5)],
        _ => &[(0.0, -4.0), (4.0, 0.0), (0.0, 4.0), (-4.0, 0.0)],
    };
    let path = gsk::PathBuilder::new();
    for (i, (x, y)) in corners.iter().enumerate() {
        let (x, y) = (at.0 + x, at.1 + y);
        if i == 0 { path.move_to(x, y) } else { path.line_to(x, y) }
    }
    path.close();
    let path = path.to_path();
    snapshot.append_stroke(&path, &gsk::Stroke::new(2.0), &scene.theme.border.alpha(1.0));
    snapshot.append_fill(&path, gsk::FillRule::Winding, &ink.alpha(1.0));
}

#[cfg(test)]
mod tests {
    use atlas_core::fixtures::{playable_world, tiny_world};
    use atlas_core::geography::Group;
    use atlas_core::geography::{FeatureId, Layer, MAX_RANK};

    use super::*;

    fn all() -> Layers {
        Layers { geography: [true; 5], ..Layers::default() }
    }

    #[test]
    fn only_named_features_of_chosen_layers_are_candidates() {
        let mut world = tiny_world();
        assert_eq!(candidates(&world, &Layers::default(), 400.0, None), []);
        let ids = candidates(&world, &all(), 400.0, None);
        assert_eq!(ids, [2, 0, 3].map(FeatureId), "the pond has no name");
        let mut layers = all();
        layers.geography[Layer::Rivers as usize] = false;
        assert_eq!(candidates(&world, &layers, 400.0, None), [0, 3].map(FeatureId));
        world.features[3].rank = 3;
        assert_eq!(candidates(&world, &all(), 4.0, None), [2, 0].map(FeatureId));
    }

    #[test]
    fn markers_of_a_game_are_all_drawn_and_the_important_ones_last() {
        let mut w = playable_world();
        let peak = w.features[3].clone();
        w.features = vec![peak; 4];
        w.features[1].rank = MAX_RANK;
        let features = vec![Mark::Answer, Mark::Open, Mark::Found, Mark::Outside];
        let look = Look { features, group: Some(Group::Peaks), ..Look::default() };
        assert_eq!(game_markers(&w, &look), [2, 1, 0].map(FeatureId), "though all are in one spot");
        let look = Look { group: None, ..look };
        assert_eq!(game_markers(&w, &look), [FeatureId(0)]);
    }

    #[test]
    fn the_spotlight_is_always_a_candidate() {
        let mut world = tiny_world();
        world.features[3].rank = MAX_RANK;
        let peak = FeatureId(3);
        assert_eq!(candidates(&world, &Layers::default(), 1.0, Some(peak)), [peak]);
        assert_eq!(candidates(&world, &all(), 400.0, Some(peak)).len(), 3, "not twice");
    }

    #[test]
    fn countries_come_first_then_the_greatest() {
        let ranks: Vec<u32> = (0..=MAX_RANK).map(|rank| priority(rank, false)).collect();
        assert!(ranks.is_sorted_by(|a, b| a > b), "{ranks:?}");
        assert!(country_priority(0.0) > ranks[0]);
        assert!(country_priority(300.0) > country_priority(200.0));
        assert!(priority(MAX_RANK, true) > country_priority(1e6));
    }

    #[test]
    fn names_of_units_give_way() {
        assert!(unit_priority(1e6) < priority(MAX_RANK, false));
        assert!(unit_priority(1e6) < country_priority(0.0));
        assert!(unit_priority(300.0) > unit_priority(200.0));
    }

    #[test]
    fn overlapping_markers_leave_the_greater_one() {
        let at = |x: f32, rank| ((x, 0.0), rank);
        assert_eq!(keep_markers(&[at(0.0, 3), at(4.0, 1), at(40.0, 6)]), [1, 2]);
        assert_eq!(keep_markers(&[at(0.0, 1), at(4.0, 1)]), [0], "the first of equals");
    }

    #[test]
    fn a_name_goes_to_the_side_without_a_marker() {
        let name = |greater: &[(f32, f32)], lesser: &[(f32, f32)]| {
            beside_marker((50.0, 50.0), (30.0, 10.0), greater, lesser)
        };
        let (right, left) = ([57.0, 45.0, 87.0, 55.0], [13.0, 45.0, 43.0, 55.0]);
        let (on_right, on_left) = ((70.0, 50.0), (30.0, 50.0));
        assert_eq!(name(&[], &[]), [right, left]);
        assert_eq!(name(&[on_right], &[]), [left]);
        assert_eq!(name(&[], &[on_right]), [left, right], "rather not over the lesser one");
        assert!(name(&[on_right, on_left], &[]).is_empty());
    }

    #[test]
    fn the_larger_of_equals_is_named_first() {
        let mut world = tiny_world();
        world.features[0].bbox = [0.0, 0.0, 1.0, 1.0];
        world.features[2].bbox = [0.0, 0.0, 2.0, 2.0];
        world.features[0].rank = 1;
        world.features[2].rank = 1;
        world.features[3].rank = 0;
        let ids = candidates(&world, &all(), 400.0, None);
        assert_eq!(ids, [3, 2, 0].map(FeatureId));
    }
}
