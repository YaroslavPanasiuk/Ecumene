//! Draws dots and labels over the map.

use std::cell::RefCell;
use std::collections::HashMap;

use atlas_core::model::{Place, PlaceId, Shape};
use atlas_core::spatial::{DOT_THRESHOLD_PX, Hit};
use gtk::{graphene, gsk, pango, prelude::*};

use super::camera::Camera;
use super::colors;
use super::labels::{LabelCand, place_labels};
use crate::store::Atlas;

const DOT_RADIUS: f32 = 3.0;

/// Label text, laid out once.
#[derive(Default)]
pub struct Cache {
    labels: RefCell<HashMap<PlaceId, pango::Layout>>,
}

impl Cache {
    pub fn clear(&self) {
        self.labels.borrow_mut().clear();
    }
}

pub struct Scene<'a> {
    pub atlas: &'a Atlas,
    pub camera: Camera,
    pub size: (f32, f32),
    pub dark: bool,
    pub accent: gtk::gdk::RGBA,
    pub selected: Option<Hit>,
    pub widget: &'a gtk::Widget,
}

pub fn draw(scene: &Scene, cache: &Cache, snapshot: &gtk::Snapshot) {
    let Scene { atlas, camera, size, dark, .. } = *scene;
    let world = &atlas.world;
    let shown: Vec<&Place> =
        world.places.iter().filter(|p| in_view(&p.shape, &camera, size)).collect();
    let slop = DOT_THRESHOLD_PX / camera.scale;
    let is_dot = |p: &Place| atlas.index.is_dot(p.id, slop);

    snapshot.push_clip(&graphene::Rect::new(0.0, 0.0, size.0, size.1));
    let disputes = world.disputes.iter().filter(|d| atlas.index.is_dispute_dot(d, slop));
    for d in disputes.filter(|d| in_view(&d.shape, &camera, size)) {
        let at = camera.to_screen(d.shape.label_at, size);
        if matches!(scene.selected, Some(Hit::Dispute { id, .. }) if id == d.id) {
            dot(snapshot, at, DOT_RADIUS + 2.5, scene.accent);
        }
        // A grey ring, where places have a filled dot.
        dot(snapshot, at, DOT_RADIUS + 0.8, colors::disputed(dark).alpha(1.0));
        dot(snapshot, at, DOT_RADIUS - 0.8, colors::border(dark).alpha(1.0));
    }
    for p in shown.iter().filter(|p| is_dot(p)) {
        let at = camera.to_screen(p.shape.label_at, size);
        if Some(Hit::Place(p.id)) == scene.selected {
            dot(snapshot, at, DOT_RADIUS + 2.5, scene.accent);
        }
        dot(snapshot, at, DOT_RADIUS + 0.8, colors::border(dark).alpha(1.0));
        dot(snapshot, at, DOT_RADIUS, colors::text(dark).alpha(0.55));
    }
    draw_labels(scene, cache, &shown, &is_dot, snapshot);
    snapshot.pop();
}

fn in_view(shape: &Shape, camera: &Camera, size: (f32, f32)) -> bool {
    let (left, top) = camera.to_screen([shape.bbox[0], shape.bbox[3]], size);
    let (right, bottom) = camera.to_screen([shape.bbox[2], shape.bbox[1]], size);
    right > -8.0 && bottom > -8.0 && left < size.0 + 8.0 && top < size.1 + 8.0
}

fn draw_labels(
    scene: &Scene,
    cache: &Cache,
    shown: &[&Place],
    is_dot: &dyn Fn(&Place) -> bool,
    snapshot: &gtk::Snapshot,
) {
    let mut layouts = cache.labels.borrow_mut();
    let mut found = Vec::new();
    for p in shown {
        let width = {
            let b = p.shape.main_part();
            (b[2] - b[0]) * scene.camera.scale
        };
        let dot = is_dot(p);
        // Dots get a name once there is room to spare around them.
        if dot && scene.camera.scale < 1600.0 {
            continue;
        }
        let layout = layouts.entry(p.id).or_insert_with(|| {
            let layout = scene.widget.create_pango_layout(Some(&p.name));
            let attrs = pango::AttrList::new();
            attrs.insert(pango::AttrFloat::new_scale(0.92));
            layout.set_attributes(Some(&attrs));
            layout
        });
        let (w, h) = layout.pixel_size();
        let (w, h) = (w as f32, h as f32);
        if !dot && width < w * 0.85 {
            continue;
        }
        let (x, y) = scene.camera.to_screen(p.shape.label_at, scene.size);
        let (left, top) = if dot { (x + 7.0, y - h / 2.0) } else { (x - w / 2.0, y - h / 2.0) };
        let cand = LabelCand {
            rect: [left - 2.0, top, left + w + 2.0, top + h],
            priority: (width * 10.0) as u32,
        };
        found.push((cand, layout.clone()));
    }
    let (cands, layouts): (Vec<_>, Vec<_>) = found.into_iter().unzip();
    for i in place_labels(&cands, scene.size) {
        let [left, top, ..] = cands[i].rect;
        let text = |dx: f32, dy: f32, color: gtk::gdk::RGBA| {
            snapshot.save();
            snapshot.translate(&graphene::Point::new(left + 2.0 + dx, top + dy));
            snapshot.append_layout(&layouts[i], &color);
            snapshot.restore();
        };
        for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
            text(dx, dy, colors::halo(scene.dark).alpha(0.45));
        }
        text(0.0, 0.0, colors::text(scene.dark).alpha(1.0));
    }
}

fn dot(snapshot: &gtk::Snapshot, at: (f32, f32), radius: f32, color: gtk::gdk::RGBA) {
    let bounds = graphene::Rect::new(at.0 - radius, at.1 - radius, radius * 2.0, radius * 2.0);
    snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(bounds, radius));
    snapshot.append_color(&color, &bounds);
    snapshot.pop();
}
