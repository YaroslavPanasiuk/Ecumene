//! About and credits.

use adw::prelude::*;

use crate::APP_ID;
use crate::i18n::tr;
use crate::store::Atlas;

const DATA: &str = "Shapes and borders: Natural Earth, public domain.\n\
    Facts: Wikidata, CC0.\n\
    Leaders and areas of control: derived from Wikipedia, CC BY-SA 4.0. \
    The derived areas are available under the same licence.\n\
    Flags: Wikimedia Commons; those that ask for attribution are listed under Credits.";

pub fn present(parent: &impl IsA<gtk::Widget>, atlas: Option<&Atlas>) {
    let about = adw::AboutDialog::builder()
        .application_name("Ecumene")
        .application_icon(APP_ID)
        .version(env!("CARGO_PKG_VERSION"))
        .comments(tr("Political world map"))
        .website("https://github.com/YaroslavPanasiuk/Ecumene")
        .issue_url("https://github.com/YaroslavPanasiuk/Ecumene/issues")
        .license_type(gtk::License::Gpl30)
        .build();
    about.add_legal_section(&tr("Map data"), None, gtk::License::Custom, Some(DATA));
    if let Some(atlas) = atlas {
        about.set_debug_info(&format!("Map data: {}", atlas.world.data_version));
        let credits: Vec<&str> = atlas.world.credits.iter().map(String::as_str).collect();
        if !credits.is_empty() {
            about.add_credit_section(Some(&tr("Flags")), &credits);
        }
    }
    about.present(Some(parent));
}
