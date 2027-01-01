//! The subdivisions of countries that are large enough on the screen. They are loaded when they come into view.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use adw::{prelude::*, subclass::prelude::*};
use atlas_core::format::FormatError;
use atlas_core::game::Mark;
use atlas_core::model::{Place, PlaceId, Pt, World};
use atlas_core::project::Projection;
use atlas_core::spatial::{Hit, outline_distance};
use atlas_core::subdivisions::{State, Units, decode, index};
use gtk::{gio, glib};

use super::MapView;
use super::camera::{Camera, Screen, with_surroundings};
use super::gl::{Renderer, UnitLines};
use super::render::in_view;
use crate::store::{Atlas, Countries};

/// How large a country is on the screen when its units appear, in pixels.
const SHOWN_PX: f32 = 180.0;

/// How many countries stay loaded, unless more are in view.
const KEPT: usize = 60;

/// A subdivision of a place of the current world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UnitId {
    pub place: PlaceId,
    /// Among the units of its country.
    pub unit: u16,
}

/// The units of a country in the projection of the map.
#[derive(Debug)]
pub struct Country {
    pub units: Units,
    pub state: State,
    /// The day whose borders these are.
    pub date: String,
}

struct Known {
    /// Nothing if the place has no units.
    country: Option<Arc<Country>>,
    /// When it was last in view, by `Loaded::now`.
    seen: u64,
}

#[derive(Default)]
pub struct Loaded {
    /// Whether the file is missing or damaged.
    has_failed: bool,
    countries: HashMap<PlaceId, Known>,
    on_their_way: HashSet<PlaceId>,
    now: u64,
}

impl Loaded {
    pub fn get(&self, id: PlaceId) -> Option<&Arc<Country>> {
        self.countries.get(&id)?.country.as_ref()
    }

    /// Those of the places in view that have to be loaded. They count as on their way from now on.
    pub fn wanted(&mut self, in_view: &[PlaceId]) -> Vec<PlaceId> {
        if self.has_failed {
            return vec![];
        }
        self.now += 1;
        let mut missing = Vec::new();
        for id in in_view {
            match self.countries.get_mut(id) {
                Some(known) => known.seen = self.now,
                None if self.on_their_way.insert(*id) => missing.push(*id),
                None => {}
            }
        }
        missing
    }

    /// Keeps a country, or that a place has no units. Returns the countries that had to go for it.
    pub fn insert(&mut self, id: PlaceId, country: Option<Arc<Country>>) -> Vec<PlaceId> {
        self.on_their_way.remove(&id);
        self.countries.insert(id, Known { country, seen: self.now });
        let with_units = self.countries.iter().filter(|(_, known)| known.country.is_some());
        let all: Vec<(u64, PlaceId)> = with_units.map(|(id, known)| (known.seen, *id)).collect();
        let too_many = all.len().saturating_sub(KEPT);
        let mut unseen: Vec<_> = all.into_iter().filter(|(seen, _)| *seen < self.now).collect();
        unseen.sort_unstable_by_key(|(seen, id)| (*seen, id.0));
        let dropped: Vec<PlaceId> = unseen.into_iter().take(too_many).map(|(_, id)| id).collect();
        dropped.iter().for_each(|id| drop(self.countries.remove(id)));
        dropped
    }

