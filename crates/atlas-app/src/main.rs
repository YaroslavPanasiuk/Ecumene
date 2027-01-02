mod about;
mod bench;
mod choice;
mod country_row;
mod game_menu;
mod game_ui;
mod hover;
mod hover_card;
mod i18n;
mod layers;
mod layers_ui;
mod learn_ui;
mod learner;
mod legend;
mod map;
mod mode_ui;
mod pane;
mod pane_view;
mod played;
mod practice;
mod profiles;
mod profiles_ui;
mod progress_ui;
mod reminder;
mod search_ui;
mod settings;
mod side;
mod sound;
mod store;
mod timeline;
mod updater;
mod window;

use std::time::Instant;

use gtk::{gio, glib, prelude::*};

use bench::Bench;

pub const APP_ID: &str = "io.github.yaroslavpanasiuk.Ecumene";

fn main() -> glib::ExitCode {
    let started = Instant::now();
    i18n::init();
    let bench = std::env::args().find_map(|a| Bench::from_arg(&a));
    let flags =
        if bench.is_some() { gio::ApplicationFlags::NON_UNIQUE } else { Default::default() };
    let app = adw::Application::builder().application_id(APP_ID).flags(flags).build();
    app.connect_startup(|_| load_style());
    app.set_accels_for_action("win.search", &["<Control>f"]);
    app.set_accels_for_action("win.mode::explore", &["<Control>1"]);
    app.set_accels_for_action("win.mode::learn", &["<Control>2"]);
    app.set_accels_for_action("win.history", &["<Control>h"]);
    app.set_accels_for_action("window.close", &["<Control>w", "<Control>q"]);
    app.connect_activate(move |app| {
        if let Some(window) = app.active_window() {
            window.present();
            return;
        }
        let window = window::Window::new(app, bench.is_some());
        window.window.present();
        if let Some(bench) = bench {
            bench::run(&window.map, started, bench);
        }
        // The window owns its contents for as long as it is open.
        let keep = std::cell::RefCell::new(Some(window.clone()));
        window.window.connect_destroy(move |_| {
            keep.take();
        });
    });
    app.run_with_args::<&str>(&[])
}

/// For the display, so it is enough to do this once.
fn load_style() {
    let css = gtk::CssProvider::new();
    css.load_from_string(include_str!("style.css"));
    let icons = include_bytes!(concat!(env!("OUT_DIR"), "/icons.gresource"));
    match gio::Resource::from_data(&glib::Bytes::from_static(icons)) {
        Ok(icons) => gio::resources_register(&icons),
        Err(error) => glib::g_warning!("ecumene", "there are no icons: {error}"),
    }
    if let Some(display) = gtk::gdk::Display::default() {
        let icons = "/io/github/yaroslavpanasiuk/Ecumene/icons";
        gtk::IconTheme::for_display(&display).add_resource_path(icons);
        let priority = gtk::STYLE_PROVIDER_PRIORITY_APPLICATION;
        gtk::style_context_add_provider_for_display(&display, &css, priority);
    }
}
