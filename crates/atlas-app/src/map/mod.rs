//! The map widget.

pub mod camera;
pub mod colors;
mod dots;
mod features;
pub mod gl;
pub mod input;
pub mod labels;
pub mod mesh;
mod press;
mod render;
mod shapes;

use std::cell::{Cell, RefCell};
use std::sync::{Arc, OnceLock};

use adw::prelude::*;
use adw::subclass::prelude::*;
use atlas_core::game::Mark;
use atlas_core::geography::{Feature, FeatureId};
use atlas_core::model::PlaceId;
use atlas_core::project::Projection;
use atlas_core::spatial::{Click, Hit};
use gtk::{gio, glib, glib::subclass::Signal};

use crate::i18n::tr;
use crate::layers::Layers;
use crate::store::Atlas;
use camera::Camera;

/// How a game shows the map: without names, disputes and conflicts.
#[derive(Clone, Debug)]
pub struct Look {
    /// By place number.
    pub marks: Vec<Mark>,
    /// Whether places can still be clicked, so that the one under the pointer is outlined.
    pub playing: bool,
}

impl Look {
    pub fn mark(&self, place: PlaceId) -> Mark {
        self.marks.get(place.index()).copied().unwrap_or(Mark::Outside)
    }

    /// The place that should have been clicked, once the game is lost.
    fn answer(&self) -> Option<PlaceId> {
        let i = self.marks.iter().position(|m| *m == Mark::Answer)?;
        Some(PlaceId(i as u16))
    }
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct MapView {
        pub atlas: RefCell<Option<Arc<Atlas>>>,
        pub camera: Cell<Option<Camera>>,
        /// The view to return to, as far as the size of the map allows, until it is moved again.
        pub wanted: Cell<Option<Camera>>,
        pub projection: Cell<Projection>,
        pub drawn_size: Cell<(i32, i32)>,
        pub selected: Cell<Option<Hit>>,
        pub cache: render::Cache,
        pub area: gtk::GLArea,
        pub renderer: RefCell<Option<gl::Renderer>>,
        /// Distinguishes the current world from ones still being prepared.
        pub generation: Cell<u32>,
        pub layers: Cell<Layers>,
        /// A feature that was searched for, which is shown whatever the layers are.
        pub spotlight: Cell<Option<FeatureId>>,
        pub hovered: Cell<Option<Hit>>,
        pub hovered_feature: Cell<Option<FeatureId>>,
        pub activated: Cell<Option<Hit>>,
        pub look: RefCell<Option<Look>>,
        /// What was last clicked in a game.
        pub clicked: RefCell<Click>,
        pub clicks: Cell<press::Clicks>,
        /// The place that a click in a game would be on.
        pub aimed: Cell<Option<PlaceId>>,
        /// Where the pointer is, unless it is away or dragging the map.
        pub pointer: Cell<Option<(f32, f32)>>,
        pub flight: RefCell<Option<adw::TimedAnimation>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for MapView {
        const NAME: &'static str = "EcumeneMapView";
        type Type = super::MapView;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_css_name("map");
            class.set_accessible_role(gtk::AccessibleRole::Img);
        }
    }

    impl ObjectImpl for MapView {
        fn signals() -> &'static [Signal] {
            static SIGNALS: OnceLock<Vec<Signal>> = OnceLock::new();
            SIGNALS.get_or_init(|| {
                ["hovered", "activated", "dismissed"].map(|s| Signal::builder(s).build()).into()
            })
        }

        fn constructed(&self) {
            self.parent_constructed();
            let map = self.obj();
            map.set_hexpand(true);
            map.set_vexpand(true);
            map.set_focusable(true);
            map.set_overflow(gtk::Overflow::Hidden);
            map.set_up_drawing();
            map.set_up_input();
            let style = adw::StyleManager::default();
            let redraw = glib::clone!(
                #[weak]
                map,
                move |_: &adw::StyleManager| map.redraw()
            );
            style.connect_dark_notify(redraw.clone());
            style.connect_accent_color_notify(redraw);
        }

