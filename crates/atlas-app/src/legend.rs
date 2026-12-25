//! What red and grey mean.

use gtk::prelude::*;

use crate::i18n::tr;

pub struct Legend {
    pub root: gtk::Box,
    pub conflict: gtk::Box,
}

impl Legend {
    pub fn new() -> Self {
        let conflict = entry("conflict", &tr("Conflict area, approximate"));
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(4)
            .halign(gtk::Align::Start)
            .valign(gtk::Align::End)
            .margin_start(12)
            .margin_bottom(12)
            .can_target(false)
            .css_classes(["legend"])
            .build();
        root.append(&conflict);
        root.append(&entry("disputed", &tr("Disputed")));
        Self { root, conflict }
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
