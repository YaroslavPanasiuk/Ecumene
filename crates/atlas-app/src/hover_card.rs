//! The card that follows the pointer.

use atlas_core::model::{Place, World};
use atlas_core::spatial::Hit;
use gtk::{gdk, glib, prelude::*};

use crate::hover::card_text;
use crate::map::{MapView, now};

/// How far the card sits from the pointer.
const GAP: i32 = 14;

pub struct HoverCard {
    pub root: gtk::Box,
    flag: gtk::Picture,
    title: gtk::Label,
    lines: gtk::Label,
    shown: std::cell::Cell<Option<Hit>>,
}

pub fn flag(place: &Place) -> Option<gdk::Texture> {
    gdk::Texture::from_bytes(&glib::Bytes::from(place.flag_png.as_ref()?)).ok()
}

/// The place whose flag suits a hit: itself, or the one under a disputed or held area.
pub fn place_of<'a>(world: &'a World, hit: &Hit) -> Option<&'a Place> {
    let id = match *hit {
        Hit::Place(id) => Some(id),
        Hit::Dispute { under, .. } | Hit::Control { under, .. } => under,
    };
    id.map(|id| &world.places[id.index()])
}

impl HoverCard {
    pub fn new() -> Self {
        let flag = gtk::Picture::builder()
            .height_request(24)
            .can_shrink(true)
            .content_fit(gtk::ContentFit::Contain)
            .valign(gtk::Align::Start)
            .build();
        let title = gtk::Label::builder().xalign(0.0).css_classes(["heading"]).build();
        let lines = gtk::Label::builder().xalign(0.0).css_classes(["caption"]).build();
        let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
        text.append(&title);
        text.append(&lines);
        let root = gtk::Box::builder()
            .spacing(10)
            .halign(gtk::Align::Start)
            .valign(gtk::Align::Start)
            .can_target(false)
            .visible(false)
            .css_classes(["hover-card"])
            .build();
        // Margins, because some themes remove padding.
        flag.set_margin_start(12);
        text.set_margin_end(12);
        text.set_margin_top(8);
        text.set_margin_bottom(8);
        flag.set_margin_top(10);
        root.append(&flag);
        root.append(&text);
        Self { root, flag, title, lines, shown: Default::default() }
    }

    pub fn follow(&self, map: &MapView, world: &World) {
        let (Some(hit), Some((x, y))) = (map.hovered(), map.pointer()) else {
            self.root.set_visible(false);
            return;
        };
        if self.shown.replace(Some(hit)) != Some(hit) {
            let text = card_text(world, &hit, now());
            self.title.set_label(&text.title);
            self.lines.set_label(&text.lines.join("\n"));
            let flag = place_of(world, &hit).and_then(flag);
            // Without a flag, the text needs the left margin itself.
            self.lines
                .parent()
                .inspect(|t| t.set_margin_start(if flag.is_some() { 0 } else { 12 }));
            self.flag.set_visible(flag.is_some());
            self.flag.set_paintable(flag.as_ref());
        }
        self.root.set_visible(true);
        let (_, size) = self.root.preferred_size();
        // Flips to the other side of the pointer rather than leaving the map.
        let place = |at: f32, length: i32, room: i32| {
            let after = at as i32 + GAP;
            let fits = after + length <= room;
            (if fits { after } else { at as i32 - GAP - length }).clamp(0, (room - length).max(0))
        };
        // The preferred size includes the current margins.
        let width = size.width() - self.root.margin_start();
        let height = size.height() - self.root.margin_top();
        self.root.set_margin_start(place(x, width, map.width()));
        self.root.set_margin_top(place(y, height, map.height()));
    }

    /// Forgets the current text, for when the data has changed.
    pub fn reset(&self) {
        self.shown.set(None);
        self.root.set_visible(false);
    }
}
