//! Pointer, touch and keyboard control of the map.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use adw::subclass::prelude::*;
use atlas_core::game::Mark;
use atlas_core::geography::{Feature, FeatureId, feature_at};
use atlas_core::model::{PlaceId, Pt};
use atlas_core::spatial::{Areas, Click, DOT_THRESHOLD_PX, Hit};
use atlas_core::thing::{Thing, click_feature};
use gtk::{gdk, glib, graphene};

use super::MapView;
use super::camera::{Camera, Screen};
use super::press::Press;
use crate::store::Atlas;

const ZOOM_STEP: f32 = 1.25;
const PAN_STEP: f32 = 80.0;

impl MapView {
    pub(super) fn set_up_input(&self) {
        self.set_up_pointer();
        self.set_up_drag();
        self.set_up_zoom();
        self.set_up_keys();
    }

    fn set_up_pointer(&self) {
        let motion = gtk::EventControllerMotion::new();
        motion.connect_enter(glib::clone!(
            #[weak(rename_to = map)]
            self,
            move |_, x, y| {
                map.imp().pointer.set(Some((x as f32, y as f32)));
                map.update_hover();
            }
        ));
        motion.connect_motion(glib::clone!(
            #[weak(rename_to = map)]
            self,
            move |motion, x, y| {
                let dragging =
                    motion.current_event_state().contains(gdk::ModifierType::BUTTON1_MASK);
                map.imp().pointer.set((!dragging).then_some((x as f32, y as f32)));
                map.update_hover();
            }
        ));
        motion.connect_leave(glib::clone!(
            #[weak(rename_to = map)]
            self,
            move |_| {
                map.imp().pointer.set(None);
                map.update_hover();
            }
        ));
        self.add_controller(motion);
    }

    fn set_up_drag(&self) {
        let drag = gtk::GestureDrag::new();
        let press = Rc::new(Cell::new(Press::default()));
        drag.connect_drag_begin(glib::clone!(
            #[weak(rename_to = map)]
            self,
            #[strong]
            press,
            move |drag, _, _| {
                map.grab_focus();
                // In a game, a double-click must not stop the way to the answer. A drag still does.
                if map.imp().look.borrow().is_none() {
                    map.stop_flight();
                }
                let fresh =
                    event_is(drag, &[gdk::EventType::ButtonPress, gdk::EventType::TouchBegin]);
                press.set(Press::begin(fresh));
            }
        ));
        drag.connect_drag_update(glib::clone!(
            #[weak(rename_to = map)]
            self,
            #[strong]
            press,
            move |_, x, y| {
                let mut now = press.get();
                let step = now.move_to((x, y));
                press.set(now);
                // Until the pointer has clearly moved, this may still be a click.
                let Some((dx, dy)) = step else { return };
                map.imp().pointer.set(None);
                map.stop_flight();
                map.change_camera(|c, screen| c.pan(dx as f32, dy as f32, screen));
            }
        ));
        drag.connect_drag_end(glib::clone!(
            #[weak(rename_to = map)]
            self,
            move |drag, x, y| {
                let Some((sx, sy)) = drag.start_point() else { return };
                let end = ((sx + x) as f32, (sy + y) as f32);
                let ends = [gdk::EventType::ButtonRelease, gdk::EventType::TouchEnd];
                if press.get().is_click((x, y), event_is(drag, &ends)) {
                    map.click(end);
                }
                map.imp().pointer.set(Some(end));
                map.update_hover();
            }
        ));
        self.add_controller(drag);
    }

    fn set_up_zoom(&self) {
        let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        scroll.connect_scroll(glib::clone!(
            #[weak(rename_to = map)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |scroll, _, dy| {
                let steps = match scroll.unit() {
                    gdk::ScrollUnit::Surface => dy as f32 / 40.0,
                    _ => dy as f32,
                };
                map.zoom_by(ZOOM_STEP.powf(-steps), map.pointer());
                glib::Propagation::Stop
            }
        ));
        self.add_controller(scroll);

