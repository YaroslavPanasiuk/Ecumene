//! Subdivisions of countries in the window.

use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use atlas_core::model::PlaceId;

use super::Window;
use crate::map::units::{Country, UnitId};
use crate::pane::{self, Target};

impl Window {
    /// Selects a subdivision and tells about it, if its country is loaded.
    pub(super) fn select_unit(self: &Rc<Self>, id: UnitId) {
        if let Some(country) = self.map.country(id.place) {
            self.show_unit(id, &country);
        }
    }

    /// The country may be from the map before, as long as its place is the same.
    fn show_unit(self: &Rc<Self>, id: UnitId, country: &Country) {
        let Some(atlas) = self.atlas.borrow().clone() else { return };
        self.map.select_unit(Some(id));
        let place = &atlas.world.places[id.place.index()];
        self.show_details(pane::unit_rows(place, country, id.unit), None);
    }

    /// Selects what a link leads to and brings it into view.
    pub(super) fn open_target(self: &Rc<Self>, target: Target) {
        let id = match target {
            Target::Hit(hit) => return self.open(hit),
            Target::Unit(id) => id,
        };
        let Some(country) = self.map.country(id.place) else { return };
        self.show_unit(id, &country);
        self.map.grab_focus(); // For the arrow keys and Escape.
        self.map.fly_to(country.units.units[usize::from(id.unit)].shape.main_part());
    }

    /// The selected unit, its country, and the key of its place, which stays the same in another world.
    pub(super) fn known_unit(&self) -> Option<KnownUnit> {
        let id = self.map.selected_unit().filter(|_| self.side.is_open())?;
        let key = self.atlas.borrow().as_ref()?.world.places[id.place.index()].key.clone();
        Some(KnownUnit { key, number: id.unit, country: self.map.country(id.place)? })
    }

    /// Selects it again if the map still shows subdivisions of its country.
    pub(super) fn restore_unit(self: &Rc<Self>, known: KnownUnit) {
        let atlas = self.atlas.borrow().clone();
        let places = atlas.iter().flat_map(|atlas| &atlas.world.places);
        let place = places.clone().position(|place| place.key == known.key);
        if let Some(place) = place.filter(|_| self.map.shows_units()) {
            let id = UnitId { place: PlaceId(place as u16), unit: known.number };
            self.show_unit(id, &known.country);
        }
    }
}

pub(super) struct KnownUnit {
    key: String,
    number: u16,
    country: Arc<Country>,
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::super::*;
    use super::*;
    use crate::map::camera::Camera;

    const S: Duration = Duration::from_secs(1);

    fn wait(until: impl Fn() -> bool, at_most: Duration) -> bool {
        let (context, start) = (glib::MainContext::default(), Instant::now());
        while !until() && start.elapsed() < at_most {
            context.iteration(false);
            std::thread::sleep(Duration::from_millis(2));
        }
        until()
    }

    /// A window that shows today's world. Each test needs a name of its own.
    fn open(test: &str, subdivisions: bool) -> Rc<Window> {
        assert_eq!(std::env::var("GSETTINGS_BACKEND").as_deref(), Ok("memory"));
        adw::init().unwrap();
        crate::load_style();
        let id = format!("{}.{test}", crate::APP_ID);
        let flags = gio::ApplicationFlags::NON_UNIQUE;
        let app = adw::Application::builder().application_id(id).flags(flags).build();
        app.register(gio::Cancellable::NONE).unwrap();
        let w = Window::new(&app, true);
        w.settings.set_boolean(layers::SUBDIVISIONS, subdivisions).unwrap();
        w.window.present();
        assert!(wait(|| w.atlas.borrow().is_some() && w.map.is_ready(), 20 * S), "the world loads");
        wait(|| false, S / 2);
        w
    }

    fn place(w: &Window, key: &str) -> PlaceId {
        let atlas = w.atlas.borrow().clone().unwrap();
        atlas.world.places.iter().find(|p| p.key == key).unwrap().id
    }

    /// Puts a country in the middle, `zoom` times as large as when it just fits.
    fn look_at(w: &Window, key: &str, zoom: f32) {
        let atlas = w.atlas.borrow().clone().unwrap();
        let shape = &atlas.world.places[place(w, key).index()].shape;
        let mut camera: Camera = w.map.camera();
        camera.frame(shape.main_part(), w.map.screen());
        camera.zoom_at(w.map.screen().middle(), zoom, w.map.screen());
        w.map.set_camera(camera);
    }

