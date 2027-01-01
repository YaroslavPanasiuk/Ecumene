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
pub mod units;

use std::cell::{Cell, Ref, RefCell};
use std::sync::{Arc, OnceLock};

use adw::prelude::*;
use adw::subclass::prelude::*;
use atlas_core::game::Mark;
use atlas_core::geography::{Feature, FeatureId, Group, Layer};
use atlas_core::model::{Place, PlaceId, Pt};
use atlas_core::progress::Level;
use atlas_core::project::Projection;
use atlas_core::spatial::{Click, DOT_THRESHOLD_PX, Hit, SpatialIndex};
use atlas_core::thing::Thing;
use gtk::{gio, glib, glib::subclass::Signal};

use crate::i18n::tr;
use crate::layers::Layers;
use crate::store::Atlas;
use camera::{Camera, Covered, Screen};

/// How a game shows the map: without names, disputes and conflicts.
#[derive(Clone, Debug, Default)]
pub struct Look {
    /// By place number.
    pub marks: Vec<Mark>,
    /// By feature number.
    pub features: Vec<Mark>,
    /// Which natural places are asked, or nothing for countries.
    pub group: Option<Group>,
    /// The features that a click may mean, in order.
    pub targets: Vec<FeatureId>,
    /// What was just found and has no questions left, though it still shines.
    pub finished: Option<Thing>,
    /// Whether places can still be clicked, so that the one under the pointer is outlined.
    pub playing: bool,
}

impl Look {
    pub fn mark(&self, thing: Thing) -> Mark {
        let mark = match thing {
            Thing::Place(id) => self.marks.get(id.index()),
            Thing::Feature(id) => self.features.get(id.index()),
        };
        mark.copied().unwrap_or(Mark::Outside)
    }

    /// Whether a click on something means anything.
    pub fn is_open(&self, thing: Thing) -> bool {
        let is_open = matches!(self.mark(thing), Mark::Open | Mark::Right);
        self.playing && is_open && self.finished != Some(thing)
    }

    /// Whether a feature is on the map. Lakes and rivers help to find the way, but the others would cover
    /// too much of it.
    pub fn shows(&self, id: FeatureId, f: &Feature) -> bool {
        let group = f.kind.group();
        match self.mark(Thing::Feature(id)) {
            Mark::Outside => false,
            Mark::Right | Mark::Wrong | Mark::Answer => true,
            Mark::Open | Mark::Found => {
                matches!(group, Group::Lakes | Group::Rivers) || self.group == Some(group)
            }
        }
    }