        fn dispose(&self) {
            self.area.unparent();
        }
    }

    impl WidgetImpl for MapView {
        fn measure(&self, orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            match orientation {
                gtk::Orientation::Horizontal => (300, 1000, -1, -1),
                _ => (220, 520, -1, -1),
            }
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            self.parent_size_allocate(width, height, baseline);
            self.area.allocate(width, height, baseline, None);
            // The first picture in a new size can come out damaged, so another one follows.
            if self.drawn_size.replace((width, height)) != (width, height) {
                self.area.queue_render();
                let frames = Cell::new(0);
                self.obj().add_tick_callback(move |map, _| {
                    map.redraw();
                    frames.set(frames.get() + 1);
                    if frames.get() < 2 {
                        glib::ControlFlow::Continue
                    } else {
                        glib::ControlFlow::Break
                    }
                });
            }
            // Settles the camera within the new size, or fits the globe the first time.
            let size = (width as f32, height as f32);
            let camera = match self.wanted.get().or(self.camera.get()) {
                Some(mut c) => {
                    c.zoom_at((size.0 / 2.0, size.1 / 2.0), 1.0, size);
                    c
                }
                None => Camera::fit(size, self.projection.get()),
            };
            self.camera.set(Some(camera));
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let map = self.obj();
            map.snapshot_child(&self.area, snapshot);
            let (atlas, Some(camera)) = (self.atlas.borrow(), self.camera.get()) else { return };
            let Some(atlas) = atlas.as_deref() else { return };
            let look = self.look.borrow();
            let scene = render::Scene {
                atlas,
                camera,
                size: map.size(),
                theme: colors::Theme::of(&*map),
                selected: map.outlined(),
                look: look.as_ref(),
                layers: self.layers.get(),
                spotlight: self.spotlight.get(),
                widget: map.upcast_ref(),
            };
            let moved = render::draw(&scene, &self.cache, snapshot);
            // Another name may be under the pointer now.
            if moved && self.pointer.get().is_some() {
                let map = map.downgrade();
                glib::idle_add_local_once(move || {
                    if let Some(map) = map.upgrade() {
                        map.update_hover();
                    }
                });
            }
        }
    }
}

