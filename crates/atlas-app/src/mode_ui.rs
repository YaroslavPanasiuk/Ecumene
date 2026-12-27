//! The switcher between today's map, those of earlier years, and games.

use adw::prelude::*;
use gtk::gio;

use crate::i18n::tr;
use crate::settings::{self, Mode};
use crate::store;

fn name(mode: Mode) -> String {
    match mode {
        // Translators: the part of the app with today's map.
        Mode::Explore => tr("Explore"),
        // Translators: the part of the app with maps of earlier years.
        Mode::History => tr("History"),
        // Translators: the part of the app with games.
        Mode::Learn => tr("Learn"),
    }
}

/// Follows the setting and changes it.
pub fn switcher(settings: &gio::Settings) -> adw::ToggleGroup {
    let group = adw::ToggleGroup::new();
    for mode in Mode::ALL {
        let is_there = mode != Mode::History || store::has_history();
        let toggle = adw::Toggle::builder().name(mode.id()).label(name(mode)).enabled(is_there);
        group.add(toggle.build());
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