    /// What should have been clicked, once the game is lost.
    fn answer(&self) -> Option<Thing> {
        let find = |marks: &[Mark]| marks.iter().position(|m| *m == Mark::Answer);
        let place = find(&self.marks).map(|i| Thing::Place(PlaceId(i as u16)));
        place.or_else(|| Some(Thing::Feature(FeatureId(find(&self.features)? as u16))))
    }
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct MapView {
        pub atlas: RefCell<Option<Arc<Atlas>>>,
        pub camera: Cell<Option<Camera>>,
        /// The view to return to and the screen that it was on, until the map is moved again.
        pub wanted: Cell<Option<(Camera, Screen)>>,
        /// The edges that lie under something else.
        pub covered: Cell<Covered>,
        /// The screen that `camera` was made for.
        pub settled: Cell<Option<Screen>>,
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
        /// How well the player knows each place, by its number, while the map shows that. Nothing for places
        /// without a question.
        pub progress: RefCell<Option<Vec<Option<Level>>>>,
        /// What was last clicked in a game.
        pub clicked: RefCell<Click>,
        pub clicked_closed: Cell<Option<(PlaceId, Pt)>>,
        pub clicks: Cell<press::Clicks>,
        /// What a click in a game would be on.
        pub aimed: Cell<Option<Thing>>,
        /// Whether the renderer has the outlines that games need, or gets them soon.
        pub has_outlines: Cell<bool>,
        /// Where the pointer is, unless it is away or dragging the map.
        pub pointer: Cell<Option<(f32, f32)>>,
        pub flight: RefCell<Option<adw::TimedAnimation>>,
        pub units: RefCell<units::Loaded>,
        pub hovered_unit: Cell<Option<units::UnitId>>,
        pub activated_unit: Cell<Option<units::UnitId>>,
        /// Instead of `selected`.
        pub selected_unit: Cell<Option<units::UnitId>>,
        /// Distinguishes the units that are wanted now from those still being loaded for something else.
        pub units_era: Cell<u32>,
        #[cfg(test)]
        pub break_units: Cell<bool>,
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
                ["hovered", "activated", "dismissed", "resized"]
                    .map(|s| Signal::builder(s).build())
                    .into()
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
                // Leaves room for the bars in the lowest window.
                _ => (200, 520, -1, -1),
            }
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            self.parent_size_allocate(width, height, baseline);
            self.area.allocate(width, height, baseline, None);
            // The first picture in a new size can come out damaged, so another one follows.
            if self.drawn_size.replace((width, height)) != (width, height) {
                self.area.queue_render();
                let map = self.obj().downgrade();
                // Nothing may change its size right now.
                glib::idle_add_local_once(move || {
                    if let Some(map) = map.upgrade() {
                        map.emit_by_name::<()>("resized", &[]);
                    }
                });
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
            self.obj().settle();
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let map = self.obj();
            map.snapshot_child(&self.area, snapshot);
            let (atlas, Some(camera)) = (self.atlas.borrow(), self.camera.get()) else { return };
            let Some(atlas) = atlas.as_deref() else { return };
            let look = self.look.borrow();
            let progress = self.progress.borrow();
            let (selected, bright) = map.outlined();
            let units = map.countries_with_units();
            let open = map.open_countries();
            let scene = render::Scene {
                atlas,
                camera,
                size: map.size(),
                theme: colors::Theme::of(&*map),
                selected,
                look: look.as_ref(),
                progress: progress.as_deref(),
                bright,
                layers: self.layers.get(),
                spotlight: self.spotlight.get(),
                units: &units,
                open: &open,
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
    pub fn size(&self) -> (f32, f32) {
        (self.width() as f32, self.height() as f32)
    }

    /// The size of the map with what covers it.
    pub fn screen(&self) -> Screen {
        Screen { size: self.size(), covered: self.imp().covered.get() }
    }

    /// Tells which edges lie under something else. The world stays clear of them.
    pub fn set_covered(&self, covered: Covered) {
        if self.imp().covered.replace(covered) != covered && self.width() > 0 {
            self.settle();
            self.update_hover();
            self.redraw();
        }
    }

    /// Keeps the view when the screen changes, or fits the globe the first time.
    fn settle(&self) {
        let (imp, screen) = (self.imp(), self.screen());
        let old = imp.settled.replace(Some(screen)).unwrap_or(screen);
        let view = imp.wanted.get().or(imp.camera.get().map(|camera| (camera, old)));
        let camera = match view {
            Some((camera, from)) => camera.settle(from, screen),
            None => Camera::fit(screen, imp.projection.get()),
        };
        imp.camera.set(Some(camera));
        self.update_units();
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
                        // Their lines have to be on this graphics card.
                        map.clear_units();
                        map.update_units();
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
        // A game always shows countries, as they are asked or help to find the way.
        let atlas = imp.atlas.borrow();
        let parts = atlas.as_ref().and_then(|a| a.world.parts.as_ref());
        let borders = layers.borders || look.is_some() || parts.is_some();
        let progress = imp.progress.borrow();
        // The colours that places have now instead of their usual ones, by their number.
        let own: Vec<Option<colors::Rgb>> = match (&*look, &*progress) {
            (Some(look), _) => look.marks.iter().map(|mark| theme.mark(*mark)).collect(),
            (None, Some(levels)) => levels.iter().map(|l| Some(theme.progress(*l))).collect(),
            (None, None) => vec![],
        };
        let marks: Vec<_> = own.iter().map(|color| color.map(|c| c.alpha(1.0))).collect();
        let old = atlas.as_ref().is_some_and(|a| a.world.old.is_some());
        let world = atlas.as_ref().map(|a| &a.world);
        let land = match &*look {
            // It takes no part, like some places.
            Some(_) => theme.mark(Mark::Outside).unwrap_or(theme.empty_land()),
            None if borders => theme.empty_land(),
            // Without borders, nothing sets places apart from the land around them.
            None => theme.land(false)[0],
        };
        let zoom = self.camera().detail(size);
        let spotlight = imp.spotlight.get();
        // The colour of a feature that is shown.
        let ink = |id, f: &Feature, usual: colors::Rgb| {
            let color = match &*look {
                Some(look) => {
                    let mark = look.shows(id, f).then(|| look.mark(Thing::Feature(id)))?;
                    theme.feature_mark(mark).unwrap_or(usual)
                }
                None => (spotlight == Some(id) || layers.shows(f, zoom)).then_some(usual)?,
            };
            Some(color.alpha(1.0))
        };
        let lake = if look.is_some() { theme.game_lake() } else { theme.ocean };
        let lakes = world.into_iter().flat_map(gl::lakes);
        let lakes: Vec<_> = lakes.map(|(id, f)| ink(id, f, lake)).collect();
        let width = |rank: u8| match rank {
            0..=1 => 1.6,
            2..=3 => 1.2,
            _ => 0.9,
        };
        let rivers = world.into_iter().flat_map(gl::rivers);
        let rivers: Vec<_> =
            rivers.map(|(id, f)| Some((width(f.rank), ink(id, f, theme.river)?))).collect();
        let outlines = world.into_iter().filter(|_| look.is_some()).flat_map(gl::outlined);
        let outlines: Vec<_> = outlines
            .map(|(id, f)| {
                let is_water = f.kind.layer() == Layer::Seas;
                let usual = if is_water { theme.river } else { theme.text };
                let color = ink(id, f, usual)?;
                Some(gl::Outline { is_water, color, is_marked: color != usual.alpha(1.0) })
            })
            .collect();
        let usual = theme.land(borders);
        let places = atlas.iter().map(|a| a.with_coasts());
        let places = places.flat_map(|(places, index)| places.iter().map(move |p| (index, p)));
        // Ragged coasts would be too heavy on a map of the world.
        let coast_width = (1.0 + zoom.log2() / 6.0).clamp(1.0, 1.5);
        // The coast of each place, and the band around it.
        let edge = |(index, p): (&SpatialIndex, &Place)| {
            // Marks are about units, and not about their countries.
            let mark = look.as_ref().filter(|_| parts.is_none());
            let mark = mark.map(|look| look.mark(Thing::Place(p.id)));
            let fill = own.get(p.id.index()).copied().flatten().filter(|_| parts.is_none());
            let fill = fill.unwrap_or(usual[p.color as usize % 6]);
            let takes_part = mark != Some(Mark::Outside);
            let coast = if takes_part { theme.coast(fill) } else { theme.faint_coast(fill) };
            let scale = self.camera().scale;
            let is_dot = index.is_dot(p.id, DOT_THRESHOLD_PX / scale);
            let reach = if is_dot { 0.0 } else { band_reach(index.land_size(p.id), scale) };
            let band = (borders && takes_part && reach > 0.0)
                .then(|| (reach * 2.0, theme.band(fill).alpha(1.0)));
            (Some((coast_width, coast.alpha(1.0))), band)
        };
        let (mut coasts, bands): (Vec<_>, Vec<_>) = places.map(edge).unzip();
        let plain = if look.is_some() { theme.faint_coast(land) } else { theme.coast(land) };
        let others = world.map_or(0, |w| w.plain.len());
        coasts.extend(std::iter::repeat_n(Some((coast_width, plain.alpha(1.0))), others));
        let open = self.open_countries();
        let units: Vec<_> = match parts {
            Some(_) => self.open_in_view(),
            None => self.countries_with_units().into_iter().map(|(id, _)| id).collect(),
        };
        let (selected, bright) = self.outlined();
        let bright = bright.and_then(|id| gl::find(world?, id));
        renderer.draw(&gl::Frame {
            camera: self.camera(),
            size: (size.0 * pixel_ratio, size.1 * pixel_ratio),
            pixel_ratio,
            ocean: theme.ocean.alpha(1.0),
            border: theme.border.alpha(1.0),
            coasts: &coasts,
            bands: &bands,
            // States have several colours there, but the coast is one line.
            old_coast: theme.coast(theme.fills[2]).alpha(1.0),
            accent: theme.accent.alpha(1.0),
            disputed: colors::disputed(dark).alpha(0.55),
            borders,
            old,
            land: land.alpha(1.0),
            // They would be hints in a game.
            todays_borders: (layers.todays_borders && look.is_none())
                .then(|| theme.border.alpha(0.35)),
            fills: &theme.land(borders).map(|fill| fill.alpha(1.0)),
            reds: &std::array::from_fn::<_, 8, _>(|slot| red(slot as u8).alpha(0.34)),
            dots: &std::array::from_fn::<_, 10, _>(|slot| match slot as u32 {
                dots::GOVERNMENT => theme.text.alpha(1.0),
                dots::CONTESTED => red(0).alpha(1.0),
                slot => red(slot as u8).alpha(1.0),
            }),
            selected,
            countries: parts.map(|parts| gl::Open { home: &parts.home, is_open: &open }),
            units: &units,
            unit_border: theme.border.alpha(0.55),
            conflicts: layers.areas.conflicts && look.is_none(),
            disputes: layers.areas.disputes && look.is_none(),
            marks: &marks,
            lakes: &lakes,
            rivers: &rivers,
            outlines: &outlines,
            bright,
        });
    }

    /// Chooses the projection of the empty globe that is shown until there is an atlas.
    pub fn start_in(&self, projection: Projection) {
        self.imp().projection.set(projection);
    }

    /// Where the camera would be in another projection.
    pub fn camera_in(&self, projection: Projection) -> Camera {
        self.camera().into_projection(projection, self.screen())
    }

    /// `first` is a level of detail that is ready to be shown at once.
    pub fn set_atlas(&self, atlas: Arc<Atlas>, first: Option<(usize, gl::Level)>) {
        self.change_projection(atlas.projection);
        self.imp().cache.clear();
        // Numbers from the old world mean nothing in the new one.
        self.imp().hovered.set(None);
        self.imp().hovered_feature.set(None);
        self.imp().hovered_unit.set(None);
        self.imp().selected.set(None);
        self.imp().selected_unit.set(None);
        self.imp().spotlight.set(None);
        self.imp().aimed.set(None);
        self.imp().clicked_closed.set(None);
        self.imp().look.take();
        self.imp().progress.take();
        self.clear_outlines();
        self.clear_units();
        let old = self.imp().atlas.replace(Some(atlas.clone()));
        if old.is_some_and(|old| old.shown() != atlas.shown()) {
            self.clear_levels(); // Another year or list of countries looks different.
        }
        let ready = first.as_ref().map(|(lod, _)| *lod);
        if let Some((lod, level)) = first {
            self.set_level(lod, level);
        }
        self.prepare_levels(ready);
        self.update_units();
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
        imp.camera.set(imp.camera.get().map(|c| c.into_projection(to, self.screen())));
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

    fn clear_outlines(&self) {
        let imp = self.imp();
        if !imp.has_outlines.replace(false) {
            return;
        }
        imp.area.make_current();
        if let Some(renderer) = imp.renderer.borrow_mut().as_mut() {
            (0..3).for_each(|lod| renderer.clear_outlines(lod));
        }
    }

    /// Has the outlines ready while a game needs them, and only then.
    fn prepare_outlines(&self) {
        let imp = self.imp();
        let Some(atlas) = imp.atlas.borrow().clone() else { return };
        let is_needed = imp.look.borrow().as_ref().is_some_and(|look| {
            let mut all = gl::outlined(&atlas.world);
            all.any(|(id, _)| look.mark(Thing::Feature(id)) != Mark::Outside)
        });
        if !is_needed {
            return self.clear_outlines();
        }
        if imp.renderer.borrow().is_none() || imp.has_outlines.replace(true) {
            return;
        }
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = map)]
            self,
            async move {
                for lod in 0..3 {
                    let own = atlas.clone();
                    let mesh = gio::spawn_blocking(move || gl::outlines(&own.world, lod));
                    let Ok(mesh) = mesh.await else { return };
                    let imp = map.imp();
                    let same = imp.atlas.borrow().as_ref().is_some_and(|a| Arc::ptr_eq(a, &atlas));
                    if !same || !imp.has_outlines.get() {
                        return; // The game is over.
                    }
                    imp.area.make_current();
                    if let Some(renderer) = imp.renderer.borrow_mut().as_mut()
                        && let Err(error) = renderer.set_outlines(lod, mesh)
                    {
                        glib::g_critical!("ecumene", "cannot prepare outlines: {error:#}");
                    }
                    map.redraw();
                }
            }
        ));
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
            .unwrap_or_else(|| Camera::fit(self.screen(), self.imp().projection.get()))
    }

    pub fn set_camera(&self, camera: Camera) {
        self.imp().wanted.set(None);
        self.imp().camera.set(Some(camera));
        self.update_units();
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

    /// How something looks in a game.
    #[cfg(test)]
    pub fn mark(&self, thing: Thing) -> Mark {
        self.imp().look.borrow().as_ref().map_or(Mark::Outside, |look| look.mark(thing))
    }

    /// Shows the map as a game does, or as usual again.
    pub fn set_look(&self, look: Option<Look>) {
        self.select(None);
        self.set_spotlight(None);
        self.imp().hovered.set(None);
        self.imp().hovered_feature.set(None);
        self.imp().hovered_unit.set(None);
        self.imp().aimed.set(None);
        self.imp().look.replace(look);
        self.prepare_outlines();
        self.update_units();
        self.update_hover();
        // In a game that says nothing, but the card has to go.
        self.emit_by_name::<()>("hovered", &[]);
        self.redraw();
    }

    /// Colours places by how well the player knows them, or as usual again. A game goes before it.
    pub fn set_progress(&self, levels: Option<Vec<Option<Level>>>) {
        if *self.imp().progress.borrow() != levels {
            self.imp().progress.replace(levels);
            self.update_units();
            self.redraw();
        }
    }

    /// What `set_progress` was given for this world.
    pub fn progress(&self) -> Ref<'_, Option<Vec<Option<Level>>>> {
        self.imp().progress.borrow()
    }

    #[cfg(test)]
    pub fn layers(&self) -> Layers {
        self.imp().layers.get()
    }

    #[cfg(test)]
    pub fn spotlight(&self) -> Option<FeatureId> {
        self.imp().spotlight.get()
    }

    #[cfg(test)]
    pub fn click_on(&self, at: (f32, f32)) {
        self.click(at);
    }

    /// As if the pointer was over something.
    #[cfg(test)]
    pub fn point_at(&self, hit: Hit) {
        self.imp().pointer.set(Some((200.0, 100.0)));
        self.imp().hovered.set(Some(hit));
        self.imp().hovered_feature.set(None);
        self.emit_by_name::<()>("hovered", &[]);
    }

    /// What was last clicked in a game; announced by "activated".
    pub fn clicked(&self) -> Click {
        self.imp().clicked.borrow().clone()
    }

    /// What has the accent colour around it. Features only have it in a game.
    fn outlined(&self) -> (Option<Hit>, Option<FeatureId>) {
        let answer = self.imp().look.borrow().as_ref().and_then(Look::answer);
        match self.imp().aimed.get().or(answer) {
            Some(Thing::Place(id)) => (Some(Hit::Place(id)), None),
            Some(Thing::Feature(id)) => (None, Some(id)),
            None => (self.imp().selected.get(), None),
        }
    }

    pub fn pointer(&self) -> Option<(f32, f32)> {
        self.imp().pointer.get()
    }

    pub fn set_layers(&self, layers: Layers) {
        self.imp().layers.set(layers);
        self.update_units();
        self.update_hover();
        self.redraw();
    }

    /// Returns to an earlier view at once. The screen is what it was made for.
    pub fn return_to(&self, camera: Camera, screen: Screen) {
        self.stop_flight();
        self.set_camera(camera.settle(screen, self.screen()));
        // The map may still be changing its size or what covers it, as when the pane opens.
        self.imp().wanted.set(Some((camera, screen)));
        self.queue_allocate();
    }

    /// Whether the middle of a box is on the screen and not covered.
    pub fn is_in_view(&self, bbox: [f32; 4]) -> bool {
        self.camera().shows(bbox, self.screen())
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
                to.frame(bbox, map.screen());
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

    /// Whether the map is on its way to somewhere.
    pub fn is_flying(&self) -> bool {
        let flight = self.imp().flight.borrow();
        flight.as_ref().is_some_and(|flight| flight.state() == adw::AnimationState::Playing)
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
        if self.imp().selected_unit.take().is_some() {
            self.outline_unit();
        }
        let atlas = self.imp().atlas.borrow();
        let name = match (hit, atlas.as_deref()) {
            (Some(hit), Some(atlas)) => crate::hover::card_text(&atlas.world, &hit, now()).title,
            _ => tr("World map"),
        };
        self.update_property(&[gtk::accessible::Property::Label(&name)]);
        self.redraw();
    }
}

