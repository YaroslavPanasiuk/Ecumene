//! Draws dots and labels over the map.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use atlas_core::game::Mark;
use atlas_core::geography::{FeatureId, Form};
use atlas_core::model::{Place, PlaceId, Shape};
use atlas_core::progress::Level;
use atlas_core::spatial::{DOT_THRESHOLD_PX, Hit};
use atlas_core::thing::Thing;
use gtk::cairo::{FontOptions, HintMetrics};
use gtk::glib::translate::{ToGlibPtr, from_glib_none};
use gtk::{graphene, gsk, pango, prelude::*};

use super::camera::Camera;
use super::features;
use super::labels::{LabelCand, Rect, beside, clear_of, place_labels};
use super::units::{Country, UnitId};
use super::{Look, colors};
use crate::layers::Layers;
use crate::store::Atlas;

const DOT_RADIUS: f32 = 3.0;
const STAR_RADIUS: f32 = 7.0;

/// Label text, laid out once.
#[derive(Default)]
pub struct Cache {
    labels: RefCell<HashMap<PlaceId, pango::Layout>>,
    /// Of the place that was selected last.
    capital: RefCell<Option<(PlaceId, pango::Layout)>>,
    units: RefCell<HashMap<UnitId, pango::Layout>>,
    features: RefCell<features::Layouts>,
    /// The features that are named on the screen now, and where.
    named: RefCell<Vec<(FeatureId, Rect)>>,
}

impl Cache {
    pub fn clear(&self) {
        self.labels.borrow_mut().clear();
        self.capital.take();
        self.units.take();
        self.features.take();
        self.named.take();
    }

    /// The feature whose name is at a point on the screen.
    pub fn named_at(&self, (x, y): (f32, f32)) -> Option<FeatureId> {
        let inside = |r: &Rect| x >= r[0] && x <= r[2] && y >= r[1] && y <= r[3];
        self.named.borrow().iter().find(|(_, rect)| inside(rect)).map(|(id, _)| *id)
    }
}

pub struct Scene<'a> {
    pub atlas: &'a Atlas,
    pub camera: Camera,
    pub size: (f32, f32),
    pub theme: colors::Theme,
    pub selected: Option<Hit>,
    /// How a game shows the map, if one is on.
    pub look: Option<&'a Look>,
    /// How well the player knows each place, if the map shows that.
    pub progress: Option<&'a [Option<Level>]>,
    /// A feature that has the accent colour around it in a game.
    pub bright: Option<FeatureId>,
    pub layers: Layers,
    /// A feature to show whatever the layers are.
    pub spotlight: Option<FeatureId>,
    /// The countries that show their subdivisions.
    pub units: &'a [(PlaceId, Arc<Country>)],
    /// Whether each country of a world of units shows them.
    pub open: &'a [bool],
    pub widget: &'a gtk::Widget,
}

