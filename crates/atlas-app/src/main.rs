mod about;
mod bench;
mod choice;
mod game_menu;
mod game_ui;
mod hover;
mod hover_card;
mod i18n;
mod layers;
mod layers_ui;
mod learn_ui;
mod legend;
mod map;
mod mode_ui;
mod pane;
mod pane_view;
mod practice;
mod progress_ui;
mod search_ui;
mod settings;
mod sound;
mod store;
mod timeline;
mod updater;
mod window;
mod year_badge;

use std::time::Instant;

use atlas_core::geography::Group;
use gtk::{gio, glib, prelude::*};

pub const APP_ID: &str = "io.github.yaroslavpanasiuk.Ecumene";

fn main() -> glib::ExitCode {
    let started = Instant::now();
    i18n::init();
    // A group of natural places, to measure the map while a game asks about it.
    let game = std::env::args().find_map(|a| Group::from_id(a.strip_prefix("--bench-game=")?));
    let bench = game.is_some() || std::env::args().any(|a| a == "--bench-pan");
    let flags = if bench { gio::ApplicationFlags::NON_UNIQUE } else { Default::default() };
    let app = adw::Application::builder().application_id(APP_ID).flags(flags).build();
    app.connect_startup(|_| load_style());
    app.set_accels_for_action("win.search", &["<Control>f"]);
    app.set_accels_for_action("win.mode::explore", &["<Control>1"]);
    app.set_accels_for_action("win.mode::history", &["<Control>2"]);
    app.set_accels_for_action("win.mode::learn", &["<Control>3"]);
    app.set_accels_for_action("window.close", &["<Control>w", "<Control>q"]);
    app.connect_activate(move |app| {
        if let Some(window) = app.active_window() {
            window.present();
            return;
        }
        let window = window::Window::new(app, bench);
        window.window.present();
        if bench {
            bench::run(&window.map, started, game);
        }
        // The window owns its contents for as long as it is open.
        let keep = std::cell::RefCell::new(Some(window.clone()));
        window.window.connect_destroy(move |_| {
            keep.take();
        });
    });
    app.run_with_args::<&str>(&[])
}

fn load_style() {
    let css = gtk::CssProvider::new();
    css.load_from_string(include_str!("style.css"));
    if let Some(display) = gtk::gdk::Display::default() {
        let priority = gtk::STYLE_PROVIDER_PRIORITY_APPLICATION;
        gtk::style_context_add_provider_for_display(&display, &css, priority);
    }
}
