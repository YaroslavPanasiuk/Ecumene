//! Keeps the world file up to date.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use atlas_core::format::{FORMAT_VERSION, Manifest, decode, peek_version};
use atlas_core::model::{Place, World};
use sha2::{Digest, Sha256};
use ureq::tls::{TlsConfig, TlsProvider};

const RELEASES: &str = "https://github.com/YaroslavPanasiuk/Ecumene/releases/download/";
const MANIFEST_URL: &str =
    "https://github.com/YaroslavPanasiuk/Ecumene/releases/download/data-latest/manifest.json";
const MAX_MANIFEST: u64 = 64 << 10;
const MAX_FILE: u64 = 30 << 20;
const MONTH: i64 = 30 * 86_400;

const CURRENT: &str = "world.ecu";
const PREVIOUS: &str = "world.previous.ecu";

pub trait Fetch {
    /// Replies larger than `max_bytes` are an error.
    fn get(&self, url: &str, max_bytes: u64) -> Result<Vec<u8>>;
}

/// Fetches over the network. Blocks, so it belongs on a worker thread.
pub struct Https;

impl Fetch for Https {
    fn get(&self, url: &str, max_bytes: u64) -> Result<Vec<u8>> {
        let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).build();
        let config = ureq::Agent::config_builder()
            .https_only(true)
            .tls_config(tls)
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_global(Some(Duration::from_secs(600)))
            .user_agent(concat!("atlas-app/", env!("CARGO_PKG_VERSION")))
            .build();
        let mut reply = ureq::Agent::new_with_config(config).get(url).call()?;
        Ok(reply.body_mut().with_config().limit(max_bytes).read_to_vec()?)
    }
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    UpToDate,
    Updated(Box<World>),
    NeedsNewApp,
    Failed(String),
}

/// Where downloaded data lives.
pub fn data_dir() -> PathBuf {
    gtk::glib::user_data_dir().join("ecumene")
}

/// Whether an automatic check is due. Times are in Unix seconds.
pub fn should_check(now: i64, last: i64, auto: bool, metered: bool) -> bool {
    // A last check in the future means that the clock was wrong then.
    auto && !metered && (last > now || now - last > MONTH)
}

/// Fetches newer data if there is any. Files change only once the new one has proved good.
/// `bundled` is the file that came with the app.
pub fn update(fetch: &dyn Fetch, current: &str, dir: &Path, bundled: &[u8]) -> Outcome {
    try_update(fetch, current, dir, bundled)
        .unwrap_or_else(|error| Outcome::Failed(format!("{error:#}")))
}

fn try_update(fetch: &dyn Fetch, current: &str, dir: &Path, bundled: &[u8]) -> Result<Outcome> {
    let json = fetch.get(MANIFEST_URL, MAX_MANIFEST)?;
    let json: serde_json::Value = serde_json::from_slice(&json).context("reading the manifest")?;
    // Looked at first, because everything else may change with the format.
    let format = json["format"].as_u64().context("the manifest names no format")?;
    if format > u64::from(FORMAT_VERSION) {
        return Ok(Outcome::NeedsNewApp);
    }
    let m: Manifest = serde_json::from_value(json).context("reading the manifest")?;
    // Versions are ISO dates, which sort as text.
    if m.data_version.as_str() <= current {
        return Ok(Outcome::UpToDate);
    }
    let path = m.url.strip_prefix(RELEASES);
    let plain = path.is_some_and(|p| !p.contains("..") && !p.contains(['%', '?', '#', '\\']));
    ensure!(plain, "unexpected address {}", m.url);
    ensure!(m.size <= MAX_FILE, "unexpected size of {} bytes", m.size);
    let bytes = fetch.get(&m.url, m.size)?;
    ensure!(bytes.len() as u64 == m.size, "the size is {} and not {}", bytes.len(), m.size);
    ensure!(sha256(&bytes) == m.sha256, "the checksum does not match");
    let world = decode(&bytes)?;
    if world.data_version != m.data_version {
        bail!("the version is {} and not {}", world.data_version, m.data_version);
    }
    save(&bytes, dir).context("saving the data")?;
    Ok(Outcome::Updated(Box::new(with_missing_parts(world, bundled))))
}

