//! About and credits.

use adw::prelude::*;
use gtk::glib;

use crate::APP_ID;
use crate::i18n::tr;
use crate::store::Atlas;

/// Where the data comes from, as markup.
fn sources(atlas: Option<&Atlas>) -> String {
    let mut lines = vec![
        tr("Shapes, borders and geography: Natural Earth, public domain."),
        tr("Facts: Wikidata, CC0."),
        tr("Flags: Wikimedia Commons. Those that ask for attribution are listed under Credits."),
        tr("Leaders and conflict areas: adapted from Wikipedia, CC BY-SA 4.0. The adapted areas \
            are available under the same licence. They are estimates, based on who holds each town."),
        tr("Borders of earlier years: adapted from Cliopatria, CC BY 4.0."),
        tr("Descriptions of states: adapted from Wikipedia, CC BY-SA 4.0."),
        String::new(),
    ];
    for c in atlas.iter().flat_map(|a| &a.world.conflicts) {
        let (url, name) =
            (glib::markup_escape_text(&c.source_url), glib::markup_escape_text(&c.name));
        lines.push(format!("<a href=\"{url}\">{name}</a>"));
    }
    lines.join("\n")
}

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
    about.add_legal_section(&tr("Map data"), None, gtk::License::Custom, Some(&sources(atlas)));
    if let Some(atlas) = atlas {
        about.set_debug_info(&format!("Map data: {}", atlas.world.data_version));
        let credits: Vec<&str> = atlas.world.credits.iter().map(String::as_str).collect();
        if !credits.is_empty() {
            about.add_credit_section(Some(&tr("Flags")), &credits);
        }
    }
    about.present(Some(parent));
}
