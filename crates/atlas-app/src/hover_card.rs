//! The card that follows the pointer.

use atlas_core::geography::FeatureId;
use atlas_core::model::{Place, World};
use atlas_core::spatial::Hit;
use gtk::{gdk, glib, graphene, gsk, prelude::*};

use crate::hover::{CardText, card_text, feature_text, unit_text};
use crate::map::units::UnitId;
use crate::map::{MapView, now};
use crate::progress_ui::level_text;

/// How far the card sits from the pointer.
const GAP: i32 = 14;

#[derive(Clone, Copy, PartialEq)]
enum Shown {
    Hit(Hit),
    Feature(FeatureId),
    Unit(UnitId),
}

pub struct HoverCard {
    pub root: gtk::Box,
    flag: gtk::Picture,
    title: gtk::Label,
    lines: gtk::Label,
    shown: std::cell::Cell<Option<Shown>>,
}

/// A flag from a PNG image, scaled to fit a height and width.
pub fn flag(png: &[u8], height: f32, max_width: f32) -> Option<gdk::Paintable> {
    let texture = gdk::Texture::from_bytes(&glib::Bytes::from(png)).ok()?;
    let (width, height) = fit(texture.width() as f32, texture.height() as f32, height, max_width);
    // The full image is kept, so it stays sharp on dense screens.
    let snapshot = gtk::Snapshot::new();
    let bounds = graphene::Rect::new(0.0, 0.0, width, height);
    snapshot.append_scaled_texture(&texture, gsk::ScalingFilter::Trilinear, &bounds);
    snapshot.to_paintable(Some(&graphene::Size::new(width, height)))
}

/// The flag as a widget of exactly its own size, however much room there is.
pub fn flag_view(png: &[u8], height: f32, max_width: f32) -> Option<adw::Clamp> {
    let flag = flag(png, height, max_width)?;
    let width = flag.intrinsic_width();
    let picture = gtk::Picture::builder().paintable(&flag).can_shrink(false).build();
    Some(
        adw::Clamp::builder()
            .maximum_size(width)
            .tightening_threshold(width)
            .child(&picture)
            .build(),
    )
}

/// In whole pixels, because widgets round up.
fn fit(width: f32, height: f32, max_height: f32, max_width: f32) -> (f32, f32) {
    let scale = (max_height / height).min(max_width / width);
    ((width * scale).round(), (height * scale).round())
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
        let flag = gtk::Picture::builder().can_shrink(false).valign(gtk::Align::Start).build();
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
            .css_classes(["over-map"])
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
        // A feature lies on top of its country.
        let hovered = map.hovered_feature().map(Shown::Feature);
        let hovered = hovered.or(map.hovered_unit().map(Shown::Unit));
        let hovered = hovered.or(map.hovered().map(Shown::Hit));
        let (Some(hovered), Some((x, y))) = (hovered, map.pointer()) else {
            self.root.set_visible(false);
            return;
        };
        if self.shown.replace(Some(hovered)) != Some(hovered) {
            let progress = map.progress();
            let (text, place) = match (hovered, &*progress) {
                // Only what the colours say, as the map asks for the rest.
                (Shown::Hit(Hit::Place(id)), Some(levels)) => {
                    let level = levels.get(id.index()).copied().flatten();
                    let title = world.places[id.index()].name.clone();
                    (CardText { title, lines: vec![level_text(level)] }, None)
                }
                (Shown::Hit(hit), _) => (card_text(world, &hit, now()), place_of(world, &hit)),
                (Shown::Unit(id), _) => {
                    let country = map.country(id.place);
                    let unit = country.as_ref().map(|c| &c.units.units[usize::from(id.unit)]);
                    let name = &world.places[id.place.index()].name;
                    let text = unit.map(|unit| unit_text(name, unit));
                    // The flag of the country would look like that of the unit.
                    (text.unwrap_or(CardText { title: name.clone(), lines: vec![] }), None)
                }
                (Shown::Feature(id), _) => (feature_text(&world.features[id.index()]), None),
            };
            self.title.set_label(&text.title);
            self.lines.set_label(&text.lines.join("\n"));
            let flag = place.and_then(|p| flag(p.flag_png.as_deref()?, 24.0, 40.0));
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

    /// The title, the lines, and whether there is a flag.
    #[cfg(test)]
    pub fn text(&self) -> (String, String, bool) {
        (self.title.label().into(), self.lines.label().into(), self.flag.get_visible())
    }

    /// Forgets the current text, for when the data has changed.
    pub fn reset(&self) {
        self.shown.set(None);
        self.root.set_visible(false);
    }
}

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn flags_keep_their_proportions() {
        assert_eq!(fit(250.0, 125.0, 24.0, 40.0), (40.0, 20.0));
        assert_eq!(fit(100.0, 125.0, 25.0, 40.0), (20.0, 25.0));
    }

    #[test]
    fn flags_have_whole_pixels() {
        assert_eq!(fit(250.0, 167.0, 120.0, 240.0), (180.0, 120.0));
    }
}