        let pinch = gtk::GestureZoom::new();
        let last = Cell::new(1.0);
        pinch.connect_begin(glib::clone!(
            #[weak(rename_to = map)]
            self,
            move |_, _| map.stop_flight()
        ));
        pinch.connect_scale_changed(glib::clone!(
            #[weak(rename_to = map)]
            self,
            move |pinch, scale| {
                let before = if scale == 1.0 { 1.0 } else { last.get() };
                last.set(scale);
                let middle = pinch.bounding_box_center().map(|(x, y)| (x as f32, y as f32));
                map.zoom_by((scale / before) as f32, middle);
            }
        ));
        self.add_controller(pinch);
    }

    fn set_up_keys(&self) {
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to = map)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, state| {
                if state.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK) {
                    return glib::Propagation::Proceed;
                }
                let pan = |dx: f32, dy: f32| {
                    map.stop_flight();
                    map.change_camera(|c, screen| c.pan(dx * PAN_STEP, dy * PAN_STEP, screen));
                };
                match key {
                    gdk::Key::Left | gdk::Key::KP_Left => pan(1.0, 0.0),
                    gdk::Key::Right | gdk::Key::KP_Right => pan(-1.0, 0.0),
                    gdk::Key::Up | gdk::Key::KP_Up => pan(0.0, 1.0),
                    gdk::Key::Down | gdk::Key::KP_Down => pan(0.0, -1.0),
                    gdk::Key::plus | gdk::Key::equal | gdk::Key::KP_Add => {
                        map.zoom_by(ZOOM_STEP, None);
                    }
                    gdk::Key::minus | gdk::Key::KP_Subtract => map.zoom_by(1.0 / ZOOM_STEP, None),
                    gdk::Key::Escape => {
                        map.set_spotlight(None);
                        map.emit_by_name::<()>("dismissed", &[]);
                    }
                    _ => return glib::Propagation::Proceed,
                }
                glib::Propagation::Stop
            }
        ));
        self.add_controller(keys);
    }

    /// Zooms around a point, or around the middle of what is not covered.
    fn zoom_by(&self, factor: f32, around: Option<(f32, f32)>) {
        self.stop_flight();
        self.change_camera(|camera, screen| {
            camera.zoom_at(around.unwrap_or(screen.middle()), factor, screen);
        });
    }

    fn change_camera(&self, change: impl FnOnce(&mut Camera, Screen)) {
        let mut camera = self.camera();
        change(&mut camera, self.screen());
        self.set_camera(camera);
    }

    pub(super) fn stop_flight(&self) {
        if let Some(flight) = self.imp().flight.take() {
            flight.pause();
        }
    }

    /// What is at a point on the screen outside a game. Units stay on the map for a while after one, but there is
    /// nothing to tell about them as if they were countries.
    fn hit_at(&self, at: (f32, f32)) -> Option<Hit> {
        let atlas = self.imp().atlas.borrow();
        let atlas = atlas.as_deref().filter(|atlas| atlas.countries.is_none())?;
        let camera = self.camera();
        let slop = DOT_THRESHOLD_PX / camera.scale;
        let areas = self.imp().layers.get().areas;
        atlas.index.hit(&atlas.world, camera.to_world(at, self.size()), slop, areas)
    }

    /// The feature whose name, marker, line or surface is at a point on the screen.
    fn feature_at(&self, at: (f32, f32)) -> Option<FeatureId> {
        let imp = self.imp();
        let atlas = imp.atlas.borrow();
        let world = &atlas.as_deref()?.world;
        let (camera, size) = (self.camera(), self.size());
        let (layers, zoom) = (imp.layers.get(), camera.detail(size));
        // The spotlight reacts whatever its layer and rank.
        let bright = imp.spotlight.get().map(|id| &world.features[id.index()]);
        let shown = |f: &Feature| {
            layers.shows(f, zoom) || bright.is_some_and(|bright| std::ptr::eq(bright, f))
        };
        let named = imp.cache.named_at(at).filter(|id| shown(&world.features[id.index()]));
        named.or_else(|| feature_at(world, camera.to_world(at, size), camera.scale, shown))
    }

    pub(super) fn click(&self, at: (f32, f32)) {
        let imp = self.imp();
        // It is not known during a drag, which any press may become.
        imp.pointer.set(Some(at));
        if imp.look.borrow().is_some() {
            let mut clicks = imp.clicks.get();
            // Clicks are compared by where they are in the window.
            let from = self.root().and_then(|root| self.compute_point(&root, &graphene_point(at)));
            let from = from.map_or(at, |p| (p.x(), p.y()));
            let now = glib::monotonic_time() / 1000;
            let repeat = clicks.is_repeat(from, now, double_click_time(self));
            imp.clicks.set(clicks);
            if repeat {
                return;
            }
            let point = self.camera().to_world(at, self.size());
            let (click, closed) = self.click_at(at);
            imp.clicked_closed.set(closed.map(|id| (id, point)));
            imp.clicked.replace(click);
        } else {
            self.set_spotlight(None);
            let hit = self.hit_at(at);
            imp.activated.set(hit);
            imp.activated_unit.set(self.unit_at(hit, self.camera().to_world(at, self.size())));
        }
        self.emit_by_name::<()>("activated", &[]);
    }

    /// What a click in a game is on, or else the closed country that it is on.
    fn click_at(&self, at: (f32, f32)) -> (Click, Option<PlaceId>) {
        let (atlas, look) = (self.imp().atlas.borrow(), self.imp().look.borrow());
        let (Some(atlas), Some(look)) = (atlas.as_deref(), look.as_ref()) else {
            return (Click::default(), None);
        };
        let scale = self.camera().scale;
        let at = self.camera().to_world(at, self.size());
        if look.group.is_some() {
            let is_meant = |id: FeatureId| look.targets.binary_search(&id).is_ok();
            return (click_feature(&atlas.world, at, scale, is_meant), None);
        }
        let takes_part = |id| look.mark(Thing::Place(id)) != Mark::Outside;
        click_place(atlas, &self.open_countries(), scale, at, takes_part)
    }

    /// Outlines what is under the pointer without telling which one it is. A closed country only has the cursor of
    /// what can be clicked.
    fn update_aim(&self) {
        let (click, closed) = self.pointer().map(|at| self.click_at(at)).unwrap_or_default();
        let look = self.imp().look.borrow();
        let look = look.as_ref();
        let aimed = click.on.filter(|thing| look.is_some_and(|look| look.is_open(*thing)));
        let opens = closed.is_some() && look.is_some_and(|look| look.playing);
        self.set_cursor_from_name((aimed.is_some() || opens).then_some("pointer"));
        if self.imp().aimed.replace(aimed) != aimed {
            self.redraw();
        }
    }

    pub(super) fn update_hover(&self) {
        if self.imp().look.borrow().is_some() {
            return self.update_aim();
        }
        let hit = self.pointer().and_then(|at| self.hit_at(at));
        let feature = self.pointer().and_then(|at| self.feature_at(at));
        let point = self.pointer().map(|at| self.camera().to_world(at, self.size()));
        let unit = point.and_then(|point| self.unit_at(hit, point));
        let changed = self.imp().hovered.replace(hit) != hit;
        let changed = self.imp().hovered_unit.replace(unit) != unit || changed;
        let changed = self.imp().hovered_feature.replace(feature) != feature || changed;
        self.set_cursor_from_name(hit.map(|_| "pointer"));
        // Also announced while the pointer moves within one place, so that the card can follow it.
        if changed || hit.is_some() || feature.is_some() {
            self.emit_by_name::<()>("hovered", &[]);
        }
    }
}