    /// Nothing can be loaded, so nothing is asked for again.
    pub fn give_up(&mut self) {
        self.clear();
        self.has_failed = true;
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    fn is_empty(&self) -> bool {
        !self.has_failed && self.now == 0
    }
}

/// Whether a country is large enough to show its units. `scale` is in pixels per projected unit.
pub fn is_shown(size: f32, scale: f32) -> bool {
    size * scale >= SHOWN_PX
}

/// Whether a country of a world of units shows them, by its size alone. `free` is how large the map is without what
/// covers it. A country that is framed is always large enough, in small windows by the second limit.
pub fn is_open([left, bottom, right, top]: [f32; 4], scale: f32, free: (f32, f32)) -> bool {
    const FRAMED: f32 = 0.6;
    const ROUNDING: f32 = 0.5;
    let size = (right - left).max(top - bottom) * scale;
    size + ROUNDING >= SHOWN_PX.min(free.0.min(free.1) * FRAMED)
}

/// A box as large as another one around a point.
fn around([x, y]: Pt, [left, bottom, right, top]: [f32; 4]) -> [f32; 4] {
    let (half, high) = ((right - left) / 2.0, (top - bottom) / 2.0);
    [x - half, y - high, x + half, y + high]
}

/// A box that holds two others.
fn union(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

impl Countries {
    /// Whether a country is large enough in a view to show its units, whatever their marks are.
    pub fn opens(&self, id: PlaceId, camera: &Camera, screen: Screen) -> bool {
        // Nothing could make them larger in the closest view.
        self.frames.len() == 1
            || camera.is_closest(screen)
            || is_open(self.frames[id.index()], camera.scale, screen.free())
    }

    /// What to bring into view to open a closed country after a click on it or beside it. What counts is the unit that
    /// was clicked, or else the nearest one, which may be far from all the rest.
    fn view_with(
        &self,
        world: &World,
        id: PlaceId,
        at: Pt,
        projection: Projection,
        screen: Screen,
    ) -> [f32; 4] {
        let frame = self.frames[id.index()];
        let units = world.parts.iter().flat_map(|parts| parts.home.iter().zip(&parts.far));
        let own = world.places.iter().zip(units).filter(|(_, (home, _))| **home == id);
        let away = |unit: &Place| {
            let land = unit.shape.lods[2].iter().map(|polygon| outline_distance(polygon, at));
            land.fold(f32::MAX, f32::min)
        };
        let nearest = own.map(|(unit, (_, is_far))| (away(unit), unit, *is_far));
        let nearest = nearest.min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((away, unit, is_far)) = nearest else { return frame };
        let is_on = away == 0.0;
        if !is_far && !is_on {
            return frame;
        }
        let [x, y] = if is_on { at } else { unit.shape.label_at };
        let held = union(frame, [x, y, x, y]);
        let held = if is_far { union(held, unit.shape.main_part()) } else { held };
        if self.opens(id, &Camera::framing(held, projection, screen), screen) {
            held
        } else if is_far {
            around([x, y], frame)
        } else {
            frame
        }
    }

    /// What to bring into view to show a unit, given its main part: its country if that has the unit in sight, or
    /// else the unit and what is around it. The country is open there. `is_covered` tells of points of the screen.
    pub fn view_of(
        &self,
        id: PlaceId,
        part: [f32; 4],
        projection: Projection,
        screen: Screen,
        is_covered: impl Fn((f32, f32)) -> bool,
    ) -> [f32; 4] {
        let frame = self.frames[id.index()];
        let middle = [(part[0] + part[2]) / 2.0, (part[1] + part[3]) / 2.0];
        let holds = frame[0] <= part[0]
            && frame[1] <= part[1]
            && frame[2] >= part[2]
            && frame[3] >= part[3];
        let framing = |bbox| Camera::framing(bbox, projection, screen);
        if holds && !is_covered(framing(frame).to_screen(middle, screen.size)) {
            return frame;
        }
        let region = with_surroundings(part);
        if self.opens(id, &framing(region), screen) { region } else { around(middle, frame) }
    }
}

/// A place, and its units with the lines between them if it has any.
type Found = (PlaceId, Option<(Country, UnitLines)>);

/// Slow enough to belong on a worker thread. Takes places with their keys.
fn load(
    bytes: &[u8],
    places: &[(PlaceId, String)],
    projection: Projection,
) -> Result<Vec<Found>, FormatError> {
    let index = index(bytes)?;
    let country = |key: &str| {
        let entry = index.entries.iter().find(|entry| entry.place == key)?;
        if !matches!(entry.state, State::Checked | State::Unchecked) {
            return None;
        }
        let units = decode(bytes, key)
            .inspect_err(|error| glib::g_warning!("ecumene", "no subdivisions of {key}: {error}"))
            .ok()?
            .into_projection(projection);
        let lines = UnitLines::borders(units.units.iter().map(|unit| &unit.shape));
        Some((Country { units, state: entry.state.clone(), date: index.date.clone() }, lines))
    };
    Ok(places.iter().map(|(id, key)| (*id, country(key))).collect())
}

impl MapView {
    /// Whether countries show their units if they are large enough.
    pub fn shows_units(&self) -> bool {
        let imp = self.imp();
        let is_today = imp.atlas.borrow().as_ref().is_some_and(|atlas| atlas.is_today());
        let is_usual = imp.look.borrow().is_none() && imp.progress.borrow().is_none();
        imp.layers.get().subdivisions && is_today && is_usual
    }

    /// The units of a country, if they are on the map now.
    pub fn country_units(&self, id: PlaceId) -> Option<Arc<Country>> {
        let atlas = self.imp().atlas.borrow();
        let size = atlas.as_ref()?.index.size(id);
        let is_shown = self.shows_units() && is_shown(size, self.camera().scale);
        self.imp().units.borrow().get(id).filter(|_| is_shown).cloned()
    }

    /// The countries that show their units now.
    pub(super) fn countries_with_units(&self) -> Vec<(PlaceId, Arc<Country>)> {
        let atlas = self.imp().atlas.borrow();
        let Some(atlas) = atlas.as_ref().filter(|_| self.shows_units()) else { return vec![] };
        let (camera, size) = (self.camera(), self.size());
        let places = atlas.world.places.iter().filter(|p| in_view(&p.shape, &camera, size));
        places.filter_map(|p| Some((p.id, self.country_units(p.id)?))).collect()
    }

    /// Whether each country of a world of units shows them, by its number. Empty for other worlds.
    pub(super) fn open_countries(&self) -> Vec<bool> {
        let atlas = self.imp().atlas.borrow();
        let Some(atlas) = atlas.as_deref() else { return vec![] };
        let (Some(countries), Some(parts)) = (&atlas.countries, &atlas.world.parts) else {
            return vec![];
        };
        let (camera, screen) = (self.camera(), self.screen());
        let all = parts.countries.places.iter();
        let mut open: Vec<bool> =
            all.map(|country| countries.opens(country.id, &camera, screen)).collect();
        let look = self.imp().look.borrow();
        let marks = look.iter().flat_map(|look| &look.marks);
        for (mark, home) in marks.zip(&parts.home) {
            if matches!(mark, Mark::Answer | Mark::Wrong) {
                open[home.index()] = true;
            }
        }
        open
    }

    /// Whether a country of a world of units is open by its size alone, and so stays open without its marks.
    pub fn is_country_large(&self, id: PlaceId) -> bool {
        let atlas = self.imp().atlas.borrow();
        let countries = atlas.as_ref().and_then(|atlas| atlas.countries.as_ref());
        countries.is_some_and(|countries| countries.opens(id, &self.camera(), self.screen()))
    }

    /// Whether a country of a world of units shows them and takes guesses.
    pub fn is_country_open(&self, id: PlaceId) -> bool {
        self.open_countries().get(id.index()).copied().unwrap_or(false)
    }

    /// The closed country that was clicked last, and where. Clicks are announced by "activated".
    pub fn clicked_closed(&self) -> Option<(PlaceId, Pt)> {
        self.imp().clicked_closed.get()
    }

    /// Glides to a closed country to open it. What was clicked of it stays in view.
    pub fn fly_to_closed(&self, id: PlaceId, at: Pt) {
        let atlas = self.imp().atlas.borrow();
        let Some(atlas) = atlas.as_deref() else { return };
        let Some(countries) = &atlas.countries else { return };
        let projection = self.camera().projection;
        self.fly_to(countries.view_with(&atlas.world, id, at, projection, self.screen()));
    }

    /// The countries of a world of units that show them and are in view.
    pub(super) fn open_in_view(&self) -> Vec<PlaceId> {
        let atlas = self.imp().atlas.borrow();
        let Some(atlas) = atlas.as_deref() else { return vec![] };
        let (camera, size) = (self.camera(), self.size());
        let places = atlas.with_coasts().0.iter().zip(self.open_countries());
        let open = places.filter(|(p, is_open)| *is_open && in_view(&p.shape, &camera, size));
        open.map(|(p, _)| p.id).collect()
    }

    /// Prepares the lines between the units of countries that have come into view open. They stay until there is
    /// another world.
    fn update_lines(&self, atlas: Arc<Atlas>) {
        let imp = self.imp();
        let wanted = imp.units.borrow_mut().wanted(&self.open_in_view());
        if wanted.is_empty() {
            return;
        }
        let era = imp.units_era.get();
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = map)]
            self,
            async move {
                let lines = gio::spawn_blocking(move || {
                    let home = atlas.world.parts.iter().flat_map(|parts| &parts.home);
                    let units = || atlas.world.places.iter().zip(home.clone());
                    let of = |id: PlaceId| units().filter(move |(_, home)| **home == id);
                    let lines = |id| UnitLines::borders(of(id).map(|(unit, _)| &unit.shape));
                    wanted.into_iter().map(|id| (id, lines(id))).collect::<Vec<_>>()
                });
                let Ok(lines) = lines.await else { return };
                let imp = map.imp();
                if imp.units_era.get() != era {
                    return;
                }
                if let Some(renderer) = imp.renderer.borrow_mut().as_mut() {
                    imp.area.make_current();
                    lines.into_iter().for_each(|(id, lines)| set_lines(renderer, id, lines));
                }
                map.redraw();
            }
        ));
    }

    /// Keeps what was loaded, and draws it from now on.
    fn add_units(&self, countries: Vec<Found>) {
        let imp = self.imp();
        imp.area.make_current();
        let (mut units, mut renderer) = (imp.units.borrow_mut(), imp.renderer.borrow_mut());
        for (id, found) in countries {
            let (country, lines) = found.unzip();
            let dropped = units.insert(id, country.map(Arc::new));
            let Some(renderer) = renderer.as_mut() else { continue };
            dropped.into_iter().for_each(|id| renderer.clear_units(id));
            if let Some(lines) = lines {
                set_lines(renderer, id, lines);
            }
        }
    }

    /// A country whose units are loaded, however small it is now.
    pub fn country(&self, id: PlaceId) -> Option<Arc<Country>> {
        self.imp().units.borrow().get(id).cloned()
    }

    /// The unit that the pointer is over; changes are announced by "hovered".
    pub fn hovered_unit(&self) -> Option<UnitId> {
        self.imp().hovered_unit.get()
    }

    /// The unit that was last clicked, if it was one; announced by "activated".
    pub fn activated_unit(&self) -> Option<UnitId> {
        self.imp().activated_unit.get()
    }

    pub fn selected_unit(&self) -> Option<UnitId> {
        self.imp().selected_unit.get()
    }

    /// Selects a unit instead of anything else. It is outlined as soon as its country is loaded.
    pub fn select_unit(&self, unit: Option<UnitId>) {
        self.select(None);
        self.imp().selected_unit.set(unit);
        self.update_units();
        self.outline_unit();
    }

    /// Outlines the selected unit, and names it for screen readers.
    pub(super) fn outline_unit(&self) {
        let imp = self.imp();
        let id = imp.selected_unit.get();
        let country = id.and_then(|id| self.country(id.place));
        let unit = id.zip(country.as_ref());
        let unit = unit.and_then(|(id, c)| c.units.units.get(usize::from(id.unit)));
        imp.area.make_current();
        if let Some(renderer) = imp.renderer.borrow_mut().as_mut()
            && let Err(error) = renderer.set_chosen_unit(unit.map(UnitLines::around))
        {
            glib::g_critical!("ecumene", "cannot outline a subdivision: {error:#}");
        }
        if let Some(unit) = unit {
            self.update_property(&[gtk::accessible::Property::Label(&unit.name)]);
        }
        self.redraw();
    }

    /// The unit at a point of the world, given what else is there.
    pub(super) fn unit_at(&self, hit: Option<Hit>, at: Pt) -> Option<UnitId> {
        let Some(Hit::Place(place)) = hit else { return None };
        let unit = self.country_units(place)?.units.at(at)?;
        Some(UnitId { place, unit })
    }

    /// Forgets all units. What is still being loaded will be thrown away.
    pub(super) fn clear_units(&self) {
        let imp = self.imp();
        if !imp.units.borrow().is_empty() {
            imp.units.borrow_mut().clear();
            imp.area.make_current();
            if let Some(renderer) = imp.renderer.borrow_mut().as_mut() {
                renderer.clear_all_units();
            }
            imp.units_era.set(imp.units_era.get().wrapping_add(1));
        }
    }

    /// Starts to load what has come into view, or forgets everything if units are not shown.
    pub(super) fn update_units(&self) {
        let imp = self.imp();
        let of_units = imp.atlas.borrow().clone().filter(|atlas| atlas.countries.is_some());
        if let Some(atlas) = of_units {
            return self.update_lines(atlas);
        }
        if !self.shows_units() {
            if imp.selected_unit.get().is_some() {
                self.select(None);
            }
            imp.hovered_unit.set(None);
            return self.clear_units();
        }
        let Some(atlas) = imp.atlas.borrow().clone() else { return };
        let (camera, size) = (self.camera(), self.size());
        let places = atlas.world.places.iter();
        let chosen = imp.selected_unit.get().map(|id| id.place);
        let places = places.filter(|p| {
            let is_large = is_shown(atlas.index.size(p.id), camera.scale);
            (is_large && in_view(&p.shape, &camera, size)) || chosen == Some(p.id)
        });
        let places: Vec<PlaceId> = places.map(|p| p.id).collect();
        let wanted = imp.units.borrow_mut().wanted(&places);
        if wanted.is_empty() {
            return;
        }
        let key = |id: PlaceId| (id, atlas.world.places[id.index()].key.clone());
        let wanted: Vec<_> = wanted.into_iter().map(key).collect();
        let (era, projection) = (imp.units_era.get(), atlas.projection);
        #[cfg(test)]
        let is_broken = imp.break_units.get();
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = map)]
            self,
            async move {
                let found = gio::spawn_blocking(move || {
                    // Read again each time, which is quick, rather than kept in memory.
                    let file = crate::store::subdivisions()?;
                    #[cfg(test)]
                    let file = if is_broken { b"broken".to_vec() } else { file };
                    anyhow::Ok(load(&file, &wanted, projection)?)
                });
                let Ok(found) = found.await else { return };
                let imp = map.imp();
                if imp.units_era.get() != era {
                    return;
                }
                match found {
                    Ok(countries) => {
                        map.add_units(countries);
                        if map.selected_unit().is_some() {
                            map.outline_unit();
                        }
                    }
                    Err(error) => {
                        // Several countries may have been asked for at once.
                        if !imp.units.borrow().has_failed {
                            glib::g_warning!("ecumene", "no subdivisions: {error:#}");
                        }
                        imp.units.borrow_mut().give_up();
                    }
                }
                map.update_hover();
                map.redraw();
                super::return_memory();
            }
        ));
    }

    /// Puts the pointer somewhere.
    #[cfg(test)]
    pub fn hover_at(&self, at: (f32, f32)) {
        self.imp().pointer.set(Some(at));
        self.update_hover();
    }

    #[cfg(test)]
    pub fn has_units(&self) -> bool {
        !self.imp().units.borrow().is_empty()
    }

    #[cfg(test)]
    pub fn has_given_up_units(&self) -> bool {
        self.imp().units.borrow().has_failed
    }

    /// As if the file was damaged.
    #[cfg(test)]
    pub fn break_units_file(&self) {
        self.imp().break_units.set(true);
    }
}

