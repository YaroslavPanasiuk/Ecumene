//! What red and grey mean.

use atlas_core::spatial::Areas;
use gtk::prelude::*;

use crate::i18n::tr;

pub struct Legend {
    pub root: gtk::Box,
    conflict: gtk::Box,
    disputed: gtk::Box,
}

impl Legend {
    pub fn new() -> Self {
        let conflict = entry("conflict", &tr("Conflict area, approximate"));
        let disputed = entry("disputed", &tr("Disputed"));
        let entries = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(4)
            .margin_top(5)
            .margin_bottom(5)
            .build();
        entries.append(&conflict);
        entries.append(&disputed);
        let root = gtk::Box::builder()
            .halign(gtk::Align::Start)
            .valign(gtk::Align::End)
            .margin_start(12)
            .margin_bottom(12)
            .can_target(false)
            .css_classes(["over-map"])
            .build();
        root.append(&entries);
        Self { root, conflict, disputed }
    }

    /// Explains the areas that are on the map, or disappears.
    pub fn explain(&self, areas: Areas) {
        self.conflict.set_visible(areas.conflicts);
        self.disputed.set_visible(areas.disputes);
        self.root.set_visible(areas.conflicts || areas.disputes);
    }
}

fn entry(class: &str, label: &str) -> gtk::Box {
    let entry = gtk::Box::builder().spacing(8).margin_start(8).margin_end(10).build();
    let swatch = gtk::Box::builder()
        .width_request(18)
        .height_request(12)
        .valign(gtk::Align::Center)
        .css_classes(["swatch", class])
        .build();
    entry.append(&swatch);
    entry.append(&gtk::Label::builder().label(label).css_classes(["caption"]).build());
    entry
}