/// The place that a click in a game is on, or else the closed country of a world of units. That takes no guesses, and
/// neither do its units. Right at a small country it wins, as in other games, but beside it a unit of an open country
/// does, such as an islet. `open` tells by its number whether a country is open.
pub(super) fn click_place(
    atlas: &Atlas,
    open: &[bool],
    scale: f32,
    at: Pt,
    takes_part: impl Fn(PlaceId) -> bool,
) -> (Click, Option<PlaceId>) {
    let parts = atlas.world.parts.as_ref();
    let is_open = |id: PlaceId| parts.is_none_or(|parts| open[parts.home[id.index()].index()]);
    let click = atlas.index.click(&atlas.world, at, scale, |id| takes_part(id) && is_open(id));
    if let (Some(countries), Some(parts)) = (&atlas.countries, parts)
        && let Some(Thing::Place(id)) =
            countries.index.click(&parts.countries, at, scale, |_| true).on
        && !open[id.index()]
    {
        let (slop, areas) = (DOT_THRESHOLD_PX / scale, Areas { conflicts: false, disputes: false });
        let is_on = countries.index.hit(&parts.countries, at, slop, areas) == Some(Hit::Place(id));
        if is_on || click.on.is_none() {
            return (Click::default(), Some(id));
        }
    }
    (click, None)
}

fn graphene_point((x, y): (f32, f32)) -> graphene::Point {
    graphene::Point::new(x, y)
}

/// How long the user may take for a double-click, in milliseconds.
pub fn double_click_time(widget: &impl IsA<gtk::Widget>) -> i64 {
    widget.settings().gtk_double_click_time().into()
}

/// Whether one of these events caused the signal being handled.
fn event_is(gesture: &gtk::GestureDrag, kinds: &[gdk::EventType]) -> bool {
    gesture.current_event().is_some_and(|event| kinds.contains(&event.event_type()))
}
