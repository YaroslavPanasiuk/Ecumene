//! The side pane.

use std::rc::Rc;

use adw::prelude::*;
use atlas_core::model::World;
use atlas_core::spatial::Hit;
use gtk::glib;

use crate::hover_card::{flag_view, place_of};
use crate::i18n::{tr, trf};
use crate::map::now;
use crate::pane;

pub struct Pane {
    pub root: gtk::ScrolledWindow,
    pub close: gtk::Button,
    content: gtk::Box,
}

impl Pane {
    pub fn new() -> Self {
        let close = gtk::Button::builder()
            .icon_name("window-close-symbolic")
            .tooltip_text(tr("Close"))
            .halign(gtk::Align::End)
            .valign(gtk::Align::Start)
            .margin_top(6)
            .margin_end(6)
            .css_classes(["flat", "circular"])
            .build();
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(18)
            .margin_top(18)
            .margin_bottom(18)
            .margin_start(12)
            .margin_end(12)
            .build();
        let overlay = gtk::Overlay::builder().child(&content).build();
        overlay.add_overlay(&close);
        let root = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .child(&overlay)
            .build();
        Self { root, close, content }
    }

    /// Fills the pane. `follow` is called when a link is chosen.
    pub fn show(&self, world: &World, hit: &Hit, follow: Rc<dyn Fn(Hit)>) {
        while let Some(child) = self.content.first_child() {
            self.content.remove(&child);
        }
        let model = pane::rows(world, hit, now());
        let heading = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let png = place_of(world, hit).and_then(|p| p.flag_png.as_deref());
        if let Some(flag) = png.and_then(|png| flag_view(png, 72.0, 160.0)) {
            flag.set_margin_bottom(6);
            heading.append(&flag);
        }
        let title = text(&model.title, &["title-2"]);
        // Clear of the button to close the pane.
        title.set_margin_start(24);
        title.set_margin_end(24);
        heading.append(&title);
        heading.append(&text(&model.subtitle, &["dim-label"]));
        self.content.append(&heading);
        if let Some(note) = &model.note {
            self.content.append(&text(note, &[]));
        }

        let facts = list();
        for (label, value) in &model.rows {
            let row = adw::ActionRow::builder()
                .title(label)
                .subtitle(value)
                .use_markup(false)
                .subtitle_selectable(true)
                .css_classes(["property"])
                .build();
            facts.append(&row);
        }
        if let Some((name, url)) = &model.source {
            let row = link_row(&trf("Source: {}", &[name]), "external-link-symbolic");
            let url = url.clone();
            row.connect_activated(move |row| {
                let window = row.root().and_downcast::<gtk::Window>();
                gtk::UriLauncher::new(&url).launch(
                    window.as_ref(),
                    gtk::gio::Cancellable::NONE,
                    |result| {
                        if let Err(error) = result {
                            glib::g_warning!("ecumene", "cannot open the source: {error}");
                        }
                    },
                );
            });
            facts.append(&row);
        }
        self.content.append(&facts);

        for (heading, links) in model.links {
            let group = gtk::Box::new(gtk::Orientation::Vertical, 6);
            let title = gtk::Label::builder().label(&heading).xalign(0.0).build();
            title.add_css_class("heading");
            group.append(&title);
            let rows = list();
            for (name, target) in links {
                let row = link_row(&name, "go-next-symbolic");
                let follow = follow.clone();
                row.connect_activated(move |_| follow(target));
                rows.append(&row);
            }
            group.append(&rows);
            self.content.append(&group);
        }
        self.root.vadjustment().set_value(0.0);
    }
}

fn text(label: &str, classes: &[&str]) -> gtk::Label {
    gtk::Label::builder()
        .label(label)
        .wrap(true)
        .justify(gtk::Justification::Center)
        .css_classes(classes.to_vec())
        .build()
}

fn list() -> gtk::ListBox {
    gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build()
}

fn link_row(title: &str, icon: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(title).use_markup(false).activatable(true).build();
    row.add_suffix(&gtk::Image::from_icon_name(icon));
    row
}
