//! The user's settings.

use atlas_core::project::Projection;
use gtk::{gio, prelude::*};

use crate::APP_ID;

/// Uses the installed schema, or the one compiled with the program when run from the repository.
pub fn open() -> gio::Settings {
    let installed = gio::SettingsSchemaSource::default().and_then(|s| s.lookup(APP_ID, true));
    let schema = installed.or_else(|| {
        let source = gio::SettingsSchemaSource::from_directory(env!("ECUMENE_SCHEMAS"), None, true);
        source.ok()?.lookup(APP_ID, false)
    });
    let schema = schema.expect("the settings schema is installed or was compiled with the program");
    gio::Settings::new_full(&schema, None::<&gio::SettingsBackend>, None)
}

pub fn projection(settings: &gio::Settings) -> Projection {
    Projection::from_id(&settings.string("projection"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_projection_can_be_saved() {
        let schema = include_str!("../data/io.github.yaroslavpanasiuk.Ecumene.gschema.xml");
        let choices: Vec<_> = schema
            .lines()
            .filter_map(|l| l.trim().strip_prefix("<choice value=\"")?.strip_suffix("\"/>"))
            .collect();
        assert_eq!(choices, Projection::ALL.map(Projection::id));
    }
}
