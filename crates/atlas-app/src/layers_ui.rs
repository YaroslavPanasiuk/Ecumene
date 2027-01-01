//! The popover on the map to choose what it shows.

use adw::prelude::*;
use atlas_core::geography::Layer;
use atlas_core::lists::CountryList;
use atlas_core::project::Projection;
use gtk::{gio, glib};

use crate::choice::{self, Choice};
use crate::hover::{year, year_note};
use crate::i18n::tr;
use crate::layers::{self, key};
use crate::settings as saved;

/// Of the popover's content, in pixels. It has to fit into the narrowest window.
const WIDTH: i32 = 336;

/// Which of the rows that do not always mean something are there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rows {
    pub todays_borders: bool,
    /// What counts as a country.
    pub list: bool,
    pub subdivisions: bool,
    /// Disputes and conflicts.
    pub areas: bool,
}

pub fn rows(is_old: bool) -> Rows {
    Rows { todays_borders: is_old, list: !is_old, subdivisions: !is_old, areas: !is_old }
}

pub fn popover(settings: &gio::Settings) -> gtk::Popover {
    let row = |key: &str, title: String, subtitle: String| {
        let row = adw::SwitchRow::builder().title(title).subtitle(subtitle).build();
        settings.bind(key, &row, "active").no_sensitivity().get().set().build();
        row
    };
    let borders =
        row(layers::TODAYS_BORDERS, tr("Today's Borders"), tr("Faint lines over an old map"));
    let map = adw::PreferencesGroup::builder().title(tr("Map")).build();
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
    let subdivisions = row(
        layers::SUBDIVISIONS,
        tr("Subdivisions"),
        tr("States, provinces and the like, once you zoom in"),
    );
    let disputes = row(layers::DISPUTES, tr("Disputed Areas"), tr("Claimed by more than one side"));
    let conflicts =
        row(layers::CONFLICTS, tr("Conflict Areas"), tr("Who holds what in current conflicts"));
    for row in [&subdivisions, &disputes, &conflicts] {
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
    [&projection, &countries].into_iter().for_each(choice::keep_focus);
    show_rows(settings, &borders, &countries, [&subdivisions, &disputes, &conflicts]);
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

/// Shows the rows that mean something, now and whenever old maps are turned on or off.
fn show_rows(
    settings: &gio::Settings,
    borders: &adw::SwitchRow,
    countries: &adw::ComboRow,
    of_today: [&adw::SwitchRow; 3],
) {
    let [subdivisions, disputes, conflicts] = of_today;
    let update = glib::clone!(
        #[weak]
        borders,
        #[weak]
        countries,
        #[weak]
        subdivisions,
        #[weak]
        disputes,
        #[weak]
        conflicts,
        move |settings: &gio::Settings| {
            let shown = rows(saved::is_history(settings));
            borders.set_visible(shown.todays_borders);
            countries.set_visible(shown.list);
            subdivisions.set_visible(shown.subdivisions);
            disputes.set_visible(shown.areas);
            conflicts.set_visible(shown.areas);
        }
    );
    update(settings);
    for key in [saved::MODE, saved::HISTORY] {
        let update = update.clone();
        settings.connect_changed(Some(key), move |settings, _| update(settings));
    }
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
        let today = Rows { todays_borders: false, list: true, subdivisions: true, areas: true };
        assert_eq!(rows(false), today);
        let old = Rows { todays_borders: true, list: false, subdivisions: false, areas: false };
        assert_eq!(rows(true), old);
    }
}
