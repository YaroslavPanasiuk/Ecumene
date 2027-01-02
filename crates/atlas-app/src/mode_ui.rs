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

/// What is on a button: a text, or only an icon where there is little room.
#[derive(Clone)]
pub struct Face {
    pub root: gtk::Box,
    icon: gtk::Image,
    pub label: gtk::Label,
}

impl Face {
    pub fn new(icon: &str, label: &str) -> Self {
        let icon = gtk::Image::builder().icon_name(icon).visible(false).build();
        let label = gtk::Label::new(Some(label));
        let root = gtk::Box::builder().halign(gtk::Align::Center).build();
        root.append(&icon);
        root.append(&label);
        Self { root, icon, label }
    }

    pub fn set_narrow(&self, is_narrow: bool) {
        self.icon.set_visible(is_narrow);
        self.label.set_visible(!is_narrow);
    }
}

/// Turns the maps of earlier years on and off.
pub fn history_button(settings: &gio::Settings) -> (gtk::ToggleButton, Face) {
    // Translators: turns on the maps of earlier years.
    let name = tr("History");
    let content = Face::new("document-open-recent-symbolic", &name);
    let button = gtk::ToggleButton::builder()
        .child(&content.root)
        .tooltip_text(tr("Show Maps of Earlier Years"))
        .sensitive(store::has_history())
        .css_classes(["over-map"])
        .build();
    button.update_property(&[gtk::accessible::Property::Label(&name)]);
    settings.bind(settings::HISTORY, &button, "active").no_sensitivity().get().set().build();
    (button, content)
}
