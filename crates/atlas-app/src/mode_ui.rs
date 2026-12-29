//! The switches between the map and games, and between today and earlier years.

use adw::prelude::*;
use gtk::gio;

use crate::i18n::tr;
use crate::settings::{self, Mode};
use crate::store;

fn name(mode: Mode) -> String {
    match mode {
        // Translators: the part of the app with the map.
        Mode::Explore => tr("Explore"),
        // Translators: the part of the app with games.
        Mode::Learn => tr("Learn"),
    }
}

/// Follows the setting and changes it.
pub fn switcher(settings: &gio::Settings) -> adw::ToggleGroup {
    let group = adw::ToggleGroup::new();
    for mode in Mode::ALL {
        group.add(adw::Toggle::builder().name(mode.id()).label(name(mode)).build());
    }
    let weak = settings.downgrade();
    settings
        .bind(settings::MODE, &group, "active-name")
        .no_sensitivity()
        // An empty setting depends on another one.
        .mapping(move |_, _| Some(settings::mode(&weak.upgrade()?).id().to_value()))
        .set_mapping(|id, _| Some(Mode::from_id(id.get().ok()?)?.id().to_variant()))
        .build();
    group
}

/// Turns the maps of earlier years on and off.
pub fn history_button(settings: &gio::Settings) -> gtk::ToggleButton {
    let button = gtk::ToggleButton::builder()
        // Translators: turns on the maps of earlier years.
        .label(tr("History"))
        .tooltip_text(tr("Show Maps of Earlier Years"))
        .sensitive(store::has_history())
        .css_classes(["over-map"])
        .build();
    settings.bind(settings::HISTORY, &button, "active").no_sensitivity().get().set().build();
    button
}
