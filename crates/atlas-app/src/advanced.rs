//! The window with a switch for everything that the map can show.

use adw::prelude::*;
use atlas_core::geography::Layer;
use atlas_core::history::YEARS;
use atlas_core::lists::CountryList;
use gtk::gio;

use crate::hover::year;
use crate::i18n::tr;
use crate::layers::{self, key};
use crate::{settings as saved, store};

pub fn present(parent: &impl IsA<gtk::Widget>, settings: &gio::Settings) {
    let row = |key: &str, title: String, subtitle: String| {
        let row = adw::SwitchRow::builder().title(title).subtitle(subtitle).build();
        settings.bind(key, &row, "active").no_sensitivity().get().set().build();
        row
    };
    let history = history(settings);
    let borders =
        row(layers::TODAYS_BORDERS, tr("Today's Borders"), tr("Faint lines over an old map"));
    settings
        .bind(saved::YEAR, &borders, "sensitive")
        .get()
        .no_sensitivity()
        .mapping(|year, _| Some(saved::known_year(year.get()?).is_some().to_value()))
        .build();
    history.add(&borders);
    // Translators: heading for countries, disputes and conflicts.
    let political = adw::PreferencesGroup::builder().title(tr("Political")).build();
    political.add(&countries(settings));
    political.add(&row(
        layers::BORDERS,
        tr("Country Borders"),
        tr("Without them, all land has one colour"),
    ));
    political.add(&row(layers::NAMES, tr("Country Names"), String::new()));
    let disputes = row(layers::DISPUTES, tr("Disputed Areas"), tr("Claimed by more than one side"));
    let conflicts =
        row(layers::CONFLICTS, tr("Conflict Areas"), tr("Who holds what in current conflicts"));
    for row in [&disputes, &conflicts] {
        // They are only shown together with borders.
        settings.bind(layers::BORDERS, row, "sensitive").get().no_sensitivity().build();
        political.add(row);
    }
    let geography = adw::PreferencesGroup::builder().title(tr("Geography")).build();
    for layer in Layer::ALL {
        let (title, subtitle) = match layer {
            Layer::Seas => (tr("Seas and Oceans"), tr("Also gulfs, bays and straits")),
            Layer::Lakes => (tr("Lakes"), String::new()),
            Layer::Rivers => (tr("Rivers"), String::new()),
            Layer::Mountains => (tr("Mountains"), tr("Peaks and ranges")),
            Layer::FamousPlaces => {
                (tr("Famous Places"), tr("Deserts, canyons, waterfalls, capes, islands and more"))
            }
        };
        geography.add(&row(key(layer), title, subtitle));
    }
    let page = adw::PreferencesPage::new();
    page.add(&history);
    page.add(&political);
    page.add(&geography);
    let dialog = adw::PreferencesDialog::builder().title(tr("Show on Map")).build();
    dialog.add(&page);
    dialog.present(Some(parent));
}

pub fn list_name(list: CountryList) -> String {
    match list {
        // Translators: the countries and territories in the standard ISO 3166.
        CountryList::Iso => tr("ISO Country Codes"),
        CountryList::UnMembers => tr("UN Members"),
        CountryList::UnStates => tr("UN Members and Observers"),
        // Translators: also those that few or no others recognise.
        CountryList::States => tr("All States"),
        CountryList::Everything => tr("Everything"),
    }
}

/// The choice of which places count as countries.
fn countries(settings: &gio::Settings) -> adw::ComboRow {
    let names = CountryList::ALL.map(list_name);
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let row = adw::ComboRow::builder()
        // Translators: which countries the map shows.
        .title(tr("Countries"))
        .subtitle(tr("Territories that are not listed join their country"))
        .model(&gtk::StringList::new(&names))
        .build();
    settings
        .bind(saved::LIST, &row, "selected")
        .no_sensitivity()
        .mapping(|id, _| {
            let list = CountryList::from_id(id.str()?);
            let row = CountryList::ALL.iter().position(|l| *l == list)?;
            Some((row as u32).to_value())
        })
        .set_mapping(|row, _| {
            let list = CountryList::ALL.get(row.get::<u32>().ok()? as usize)?;
            Some(list.id().to_variant())
        })
        .build();
    // Maps of earlier years have their own states.
    settings
        .bind(saved::YEAR, &row, "sensitive")
        .get()
        .no_sensitivity()
        .mapping(|year, _| Some(saved::known_year(year.get()?).is_none().to_value()))
        .build();
    row
}

/// Today's map, then those of some years.
pub fn map_names(years: &[i32]) -> Vec<String> {
    std::iter::once(tr("Today")).chain(years.iter().map(|y| year(*y))).collect()
}

/// The choice between today's map and those of earlier years.
fn history(settings: &gio::Settings) -> adw::PreferencesGroup {
    let names = map_names(&YEARS);
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let map =
        adw::ComboRow::builder().title(tr("Map")).model(&gtk::StringList::new(&names)).build();
    settings
        .bind(saved::YEAR, &map, "selected")
        .no_sensitivity()
        .mapping(|year, _| {
            let year: i32 = year.get()?;
            let row = YEARS.iter().position(|y| *y == year).map_or(0, |i| i + 1);
            Some((row as u32).to_value())
        })
        .set_mapping(|row, _| {
            let row = row.get::<u32>().ok()? as usize;
            let year = row.checked_sub(1).and_then(|i| YEARS.get(i)).copied();
            Some(year.unwrap_or(0).to_variant())
        })
        .build();
    let group = adw::PreferencesGroup::builder().title(tr("History")).build();
    group.set_sensitive(store::has_history());
    group.add(&map);
    group
}
