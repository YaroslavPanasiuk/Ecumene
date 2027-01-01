//! Subdivisions of countries in the window.

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use atlas_core::model::PlaceId;

    use super::super::*;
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
        assert!(!w.map.has_units_file() && count(&w, "UKR").is_none());
        w.turn_on(layers::SUBDIVISIONS);
        assert!(wait(|| count(&w, "UKR") == Some(27), 5 * S));
        look_at(&w, "UKR", 0.05);
        assert_eq!(count(&w, "UKR"), None, "it is small now");
        look_at(&w, "UKR", 1.0);
        assert_eq!(count(&w, "UKR"), Some(27), "it was kept");
        w.settings.set_boolean(layers::BORDERS, false).unwrap();
        assert!(!w.map.has_units_file(), "nothing is kept without the layer");
        w.settings.set_boolean(layers::BORDERS, true).unwrap();
        assert!(wait(|| count(&w, "UKR") == Some(27), 5 * S));
        settings::set_mode(&w.settings, Mode::Learn);
        assert!(!w.map.has_units_file(), "Learn has no units");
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
        assert!(!w.map.has_units_file() && count(&w, "UKR").is_none());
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
}
