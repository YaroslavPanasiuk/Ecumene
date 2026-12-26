//! The window with a switch for everything that the map can show.

use adw::prelude::*;
use atlas_core::geography::Layer;
use gtk::gio;

use crate::i18n::tr;
use crate::layers::{self, key};

pub fn present(parent: &impl IsA<gtk::Widget>, settings: &gio::Settings) {
    let row = |key: &str, title: String, subtitle: String| {
        let row = adw::SwitchRow::builder().title(title).subtitle(subtitle).build();
        settings.bind(key, &row, "active").no_sensitivity().get().set().build();
        row
    };
    // Translators: heading for countries, disputes and conflicts.
    let political = adw::PreferencesGroup::builder().title(tr("Political")).build();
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
    page.add(&political);
    page.add(&geography);
    let dialog = adw::PreferencesDialog::builder().title(tr("Show on Map")).build();
    dialog.add(&page);
    dialog.present(Some(parent));
}
