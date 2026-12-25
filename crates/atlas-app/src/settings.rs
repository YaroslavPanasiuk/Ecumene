//! The user's settings.

use gtk::gio;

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
