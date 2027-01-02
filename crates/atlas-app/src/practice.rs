//! Keeps what the player knows in a file.

use std::cell::{Ref, RefCell};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::Result;
use atlas_core::progress::Progress;
use gtk::glib;

const FILE: &str = "practice.json";
/// What the file is called while it is written.
const PART: &str = "practice.json.part";
/// What a file that cannot be read is renamed to.
const DAMAGED: &str = "practice.damaged.json";

/// All files that a notebook may have.
pub const FILES: [&str; 3] = [FILE, PART, DAMAGED];

pub struct Notebook {
    /// Nothing is saved without one.
    dir: Option<PathBuf>,
    progress: RefCell<Progress>,
}

impl Notebook {
    /// The one in the folder of a player. Tests get one that is never saved.
    pub fn open(dir: PathBuf) -> Self {
        if cfg!(test) {
            return Self { dir: None, progress: Default::default() };
        }
        Self::open_in(dir)
    }

    fn open_in(dir: PathBuf) -> Self {
        let progress = read(&dir).unwrap_or_else(|error| {
            glib::g_warning!("ecumene", "cannot read what was practised: {error:#}");
            if let Err(error) = fs::rename(dir.join(FILE), dir.join(DAMAGED)) {
                glib::g_warning!("ecumene", "cannot set the damaged file aside: {error}");
            }
            Progress::default()
        });
        Self { dir: Some(dir), progress: RefCell::new(progress) }
    }

    pub fn progress(&self) -> Ref<'_, Progress> {
        self.progress.borrow()
    }

    /// Remembers an answer to the question with this `id`.
    pub fn note(&self, id: &str, is_right: bool) {
        self.progress.borrow_mut().note(id, is_right, glib::real_time() / 1_000_000);
        self.save();
    }

    pub fn reset(&self) {
        self.progress.replace(Progress::default());
        self.save();
    }

    fn save(&self) {
        let Some(dir) = &self.dir else { return };
        if let Err(error) = write(dir, &self.progress()) {
            glib::g_warning!("ecumene", "cannot save what was practised: {error:#}");
        }
    }
}

fn read(dir: &Path) -> Result<Progress> {
    match fs::read(dir.join(FILE)) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Progress::default()),
        Err(error) => Err(error.into()),
    }
}

/// Never leaves half a file. It does not wait for the disk, as this happens during a game.
fn write(dir: &Path, progress: &Progress) -> Result<()> {
    fs::create_dir_all(dir)?;
    let part = dir.join(PART);
    fs::write(&part, serde_json::to_vec(progress)?)?;
    fs::rename(&part, dir.join(FILE))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_remembered_and_can_be_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let open = || Notebook::open_in(dir.path().join("new"));
        let first = open();
        first.note("flag:FRA", false);
        first.note("flag:DEU", true);
        let again = open();
        assert_eq!(*again.progress(), *first.progress());
        assert!(again.progress().is_mistake("flag:FRA"));
        again.reset();
        assert_eq!(*open().progress(), Progress::default());
    }

    #[test]
    fn a_damaged_file_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FILE), b"{\"questions\": {\"fl").unwrap();
        let notebook = Notebook::open_in(dir.path().into());
        assert_eq!(*notebook.progress(), Progress::default());
        notebook.note("flag:FRA", false);
        let kept = fs::read(dir.path().join(DAMAGED)).unwrap();
        assert_eq!(kept, b"{\"questions\": {\"fl");
        assert!(Notebook::open_in(dir.path().into()).progress().is_mistake("flag:FRA"));
    }

    #[test]
    fn a_file_of_another_version_can_be_read() {
        let dir = tempfile::tempdir().unwrap();
        let text = r#"{"questions": {"flag:FRA": {"wrong": 1, "mood": "sad"}}, "more": 1}"#;
        fs::write(dir.path().join(FILE), text).unwrap();
        assert!(Notebook::open_in(dir.path().into()).progress().is_mistake("flag:FRA"));
    }
}