fn set_lines(renderer: &mut Renderer, id: PlaceId, lines: UnitLines) {
    if let Err(error) = renderer.set_units(id, lines) {
        glib::g_critical!("ecumene", "cannot prepare subdivisions: {error:#}");
    }
}

#[cfg(test)]
pub mod fixtures {
    use atlas_core::fixtures::{shape, square};
    use atlas_core::model::Polygon;
    use atlas_core::subdivisions::Unit;

    /// A square unit with no facts but its type.
    pub fn unit(name: &str, x: f32) -> Unit {
        Unit {
            key: format!("AA-{name}"),
            name: name.into(),
            local_name: None,
            kind: "oblast".into(),
            qid: String::new(),
            capital: None,
            capital_at: None,
            population: None,
            area_km2: None,
            neighbours: vec![],
            shape: shape(vec![Polygon { rings: vec![square(x, 0.0, x + 1.0, 1.0)] }]),
            color: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use atlas_core::continents::{Continent, view_box};
    use atlas_core::spatial::Click;
    use atlas_core::thing::Thing;

    use super::*;
    use crate::map::Look;
    use crate::map::camera::Covered;
    use crate::map::input::click_place;

    fn country() -> Option<Arc<Country>> {
        let units = Units { units: vec![], quiz: vec![] };
        Some(Arc::new(Country { units, state: State::Checked, date: "2026-12-01".into() }))
    }

    fn ids(of: std::ops::Range<usize>) -> Vec<PlaceId> {
        of.map(|i| PlaceId(i as u16)).collect()
    }

    #[test]
    fn loading_asks_once() {
        let mut loaded = Loaded::default();
        let [a, b] = [PlaceId(1), PlaceId(2)];
        assert_eq!(loaded.wanted(&[a, b]), [a, b]);
        assert!(loaded.wanted(&[a, b]).is_empty(), "they are on their way");
        loaded.insert(a, country());
        loaded.insert(b, None);
        assert!(loaded.wanted(&[a, b]).is_empty(), "one is there and the other has none");
        assert!(loaded.get(a).is_some() && loaded.get(b).is_none());
        loaded.clear();
        assert!(loaded.get(a).is_none());
        assert_eq!(loaded.wanted(&[a]), [a]);
    }

    #[test]
    fn what_is_in_view_is_never_dropped() {
        let mut loaded = Loaded::default();
        let many = ids(0..KEPT + 5);
        loaded.wanted(&many);
        for id in &many {
            assert!(loaded.insert(*id, country()).is_empty());
        }
        // The first is seen again later than the others.
        let (again, new) = (many[0], PlaceId(900));
        assert_eq!(loaded.wanted(&[again, new]), [new]);
        let dropped = loaded.insert(new, country());
        assert_eq!(dropped.len(), 6);
        assert!(!dropped.contains(&again) && !dropped.contains(&new));
        assert_eq!(loaded.wanted(&dropped), dropped, "they can come back");
    }

    #[test]
    fn a_country_shows_units_when_it_is_large() {
        assert!(is_shown(0.1, 1800.1));
        assert!(!is_shown(0.1, 1790.0));
    }

    #[test]
    fn a_country_opens_when_it_is_large_enough() {
        let frame = [0.0, 0.0, 1.0, 0.5];
        let open = |scale, free| is_open(frame, scale, free);
        assert_eq!([179.0, 180.0].map(|scale| open(scale, (1200.0, 700.0))), [false, true]);
        assert_eq!([119.0, 120.0].map(|scale| open(scale, (360.0, 200.0))), [false, true]);
    }

    #[test]
    fn a_broken_file_gives_nothing() {
        let asked = [(PlaceId(0), "UKR".to_string())];
        assert!(load(b"broken", &asked, Projection::Mercator).is_err());
        let mut loaded = Loaded::default();
        loaded.give_up();
        assert!(loaded.wanted(&[PlaceId(0), PlaceId(1)]).is_empty());
    }

    #[test]
    fn places_without_units_are_known_to_have_none() {
        let bytes = crate::store::subdivisions().unwrap();
        let asked = ["UKR", "VAT", "XXX"].map(|key| key.to_string());
        let asked: Vec<_> = asked.into_iter().zip(0..).map(|(key, i)| (PlaceId(i), key)).collect();
        let found = load(&bytes, &asked, Projection::Mercator).unwrap();
        let count = |i: usize| found[i].1.as_ref().map(|(country, _)| country.units.units.len());
        assert_eq!([count(0), count(1), count(2)], [Some(27), None, None]);
        assert_eq!(found[0].1.as_ref().unwrap().0.date, "2026-12-01");
    }

    /// Screens with the question over them, and every projection with all countries that can be played.
    fn views(mut look: impl FnMut(&Atlas, Screen)) {
        for projection in Projection::ALL {
            let atlas = crate::store::load_units(projection, None).unwrap();
            for (size, top) in
                [((1280.0, 720.0), 70.0), ((360.0, 300.0), 125.0), ((360.0, 640.0), 125.0)]
            {
                look(&atlas, Screen { size, covered: Covered { top, ..Covered::default() } });
            }
        }
    }

    /// The units of a world with the numbers of their countries, and whether they are far away.
    fn all_units(atlas: &Atlas) -> impl Iterator<Item = (&Place, PlaceId, bool)> {
        let parts = atlas.world.parts.as_ref().unwrap();
        let units = atlas.world.places.iter().zip(&parts.home).zip(&parts.far);
        units.map(|((unit, home), is_far)| (unit, *home, *is_far))
    }

    #[test]
    fn a_closed_country_is_open_on_arrival_and_holds_the_click() {
        let (mut wide, mut apart) = (0, 0);
        views(|atlas, screen| {
            let countries = atlas.countries.as_ref().unwrap();
            // The others take long, and lead to the same view in every projection.
            let is_usual = atlas.projection == Projection::EqualEarth;
            for (unit, home, is_far) in all_units(atlas).filter(|(.., is_far)| *is_far || is_usual)
            {
                let at = unit.shape.label_at;
                let view = countries.view_with(&atlas.world, home, at, atlas.projection, screen);
                let camera = Camera::framing(view, atlas.projection, screen);
                let why = || format!("{} in {:?} at {screen:?}", unit.key, atlas.projection);
                assert!(countries.opens(home, &camera, screen), "{}", why());
                assert!(camera.shows([at[0], at[1], at[0], at[1]], screen), "{}", why());
                let frame = countries.frames[home.index()];
                let holds_frame = view[0] <= frame[0] && view[2] >= frame[2];
                assert!(is_far || view == frame, "{}", why());
                wide += usize::from(is_far && holds_frame);
                apart += usize::from(is_far && !holds_frame);
            }
        });
        assert!(wide > 0 && apart > 0, "{wide} and {apart}");
    }

    /// Clicks at every closed country in a view, at its far units, and so far beside both in four directions. Returns
    /// how many clicks there were, and which of them lead to where the country is closed or out of sight.
    fn click_closed(
        atlas: &Atlas,
        screen: Screen,
        start: Camera,
        beside: &[f32],
    ) -> (usize, Vec<String>) {
        let countries = atlas.countries.as_ref().unwrap();
        let all = &atlas.world.parts.as_ref().unwrap().countries.places;
        let open: Vec<bool> = all.iter().map(|c| countries.opens(c.id, &start, screen)).collect();
        let Screen { size, covered } = screen;
        let is_free =
            |(x, y): (f32, f32)| (0.0..=size.0).contains(&x) && (covered.top..=size.1).contains(&y);
        let far = all_units(atlas).filter(|(.., is_far)| *is_far);
        let far: Vec<(Pt, PlaceId)> = far.map(|(u, home, _)| (u.shape.label_at, home)).collect();
        let targets = all.iter().map(|c| (c.shape.label_at, c.id)).chain(far.iter().copied());
        let beside = beside.iter().flat_map(|d| [(*d, 0.0), (-d, 0.0), (0.0, *d), (0.0, -d)]);
        let offsets: Vec<(f32, f32)> = [(0.0, 0.0)].into_iter().chain(beside).collect();
        let clicks = targets.flat_map(|target| offsets.iter().map(move |offset| (target, *offset)));
        let (mut count, mut lost) = (0, vec![]);
        for ((target, id), (dx, dy)) in clicks {
            let (x, y) = start.to_screen(target, size);
            let to = (x + dx, y + dy);
            let at = start.to_world(to, size);
            if open[id.index()]
                || !is_free(to)
                || click_place(atlas, &open, start.scale, at, |_| true).1 != Some(id)
            {
                continue;
            }
            count += 1;
            let view = countries.view_with(&atlas.world, id, at, atlas.projection, screen);
            let camera = Camera::framing(view, atlas.projection, screen);
            let land = &all[id.index()].shape.lods[2];
            let mut points = land.iter().flat_map(|polygon| polygon.rings.iter().flatten());
            let is_land = |at: Pt| land.iter().any(|polygon| polygon.contains(at));
            let is_seen = points.any(|p| is_free(camera.to_screen(*p, size)))
                || is_land(camera.to_world(screen.middle(), size));
            // Without far units, only land that was clicked can change what is shown.
            let has_far = far.iter().any(|(_, home)| *home == id);
            let is_framed = has_far || is_land(at) || view == countries.frames[id.index()];
            if !countries.opens(id, &camera, screen) || !is_seen || !is_framed {
                lost.push(format!("{} from ({dx}, {dy}) at {size:?}", all[id.index()].key));
            }
        }
        (count, lost)
    }

    #[test]
    fn a_click_beside_a_closed_country_finds_it() {
        const BESIDE: &[f32] = &[2.0, 6.0, 10.0, 14.0];
        // All clicks in all projections would take more than a minute.
        let click_in = |projection: Projection| {
            let atlas = crate::store::load_units(projection, None).unwrap();
            let countries = &atlas.world.parts.as_ref().unwrap().countries;
            let beside = if projection == Projection::EqualEarth { BESIDE } else { &[] };
            let mut views = vec![];
            for (size, top) in [((1280.0, 720.0), 70.0), ((360.0, 300.0), 125.0)] {
                let screen = Screen { size, covered: Covered { top, ..Covered::default() } };
                views.push((screen, Camera::fit(screen, projection)));
                views.extend(Continent::ALL.map(|continent| {
                    let view = view_box(countries, &[continent]);
                    (screen, Camera::framing(view, projection, screen))
                }));
            }
            at_once(views, |(screen, start)| click_closed(&atlas, screen, start, beside))
        };
        let found = at_once(Projection::ALL.to_vec(), click_in);
        let (counts, lost): (Vec<_>, Vec<_>) = found.into_iter().flatten().unzip();
        let (count, lost) = (counts.iter().sum::<usize>(), lost.concat());
        println!("{count} clicks");
        assert!(count > 0 && lost.is_empty(), "{} of {count}: {lost:#?}", lost.len());
    }

    /// Does the same with everything, each in a thread of its own.
    fn at_once<T: Send, R: Send>(all: Vec<T>, run: impl Fn(T) -> R + Sync) -> Vec<R> {
        let run = &run;
        std::thread::scope(|scope| {
            let threads: Vec<_> =
                all.into_iter().map(|one| scope.spawn(move || run(one))).collect();
            threads.into_iter().map(|thread| thread.join().unwrap()).collect()
        })
    }

    #[test]
    fn an_answer_is_seen_in_its_country() {
        let none = |_| false;
        views(|atlas, screen| {
            let countries = atlas.countries.as_ref().unwrap();
            for (unit, home, is_far) in all_units(atlas) {
                let part = unit.shape.main_part();
                let why = || format!("{} in {:?} at {screen:?}", unit.key, atlas.projection);
                let view = countries.view_of(home, part, atlas.projection, screen, none);
                assert!(is_far || view == countries.frames[home.index()], "{}", why());
                // As long an explanation as there can be.
                let end = screen.covered.top + 40.0;
                let below =
                    countries.view_of(home, part, atlas.projection, screen, |(_, y)| y < end);
                let middle = [(part[0] + part[2]) / 2.0, (part[1] + part[3]) / 2.0];
                for (view, top) in [(view, screen.covered.top), (below, end)] {
                    let camera = Camera::framing(view, atlas.projection, screen);
                    assert!(countries.opens(home, &camera, screen), "{}", why());
                    assert!(camera.shows(part, screen), "{}", why());
                    // The map cannot move further than to the edge of the globe.
                    let is_arctic = part[3] > 0.8 * atlas.projection.extent()[1];
                    let (_, y) = camera.to_screen(middle, screen.size);
                    assert!(y >= top || is_arctic, "{}", why());
                }
            }
        });
    }

    /// A map of its own in a window of this size, with the units of some countries, or of all, in a game.
    fn playing(size: (i32, i32), keys: Option<&[String]>) -> (gtk::Window, MapView) {
        let map = MapView::default();
        let window = gtk::Window::builder().decorated(false).child(&map).build();
        window.set_default_size(size.0, size.1);
        window.present();
        assert!(wait(|| map.width() > 0), "the window appears");
        assert_eq!((map.width(), map.height()), size);
        let atlas = crate::store::load_units(Projection::EqualEarth, keys).unwrap();
        let marks = vec![Mark::Open; atlas.world.places.len()];
        map.set_atlas(Arc::new(atlas), None);
        map.set_look(Some(Look { marks, playing: true, ..Look::default() }));
        (window, map)
    }

    fn wait(until: impl Fn() -> bool) -> bool {
        let (context, start) = (glib::MainContext::default(), Instant::now());
        while !until() && start.elapsed() < Duration::from_secs(20) {
            context.iteration(false);
            std::thread::sleep(Duration::from_millis(2));
        }
        until()
    }

    fn atlas(map: &MapView) -> Arc<Atlas> {
        map.imp().atlas.borrow().clone().unwrap()
    }

    fn country_id(map: &MapView, key: &str) -> PlaceId {
        let atlas = atlas(map);
        let keys = &atlas.countries.as_ref().unwrap().keys;
        PlaceId(keys.iter().position(|k| k == key).unwrap() as u16)
    }

    fn frame(map: &MapView, id: PlaceId) {
        let mut camera = map.camera();
        camera.frame(atlas(map).countries.as_ref().unwrap().frames[id.index()], map.screen());
        map.set_camera(camera);
    }

    /// Clicks where the name of a country would be, and returns where that is in the world.
    fn click_country(map: &MapView, id: PlaceId) -> Pt {
        let at = atlas(map).with_coasts().0[id.index()].shape.label_at;
        map.imp().clicks.take(); // It is no double-click.
        map.click_on(map.camera().to_screen(at, map.size()));
        at
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn closed_countries_take_no_guesses() {
        let bytes = crate::store::subdivisions().unwrap();
        let europe = index(&bytes).unwrap().entries.into_iter().filter(|e| e.units > 0);
        let europe = europe.filter(|e| Continent::Europe.has(&e.place));
        let europe: Vec<String> = europe.map(|e| e.place).collect();
        let (window, map) = playing((1280, 720), Some(&europe));
        let slovenia = country_id(&map, "SVN");
        let home = |unit: PlaceId| atlas(&map).world.parts.as_ref().unwrap().home[unit.index()];

        assert!(!map.is_country_open(slovenia));
        let at = click_country(&map, slovenia);
        let (closed, where_to) = map.clicked_closed().unwrap();
        assert_eq!((closed, map.clicked()), (slovenia, Click::default()));
        assert!((where_to[0] - at[0]).hypot(where_to[1] - at[1]) < 1e-3);
        map.hover_at(map.camera().to_screen(at, map.size()));
        assert_eq!(map.imp().aimed.get(), None);
        let cursor = || map.cursor().and_then(|cursor| cursor.name());
        assert_eq!(cursor().as_deref(), Some("pointer"), "it can be clicked");
        map.hover_at((2.0, 2.0));
        assert_eq!(cursor(), None, "there is nothing");

        frame(&map, slovenia);
        assert!(map.is_country_open(slovenia));
        click_country(&map, slovenia);
        let Some(Thing::Place(unit)) = map.clicked().on else { panic!("no unit was clicked") };
        assert_eq!((home(unit), map.clicked_closed()), (slovenia, None));

        // A mistake opens it in any view.
        let mut look = map.imp().look.borrow().clone().unwrap();
        look.marks[unit.index()] = Mark::Answer;
        map.set_camera(Camera::fit(map.screen(), Projection::EqualEarth));
        map.set_look(Some(look));
        assert!(map.is_country_open(slovenia));
        window.destroy();
    }

    /// Labuan is a small island of Malaysia beside Brunei.
    #[gtk::test]
    #[ignore = "needs a display"]
    fn an_islet_wins_over_a_closed_country_nearby() {
        let keys = ["MYS", "BRN"].map(String::from);
        let (window, map) = playing((600, 500), Some(&keys));
        let [malaysia, brunei] = ["MYS", "BRN"].map(|key| country_id(&map, key));
        frame(&map, malaysia);
        assert!(map.is_country_open(malaysia) && !map.is_country_open(brunei));
        let atlas = atlas(&map);
        let labuan = atlas.world.places.iter().find(|unit| unit.key == "MY-15").unwrap();
        let (x, y) = map.camera().to_screen(labuan.shape.label_at, map.size());
        let (places, index) = atlas.with_coasts();
        let parts = atlas.world.parts.as_ref().unwrap();
        let (mut in_water, mut on_land) = (0, 0);
        for (dx, dy) in (-20..=30).flat_map(|dx| (-20..=30).map(move |dy| (dx, dy))) {
            let to = (x + dx as f32, y + dy as f32);
            let at = map.camera().to_world(to, map.size());
            let click = index.click(&parts.countries, at, map.camera().scale, |_| true);
            if click.on != Some(Thing::Place(brunei)) {
                continue;
            }
            map.imp().clicks.take(); // It is no double-click.
            map.click_on(to);
            let closed = map.clicked_closed().map(|(id, _)| id);
            let is_land =
                places[brunei.index()].shape.lods[2].iter().any(|polygon| polygon.contains(at));
            if is_land {
                assert_eq!((closed, map.clicked()), (Some(brunei), Click::default()));
                on_land += 1;
            } else if map.clicked().on == Some(Thing::Place(labuan.id)) {
                assert_eq!(closed, None);
                in_water += 1;
            } else {
                assert!(closed == Some(brunei) || map.clicked().on.is_some());
            }
        }
        assert!(in_water > 0 && on_land > 0, "{in_water} and {on_land}");
        window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn every_country_opens_when_framed() {
        for size in [(1280, 720), (360, 300)] {
            let (window, map) = playing(size, None);
            // As the question and the controls of a game do.
            map.set_covered(Covered { top: 60.0, bottom: 50.0, ..Covered::default() });
            let atlas = atlas(&map);
            let keys = &atlas.countries.as_ref().unwrap().keys;
            for (id, key) in ids(0..keys.len()).into_iter().zip(keys) {
                frame(&map, id);
                assert!(map.is_country_open(id), "{key} at {size:?}");
            }
            window.destroy();
        }
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn lines_between_units_come_with_their_country() {
        let keys = ["JPN", "SVN"].map(String::from);
        let (window, map) = playing((1280, 720), Some(&keys));
        let [japan, slovenia] = ["JPN", "SVN"].map(|key| country_id(&map, key));
        let has_lines = |id| {
            let renderer = map.imp().renderer.borrow();
            renderer.as_ref().is_some_and(|renderer| renderer.has_units(id))
        };
        assert!(!map.is_country_open(japan) && !has_lines(japan));
        frame(&map, japan);
        assert_eq!(map.open_in_view(), [japan]);
        assert!(wait(|| has_lines(japan)) && !has_lines(slovenia));
        window.destroy();

        // The only country is always open.
        let (window, map) = playing((1280, 720), Some(&keys[1..]));
        assert!(map.is_country_open(country_id(&map, "SVN")));
        window.destroy();
    }
}
