//! The choice of a country whose subdivisions are asked, and how well they were checked.

use adw::prelude::*;
use atlas_core::setup::{Playable, Setup};
use gtk::glib;

use crate::choice::{self, Choice};
use crate::i18n::{tr, trf};

/// Enough letters for every name to fit in two lines.
const NAME_WIDTH: i32 = 20;

/// A row that chooses one country from a list that can be searched.
pub struct CountryRow {
    pub root: adw::ComboRow,
    /// In the order of the list.
    keys: Vec<String>,
}

impl CountryRow {
    /// Begins with the first country if the one that was `chosen` is not there.
    pub fn new(countries: &[(&Playable, &str)], chosen: Option<&str>) -> Self {
        let mut countries = countries.to_vec();
        countries.sort_by_cached_key(|(_, name)| glib::CollationKey::from(*name));
        let choice = |(country, name): &(&Playable, &str)| Choice {
            name: (*name).into(),
            note: match country.units.len() {
                1 => tr("1 subdivision"),
                // Translators: how many subdivisions a country has.
                count => trf("{} subdivisions", &[&count.to_string()]),
            },
        };
        // Translators: the one country whose subdivisions a game asks.
        let title = tr("Country");
        let root = choice::plain_combo(title, countries.iter().map(choice).collect(), NAME_WIDTH);
        let name = gtk::PropertyExpression::new(
            gtk::StringObject::static_type(),
            None::<&gtk::Expression>,
            "string",
        );
        root.set_expression(Some(&name));
        root.set_enable_search(true);
        root.set_search_match_mode(gtk::StringFilterMatchMode::Substring);
        let keys: Vec<String> = countries.iter().map(|(country, _)| country.key.clone()).collect();
        let at = chosen.and_then(|chosen| keys.iter().position(|key| key == chosen));
        root.set_selected(at.unwrap_or(0) as u32);
        let checked: Vec<bool> = countries.iter().map(|(country, _)| country.is_checked).collect();
        root.bind_property("selected", &root, "subtitle")
            .transform_to(move |_, chosen: u32| {
                let is_checked = checked.get(chosen as usize).is_none_or(|checked| *checked);
                Some(if is_checked { String::new() } else { not_checked() })
            })
            .sync_create()
            .build();
        Self { root, keys }
    }

    pub fn key(&self) -> Option<String> {
        self.keys.get(self.root.selected() as usize).cloned()
    }
}

fn not_checked() -> String {
    // Translators: nobody has compared all subdivisions of a country with other sources yet.
    tr("Not fully checked")
}

/// Such as "32 of 53 countries are not fully checked". Nothing if all are.
pub fn checked_text(setup: &Setup, countries: &[(&Playable, &str)]) -> Option<String> {
    let is_asked = |country: &&Playable| match &setup.country {
        Some(key) => country.key == *key,
        None => setup.continents.iter().any(|continent| continent.has(&country.key)),
    };
    let asked: Vec<&Playable> = countries.iter().map(|(c, _)| *c).filter(is_asked).collect();
    let unchecked = asked.iter().filter(|country| !country.is_checked).count();
    let all = asked.len().to_string();
    match unchecked {
        0 => None,
        _ if setup.country.is_some() => Some(not_checked()),
        1 => Some(trf("1 of {} countries is not fully checked", &[&all])),
        // Translators: of the countries whose subdivisions a game asks. The first number is at least 2.
        _ => Some(trf("{} of {} countries are not fully checked", &[&unchecked.to_string(), &all])),
    }
}

#[cfg(test)]
mod tests {
    use atlas_core::continents::Continent;
    use atlas_core::ready::Ready;
    use atlas_core::setup::Topic;

    use super::*;
    use crate::store::bundled_playable;

    fn units(country: Option<&str>, continents: &[Continent]) -> Setup {
        Setup {
            topics: vec![Topic::Subdivision],
            country: country.map(Into::into),
            continents: continents.to_vec(),
            ..Ready::World.setup()
        }
    }

    #[test]
    fn checked_text_counts_what_is_chosen() {
        let countries = bundled_playable();
        let named: Vec<(&Playable, &str)> = countries.iter().map(|c| (c, &c.key[..])).collect();
        let text =
            |country, continents: &[Continent]| checked_text(&units(country, continents), &named);
        let is_checked = |key: &str| countries.iter().find(|c| c.key == key).unwrap().is_checked;
        assert!(is_checked("UKR"));
        assert_eq!(text(Some("UKR"), &[]), None);
        let africa = "35 of 51 countries are not fully checked";
        assert_eq!(text(None, &[Continent::Africa]).as_deref(), Some(africa));
        let unchecked = countries.iter().find(|c| !c.is_checked).unwrap();
        assert_eq!(text(Some(&unchecked.key), &[]).as_deref(), Some("Not fully checked"));
        assert_eq!(text(None, &[]), None);
        // Each country counts once, also on two continents.
        let all = countries.iter().filter(|c| !c.is_checked).count();
        let world = format!("{all} of 173 countries are not fully checked");
        assert_eq!(text(None, &Continent::ALL), Some(world));
        let two = [(unchecked, "One"), (&countries[0], "Two")];
        let one = Playable { is_checked: true, ..countries[0].clone() };
        let two = [two[0], (&one, two[1].1)];
        let text = checked_text(&units(None, &Continent::ALL), &two);
        assert_eq!(text.as_deref(), Some("1 of 2 countries is not fully checked"));
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn countries_are_in_the_order_of_the_alphabet() {
        adw::init().unwrap();
        let country = |key: &str, count: usize, is_checked| Playable {
            key: key.into(),
            is_checked,
            units: vec![String::new(); count],
        };
        let (japan, chad, peru) =
            (country("JPN", 47, true), country("TCD", 23, false), country("PER", 1, true));
        let countries = [(&japan, "Japan"), (&chad, "Chad"), (&peru, "Peru")];
        let row = CountryRow::new(&countries, Some("JPN"));
        assert_eq!((row.key().as_deref(), row.root.selected()), (Some("JPN"), 1));
        assert_eq!(row.root.subtitle().as_deref(), Some(""));
        row.root.set_selected(0);
        assert_eq!(row.key().as_deref(), Some("TCD"));
        assert_eq!(row.root.subtitle().as_deref(), Some("Not fully checked"));
        assert_eq!(CountryRow::new(&countries, Some("XXX")).key().as_deref(), Some("TCD"));
        assert_eq!(CountryRow::new(&[], None).key(), None);
    }
}
