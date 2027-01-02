//! The people who learn on this device.

use std::io::{self, ErrorKind};
use std::path::Path;

use gtk::{gio, glib, prelude::*};

use crate::learner::{FIRST, folder};
use crate::practice;

const PROFILES: &str = "profiles";
const PROFILE: &str = "profile";

/// The most characters of a name.
pub const MAX_NAME: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub id: String,
    pub name: String,
}

/// Why a name cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameError {
    Empty,
    TooLong,
    /// Someone else has it, perhaps in another case.
    Taken,
}

/// Everyone, or nobody until a second person was added.
pub fn list(settings: &gio::Settings) -> Vec<Profile> {
    let saved: Vec<(String, String)> = settings.value(PROFILES).get().unwrap_or_default();
    let mut profiles: Vec<Profile> = vec![];
    for (id, name) in saved {
        if is_id(&id) && profiles.iter().all(|other| other.id != id) {
            profiles.push(Profile { id, name });
        }
    }
    profiles
}

/// Ids are parts of paths, and may have been changed by hand.
fn is_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// The id of whoever played last.
pub fn current(settings: &gio::Settings) -> String {
    let (saved, profiles) = (settings.string(PROFILE), list(settings));
    let found = profiles.iter().find(|profile| profile.id == saved).or(profiles.first());
    found.map_or_else(|| FIRST.into(), |profile| profile.id.clone())
}

pub fn select(settings: &gio::Settings, id: &str) {
    warn(settings.set_string(PROFILE, id));
}

/// Gives the name as it is saved.
pub fn check(name: &str, others: &[Profile]) -> Result<String, NameError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(NameError::Empty);
    }
    if name.chars().count() > MAX_NAME {
        return Err(NameError::TooLong);
    }
    let is_same = |other: &Profile| other.name.to_lowercase() == name.to_lowercase();
    if others.iter().any(is_same) { Err(NameError::Taken) } else { Ok(name.into()) }
}

/// Adds someone and gives their id. The first time, whoever played until now needs their `own` name.
pub fn add(settings: &gio::Settings, own: Option<&str>, name: &str) -> Result<String, NameError> {
    let (profiles, id) = with_new(list(settings), own, name)?;
    save(settings, profiles);
    Ok(id)
}

/// Whether someone can be added under this name.
pub fn can_add(settings: &gio::Settings, own: Option<&str>, name: &str) -> Result<(), NameError> {
    with_new(list(settings), own, name).map(|_| ())
}

fn with_new(
    mut profiles: Vec<Profile>,
    own: Option<&str>,
    name: &str,
) -> Result<(Vec<Profile>, String), NameError> {
    if profiles.is_empty() {
        let name = check(own.unwrap_or_default(), &[])?;
        profiles.push(Profile { id: FIRST.into(), name });
    }
    let name = check(name, &profiles)?;
    let id = glib::uuid_string_random().to_string();
    profiles.push(Profile { id: id.clone(), name });
    Ok((profiles, id))
}

pub fn rename(settings: &gio::Settings, id: &str, name: &str) -> Result<(), NameError> {
    let mut profiles = list(settings);
    let others: Vec<Profile> = profiles.iter().filter(|other| other.id != id).cloned().collect();
    let name = check(name, &others)?;
    if let Some(profile) = profiles.iter_mut().find(|profile| profile.id == id) {
        profile.name = name;
    }
    save(settings, profiles);
    Ok(())
}

/// Takes someone off the list, unless nobody else is there. What they did stays until `erase`.
pub fn remove(settings: &gio::Settings, id: &str) -> bool {
    let (mut profiles, current) = (list(settings), current(settings));
    if profiles.len() < 2 || profiles.iter().all(|profile| profile.id != id) {
        return false;
    }
    profiles.retain(|profile| profile.id != id);
    if current == id {
        select(settings, &profiles[0].id);
    }
    save(settings, profiles);
    true
}

/// Deletes what someone did for good. The `data` folder is also that of the first profile.
pub fn erase(personal: &gio::Settings, data: &Path, id: &str) -> io::Result<()> {
    if let Some(schema) = personal.settings_schema() {
        schema.list_keys().iter().for_each(|key| personal.reset(key));
    }
    let folder = folder(data, id);
    if id != FIRST {
        return unless_missing(std::fs::remove_dir_all(folder));
    }
    practice::FILES
        .iter()
        .try_for_each(|file| unless_missing(std::fs::remove_file(folder.join(file))))
}

fn unless_missing(result: io::Result<()>) -> io::Result<()> {
    result.or_else(|error| if error.kind() == ErrorKind::NotFound { Ok(()) } else { Err(error) })
}

fn save(settings: &gio::Settings, profiles: Vec<Profile>) {
    let saved: Vec<(String, String)> = profiles.into_iter().map(|p| (p.id, p.name)).collect();
    warn(settings.set_value(PROFILES, &saved.to_variant()));
}

