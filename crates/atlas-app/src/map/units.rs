//! The subdivisions of countries that are large enough on the screen. They are loaded when they come into view.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use adw::{prelude::*, subclass::prelude::*};
use atlas_core::format::FormatError;
use atlas_core::model::{PlaceId, Pt};
use atlas_core::project::Projection;
use atlas_core::spatial::Hit;
use atlas_core::subdivisions::{State, Units, decode, index};
use gtk::{gio, glib};

use super::MapView;
use super::gl::UnitLines;
use super::render::in_view;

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
    file: Option<Arc<Vec<u8>>>,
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
        self.file.is_none() && !self.has_failed && self.now == 0
    }
}

/// Whether a country is large enough to show its units. `scale` is in pixels per projected unit.
pub fn is_shown(size: f32, scale: f32) -> bool {
    size * scale >= SHOWN_PX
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
        let lines = UnitLines::borders(&units);
        Some((Country { units, state: entry.state.clone(), date: index.date.clone() }, lines))
    };
    Ok(places.iter().map(|(id, key)| (*id, country(key))).collect())
}

impl MapView {
    /// Whether countries show their units if they are large enough.
    pub fn shows_units(&self) -> bool {
        let imp = self.imp();
        let is_today = imp.atlas.borrow().as_ref().is_some_and(|atlas| atlas.year().is_none());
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
            if let Some(Err(error)) = lines.map(|lines| renderer.set_units(id, lines)) {
                glib::g_critical!("ecumene", "cannot prepare subdivisions: {error:#}");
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
        let file = imp.units.borrow().file.clone();
        #[cfg(test)]
        let file = if imp.break_units.get() { Some(Arc::new(b"broken".to_vec())) } else { file };
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = map)]
            self,
            async move {
                let found = gio::spawn_blocking(move || {
                    let file = match file {
                        Some(file) => file,
                        None => Arc::new(crate::store::subdivisions()?),
                    };
                    let countries = load(&file, &wanted, projection)?;
                    anyhow::Ok((file, countries))
                });
                let Ok(found) = found.await else { return };
                let imp = map.imp();
                if imp.units_era.get() != era {
                    return;
                }
                match found {
                    Ok((file, countries)) => {
                        imp.units.borrow_mut().file = Some(file);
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
    pub fn has_units_file(&self) -> bool {
        self.imp().units.borrow().file.is_some()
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
    use super::*;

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
}
