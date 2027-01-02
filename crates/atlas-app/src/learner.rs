//! What belongs to one player: what they know, their scores and their games.

use std::path::{Path, PathBuf};

use gtk::gio;

use crate::practice::Notebook;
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