/// Tells whether names of features have moved, appeared or gone since the last time.
pub fn draw(scene: &Scene, cache: &Cache, snapshot: &gtk::Snapshot) -> bool {
    let Scene { atlas, camera, size, theme, .. } = *scene;
    let world = &atlas.world;
    let is_open = |id: PlaceId| scene.open.get(id.index()).copied().unwrap_or(false);
    let parts = world.parts.as_ref();
    let takes_part = |p: &Place| parts.is_none_or(|parts| is_open(parts.home[p.id.index()]));
    let places = world.places.iter().filter(|p| takes_part(p));
    let shown: Vec<&Place> = places.filter(|p| in_view(&p.shape, &camera, size)).collect();
    let slop = DOT_THRESHOLD_PX / camera.scale;
    let is_dot = |p: &Place| atlas.index.is_dot(p.id, slop);

    snapshot.push_clip(&graphene::Rect::new(0.0, 0.0, size.0, size.1));
    let disputes =
        if scene.look.is_none() && scene.layers.areas.disputes { &world.disputes[..] } else { &[] };
    let disputes = disputes.iter().filter(|d| atlas.index.is_dispute_dot(d, slop));
    for d in disputes.filter(|d| in_view(&d.shape, &camera, size)) {
        let at = camera.to_screen(d.shape.label_at, size);
        if matches!(scene.selected, Some(Hit::Dispute { id, .. }) if id == d.id) {
            dot(snapshot, at, DOT_RADIUS + 2.5, theme.accent.alpha(1.0));
        }
        // A grey ring, where places have a filled dot.
        dot(snapshot, at, DOT_RADIUS + 0.8, colors::disputed(theme.dark).alpha(1.0));
        dot(snapshot, at, DOT_RADIUS - 0.8, theme.border.alpha(1.0));
    }
    if let Some(parts) = parts {
        let index = atlas.with_coasts().1;
        let closed = parts.countries.places.iter().filter(|p| !is_open(p.id));
        for p in closed.filter(|p| index.is_dot(p.id, slop) && in_view(&p.shape, &camera, size)) {
            let at = camera.to_screen(p.shape.label_at, size);
            // The marks of its units would tell what is found there.
            let color = theme.fills[p.color as usize % 6];
            dot(snapshot, at, DOT_RADIUS + 0.8, theme.coast(color).alpha(1.0));
            dot(snapshot, at, DOT_RADIUS, color.alpha(1.0));
        }
    }
    for p in shown.iter().filter(|p| is_dot(p)) {
        let at = camera.to_screen(p.shape.label_at, size);
        if Some(Hit::Place(p.id)) == scene.selected {
            dot(snapshot, at, DOT_RADIUS + 2.5, theme.accent.alpha(1.0));
        }
        let levels = scene.progress.filter(|_| scene.look.is_none());
        let shade = levels.map(|l| theme.progress(l.get(p.id.index()).copied().flatten()));
        // A pale dot would be lost on the sea without a strong ring.
        let ring = shade.map_or(theme.border, |color| theme.coast(color));
        dot(snapshot, at, DOT_RADIUS + 0.8, ring.alpha(1.0));
        let color = match scene.look {
            // Darker than usual, to tell them from the grey ones that are found.
            Some(look) => {
                theme.mark(look.mark(Thing::Place(p.id))).unwrap_or(theme.text).alpha(1.0)
            }
            None => shade.map_or(theme.text.alpha(0.55), |color| color.alpha(1.0)),
        };
        dot(snapshot, at, DOT_RADIUS, color);
    }
    if let Some(look) = scene.look {
        features::draw_game_markers(scene, look, scene.bright, snapshot);
        name_ending(scene, look, &is_dot, snapshot);
        snapshot.pop();
        return !cache.named.take().is_empty();
    }
    let capital = capital(scene).filter(|(p, _)| !is_dot(p));
    if let Some((_, at)) = capital {
        star(snapshot, at, &theme);
    }
    let named = draw_labels(scene, cache, &shown, &is_dot, capital, snapshot);
    snapshot.pop();
    let before = cache.named.replace(named);
    before != *cache.named.borrow()
}

/// The selected place, and where on the screen its capital is.
fn capital<'a>(scene: &Scene<'a>) -> Option<(&'a Place, (f32, f32))> {
    let Some(Hit::Place(id)) = scene.selected else { return None };
    let place = scene.atlas.world.places.get(id.index())?;
    Some((place, scene.camera.to_screen(place.capital_at?, scene.size)))
}

pub(super) fn in_view(shape: &Shape, camera: &Camera, size: (f32, f32)) -> bool {
    let (left, top) = camera.to_screen([shape.bbox[0], shape.bbox[3]], size);
    let (right, bottom) = camera.to_screen([shape.bbox[2], shape.bbox[1]], size);
    right > -8.0 && bottom > -8.0 && left < size.0 + 8.0 && top < size.1 + 8.0
}

