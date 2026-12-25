//! The search button and its results.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use atlas_core::model::World;
use atlas_core::search::Found;
use atlas_core::spatial::Hit;
use gtk::{gdk, glib};

use crate::hover::status;
use crate::hover_card::flag_view;
use crate::i18n::tr;
use crate::store::Atlas;

const LIMIT: usize = 8;

pub struct Search {
    pub button: gtk::MenuButton,
    entry: gtk::SearchEntry,
    results: gtk::ListBox,
    empty: gtk::Label,
    found: RefCell<Vec<Hit>>,
    atlas: RefCell<Option<Arc<Atlas>>>,
    choose: Box<dyn Fn(Hit)>,
}

/// What selecting a search result selects on the map.
pub fn target(world: &World, found: Found) -> Hit {
    match found {
        Found::Place(id) => Hit::Place(id),
        Found::Dispute(id) => {
            Hit::Dispute { id, under: world.disputes[id.index()].places.first().copied() }
        }
    }
}

impl Search {
    pub fn new(choose: impl Fn(Hit) + 'static) -> Rc<Self> {
        let entry = gtk::SearchEntry::builder()
            .placeholder_text(tr("Search places"))
            .search_delay(60)
            .width_request(300)
            .build();
        let results = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .visible(false)
            .build();
        let empty = gtk::Label::builder()
            .label(tr("No places found"))
            .css_classes(["dim-label"])
            .visible(false)
            .margin_top(6)
            .margin_bottom(6)
            .build();
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .margin_top(6)
            .margin_bottom(6)
            .margin_start(6)
            .margin_end(6)
            .build();
        content.append(&entry);
        content.append(&results);
        content.append(&empty);
        let popover = gtk::Popover::builder().child(&content).build();
        let button = gtk::MenuButton::builder()
            .icon_name("system-search-symbolic")
            .tooltip_text(tr("Search"))
            .popover(&popover)
            .build();
        let this = Rc::new(Self {
            button,
            entry,
            results,
            empty,
            found: RefCell::default(),
            atlas: RefCell::default(),
            choose: Box::new(choose),
        });
        this.connect(&popover);
        this
    }

    fn connect(self: &Rc<Self>, popover: &gtk::Popover) {
        popover.connect_show(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |_| {
                this.entry.set_text("");
                this.entry.grab_focus();
            }
        ));
        self.entry.connect_search_changed(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |_| this.update()
        ));
        self.entry.connect_activate(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |_| {
                this.update(); // Enter may come before the delayed search.
                this.pick(0);
            }
        ));
        self.entry.connect_stop_search(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |_| this.button.popdown()
        ));
        self.results.connect_row_activated(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |_, row| this.pick(row.index() as usize)
        ));
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to = this)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, _| match this.results.row_at_index(0) {
                Some(first) if matches!(key, gdk::Key::Down | gdk::Key::KP_Down) => {
                    first.grab_focus();
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        ));
        self.entry.add_controller(keys);
    }

    pub fn set_atlas(&self, atlas: Arc<Atlas>) {
        self.atlas.replace(Some(atlas));
        self.update();
    }

    fn pick(&self, index: usize) {
        let hit = self.found.borrow().get(index).copied();
        if let Some(hit) = hit {
            self.button.popdown();
            (self.choose)(hit);
        }
    }

    fn update(&self) {
        let query = self.entry.text();
        let atlas = self.atlas.borrow();
        let hits: Vec<Hit> = atlas
            .iter()
            .flat_map(|a| a.search.find(&query, LIMIT).into_iter().map(|f| target(&a.world, f)))
            .collect();
        self.results.remove_all();
        for hit in &hits {
            if let Some(atlas) = atlas.as_deref() {
                self.results.append(&result_row(&atlas.world, hit));
            }
        }
        self.results.set_visible(!hits.is_empty());
        self.empty.set_visible(hits.is_empty() && !query.trim().is_empty());
        self.found.replace(hits);
    }
}

fn result_row(world: &World, hit: &Hit) -> adw::ActionRow {
    let (title, subtitle, place) = match *hit {
        Hit::Dispute { id, .. } => (&world.disputes[id.index()].name, tr("Disputed area"), None),
        Hit::Place(id) | Hit::Control { under: Some(id), .. } => {
            let p = &world.places[id.index()];
            (&p.name, status(world, p), Some(p))
        }
        Hit::Control { conflict, .. } => {
            (&world.conflicts[conflict.index()].name, tr("Conflict"), None)
        }
    };
    let row = adw::ActionRow::builder()
        .title(title)
        .subtitle(subtitle)
        .use_markup(false)
        .activatable(true)
        .build();
    // Always there, so that names line up. It must not take on the flag's wish to expand.
    let room =
        gtk::Box::builder().width_request(30).hexpand(false).valign(gtk::Align::Center).build();
    if let Some(flag) = place.and_then(|p| flag_view(p, 20.0, 30.0)) {
        flag.set_hexpand(true);
        room.append(&flag);
    }
    row.add_prefix(&room);
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_core::fixtures::tiny_world;
    use atlas_core::model::*;

    #[test]
    fn results_lead_to_the_map() {
        let w = tiny_world();
        assert_eq!(target(&w, Found::Place(PlaceId(2))), Hit::Place(PlaceId(2)));
        let hit = Hit::Dispute { id: DisputeId(0), under: Some(PlaceId(0)) };
        assert_eq!(target(&w, Found::Dispute(DisputeId(0))), hit);
    }
}
