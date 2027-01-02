//! What belongs to one player: what they know, their scores and their games.

use std::path::{Path, PathBuf};

use gtk::{gio, glib};

use crate::practice::Notebook;
use crate::profiles;
use crate::settings;
use crate::updater::data_dir;

/// The profile of whoever played before there were profiles.
pub const FIRST: &str = "main";

pub struct Learner {
    /// Of their profile.
    pub id: String,
    /// Games and scores.
    pub settings: gio::Settings,
    /// What is known.
    pub notebook: Notebook,
}

impl Learner {
    /// Opens what belongs to a profile.
    pub fn open(id: &str) -> Self {
        let settings = settings::open_personal(id);
        settings::migrate_personal(&settings);
        let notebook = Notebook::open(folder(&data_dir(), id));
        Self { id: id.into(), settings, notebook }
    }
}

/// Deletes what belongs to a profile for good. Tests never touch the files of the user.
pub fn erase(id: &str) {
    let data = if cfg!(test) { std::env::temp_dir().join("ecumene-test") } else { data_dir() };
    if let Err(error) = profiles::erase(&settings::open_personal(id), &data, id) {
        glib::g_warning!("ecumene", "cannot delete what was practised: {error}");
    }
}

/// Where a profile has its files. The first one shares the folder of the app.
pub fn folder(data: &Path, id: &str) -> PathBuf {
    if id == FIRST { data.into() } else { data.join("profiles").join(id) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_profile_stays_in_the_folder_of_the_app() {
        assert_eq!(folder(Path::new("/d"), FIRST), Path::new("/d"));
        assert_eq!(folder(Path::new("/d"), "a"), Path::new("/d/profiles/a"));
    }
}