/// Names what ended the game and what was asked for, and nothing else.
fn name_ending(
    scene: &Scene,
    look: &Look,
    is_dot: &dyn Fn(&Place) -> bool,
    snapshot: &gtk::Snapshot,
) {
    let world = &scene.atlas.world;
    let find = |marks: &[Mark], mark| marks.iter().position(|m| *m == mark);
    let mut first: Option<Rect> = None;
    for mark in [Mark::Answer, Mark::Wrong] {
        // The name, where it goes, and whether that is a dot or marker.
        let (text, at, is_beside) = if let Some(i) = find(&look.marks, mark) {
            let p = &world.places[i];
            (&p.name, p.shape.label_at, is_dot(p))
        } else if let Some(i) = find(&look.features, mark) {
            let f = &world.features[i];
            (&f.name, f.label_at, matches!(f.form, Form::Point))
        } else {
            continue;
        };
        let layout = layout(scene.widget, text, 0.92);
        let (w, h) = layout.pixel_size();
        let (w, h) = (w as f32 + 4.0, h as f32);
        let (x, y) = scene.camera.to_screen(at, scene.size);
        let left = if is_beside { x + 7.0 } else { x - w / 2.0 };
        let top = y - h / 2.0;
        let rect = [left, top, left + w, top + h];
        let rect = first.map_or(rect, |first| clear_of(rect, first));
        first = Some(rect);
        label(snapshot, &layout, rect, &scene.theme, scene.theme.text.alpha(1.0));
    }
}

fn draw_labels(
    scene: &Scene,
    cache: &Cache,
    shown: &[&Place],
    is_dot: &dyn Fn(&Place) -> bool,
    capital: Option<(&Place, (f32, f32))>,
    snapshot: &gtk::Snapshot,
) -> Vec<(FeatureId, Rect)> {
    let mut layouts = cache.labels.borrow_mut();
    let star = capital.map(|(p, (x, y))| {
        let r = STAR_RADIUS + 1.0;
        (p.id, [x - r, y - r, x + r, y + r])
    });
    let mut own_name: Option<Rect> = None;
    let names = features::draw_markers(scene, &mut cache.features.borrow_mut(), snapshot);
    // They stay first, so a label with the number of one of these belongs to it.
    let ids: Vec<FeatureId> = names.iter().map(|name| name.id).collect();
    let mut found: Vec<_> =
        names.into_iter().map(|name| (name.cand, Some((name.layout, name.ink)))).collect();
    let ink = scene.theme.text.alpha(1.0);
    for p in shown {
        if !scene.layers.names && scene.selected != Some(Hit::Place(p.id)) {
            continue;
        }
        let width = {
            let b = p.shape.main_part();
            (b[2] - b[0]) * scene.camera.scale
        };
        let dot = is_dot(p);
        // Dots get a name once there is room to spare around them.
        if dot && scene.camera.scale < 1600.0 {
            continue;
        }
        let layout = layouts.entry(p.id).or_insert_with(|| layout(scene.widget, &p.name, 0.92));
        let (w, h) = layout.pixel_size();
        let (w, h) = (w as f32, h as f32);
        if !dot && width < w * 0.85 {
            continue;
        }
        let (x, y) = scene.camera.to_screen(p.shape.label_at, scene.size);
        let (left, top) = if dot { (x + 7.0, y - h / 2.0) } else { (x - w / 2.0, y - h / 2.0) };
        let mut rect = [left - 2.0, top, left + w + 2.0, top + h];
        if let Some((_, star)) = star.filter(|(id, _)| *id == p.id) {
            rect = clear_of(rect, star);
            own_name = Some(rect);
        }
        let cand = LabelCand::new(rect, features::country_priority(width));
        found.push((cand, Some((layout.clone(), ink))));
    }
    found.extend(unit_names(scene, &mut cache.units.borrow_mut()));
    if let (Some((p, _)), Some((_, star))) = (capital, star) {
        // Other names make way for the star and the capital's name.
        found.push((LabelCand::new(star, u32::MAX), None));
        let mut cached = cache.capital.borrow_mut();
        if cached.as_ref().is_none_or(|(id, _)| *id != p.id) {
            let name = p.facts.capital.as_deref().unwrap_or_default();
            *cached = Some((p.id, layout(scene.widget, name, 0.85)));
        }
        if let Some((_, layout)) = &*cached {
            let (w, h) = layout.pixel_size();
            if let Some(rect) = beside(star, (w as f32 + 4.0, h as f32), own_name, scene.size) {
                found.push((LabelCand::new(rect, u32::MAX), Some((layout.clone(), ink))));
            }
        }
    }
    let (cands, layouts): (Vec<_>, Vec<_>) = found.into_iter().unzip();
    let mut named = Vec::new();
    for (i, rect) in place_labels(&cands, scene.size) {
        let Some((layout, ink)) = &layouts[i] else { continue };
        label(snapshot, layout, rect, &scene.theme, *ink);
        named.extend(ids.get(i).map(|id| (*id, rect)));
    }
    named
}