glib::wrapper! {
    pub struct MapView(ObjectSubclass<imp::MapView>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for MapView {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl MapView {
    fn size(&self) -> (f32, f32) {
        (self.width() as f32, self.height() as f32)
    }

    fn redraw(&self) {
        self.imp().area.queue_render();
        self.queue_draw();
    }

    fn set_up_drawing(&self) {
        let area = &self.imp().area;
        area.set_parent(self);
        area.set_auto_render(false);
        area.set_has_stencil_buffer(true);
        area.set_can_target(false);
        area.connect_realize(glib::clone!(
            #[weak(rename_to = map)]
            self,
            move |area| {
                area.make_current();
                let renderer = match area.error() {
                    Some(error) => Err(error.into()),
                    None => gl::Renderer::new(map.imp().projection.get()),
                };
                match renderer {
                    Ok(renderer) => {
                        map.imp().renderer.replace(Some(renderer));
                        map.prepare_levels(None);
                    }
                    Err(error) => glib::g_critical!("ecumene", "cannot draw the map: {error:#}"),
                }
            }
        ));
        area.connect_unrealize(glib::clone!(
            #[weak(rename_to = map)]
            self,
            move |area| {
                area.make_current();
                if let Some(renderer) = map.imp().renderer.take() {
                    renderer.destroy();
                }
            }
        ));
        area.connect_render(glib::clone!(
            #[weak(rename_to = map)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |area, _| {
                map.draw_shapes(area.scale_factor() as f32);
                glib::Propagation::Stop
            }
        ));
    }

    fn draw_shapes(&self, pixel_ratio: f32) {
        let imp = self.imp();
        let renderer = imp.renderer.borrow();
        let Some(renderer) = renderer.as_ref() else { return };
        let theme = colors::Theme::of(self);
        let dark = theme.dark;
        let size = self.size();
        let layers = imp.layers.get();
        let red = |slot: u8| colors::conflict(slot % 4, slot >= 4, dark);
        let look = imp.look.borrow();
        // A game is about countries, so it always shows them.
        let borders = layers.borders || look.is_some();
        let marks: Vec<_> = look.iter().flat_map(|look| &look.marks).collect();
        let marks: Vec<_> =
            marks.into_iter().map(|m| theme.mark(*m).map(|c| c.alpha(1.0))).collect();
        let atlas = imp.atlas.borrow();
        let old = atlas.as_ref().is_some_and(|a| a.world.old.is_some());
        let atlas = atlas.as_deref().filter(|_| look.is_none());
        let land = match &*look {
            // It takes no part, like some places.
            Some(_) => theme.mark(Mark::Outside).unwrap_or(theme.empty_land()),
            None if borders => theme.empty_land(),
            // Without borders, nothing sets places apart from the land around them.
            None => theme.land(false)[0],
        };
        let zoom = self.camera().zoom(size);
        let spotlight = imp.spotlight.get();
        let shows = |id, f: &Feature| spotlight == Some(id) || layers.shows(f, zoom);
        let lakes = atlas.iter().flat_map(|a| gl::lakes(&a.world));
        let lakes: Vec<bool> = lakes.map(|(id, f)| shows(id, f)).collect();
        let rivers = atlas.iter().flat_map(|a| gl::rivers(&a.world));
        let width = |rank: u8| match rank {
            0..=1 => 1.6,
            2..=3 => 1.2,
            _ => 0.9,
        };
        let rivers = rivers.map(|(id, f)| if shows(id, f) { width(f.rank) } else { 0.0 });
        let rivers: Vec<f32> = rivers.collect();
        renderer.draw(&gl::Frame {
            camera: self.camera(),
            size: (size.0 * pixel_ratio, size.1 * pixel_ratio),
            pixel_ratio,
            ocean: theme.ocean.alpha(1.0),
            border: theme.border.alpha(1.0),
            accent: theme.accent.alpha(1.0),
            disputed: colors::disputed(dark).alpha(0.55),
            borders,
            old,
            land: land.alpha(1.0),
            todays_borders: layers.todays_borders.then(|| theme.border.alpha(0.35)),
            fills: &theme.land(borders).map(|fill| fill.alpha(1.0)),
            reds: &std::array::from_fn::<_, 8, _>(|slot| red(slot as u8).alpha(0.34)),
            dots: &std::array::from_fn::<_, 10, _>(|slot| match slot as u32 {
                dots::GOVERNMENT => theme.text.alpha(1.0),
                dots::CONTESTED => red(0).alpha(1.0),
                slot => red(slot as u8).alpha(1.0),
            }),
            selected: self.outlined(),
            conflicts: layers.areas.conflicts && look.is_none(),
            disputes: layers.areas.disputes && look.is_none(),
            marks: &marks,
            river: theme.river.alpha(1.0),
            lakes: &lakes,
            rivers: &rivers,
        });
    }

    /// Chooses the projection of the empty globe that is shown until there is an atlas.
    pub fn start_in(&self, projection: Projection) {
        self.imp().projection.set(projection);
    }

    /// Where the camera would be in another projection.
    pub fn camera_in(&self, projection: Projection) -> Camera {
        self.camera().into_projection(projection, self.size())
    }

    /// `first` is a level of detail that is ready to be shown at once.
    pub fn set_atlas(&self, atlas: Arc<Atlas>, first: Option<(usize, gl::Level)>) {
        self.change_projection(atlas.projection);
        self.imp().cache.clear();
        // Numbers from the old world mean nothing in the new one.
        self.imp().hovered.set(None);
        self.imp().hovered_feature.set(None);
        self.imp().selected.set(None);
        self.imp().spotlight.set(None);
        self.imp().aimed.set(None);
        self.imp().look.take();
        let shown = (atlas.year(), atlas.list);
        let old = self.imp().atlas.replace(Some(atlas));
        if old.is_some_and(|old| (old.year(), old.list) != shown) {
            self.clear_levels(); // Another year or list of countries looks different.
        }
        let ready = first.as_ref().map(|(lod, _)| *lod);
        if let Some((lod, level)) = first {
            self.set_level(lod, level);
        }
        self.prepare_levels(ready);
        self.update_hover();
        self.redraw();
    }

    fn change_projection(&self, to: Projection) {
        let imp = self.imp();
        if imp.projection.get() == to {
            return;
        }
        imp.wanted.set(None);
        self.stop_flight(); // It leads to a place in the old projection.
        imp.camera.set(imp.camera.get().map(|c| c.into_projection(to, self.size())));
        imp.projection.set(to);
        imp.area.make_current();
        if let Some(renderer) = imp.renderer.borrow_mut().as_mut()
            && let Err(error) = renderer.restart(to)
        {
            glib::g_critical!("ecumene", "cannot change the projection: {error:#}");
        }
    }

    fn clear_levels(&self) {
        self.imp().area.make_current();
        if let Some(renderer) = self.imp().renderer.borrow_mut().as_mut() {
            (0..3).for_each(|lod| renderer.clear_level(lod));
        }
    }

    fn set_level(&self, lod: usize, level: gl::Level) {
        self.imp().area.make_current();
        if let Some(renderer) = self.imp().renderer.borrow_mut().as_mut()
            && let Err(error) = renderer.set_level(lod, level)
        {
            glib::g_critical!("ecumene", "cannot prepare the map: {error:#}");
        }
    }

    /// Builds each level of detail on a worker thread, coarsest first, except one that is `ready`.
    fn prepare_levels(&self, ready: Option<usize>) {
        let imp = self.imp();
        let Some(atlas) = imp.atlas.borrow().clone() else { return };
        if imp.renderer.borrow().is_none() {
            return;
        }
        let generation = imp.generation.get().wrapping_add(1);
        imp.generation.set(generation);
        let now = now();
        imp.area.make_current();
        if let Some(renderer) = imp.renderer.borrow_mut().as_mut()
            && let Err(error) = renderer.set_dots(dots::Dots::build(&atlas.world, now))
        {
            glib::g_critical!("ecumene", "cannot prepare towns: {error:#}");
        }
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = map)]
            self,
            async move {
                for lod in (0..3).filter(|lod| Some(*lod) != ready) {
                    let atlas = atlas.clone();
                    let level =
                        gio::spawn_blocking(move || gl::Level::build(&atlas.world, lod, now));
                    let Ok(level) = level.await else { return };
                    if map.imp().generation.get() != generation {
                        return;
                    }
                    map.set_level(lod, level);
                    map.redraw();
                }
                drop(atlas);
                return_memory();
            }
        ));
    }

    /// Whether shapes are on the graphics card and can be drawn.
    pub fn is_ready(&self) -> bool {
        self.imp().renderer.borrow().as_ref().is_some_and(|r| r.is_ready())
    }

    pub fn camera(&self) -> Camera {
        self.imp()
            .camera
            .get()
            .unwrap_or_else(|| Camera::fit(self.size(), self.imp().projection.get()))
    }

    pub fn set_camera(&self, camera: Camera) {
        self.imp().wanted.set(None);
        self.imp().camera.set(Some(camera));
        self.update_hover();
        self.redraw();
    }

    /// What the pointer is over; changes are announced by "hovered".
    pub fn hovered(&self) -> Option<Hit> {
        self.imp().hovered.get()
    }

    /// The feature that the pointer is over, on top of what is `hovered`.
    pub fn hovered_feature(&self) -> Option<FeatureId> {
        self.imp().hovered_feature.get()
    }

    /// What was last clicked; announced by "activated".
    pub fn activated(&self) -> Option<Hit> {
        self.imp().activated.get()
    }

    /// Shows the map as a game does, or as usual again.
    pub fn set_look(&self, look: Option<Look>) {
        self.select(None);
        self.set_spotlight(None);
        self.imp().hovered.set(None);
        self.imp().hovered_feature.set(None);
        self.imp().aimed.set(None);
        self.imp().look.replace(look);
        self.update_hover();
        // In a game that says nothing, but the card has to go.
        self.emit_by_name::<()>("hovered", &[]);
        self.redraw();
    }

    /// What was last clicked in a game; announced by "activated".
    pub fn clicked(&self) -> Click {
        self.imp().clicked.borrow().clone()
    }

    /// What has the accent colour around it.
    fn outlined(&self) -> Option<Hit> {
        let answer = self.imp().look.borrow().as_ref().and_then(Look::answer);
        let place = self.imp().aimed.get().or(answer);
        place.map(Hit::Place).or(self.imp().selected.get())
    }

    pub fn pointer(&self) -> Option<(f32, f32)> {
        self.imp().pointer.get()
    }

    pub fn set_layers(&self, layers: Layers) {
        self.imp().layers.set(layers);
        self.update_hover();
        self.redraw();
    }

    /// Returns to an earlier view at once.
    pub fn return_to(&self, camera: Camera) {
        self.stop_flight();
        self.set_camera(camera);
        // The map may still be changing its size, as when the pane opens.
        self.imp().wanted.set(Some(camera));
        self.queue_allocate();
    }

    /// Glides to show a box.
    pub fn fly_to(&self, bbox: [f32; 4]) {
        let from = self.camera();
        let target = adw::CallbackAnimationTarget::new(glib::clone!(
            #[weak(rename_to = map)]
            self,
            move |t| {
                // The map may change its size on the way, as when the pane closes.
                let mut to = from;
                to.frame(bbox, map.size());
                map.set_camera(from.between(to, t as f32));
            }
        ));
        let flight = adw::TimedAnimation::new(self, 0.0, 1.0, 600, target);
        flight.set_easing(adw::Easing::EaseInOutCubic);
        flight.play();
        if let Some(old) = self.imp().flight.replace(Some(flight)) {
            old.pause();
        }
    }

    pub fn selected(&self) -> Option<Hit> {
        self.imp().selected.get()
    }

    /// Shows a feature in the accent colour until something else is clicked or selected.
    pub fn set_spotlight(&self, feature: Option<FeatureId>) {
        if self.imp().spotlight.replace(feature) != feature {
            self.redraw();
        }
    }

    pub fn select(&self, hit: Option<Hit>) {
        if hit.is_some() {
            self.set_spotlight(None);
        }
        self.imp().selected.set(hit);
        let atlas = self.imp().atlas.borrow();
        let name = match (hit, atlas.as_deref()) {
            (Some(hit), Some(atlas)) => crate::hover::card_text(&atlas.world, &hit, now()).title,
            _ => tr("World map"),
        };
        self.update_property(&[gtk::accessible::Property::Label(&name)]);
        self.redraw();
    }
}