fn warn(result: Result<(), glib::BoolError>) {
    if let Err(error) = result {
        glib::g_warning!("ecumene", "cannot save profiles: {error}");
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::settings::{best, open_in, open_personal_in, record};
    use atlas_core::timing::Score;

    fn in_memory() -> gio::Settings {
        open_in(Some(&gio::memory_settings_backend_new()))
    }

    fn names(settings: &gio::Settings) -> Vec<String> {
        list(settings).into_iter().map(|profile| profile.name).collect()
    }

    fn save_by_hand(settings: &gio::Settings, profiles: &[(&str, &str)]) {
        settings.set_value("profiles", &profiles.to_variant()).unwrap();
    }

    #[test]
    fn nobody_was_added() {
        let settings = in_memory();
        assert_eq!(list(&settings), []);
        assert_eq!(current(&settings), "main");
    }

    #[test]
    fn the_first_person_is_named_with_the_second() {
        let settings = in_memory();
        let id = add(&settings, Some("Olena"), " Taras ").unwrap();
        assert_eq!(names(&settings), ["Olena", "Taras"]);
        assert_eq!(list(&settings)[0].id, "main");
        assert_eq!(list(&settings)[1].id, id);
        assert_eq!(current(&settings), "main");
        select(&settings, &id);
        assert_eq!(current(&settings), id);
        add(&settings, None, "Ira").unwrap();
        assert_eq!(names(&settings), ["Olena", "Taras", "Ira"]);
    }

    #[test]
    fn names_are_checked() {
        let olena = [Profile { id: "main".into(), name: "Олена".into() }];
        assert_eq!(check("", &[]), Err(NameError::Empty));
        assert_eq!(check("  ", &[]), Err(NameError::Empty));
        assert_eq!(check(&"я".repeat(41), &[]), Err(NameError::TooLong));
        assert_eq!(check(&"я".repeat(40), &[]), Ok("я".repeat(40)));
        assert_eq!(check("олена", &olena), Err(NameError::Taken));

        let settings = in_memory();
        assert_eq!(add(&settings, Some("A"), "a"), Err(NameError::Taken));
        assert_eq!(list(&settings), [], "nothing is saved");
        add(&settings, Some("A"), "B").unwrap();
        assert_eq!(rename(&settings, "main", "b"), Err(NameError::Taken));
        assert_eq!(rename(&settings, "main", "a"), Ok(()), "its own name in another case");
        assert_eq!(names(&settings), ["a", "B"]);
    }

    #[test]
    fn the_last_one_stays() {
        let settings = in_memory();
        let id = add(&settings, Some("A"), "B").unwrap();
        select(&settings, &id);
        assert!(remove(&settings, &id));
        assert_eq!(current(&settings), "main");
        assert!(!remove(&settings, "main"));
        assert_eq!(names(&settings), ["A"]);
    }

    #[test]
    fn removing_someone_else_keeps_who_is_playing() {
        let settings = in_memory();
        let id = add(&settings, Some("A"), "B").unwrap();
        select(&settings, &id);
        assert!(!remove(&settings, "nobody"));
        assert!(remove(&settings, "main"));
        assert_eq!(current(&settings), id);
    }

    #[test]
    fn ids_changed_by_hand_are_ignored() {
        let settings = in_memory();
        save_by_hand(
            &settings,
            &[("../x", "A"), ("", "B"), ("a/b", "C"), ("main", "D"), ("main", "E")],
        );
        assert_eq!(names(&settings), ["D"]);
        save_by_hand(&settings, &[("a", "A"), ("main", "D")]);
        settings.set_string("profile", "gone").unwrap();
        assert_eq!(current(&settings), "a");
    }

    #[test]
    fn erasing_the_first_keeps_map_data() {
        let dir = tempfile::tempdir().unwrap();
        let at = |file: &str| -> PathBuf { dir.path().join(file) };
        std::fs::create_dir_all(at("profiles/a")).unwrap();
        for file in
            ["practice.json", "practice.damaged.json", "world.ecu", "profiles/a/practice.json"]
        {
            std::fs::write(at(file), "{}").unwrap();
        }
        let backend = gio::memory_settings_backend_new();
        let [first, other] = ["main", "a"].map(|id| open_personal_in(id, Some(&backend)));
        for personal in [&first, &other] {
            record(personal, "flag:asia", Score { points: 7, millis: None });
        }
        erase(&first, dir.path(), "main").unwrap();
        assert!(!at("practice.json").exists() && !at("practice.damaged.json").exists());
        assert!(at("world.ecu").exists() && at("profiles/a/practice.json").exists());
        assert_eq!(best(&first, "flag:asia").points, 0);
        assert_eq!(best(&other, "flag:asia").points, 7);
        erase(&other, dir.path(), "a").unwrap();
        assert!(!at("profiles/a").exists() && at("world.ecu").exists());
        erase(&other, dir.path(), "a").unwrap();
        erase(&first, dir.path(), "main").unwrap();
    }
}
