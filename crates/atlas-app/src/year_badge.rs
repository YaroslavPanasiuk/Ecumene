//! Tells which year an old map shows, so that it is never taken for today's.

use gtk::prelude::*;

use crate::hover::{year, year_note};
use crate::i18n::tr;
use crate::pane::GOOD_BORDERS;

pub struct YearBadge {
    pub root: gtk::Box,
    year: gtk::Label,
    /// What the year stands for.
    note: gtk::Label,
    estimated: gtk::Label,
}

impl YearBadge {
    pub fn new() -> Self {
        let label = |classes: &[&str]| {
            gtk::Label::builder()
                .wrap(true)
                .justify(gtk::Justification::Center)
                .css_classes(classes)
                .build()
        };
        let (year, note, estimated) =
            (label(&["heading"]), label(&["caption"]), label(&["caption", "dimmed"]));
        estimated.set_label(&tr("Borders are estimates"));
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Start)
            .margin_top(12)
            // Clear of the button beside it in narrow windows.
            .margin_start(60)
            .margin_end(60)
            .can_target(false)
            .visible(false)
            .css_classes(["osd", "year"])
            .build();
        [&year, &note, &estimated].into_iter().for_each(|label| root.append(label));
        Self { root, year, note, estimated }
    }

    /// Nothing for today's map. In a game the note could give an answer away.
    pub fn show(&self, shown: Option<i32>, in_game: bool) {
        self.root.set_visible(shown.is_some());
        self.year.set_label(&shown.map(year).unwrap_or_default());
        let note = shown.filter(|_| !in_game).map(year_note).unwrap_or_default();
        self.note.set_visible(!note.is_empty());
        self.note.set_label(&note);
        self.estimated.set_visible(shown.is_some_and(|year| year < GOOD_BORDERS));
    }

    /// Everything that can be read, line by line.
    #[cfg(test)]
    pub fn text(&self) -> String {
        if !self.root.is_visible() {
            return String::new();
        }
        let labels = [&self.year, &self.note, &self.estimated].into_iter();
        let lines: Vec<_> = labels.filter(|l| l.is_visible()).map(|l| l.label()).collect();
        lines.join("\n")
    }
}