/// The names of subdivisions that fit into them.
fn unit_names(
    scene: &Scene,
    layouts: &mut HashMap<UnitId, pango::Layout>,
) -> Vec<(LabelCand, Option<(pango::Layout, gtk::gdk::RGBA)>)> {
    /// No letter is narrower on average, in pixels. Saves measuring names that cannot fit.
    const NARROWEST: f32 = 3.0;
    let Scene { camera, size, .. } = *scene;
    let ink = scene.theme.text.alpha(0.75);
    layouts.retain(|id, _| scene.units.iter().any(|(place, _)| *place == id.place));
    let mut found = Vec::new();
    for (place, country) in scene.units {
        for (unit, i) in country.units.units.iter().zip(0..) {
            let fits = |width: f32, name: f32| width >= name * 0.85;
            let whole = (unit.shape.bbox[2] - unit.shape.bbox[0]) * camera.scale;
            let least = unit.name.chars().count() as f32 * NARROWEST;
            if !fits(whole, least) || !in_view(&unit.shape, &camera, size) {
                continue;
            }
            let id = UnitId { place: *place, unit: i };
            let layout = layouts.entry(id).or_insert_with(|| layout(scene.widget, &unit.name, 0.8));
            let (w, h) = layout.pixel_size();
            let (w, h) = (w as f32, h as f32);
            let part = unit.shape.main_part();
            let width = (part[2] - part[0]) * camera.scale;
            if !fits(width, w) {
                continue;
            }
            let (x, y) = camera.to_screen(unit.shape.label_at, size);
            let rect = [x - w / 2.0 - 2.0, y - h / 2.0, x + w / 2.0 + 2.0, y + h / 2.0];
            let cand = LabelCand::new(rect, features::unit_priority(width));
            found.push((cand, Some((layout.clone(), ink))));
        }
    }
    found
}

/// Text with an outline that keeps it readable on any land.
fn label(
    snapshot: &gtk::Snapshot,
    layout: &pango::Layout,
    rect: Rect,
    theme: &colors::Theme,
    ink: gtk::gdk::RGBA,
) {
    let [left, top, ..] = rect;
    let text = |dx: f32, dy: f32, color: gtk::gdk::RGBA| {
        snapshot.save();
        snapshot.translate(&graphene::Point::new(left + 2.0 + dx, top + dy));
        snapshot.append_layout(layout, &color);
        snapshot.restore();
    };
    for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
        text(dx, dy, theme.border.alpha(0.45));
    }
    text(0.0, 0.0, ink);
}

fn layout(widget: &gtk::Widget, text: &str, scale: f64) -> pango::Layout {
    let attrs = pango::AttrList::new();
    attrs.insert(pango::AttrFloat::new_scale(scale));
    text_layout(widget, text, &attrs)
}

