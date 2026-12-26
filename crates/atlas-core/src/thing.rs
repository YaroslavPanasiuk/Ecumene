//! What a game can ask about, and what a click on nature reaches.

use crate::geography::{Feature, FeatureId, Form};
use crate::model::{PlaceId, Pt, World};
use crate::spatial::{Click, REACH_PX, SMALL_PX, distance, outline_distance, segment_distance};

/// Something on the map that can be the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Thing {
    Place(PlaceId),
    Feature(FeatureId),
}

/// How a click is on a feature. The first wins.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Touch {
    /// How far away the marker or line is.
    Near(f32),
    /// How large the area around the point is.
    Inside(f32),
    /// How far away the small area is.
    Beside(f32),
}

/// What a click reaches while features are asked, among those that it may mean. `scale` is in pixels per
/// projected unit.
pub fn click_feature(w: &World, p: Pt, scale: f32, among: impl Fn(FeatureId) -> bool) -> Click {
    if !p[0].is_finite() || !p[1].is_finite() {
        return Click::default();
    }
    let all = w.features.iter().enumerate().map(|(i, f)| (FeatureId(i as u16), f));
    let found = all.filter(|(id, _)| among(*id));
    let found: Vec<(Touch, Thing)> =
        found.filter_map(|(id, f)| Some((touch(f, p, scale)?, Thing::Feature(id)))).collect();
    let first = found.iter().min_by(|a, b| a.0.partial_cmp(&b.0).expect("only finite numbers"));
    Click { on: first.map(|(_, thing)| *thing), reach: found.iter().map(|(_, t)| *t).collect() }
}

fn touch(f: &Feature, p: Pt, scale: f32) -> Option<Touch> {
    let reach = REACH_PX / scale;
    let [left, bottom, right, top] = f.bbox;
    let size = (right - left).max(top - bottom);
    let is_near = p[0] >= left - reach
        && p[0] <= right + reach
        && p[1] >= bottom - reach
        && p[1] <= top + reach;
    match &f.form {
        Form::Point => Some(distance(p, f.label_at)).filter(|d| *d <= reach).map(Touch::Near),
        Form::Line(lods) => {
            let segments = lods[2].iter().filter(|_| is_near).flat_map(|line| line.windows(2));
            let away = segments.map(|s| segment_distance(p, s[0], s[1])).fold(f32::MAX, f32::min);
            (away <= reach).then_some(Touch::Near(away))
        }
        Form::Area(_) | Form::Name => {
            // The box may be only that of the main part, if there is no form.
            if !is_near && matches!(f.form, Form::Area(_)) {
                return None;
            }
            let areas = f.areas(2);
            if areas.iter().any(|polygon| polygon.contains(p)) {
                return Some(Touch::Inside(size));
            }
            if size * scale >= SMALL_PX {
                return None;
            }
            let away = areas.iter().map(|x| outline_distance(x, p)).fold(f32::MAX, f32::min);
            (away <= reach).then_some(Touch::Beside(away))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::playable_world;
    use crate::geography::Group;
    use crate::model::Polygon;

    /// Names of what a click is on and of what it reaches, at 1000 pixels per unit.
    fn click(w: &World, p: Pt, group: Group) -> (Option<String>, Vec<String>) {
        let name = |thing: &Thing| match thing {
            Thing::Feature(id) => w.features[id.index()].name.clone(),
            Thing::Place(id) => panic!("{id:?} is a place"),
        };
        let among = |id: FeatureId| w.features[id.index()].kind.group() == group;
        let click = click_feature(w, p, 1000.0, among);
        (click.on.as_ref().map(name), click.reach.iter().map(name).collect())
    }

    #[test]
    fn rivers_and_markers_are_reached_from_14_pixels() {
        let w = playable_world();
        let on = |p, group| click(&w, p, group).0;
        assert_eq!(on([0.45, 0.1139], Group::Rivers).as_deref(), Some("Long River"));
        assert_eq!(on([0.45, 0.1141], Group::Rivers), None);
        assert_eq!(on([0.9139, 0.9], Group::Peaks).as_deref(), Some("Mount High"));
        assert_eq!(on([0.9141, 0.9], Group::Peaks), None);
        assert_eq!(on([0.9, 0.9], Group::Rivers), None, "another group");
    }

    #[test]
    fn large_areas_count_only_inside_and_small_ones_also_nearby() {
        let mut w = playable_world();
        let on = |w: &World, p| click(w, p, Group::Lakes).0;
        assert_eq!(on(&w, [0.75, 0.75]).as_deref(), Some("Lake Blue"));
        assert_eq!(on(&w, [0.805, 0.75]), None);
        let small = vec![Polygon { rings: vec![crate::fixtures::square(0.7, 0.7, 0.72, 0.72)] }];
        w.features[0].form = Form::Area([small.clone(), small.clone(), small]);
        w.features[0].bbox = [0.7, 0.7, 0.72, 0.72];
        assert_eq!(on(&w, [0.733, 0.71]).as_deref(), Some("Lake Blue"));
        assert_eq!(on(&w, [0.735, 0.71]), None);
    }

    #[test]
    fn the_smallest_of_overlapping_areas_was_clicked() {
        let w = playable_world();
        let both = ["Great Range", "Little Range"].map(String::from).to_vec();
        let hit = click(&w, [0.25, 0.75], Group::Ranges);
        assert_eq!(hit, (Some("Little Range".into()), both));
        let hit = click(&w, [0.15, 0.65], Group::Ranges);
        assert_eq!(hit, (Some("Great Range".into()), vec!["Great Range".into()]));
    }

    #[test]
    fn nothing_is_reached_beside_the_globe() {
        let w = playable_world();
        assert_eq!(click_feature(&w, [f32::NAN, 0.0], 1000.0, |_| true), Click::default());
    }
}
