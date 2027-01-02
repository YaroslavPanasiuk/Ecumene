//! What reminds the player of a country or a part of one after a guess.

use atlas_core::model::Place;
use gtk::{gdk, pango, prelude::*};

use crate::hover_card::flag;
use crate::i18n::{tr, trf};
use crate::side::MARGIN;

/// The height and greatest width of the flag in the card, in pixels.
pub const FLAG: (f32, f32) = (32.0, 48.0);

/// A country or a subdivision as the player should remember it. Where it is, the map shows.
pub struct Profile {
    pub name: String,
    /// That of a subdivision, if the name does not tell it.
    pub country: Option<String>,
    pub capital: Option<String>,
    /// Nothing either if it cannot be shown.
    pub flag: Option<gdk::Paintable>,
}

impl Profile {
    /// Tells only the name.
    pub fn named(name: &str) -> Self {
        Self { name: name.into(), country: None, capital: None, flag: None }
    }

    /// The flag fits into a height and width.
    pub fn of(place: &Place, (height, width): (f32, f32)) -> Self {
        Self {
            name: place.name.clone(),
            country: None,
            capital: place.capital().map(String::from),
            flag: place.flag().and_then(|png| flag(png, height, width)),
        }
    }

    /// Whether there is more to tell than the name.
    pub fn has_facts(&self) -> bool {
        self.capital.is_some() || self.flag.is_some()
    }
}

pub fn capital_text(capital: &str) -> String {
    // Translators: {} is the capital of a country, or of a part of one such as a province, that is named above.
    trf("Capital: {}", &[capital])
}

/// What a place that was just found is, in a corner of the map while the next question is asked.
pub struct Card {
    pub root: gtk::Box,
    flag: gtk::Picture,
    name: gtk::Label,
    country: gtk::Label,
    capital: gtk::Label,
}

impl Card {
    pub fn new() -> Self {
        let text = |class: &str| {
            gtk::Label::builder()
                .xalign(0.0)
                .wrap(true)
                .wrap_mode(pango::WrapMode::WordChar)
                .max_width_chars(28)
                .css_classes([class])
                .build()
        };
        let (name, country, capital) = (text("heading"), text("caption"), text("caption"));
        let texts = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .valign(gtk::Align::Center)
            .build();
        texts.append(&name);
        texts.append(&country);
        texts.append(&capital);
        let flag = gtk::Picture::builder()
            .can_shrink(false)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .alternative_text(tr("Flag"))
            .css_classes(["question-flag"])
            .build();
        // Margins, because some themes remove padding.
        let inside = gtk::Box::builder()
            .spacing(10)
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(12)
            .margin_end(12)
            .build();
        inside.append(&gtk::Image::from_icon_name("object-select-symbolic"));
        inside.append(&flag);
        inside.append(&texts);
        let root = gtk::Box::builder()
            .halign(gtk::Align::Start)
            .valign(gtk::Align::End)
            .margin_start(MARGIN)
            .margin_end(MARGIN)
            .margin_bottom(MARGIN)
            .can_target(false)
            .visible(false)
            .css_classes(["over-map"])
            .build();
        root.append(&inside);
        Self { root, flag, name, country, capital }
    }

    pub fn show(&self, profile: &Profile) {
        self.name.set_label(&profile.name);
        self.country.set_label(profile.country.as_deref().unwrap_or_default());
        self.country.set_visible(profile.country.is_some());
        show_facts(profile, &self.capital, &self.flag);
        self.root.set_visible(true);
    }

    pub fn hide(&self) {
        self.root.set_visible(false);
    }
}

/// Leaves no gap for what is not known.
pub fn show_facts(of: &Profile, capital: &gtk::Label, flag: &gtk::Picture) {
    capital.set_label(&of.capital.as_deref().map(capital_text).unwrap_or_default());
    capital.set_visible(of.capital.is_some());
    flag.set_paintable(of.flag.as_ref());
    flag.set_visible(of.flag.is_some());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_leaves_out_what_is_not_known() {
        assert!(!Profile::named("Laos").has_facts());
        let capital = Some("Vientiane".to_string());
        assert!(Profile { capital, ..Profile::named("Laos") }.has_facts());
        let flag = Some(gdk::Paintable::new_empty(3, 2));
        assert!(Profile { flag, ..Profile::named("Laos") }.has_facts());
    }

    #[test]
    fn a_state_of_an_old_map_has_the_capital_of_its_time() {
        let mut place = atlas_core::fixtures::tiny_world().places.remove(0);
        let today = place.facts.capital.take();
        assert!(today.is_some());
        place.past = Some(atlas_core::model::Past {
            from: 1867,
            to: Some(1918),
            article: String::new(),
            description: String::new(),
            continents: vec![],
            capital: Some("Vienna".into()),
            flag_png: None,
            flag_undated: false,
        });
        assert_eq!(Profile::of(&place, FLAG).capital.as_deref(), Some("Vienna"));
    }
}