/// How far the band around the islands of a small country reaches into the sea, in whole pixels. It goes once
/// they are large on the screen. `size` is that of all its land, in projected units.
fn band_reach(size: f32, scale: f32) -> f32 {
    const WIDEST: f32 = 6.0;
    const NARROWS_AT: f32 = 100.0;
    const GONE_AT: f32 = 200.0;
    if size > mesh::SMALL {
        return 0.0;
    }
    (WIDEST * (GONE_AT - size * scale) / (GONE_AT - NARROWS_AT)).clamp(0.0, WIDEST).round()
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
    use atlas_core::fixtures::{playable_world, tiny_world};

    use super::*;

    /// Which features of `playable_world` a game shows while it asks about a group.
    fn shown(marks: &[(u16, Mark)], group: Option<Group>) -> Vec<u16> {
        let w = playable_world();
        let mut features = vec![Mark::Outside; w.features.len()];
        marks.iter().for_each(|(i, mark)| features[usize::from(*i)] = *mark);
        let look = Look { features, group, playing: true, ..Look::default() };
        let all = w.features.iter().enumerate();
        all.filter(|(i, f)| look.shows(FeatureId(*i as u16), f)).map(|(i, _)| i as u16).collect()
    }

    const LAKE: u16 = 0;
    const POND: u16 = 1;
    const RIVER: u16 = 2;
    const PEAK: u16 = 3;
    const SEA: u16 = 4;
    const RANGE: u16 = 7;

    #[test]
    fn what_is_finished_cannot_be_clicked_while_it_shines() {
        let place = |id| Thing::Place(PlaceId(id));
        let marks = vec![Mark::Right, Mark::Open, Mark::Found];
        let look = Look { marks, playing: true, ..Look::default() };
        assert!(look.is_open(place(0)) && look.is_open(place(1)) && !look.is_open(place(2)));
        let look = Look { finished: Some(place(0)), ..look };
        assert!(!look.is_open(place(0)) && look.is_open(place(1)));
        assert!(!Look { playing: false, ..look }.is_open(place(1)));
    }

    #[test]
    fn lakes_and_rivers_are_shown_all_the_time_and_others_while_they_are_asked() {
        let open = [LAKE, RIVER, PEAK, SEA, RANGE].map(|i| (i, Mark::Open));
        assert_eq!(shown(&open, None), [LAKE, RIVER], "a country is asked");
        assert_eq!(shown(&open, Some(Group::Lakes)), [LAKE, RIVER]);
        assert_eq!(shown(&open, Some(Group::Peaks)), [LAKE, RIVER, PEAK]);
        assert_eq!(shown(&open, Some(Group::Seas)), [LAKE, RIVER, SEA]);
        assert_eq!(shown(&open, Some(Group::Ranges)), [LAKE, RIVER, RANGE]);
        assert_eq!(shown(&[(PEAK, Mark::Found)], Some(Group::Peaks)), [PEAK]);
        assert!(shown(&[], Some(Group::Lakes)).is_empty(), "they take no part");
    }

    #[test]
    fn what_a_click_was_about_is_shown_whatever_is_asked_next() {
        for mark in [Mark::Right, Mark::Wrong, Mark::Answer] {
            assert_eq!(shown(&[(PEAK, mark), (POND, mark)], None), [POND, PEAK], "{mark:?}");
        }
    }

    #[test]
    fn small_countries_have_a_band_that_goes_as_they_grow() {
        let reach = [1e3, 1e4, 1.5e4, 2e4, 9e4].map(|scale| band_reach(0.01, scale));
        assert_eq!(reach, [6.0, 6.0, 3.0, 0.0, 0.0]);
        assert_eq!(band_reach(0.05, 1e3), 0.0, "Cuba needs none");
    }

    #[test]
    fn a_look_tells_the_answer_of_a_lost_game() {
        let answer = |marks, features| Look { marks, features, ..Look::default() }.answer();
        let (open, right) = (vec![Mark::Open; 2], vec![Mark::Open, Mark::Answer]);
        assert_eq!(answer(open.clone(), open.clone()), None);
        assert_eq!(answer(right.clone(), open.clone()), Some(Thing::Place(PlaceId(1))));
        assert_eq!(answer(open, right), Some(Thing::Feature(FeatureId(1))));
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn a_game_announces_that_nothing_is_hovered() {
        let map = MapView::default();
        map.set_atlas(
            Arc::new(Atlas::of_today(tiny_world(), Projection::default(), Default::default())),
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
        map.set_look(Some(Look { playing: true, ..Look::default() }));
        assert!(told.get());
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn another_world_has_other_progress() {
        let map = MapView::default();
        let atlas =
            || Arc::new(Atlas::of_today(tiny_world(), Projection::default(), Default::default()));
        map.set_atlas(atlas(), None);
        let levels = Some(vec![Some(Level::Asked(10)), None]);
        map.set_progress(levels.clone());
        map.set_look(Some(Look::default()));
        map.set_look(None);
        assert_eq!(*map.progress(), levels, "a game only covers it");
        map.set_atlas(atlas(), None);
        assert_eq!(*map.progress(), None, "places may have other numbers");
    }
}