    fn count(w: &Window, key: &str) -> Option<usize> {
        w.map.country_units(place(w, key)).map(|country| country.units.units.len())
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn units_load_only_with_the_switch() {
        let w = open("Units", false);
        look_at(&w, "UKR", 1.0);
        wait(|| false, S / 2);
        assert!(!w.map.has_units() && count(&w, "UKR").is_none());
        w.turn_on(layers::SUBDIVISIONS);
        assert!(wait(|| count(&w, "UKR") == Some(27), 5 * S));
        look_at(&w, "UKR", 0.05);
        assert_eq!(count(&w, "UKR"), None, "it is small now");
        look_at(&w, "UKR", 1.0);
        assert_eq!(count(&w, "UKR"), Some(27), "it was kept");
        w.settings.set_boolean(layers::BORDERS, false).unwrap();
        assert!(!w.map.has_units(), "nothing is kept without the layer");
        w.settings.set_boolean(layers::BORDERS, true).unwrap();
        assert!(wait(|| count(&w, "UKR") == Some(27), 5 * S));
        settings::set_mode(&w.settings, Mode::Learn);
        assert!(!w.map.has_units(), "Learn has no units");
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn a_late_country_is_thrown_away() {
        let w = open("LateUnits", false);
        look_at(&w, "UKR", 1.0);
        w.turn_on(layers::SUBDIVISIONS);
        w.settings.set_boolean(layers::SUBDIVISIONS, false).unwrap();
        wait(|| false, S / 2);
        assert!(!w.map.has_units() && count(&w, "UKR").is_none());
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn a_broken_file_is_read_once() {
        let w = open("BrokenUnits", false);
        w.map.break_units_file();
        look_at(&w, "UKR", 1.0);
        w.turn_on(layers::SUBDIVISIONS);
        wait(|| false, S / 2);
        assert!(count(&w, "UKR").is_none() && w.map.has_given_up_units());
        look_at(&w, "FRA", 1.0);
        wait(|| false, S / 2);
        assert!(count(&w, "FRA").is_none(), "it is not tried again");
        w.window.destroy();
    }

    /// Clicks on a place on the globe, wherever that is on the screen now.
    fn click(w: &Window, lon: f64, lat: f64) {
        let camera = w.map.camera();
        let at = camera.to_screen(camera.projection.project(lon, lat), w.map.size());
        w.map.click_on(at);
    }

    fn selected(w: &Window) -> Option<String> {
        let id = w.map.selected_unit()?;
        Some(w.map.country(id.place)?.units.units[usize::from(id.unit)].key.clone())
    }

    fn open_at(test: &str, key: &str) -> Rc<Window> {
        let w = open(test, true);
        look_at(&w, key, 1.0);
        assert!(wait(|| count(&w, key).is_some(), 5 * S), "its units are there");
        w
    }

    const LVIV: (f64, f64) = (24.03, 49.84);

    #[gtk::test]
    #[ignore = "needs a display"]
    fn a_click_selects_a_unit() {
        let w = open_at("ClickUnit", "UKR");
        click(&w, LVIV.0, LVIV.1);
        assert_eq!(selected(&w).as_deref(), Some("UA-46"));
        assert!(w.map.selected().is_none() && w.side.is_open());
        look_at(&w, "UKR", 0.05);
        assert_eq!(selected(&w).as_deref(), Some("UA-46"), "it stays while it is small");
        click(&w, LVIV.0, LVIV.1);
        assert_eq!(selected(&w), None);
        assert_eq!(w.map.selected(), Some(Hit::Place(place(&w, "UKR"))));
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn disputes_win_over_units() {
        let w = open_at("DisputeUnit", "UKR");
        w.settings.set_boolean(layers::CONFLICTS, false).unwrap();
        click(&w, 34.1, 45.2);
        assert!(matches!(w.map.selected(), Some(Hit::Dispute { .. })), "{:?}", w.map.selected());
        assert_eq!(selected(&w), None);
        w.settings.set_boolean(layers::DISPUTES, false).unwrap();
        click(&w, 34.1, 45.2);
        assert_eq!(selected(&w).as_deref(), Some("UA-43"));
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn a_joined_territory_selects_its_country() {
        let w = open("JoinedUnit", true);
        let list = atlas_core::lists::CountryList::UnMembers;
        w.settings.set_string(settings::LIST, list.id()).unwrap();
        let is_there = || w.atlas.borrow().as_ref().is_some_and(|atlas| atlas.list == list);
        assert!(wait(is_there, 20 * S));
        look_at(&w, "SUR", 0.3);
        assert!(wait(|| count(&w, "FRA").is_some(), 5 * S));
        click(&w, -53.0, 4.0);
        assert_eq!(w.map.selected(), Some(Hit::Place(place(&w, "FRA"))));
        assert_eq!(selected(&w), None);
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn a_unit_stays_selected_in_another_projection() {
        let w = open_at("ProjectedUnit", "UKR");
        click(&w, LVIV.0, LVIV.1);
        let to = atlas_core::project::Projection::Mercator;
        assert_ne!(w.map.camera().projection, to);
        w.settings.set_string(settings::PROJECTION, to.id()).unwrap();
        assert!(wait(|| w.map.camera().projection == to, 20 * S));
        assert!(wait(|| selected(&w).as_deref() == Some("UA-46"), 5 * S));
        assert!(w.side.is_open());
        let id = w.map.selected_unit().unwrap();
        let country = w.map.country(id.place).unwrap();
        let (x, y) = LVIV;
        assert_eq!(country.units.at(to.project(x, y)), Some(id.unit), "it has moved along");
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn turning_it_off_closes_the_unit() {
        let w = open_at("CloseUnit", "UKR");
        let choose = || {
            assert!(wait(|| count(&w, "UKR").is_some(), 20 * S));
            click(&w, LVIV.0, LVIV.1);
            assert!(selected(&w).is_some() && w.side.is_open());
        };
        for layer in [layers::SUBDIVISIONS, layers::BORDERS] {
            choose();
            w.settings.set_boolean(layer, false).unwrap();
            assert!(w.map.selected_unit().is_none() && !w.side.is_open(), "{layer}");
            w.turn_on(layer);
        }
        choose();
        settings::set_history(&w.settings, true);
        assert!(wait(|| w.atlas.borrow().as_ref().is_some_and(|a| a.year().is_some()), 20 * S));
        assert!(w.map.selected_unit().is_none() && !w.side.is_open(), "History");
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn flying_to_chukotka_frames_its_main_part() {
        let w = open_at("FlyToUnit", "RUS");
        let place = place(&w, "RUS");
        let country = w.map.country(place).unwrap();
        let unit = country.units.units.iter().position(|unit| unit.key == "RU-CHU").unwrap();
        w.open_target(Target::Unit(UnitId { place, unit: unit as u16 }));
        wait(|| false, S);
        assert_eq!(selected(&w).as_deref(), Some("RU-CHU"));
        assert!(w.map.camera().zoom(w.map.size()) > 3.0);
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_card_tells_about_a_unit() {
        let w = open_at("UnitCard", "UKR");
        let camera = w.map.camera();
        w.map.hover_at(camera.to_screen(camera.projection.project(LVIV.0, LVIV.1), w.map.size()));
        let (title, lines, has_flag) = w.card.text();
        assert_eq!((title.as_str(), has_flag), ("Lviv", false));
        assert!(lines.starts_with("Oblast · Ukraine\nLviv · "), "{lines}");
        w.window.destroy();
    }

    /// Shows fewer countries while the pointer is on one whose number is beyond the end of the new list.
    fn list_fewer(w: &Window, key: &str) {
        let list = atlas_core::lists::CountryList::UnMembers;
        let number = place(w, key).index();
        w.settings.set_string(settings::LIST, list.id()).unwrap();
        // As if the pointer came back to the map before the new world is there. So close that the land stays
        // under it when the pane closes and the map moves.
        look_at(w, key, 12.0);
        let label = w.atlas.borrow().as_ref().unwrap().world.places[number].shape.label_at;
        w.map.hover_at(w.map.camera().to_screen(label, w.map.size()));
        assert!(w.map.hovered().is_some());
        let is_there = || w.atlas.borrow().as_ref().is_some_and(|atlas| atlas.list == list);
        assert!(wait(is_there, 20 * S));
        let count = w.atlas.borrow().as_ref().unwrap().world.places.len();
        assert!(number >= count, "{number} would be there by chance: {count}");
        wait(|| false, S / 2);
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn another_list_keeps_a_unit_under_the_pointer() {
        let w = open_at("ListUnit", "JAM");
        let place = place(&w, "JAM");
        w.select_unit(UnitId { place, unit: 3 });
        let key = selected(&w).unwrap();
        list_fewer(&w, "JAM");
        assert!(wait(|| selected(&w).as_ref() == Some(&key), 5 * S), "the same unit");
        assert!(w.side.is_open());
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn another_list_lets_go_of_a_country_under_the_pointer() {
        let w = open("ListCountry", false);
        look_at(&w, "SJM", 1.0);
        w.select(Hit::Place(place(&w, "SJM")));
        list_fewer(&w, "SJM");
        assert!(w.map.selected().is_none() && !w.side.is_open(), "it is not in the list");
        w.window.destroy();
    }
}