fn save(bytes: &[u8], dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    let part = dir.join("world.ecu.part");
    let mut file = File::create(&part)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    let current = dir.join(CURRENT);
    // A damaged file must not take the place of a good previous one.
    if fs::read(&current).is_ok_and(|old| decode(&old).is_ok()) {
        fs::rename(&current, dir.join(PREVIOUS))?;
    }
    fs::rename(&part, &current)?;
    Ok(())
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// The newest file that can be read: downloaded, the one before, or the one that came with the app.
pub fn load_best(dir: &Path, bundled: &[u8]) -> Result<World> {
    let downloaded = [CURRENT, PREVIOUS].map(|name| fs::read(dir.join(name)).unwrap_or_default());
    let mut files: Vec<&[u8]> = vec![bundled];
    files.extend(downloaded.iter().map(Vec::as_slice));
    files.sort_by_cached_key(|f| std::cmp::Reverse(peek_version(f)));
    let good = files.iter().find_map(|f| decode(f).ok());
    let world = match good {
        Some(world) => world,
        None => decode(bundled)?,
    };
    Ok(with_missing_parts(world, bundled))
}

/// Fills in what the data lacks from the file that came with the app: geography, if the data is from
/// before it had any or has a kind that this version does not know, and where capitals are.
fn with_missing_parts(mut world: World, bundled: &[u8]) -> World {
    let no_features = world.features.is_empty();
    let no_capitals = world.places.iter().all(|p| p.capital_at.is_none());
    if !no_features && !no_capitals {
        return world;
    }
    let Ok(app) = decode(bundled) else { return world };
    if no_capitals {
        for place in &mut world.places {
            // A capital that has changed since is somewhere else.
            let same = |p: &&Place| p.key == place.key && p.facts.capital == place.facts.capital;
            place.capital_at = app.places.iter().find(same).and_then(|p| p.capital_at);
        }
    }
    if no_features {
        world.features = app.features;
    }
    world
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_core::fixtures::tiny_world;
    use atlas_core::format::encode;
    use std::collections::HashMap;

    const DAY: i64 = 86_400;
    const URL: &str =
        "https://github.com/YaroslavPanasiuk/Ecumene/releases/download/data-2027-01-01/world.ecu";

    fn world(version: &str) -> World {
        World { data_version: version.into(), ..tiny_world() }
    }

    /// Answers from memory. Anything else is as if offline.
    #[derive(Default)]
    struct Fake(HashMap<String, Vec<u8>>);

    impl Fetch for Fake {
        fn get(&self, url: &str, max_bytes: u64) -> Result<Vec<u8>> {
            let bytes = self.0.get(url).ok_or_else(|| anyhow::anyhow!("offline"))?;
            anyhow::ensure!(bytes.len() as u64 <= max_bytes, "too large");
            Ok(bytes.clone())
        }
    }

    fn manifest(file: &[u8], version: &str) -> Manifest {
        Manifest {
            format: 1,
            data_version: version.into(),
            url: URL.into(),
            sha256: sha256(file),
            size: file.len() as u64,
        }
    }

    fn serve(m: &Manifest, file: &[u8]) -> Fake {
        let json = serde_json::to_vec(m).unwrap();
        Fake([(MANIFEST_URL.to_string(), json), (m.url.clone(), file.to_vec())].into())
    }

    /// A folder with data from December in it.
    fn folder() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("world.ecu"), encode(&world("2026-12-01"))).unwrap();
        dir
    }

    fn assert_untouched(dir: &tempfile::TempDir) {
        let names: Vec<_> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["world.ecu"]);
        assert_eq!(load_best(dir.path(), b"").unwrap().data_version, "2026-12-01");
    }

    fn fails(fetch: &Fake, because: &str) {
        let dir = folder();
        match update(fetch, "2026-12-01", dir.path(), b"") {
            Outcome::Failed(why) => assert!(why.contains(because), "{why}"),
            other => panic!("{other:?}"),
        }
        assert_untouched(&dir);
    }

    #[test]
    fn checks_monthly() {
        let last = 1_800_000_000;
        assert!(!should_check(last + 29 * DAY, last, true, false));
        assert!(should_check(last + 31 * DAY, last, true, false));
        assert!(!should_check(last + 31 * DAY, last, true, true), "metered");
        assert!(!should_check(last + 31 * DAY, last, false, false), "turned off");
        assert!(should_check(last - DAY, last, true, false), "the clock was wrong last time");
        assert!(should_check(last, 0, true, false), "never checked");
    }

    #[test]
    fn a_new_file_replaces_the_old_one_and_keeps_it() {
        let dir = folder();
        let new = world("2027-01-01");
        let file = encode(&new);
        let outcome =
            update(&serve(&manifest(&file, "2027-01-01"), &file), "2026-12-01", dir.path(), b"");
        assert_eq!(outcome, Outcome::Updated(Box::new(new)));
        assert_eq!(fs::read(dir.path().join("world.ecu")).unwrap(), file);
        let previous = fs::read(dir.path().join("world.previous.ecu")).unwrap();
        assert_eq!(decode(&previous).unwrap().data_version, "2026-12-01");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2, "nothing left over");
    }

    #[test]
    fn the_first_download_creates_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let file = encode(&world("2027-01-01"));
        let fetch = serve(&manifest(&file, "2027-01-01"), &file);
        let inner = dir.path().join("a/ecumene");
        assert!(matches!(update(&fetch, "2026-12-01", &inner, b""), Outcome::Updated(_)));
        assert!(inner.join("world.ecu").exists());
    }

    #[test]
    fn failures_leave_files_alone() {
        let file = encode(&world("2027-01-01"));
        let good = manifest(&file, "2027-01-01");
        fails(&Fake::default(), "offline");
        fails(&serve(&Manifest { sha256: "0".repeat(64), ..good.clone() }, &file), "checksum");
        fails(&serve(&good, &file[..file.len() - 1]), "size");
        fails(&serve(&Manifest { size: 31 << 20, ..good.clone() }, &file), "size");
        fails(&serve(&Manifest { size: 10, ..good }, &file), "too large");
        fails(&serve(&manifest(b"junk", "2027-01-01"), b"junk"), "not an Ecumene");
        fails(&serve(&manifest(&file, "2027-02-01"), &file), "version");
        let fake = Fake([(MANIFEST_URL.to_string(), b"<html>".to_vec())].into());
        fails(&fake, "manifest");
    }

    #[test]
    fn only_files_from_the_releases_are_accepted() {
        let file = encode(&world("2027-01-01"));
        let good = manifest(&file, "2027-01-01");
        for url in [
            "https://example.org/world.ecu",
            "http://github.com/YaroslavPanasiuk/Ecumene/releases/download/x/world.ecu",
            "https://github.com/YaroslavPanasiuk/Ecumene/releases/download/../../../../other/world.ecu",
            "https://github.com/YaroslavPanasiuk/Ecumene/releases/download/%2e%2e/x/world.ecu",
        ] {
            fails(&serve(&Manifest { url: url.into(), ..good.clone() }, &file), "address");
        }
    }

    #[test]
    fn a_newer_format_needs_a_newer_app() {
        let dir = folder();
        let json = br#"{"format": 2, "something": "else"}"#.to_vec();
        let fetch = Fake([(MANIFEST_URL.to_string(), json)].into());
        assert_eq!(update(&fetch, "2026-12-01", dir.path(), b""), Outcome::NeedsNewApp);
        assert_untouched(&dir);
    }

    #[test]
    fn the_same_or_older_data_is_not_downloaded() {
        let dir = folder();
        for version in ["2026-12-01", "2026-11-01"] {
            let mut fetch = serve(&manifest(b"", version), b"");
            fetch.0.remove(URL);
            assert_eq!(update(&fetch, "2026-12-01", dir.path(), b""), Outcome::UpToDate);
        }
        assert_untouched(&dir);
    }

    #[test]
    fn the_newest_readable_file_is_used() {
        let dir = folder();
        let version =
            |bundled: &str| load_best(dir.path(), &encode(&world(bundled))).unwrap().data_version;
        assert_eq!(version("2026-11-01"), "2026-12-01");
        assert_eq!(version("2027-03-01"), "2027-03-01", "after an app upgrade");
        let current = dir.path().join("world.ecu");
        fs::rename(&current, dir.path().join("world.previous.ecu")).unwrap();
        assert_eq!(version("2026-11-01"), "2026-12-01", "previous, when there is no current");
        // Starts like a good file, so that only decoding shows the damage.
        let newer = encode(&world("2027-01-01"));
        fs::write(&current, &newer[..newer.len() - 9]).unwrap();
        assert_eq!(version("2026-11-01"), "2026-12-01", "previous, when current is damaged");
        fs::write(dir.path().join("world.previous.ecu"), b"junk").unwrap();
        assert_eq!(version("2026-11-01"), "2026-11-01", "bundled, when both are damaged");
        assert!(load_best(dir.path(), b"junk").is_err());
    }

    #[test]
    fn data_without_geography_gets_that_of_the_app() {
        let dir = folder();
        let mut newer = world("2027-01-01");
        newer.features.clear();
        fs::write(dir.path().join("world.ecu"), encode(&newer)).unwrap();
        let best = load_best(dir.path(), &encode(&world("2026-12-01"))).unwrap();
        assert_eq!(best.data_version, "2027-01-01");
        assert_eq!(best.features, tiny_world().features);
        assert_eq!(load_best(dir.path(), b"junk").unwrap().data_version, "2027-01-01");
    }

    #[test]
    fn an_update_without_geography_gets_that_of_the_app_at_once() {
        let mut newer = world("2027-01-01");
        newer.features.clear();
        let file = encode(&newer);
        let fetch = serve(&manifest(&file, "2027-01-01"), &file);
        let bundled = encode(&world("2026-12-01"));
        match update(&fetch, "2026-12-01", folder().path(), &bundled) {
            Outcome::Updated(new) => {
                assert_eq!(new.data_version, "2027-01-01");
                assert_eq!(new.features, tiny_world().features);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn data_from_before_capitals_had_positions_gets_those_of_the_app() {
        let app = world("2026-12-01");
        let mut new = world("2027-01-01");
        new.places.iter_mut().for_each(|p| p.capital_at = None);
        new.places[1].facts.capital = Some("Elsewhere".into());
        let file = encode(&new);
        let dir = folder();
        let fetch = serve(&manifest(&file, "2027-01-01"), &file);
        let Outcome::Updated(updated) = update(&fetch, "2026-12-01", dir.path(), &encode(&app))
        else {
            panic!("not updated")
        };
        let loaded = load_best(dir.path(), &encode(&app)).unwrap();
        for w in [&*updated, &loaded] {
            assert_eq!(w.data_version, "2027-01-01");
            assert!(w.places[0].capital_at.is_some());
            assert_eq!(w.places[0].capital_at, app.places[0].capital_at);
            assert_eq!(w.places[1].capital_at, None, "the capital has moved");
        }
    }

    #[test]
    fn data_with_positions_of_capitals_keeps_its_own() {
        let mut new = world("2027-01-01");
        new.places[0].capital_at = None;
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("world.ecu"), encode(&new)).unwrap();
        let loaded = load_best(dir.path(), &encode(&world("2026-12-01"))).unwrap();
        assert_eq!(loaded.places[0].capital_at, None);
        assert_eq!(loaded.places[1].capital_at, new.places[1].capital_at);
    }
}