/// Hands freed memory back to the system. Without this, about 80 MB of old maps stay with the
/// allocator after a few changes of projection.
fn return_memory() {
    #[cfg(target_env = "gnu")]
    gio::spawn_blocking(|| {
        // SAFETY: may be called at any time from any thread.
        unsafe { libc::malloc_trim(0) }
    });
}

/// The current time in Unix seconds.
pub fn now() -> i64 {
    glib::real_time() / 1_000_000
}

#[cfg(test)]
mod tests {
    use atlas_core::fixtures::tiny_world;

    use super::*;

    #[test]
    #[ignore = "needs a display"]
    fn a_game_announces_that_nothing_is_hovered() {
        gtk::init().unwrap();
        let map = MapView::default();
        map.set_atlas(
            Arc::new(Atlas::new(tiny_world(), Projection::default(), Default::default())),
            None,
        );
        map.imp().hovered.set(Some(Hit::Place(PlaceId(0))));
        map.imp().hovered_feature.set(Some(FeatureId(0)));
        let told = std::rc::Rc::new(Cell::new(false));
        let seen = told.clone();
        map.connect_local("hovered", false, move |values| {
            let map: MapView = values[0].get().unwrap();
            seen.set(map.hovered().is_none() && map.hovered_feature().is_none());
            None
        });
        map.set_look(Some(Look { marks: vec![], playing: true }));
        assert!(told.get());
    }
}
