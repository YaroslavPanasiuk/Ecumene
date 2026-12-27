//! The popover on the map to choose what it shows.

use adw::prelude::*;
use atlas_core::geography::Layer;
use atlas_core::history::YEARS;
use atlas_core::lists::CountryList;
use atlas_core::project::Projection;
use gtk::{gio, glib};

use crate::choice::{self, Choice};
use crate::hover::{year, year_note};
use crate::i18n::tr;
use crate::layers::{self, key};
use crate::{settings as saved, store};

/// Of the popover's content, in pixels. It has to fit into the narrowest window.
const WIDTH: i32 = 336;

/// Which of the rows that do not always mean something are there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rows {
    pub year: bool,
    pub todays_borders: bool,
    /// What counts as a country.
    pub list: bool,
    /// Disputes and conflicts.
    pub areas: bool,
}

/// By the year of the map, or nothing for today's.
pub fn rows(year: Option<i32>, has_history: bool) -> Rows {
    let is_old = year.is_some();
    Rows { year: has_history, todays_borders: is_old, list: !is_old, areas: !is_old }
}

pub fn popover(settings: &gio::Settings) -> gtk::Popover {
    let row = |key: &str, title: String, subtitle: String| {
        let row = adw::SwitchRow::builder().title(title).subtitle(subtitle).build();
        settings.bind(key, &row, "active").no_sensitivity().get().set().build();
        row
    };
    let year = years(settings);
    let borders =
        row(layers::TODAYS_BORDERS, tr("Today's Borders"), tr("Faint lines over an old map"));
    let map = adw::PreferencesGroup::builder().title(tr("Map")).build();
    map.add(&year);
    map.add(&borders);
    let projection = projections(settings);
    map.add(&projection);
    // Translators: heading for countries, disputes and conflicts.
    let political = adw::PreferencesGroup::builder().title(tr("Political")).build();
    let countries = countries(settings);
    political.add(&countries);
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
    [&year, &projection, &countries].into_iter().for_each(choice::keep_focus);
    show_rows(settings, &year, &borders, &countries, [&disputes, &conflicts]);
    let groups = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(18)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();
    [&map, &political, &geography].into_iter().for_each(|group| groups.append(group));
    let content = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .width_request(WIDTH)
        .child(&groups)
        .build();
    gtk::Popover::builder().child(&content).build()
}

/// Shows the rows that mean something, now and whenever another map is chosen.
fn show_rows(
    settings: &gio::Settings,
    year: &adw::ComboRow,
    borders: &adw::SwitchRow,
    countries: &adw::ComboRow,
    areas: [&adw::SwitchRow; 2],
) {
    let [disputes, conflicts] = areas;
    let update = glib::clone!(
        #[weak]
        year,
        #[weak]
        borders,
        #[weak]
        countries,
        #[weak]
        disputes,
        #[weak]
        conflicts,
        move |settings: &gio::Settings| {
            let shown = rows(saved::year(settings), store::has_history());
            year.set_visible(shown.year);
            borders.set_visible(shown.todays_borders);
            countries.set_visible(shown.list);
            disputes.set_visible(shown.areas);
            conflicts.set_visible(shown.areas);
        }
    );
    update(settings);
    settings.connect_changed(Some(saved::YEAR), move |settings, _| update(settings));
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
    let lists = CountryList::ALL.map(|list| list_name(list).into()).to_vec();
    // Translators: which countries the map shows.
    let row = choice::combo(tr("Countries"), lists);
    row.set_subtitle(&tr("Territories that are not listed join their country"));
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
    row
}

/// Today's map, then those of some years and what they stand for.
pub fn map_choices(years: &[i32]) -> Vec<Choice> {
    let old = years.iter().map(|y| Choice { name: year(*y), note: year_note(*y) });
    std::iter::once(tr("Today").into()).chain(old).collect()
}

/// The choice between today's map and those of earlier years.
fn years(settings: &gio::Settings) -> adw::ComboRow {
    // Translators: the year of the map.
    let map = choice::combo(tr("Year"), map_choices(&YEARS));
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
    map
}

fn projection_name(projection: Projection) -> String {
    match projection {
        Projection::EqualEarth => tr("Equal Earth"),
        Projection::Robinson => tr("Robinson"),
        Projection::WinkelTripel => tr("Winkel Tripel"),
        Projection::NaturalEarth => tr("Natural Earth"),
        Projection::Mollweide => tr("Mollweide"),
        Projection::Mercator => tr("Mercator"),
        Projection::GallPeters => tr("Gall–Peters"),
        Projection::Equirectangular => tr("Equirectangular"),
    }
}

fn projections(settings: &gio::Settings) -> adw::ComboRow {
    let names = Projection::ALL.map(|p| projection_name(p).into()).to_vec();
    // Translators: how the globe is flattened into a map.
    let row = choice::combo(tr("Projection"), names);
    settings
        .bind(saved::PROJECTION, &row, "selected")
        .no_sensitivity()
        .mapping(|id, _| {
            let projection = Projection::from_id(id.str()?);
            let row = Projection::ALL.iter().position(|p| *p == projection)?;
            Some((row as u32).to_value())
        })
        .set_mapping(|row, _| {
            let projection = Projection::ALL.get(row.get::<u32>().ok()? as usize)?;
            Some(projection.id().to_variant())
        })
        .build();
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_rows_that_mean_something_are_there() {
        let today = Rows { year: true, todays_borders: false, list: true, areas: true };
        assert_eq!(rows(None, true), today);
        let old = Rows { year: true, todays_borders: true, list: false, areas: false };
        assert_eq!(rows(Some(1914), true), old);
        assert_eq!(rows(None, false), Rows { year: false, ..today });
    }
}