/// Text that is drawn whole. GTK cuts each letter to its measured size, and unless that is rounded to whole
/// pixels like the letter itself, the tops of letters are lost in some font sizes.
pub(super) fn text_layout(
    widget: &gtk::Widget,
    text: &str,
    attrs: &pango::AttrList,
) -> pango::Layout {
    let context = widget.create_pango_context();
    // SAFETY: the context is valid, and its options are copied.
    let options: Option<FontOptions> = unsafe {
        let context = context.to_glib_none().0;
        from_glib_none(pangocairo::ffi::pango_cairo_context_get_font_options(context))
    };
    if let Some(mut options) = options.or_else(|| FontOptions::new().ok()) {
        options.set_hint_metrics(HintMetrics::On);
        pangocairo::functions::context_set_font_options(&context, Some(&options));
    }
    let layout = pango::Layout::new(&context);
    layout.set_text(text);
    layout.set_attributes(Some(attrs));
    layout
}

/// A five-pointed star with an outline that sets it off from the land.
fn star(snapshot: &gtk::Snapshot, at: (f32, f32), theme: &colors::Theme) {
    let path = gsk::PathBuilder::new();
    for i in 0..10 {
        let radius = if i % 2 == 0 { STAR_RADIUS } else { STAR_RADIUS * 0.45 };
        let (sin, cos) = (i as f32 * std::f32::consts::PI / 5.0).sin_cos();
        let (x, y) = (at.0 + radius * sin, at.1 - radius * cos);
        if i == 0 { path.move_to(x, y) } else { path.line_to(x, y) }
    }
    path.close();
    let path = path.to_path();
    snapshot.append_stroke(&path, &gsk::Stroke::new(2.5), &theme.border.alpha(1.0));
    snapshot.append_fill(&path, gsk::FillRule::Winding, &theme.text.alpha(1.0));
}

pub(super) fn dot(snapshot: &gtk::Snapshot, at: (f32, f32), radius: f32, color: gtk::gdk::RGBA) {
    let bounds = graphene::Rect::new(at.0 - radius, at.1 - radius, radius * 2.0, radius * 2.0);
    snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(bounds, radius));
    snapshot.append_color(&color, &bounds);
    snapshot.pop();
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: usize = 420;
    const HEIGHT: usize = 40;

    /// How dark each row of pixels is.
    fn rows(renderer: &gsk::Renderer, layout: &pango::Layout, top: f32) -> Vec<i64> {
        let bounds = graphene::Rect::new(0.0, 0.0, WIDTH as f32, HEIGHT as f32);
        let snapshot = gtk::Snapshot::new();
        snapshot.append_color(&gtk::gdk::RGBA::WHITE, &bounds);
        snapshot.translate(&graphene::Point::new(5.0, top));
        snapshot.append_layout(layout, &gtk::gdk::RGBA::BLACK);
        let texture = renderer.render_texture(snapshot.to_node().unwrap(), Some(&bounds));
        let mut data = vec![0; WIDTH * HEIGHT * 4];
        texture.download(&mut data, WIDTH * 4);
        let dark = |row: &[u8]| row.chunks(4).map(|pixel| 255 - i64::from(pixel[1])).sum();
        data.chunks(WIDTH * 4).map(dark).collect()
    }

    /// In the sizes of the map. Cairo never cuts letters, so the renderer of the window has to draw the same.
    #[gtk::test]
    #[ignore = "needs a display"]
    fn letters_are_drawn_whole() {
        let window = gtk::Window::new();
        window.present();
        let (renderer, surface) = (window.renderer().unwrap(), window.surface().unwrap());
        let cairo = gsk::CairoRenderer::new();
        cairo.realize(Some(&surface)).unwrap();
        for scale in [0.85, 0.92] {
            let layout = layout(window.upcast_ref(), "Österreich EflthOSCG ÉÅ Україна Їжґф", scale);
            let drawn = rows(&renderer, &layout, 5.0);
            // Only Cairo draws between whole pixels, so one of these is at the same height.
            let difference = |i| {
                let whole = rows(cairo.upcast_ref(), &layout, 4.5 + i as f32 / 16.0);
                drawn.iter().zip(whole).map(|(a, b)| (a - b).abs()).sum::<i64>()
            };
            let least = (0..16).map(difference).min().unwrap();
            assert!(least < 100, "{least} is missing at {scale}");
        }
        cairo.unrealize();
    }
}
