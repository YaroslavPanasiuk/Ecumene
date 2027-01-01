//! First-level subdivisions of countries: what each country should have, and how that is built.

mod checks;
mod file;
mod fit;
mod osm;
mod page;
pub mod propose;
pub mod watch;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;

use anyhow::{Context, Result, ensure};
use atlas_core::subdivisions::{Entry, Index, State, encode};
use geo::orient::{Direction, Orient};
use geo::{MultiPolygon, Simplify};
use serde::Deserialize;

use crate::corrections::PlaceDraft;
use crate::{cache_dir, http, repo, topology, wikidata, world};
use osm::Unit;
use page::Done;

/// The tolerance of the finest level of detail. That of the countries would make a file of 13 MB instead of 9.
const FINEST: f64 = 4e-9;

/// What `data/subdivisions.toml` says, keyed like the places of the app.
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct List {
    /// The date at which OpenStreetMap is read.
    pub snapshot: String,
    /// Other borders for the countries that name none.
    #[serde(default)]
    pub second: Vec<Second>,
    /// Places without subdivisions.
    #[serde(default)]
    pub none: Vec<Without>,
    pub country: BTreeMap<String, Country>,
}

/// Places that have no subdivisions, all for the same reason.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Without {
    pub places: Vec<String>,
    pub reason: String,
    pub source: String,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Country {
    /// ISO 3166-1 alpha-2, with which the codes of its units begin.
    pub iso: String,
    /// OpenStreetMap's administrative levels, separated by spaces. Empty if all units are named by relation.
    pub level: String,
    /// Ids of OpenStreetMap's relations by code, where they have no code or that of something else. Codes that
    /// ISO does not have begin with an x after the country.
    #[serde(default)]
    pub relations: BTreeMap<String, u64>,
    /// New units that OpenStreetMap does not have yet, by code: the codes of the smaller ones that they join.
    #[serde(default)]
    pub join: BTreeMap<String, Vec<String>>,
    /// What most of its units are, such as "province".
    pub kind: String,
    /// What the others are, by code.
    #[serde(default)]
    pub kinds: BTreeMap<String, String>,
    /// How many units there are, without those that are dropped.
    pub count: usize,
    /// Of what OpenStreetMap answers. Empty until it is known.
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub drop: Vec<Dropped>,
    /// Names by code, which win over all sources.
    #[serde(default)]
    pub names: BTreeMap<String, String>,
    /// Wikidata ids by code, where OpenStreetMap has none or that of something else.
    #[serde(default)]
    pub wikidata: BTreeMap<String, String>,
    /// Names of capitals by code, where Wikidata has several.
    #[serde(default)]
    pub capitals: BTreeMap<String, String>,
    /// Words for the type of a unit, which names lose: at their end, or at their start if a word ends in a
    /// space. The first that fits counts.
    #[serde(default)]
    pub strip: Vec<String>,
    /// Units joined to larger ones for the quiz, by name.
    #[serde(default)]
    pub quiz: BTreeMap<String, Vec<String>>,
    /// Other borders. A unit has to fit those of one source.
    #[serde(default)]
    pub second: Vec<Second>,
    #[serde(default)]
    pub approve: Vec<Approved>,
    pub reason: String,
    pub source: String,
}

impl Country {
    pub fn kind_of(&self, code: &str) -> &str {
        self.kinds.get(code).unwrap_or(&self.kind)
    }
}

/// A unit of the source that is not a subdivision of this country on the map.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Dropped {
    pub code: String,
    pub reason: String,
    pub source: String,
}

/// A failed check that was looked at and is fine.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Approved {
    pub check: String,
    /// The code of a unit, or empty for the whole country.
    pub unit: String,
    /// What the finding was when it was approved, in percent. Those without a number have none.
    pub amount: Option<f64>,
    pub reason: String,
    pub source: String,
}

/// Other borders, only to compare with.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Second {
    pub kind: SecondKind,
    pub url: String,
    pub sha256: String,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SecondKind {
    #[serde(rename = "geoboundaries")]
    GeoBoundaries,
    NaturalEarth,
    /// Municipalities of Europe, from Eurostat.
    Eurostat,
}

pub fn read_list(text: &str) -> Result<List> {
    let mut list: List = toml::from_str(text).context("reading the list of subdivisions")?;
    let explained = |what: &str, reason: &str, source: &str| {
        let is_there = !reason.trim().is_empty() && !source.trim().is_empty();
        ensure!(is_there, "{what} needs a reason and a source");
        Ok(())
    };
    for (key, c) in &mut list.country {
        explained(key, &c.reason, &c.source)?;
        for d in &c.drop {
            explained(&format!("{key}: dropping {}", d.code), &d.reason, &d.source)?;
        }
        for a in &c.approve {
            let what = format!("{key}: approving {} {}", a.check, a.unit);
            explained(&what, &a.reason, &a.source)?;
        }
        ensure!(!c.kind.is_empty(), "{key} does not say what its units are");
        if c.second.is_empty() {
            c.second = list.second.clone();
        }
    }
    let mut seen: BTreeSet<&String> = list.country.keys().collect();
    for without in &list.none {
        explained(&without.places.join(" "), &without.reason, &without.source)?;
        for place in &without.places {
            ensure!(seen.insert(place), "{place} is in the list twice");
        }
    }
    Ok(list)
}

/// Those of the places that the list says nothing about.
pub fn missing(list: &List, places: &[String]) -> Vec<String> {
    let has_none = |place: &String| list.none.iter().any(|w| w.places.contains(place));
    let is_missing = |place: &&String| !list.country.contains_key(*place) && !has_none(place);
    places.iter().filter(is_missing).cloned().collect()
}

/// The positions of the units in each set. Together the sets have every unit once.
fn quiz_sets(
    quiz: &BTreeMap<String, Vec<String>>,
    units: &[Unit],
) -> Result<Vec<(String, Vec<usize>)>> {
    let mut left: BTreeMap<&str, usize> =
        units.iter().enumerate().map(|(i, u)| (u.code.as_str(), i)).collect();
    let mut sets = Vec::new();
    for (name, codes) in quiz {
        let mut take = |code: &String| {
            let taken = left.remove(code.as_str());
            taken.with_context(|| format!("{code} in {name} is no unit, or in two sets"))
        };
        let mut set = codes.iter().map(&mut take).collect::<Result<Vec<_>>>()?;
        set.sort_unstable();
        sets.push((name.clone(), set));
    }
    if let Some(code) = left.keys().next().filter(|_| !quiz.is_empty()) {
        anyhow::bail!("{code} is in no quiz set");
    }
    Ok(sets)
}

/// The union counts how often lines wind around a point, so rings in different directions would cancel out.
fn joined_shape(units: &[Unit]) -> MultiPolygon<f64> {
    let parts: Vec<_> = units.iter().map(|u| u.geom.orient(Direction::Default)).collect();
    geo::unary_union(&parts)
}

/// The units that count, with the Wikidata ids of the list. Units that it names must be there.
fn counted(key: &str, country: &Country, mut units: Vec<Unit>) -> Result<Vec<Unit>> {
    for dropped in &country.drop {
        let is_there = units.iter().any(|u| u.code == dropped.code);
        ensure!(is_there, "{key} drops {}, which is not there", dropped.code);
        units.retain(|u| u.code != dropped.code);
    }
    for (code, parts) in &country.join {
        for part in parts {
            ensure!(
                units.iter().any(|u| u.code == *part),
                "{key} joins {part}, which is not there"
            );
        }
        let (joined, rest): (Vec<_>, Vec<_>) =
            units.into_iter().partition(|u| parts.contains(&u.code));
        units = rest;
        units.push(Unit {
            code: code.clone(),
            name: String::new(),
            local: String::new(),
            qid: String::new(),
            geom: joined_shape(&joined),
        });
    }
    units.sort_by(|a, b| a.code.cmp(&b.code));
    for (code, qid) in &country.wikidata {
        let unit = units.iter_mut().find(|u| u.code == *code);
        unit.with_context(|| format!("{key} has no {code}"))?.qid = qid.clone();
    }
    for code in country.capitals.keys().chain(country.kinds.keys()).chain(country.names.keys()) {
        let is_there = units.iter().any(|u| u.code == *code);
        ensure!(is_there, "{key} says something about {code}, which is not there");
    }
    Ok(units)
}

/// How many countries are built at once.
const THREADS: usize = 7;
/// Countries ask Wikidata one after another, each a few things at once, which is what it allows.
static NETWORK: Mutex<()> = Mutex::new(());

/// What the network has about a country.
struct Asked {
    units: Vec<Unit>,
    facts: std::collections::HashMap<String, wikidata::Subdivision>,
}

fn ask(key: &str, country: &Country, snapshot: &str) -> Result<Asked> {
    let units = counted(key, country, osm::fetch(key, country, snapshot, cache_dir())?)?;
    let known = units.iter().map(|u| u.qid.clone()).filter(|qid| wikidata::is_id(qid));
    let _alone = NETWORK.lock().map_err(|_| anyhow::anyhow!("another country failed"))?;
    let facts = wikidata::subdivisions(&known.collect::<Vec<_>>(), cache_dir())?;
    Ok(Asked { units, facts })
}

fn build(country: &Country, place: (&str, &MultiPolygon<f64>), asked: Asked) -> Result<Done> {
    let started = Instant::now();
    let (name, shape) = place;
    let Asked { units, facts } = asked;
    let fitted = fit::fit(shape, &units)?;
    ensure!(fit::is_exact(shape, &fitted, 1e-4), "the units do not fill the country");
    let second = country.second.iter();
    let second = second.map(|s| checks::second(s, &country.iso, shape, cache_dir()));
    let second = second.collect::<Result<Vec<_>>>()?;
    let shares = checks::best_shares(&fitted.geoms, &second);
    // Only a hint, for which less detail does, and it takes a tenth of the time.
    let rough = |geoms: &Vec<MultiPolygon<f64>>| -> Vec<MultiPolygon<f64>> {
        geoms.iter().map(|g| g.simplify(0.003)).collect()
    };
    let is_bad = |share: &f64| *share < checks::LEAST_SHARE;
    let has_bad = shares.iter().any(is_bad);
    let rough_units = if has_bad { rough(&fitted.geoms) } else { vec![] };
    let rough_second: Vec<_> = if has_bad { second.iter().map(rough).collect() } else { vec![] };
    let together = |(i, share): (usize, &f64)| {
        is_bad(share).then(|| checks::together(i, &rough_units, &rough_second)).flatten()
    };
    let together: Vec<_> = shares.iter().enumerate().map(together).collect();
    let input = checks::Input {
        country,
        units: &units,
        fitted: &fitted,
        facts: &facts,
        shares: &shares,
        together: &together,
    };
    let findings = checks::check(&input)?;
    let names = units.iter().map(|unit| checks::name(unit, &input)).collect();
    let capitals = units.iter().map(|u| checks::capital(u, country, facts.get(&u.qid))).collect();
    let kinds = units.iter().map(|u| country.kind_of(&u.code).to_string()).collect();
    let quiz = quiz_sets(&country.quiz, &units)?;
    let built = topology::build_shapes_to(&fitted.geoms, FINEST);
    Ok(Done {
        name: name.into(),
        source: country.source.clone(),
        dropped: country.drop.clone(),
        units,
        capitals,
        kinds,
        quiz,
        fitted,
        names,
        facts,
        findings,
        second: second.into_iter().flatten().collect(),
        shares,
        shapes: built.shapes,
        neighbours: built.neighbours,
        seconds: started.elapsed().as_secs_f64(),
    })
}

/// Builds countries and gives each to `finish`. Only a few are in memory at once, as their borders are large.
fn each<T: Send>(
    list: &List,
    places: &[PlaceDraft],
    finish: impl Fn(&str, Done) -> Result<T> + Sync,
) -> Result<Vec<(String, Result<T, String>)>> {
    let countries: Vec<_> = list.country.iter().collect();
    http::parallel(&countries, THREADS, |(key, country)| {
        let place = places.iter().find(|p| p.key == **key);
        let done = place.context("it is no place of the map").and_then(|place| {
            build(country, (&place.name, &place.geom), ask(key, country, &list.snapshot)?)
        });
        let result = match done {
            Ok(done) => Ok(finish(key, done)?),
            Err(error) => Err(format!("{error:#}")),
        };
        if let Err(error) = &result {
            println!("{key}: failed: {error}");
        }
        Ok((key.to_string(), result))
    })
}

/// The list and the places of the map.
fn read() -> Result<(List, Vec<PlaceDraft>)> {
    let text = std::fs::read_to_string(repo().join("data/subdivisions.toml"))?;
    Ok((read_list(&text)?, world::drafts()?.places))
}

/// Those of the places that the list says nothing about.
fn missing_places(list: &List, places: &[PlaceDraft]) -> Vec<String> {
    missing(list, &places.iter().map(|p| p.key.clone()).collect::<Vec<_>>())
}

/// Builds every country of the list, or only those named, and writes pages about them. Says whether all could be
/// built.
pub fn trial(out: &Path, only: &[String]) -> Result<bool> {
    let (mut list, places) = read()?;
    println!("not in the list: {}", missing_places(&list, &places).join(" "));
    for key in only {
        ensure!(list.country.contains_key(key), "there is no {key} in the list");
    }
    list.country.retain(|key, _| only.is_empty() || only.contains(key));
    std::fs::create_dir_all(out)?;
    let done = each(&list, &places, |key, done| {
        std::fs::write(out.join(format!("{key}.html")), page::page(key, &done))?;
        let summary = page::Summary::from(done);
        println!("{key}: {} units, {}", summary.units, summary.state);
        Ok(summary)
    })?;
    let file = out.join("index.html");
    std::fs::write(&file, page::index(&done, &list.snapshot))?;
    std::fs::write(out.join("findings.tsv"), page::table(&done))?;
    println!("{}", file.display());
    Ok(done.iter().all(|(_, result)| result.is_ok()))
}

/// Writes the file of the app, which has to say something about every place.
pub fn write(out: &Path) -> Result<()> {
    let (list, places) = read()?;
    let missing = missing_places(&list, &places);
    ensure!(missing.is_empty(), "the list says nothing about {}", missing.join(" "));
    let built = each(&list, &places, |_, done| {
        let state = if done.is_checked() { State::Checked } else { State::Unchecked };
        Ok((state, file::units(&done)?))
    })?;
    let mut built: BTreeMap<String, Result<_, String>> = built.into_iter().collect();
    let failed: Vec<&str> =
        built.iter().filter(|(_, r)| r.is_err()).map(|(key, _)| key.as_str()).collect();
    ensure!(failed.is_empty(), "could not build {}", failed.join(" "));
    let mut keys: Vec<&String> = places.iter().map(|p| &p.key).collect();
    keys.sort();
    let (mut entries, mut countries) = (Vec::new(), Vec::new());
    for key in keys {
        let (state, units) = match built.remove(key) {
            Some(Ok((state, units))) => {
                units.validate().map_err(|error| anyhow::anyhow!("{key}: {error}"))?;
                let count = units.units.len() as u32;
                countries.push(units);
                (state, count)
            }
            _ => (State::None, 0),
        };
        entries.push(Entry { place: key.clone(), state, units });
    }
    let count = |state: State| entries.iter().filter(|e| e.state == state).count();
    println!(
        "{} checked, {} unchecked, {} without subdivisions",
        count(State::Checked),
        count(State::Unchecked),
        count(State::None)
    );
    let date = list.snapshot.split('T').next().unwrap_or_default().to_string();
    let index = Index { date, entries, credits: file::CREDITS.map(String::from).to_vec() };
    let bytes = encode(&index, &countries);
    println!("{:.1} MB", bytes.len() as f64 / 1e6);
    std::fs::write(out, bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::Contains;

    const GOOD: &str = r#"
snapshot = "2026-12-01T00:00:00Z"

[country.AAA]
iso = "AA"
level = "4"
kind = "province"
count = 2
reason = "Eastern half"
source = "https://example.org/list"
[[country.AAA.second]]
kind = "geoboundaries"
url = "https://example.org/aaa.geojson"
sha256 = "00"
"#;

    #[test]
    fn a_decision_needs_a_reason_and_a_source() {
        assert!(read_list(GOOD).is_ok());
        for field in ["reason", "source"] {
            let lines = GOOD.lines().filter(|l| !l.starts_with(field));
            let without: String = lines.map(|l| format!("{l}\n")).collect();
            assert!(format!("{:#}", read_list(&without).unwrap_err()).contains(field));
        }
        let empty = GOOD.replace("reason = \"Eastern half\"", "reason = \"\"");
        assert!(read_list(&empty).unwrap_err().to_string().contains("AAA"));
    }

    #[test]
    fn what_is_dropped_or_approved_needs_them_too() {
        for entry in [
            "[[country.AAA.drop]]\ncode = \"AA-9\"\nreason = \" \"\nsource = \"https://example.org\"",
            "[[country.AAA.approve]]\ncheck = \"area\"\nunit = \"AA-9\"\nreason = \"Old\"\nsource = \"\"",
        ] {
            let error = read_list(&format!("{GOOD}\n{entry}")).unwrap_err().to_string();
            assert!(error.contains("AAA") && error.contains("AA-9"), "{error}");
        }
    }

    const NONE: &str = r#"
[[none]]
places = ["BBB", "CCC"]
reason = "They are tiny"
source = "https://example.org/tiny"
"#;

    #[test]
    fn a_place_is_in_the_list_once() {
        assert!(read_list(&format!("{GOOD}{NONE}")).is_ok());
        for twice in ["AAA", "BBB"] {
            let error = read_list(&format!("{GOOD}{}", NONE.replace("CCC", twice)));
            assert!(error.unwrap_err().to_string().contains(twice));
        }
        let unexplained = NONE.replace("They are tiny", "");
        assert!(read_list(&format!("{GOOD}{unexplained}")).is_err());
    }

    #[test]
    fn every_place_is_accounted_for() {
        let list = read_list(&format!("{GOOD}{NONE}")).unwrap();
        let places = ["AAA", "BBB", "CCC", "DDD"].map(String::from);
        assert_eq!(missing(&list, &places), ["DDD"]);
        assert!(missing(&list, &places[..3]).is_empty());
    }

    #[test]
    fn countries_without_other_borders_use_those_of_the_list() {
        let own = GOOD.split("[[country").next().unwrap();
        let shared = own.replace(
            "[country",
            "second = [{ kind = \"natural-earth\", url = \"u\", sha256 = \"0\" }]\n[country",
        );
        let kind = |text: &str| read_list(text).unwrap().country["AAA"].second[0].kind;
        assert_eq!(kind(&shared), SecondKind::NaturalEarth);
        assert_eq!(kind(GOOD), SecondKind::GeoBoundaries);
    }

    fn unit(code: &str) -> Unit {
        let geom = MultiPolygon(vec![]);
        Unit {
            code: code.into(),
            name: String::new(),
            local: String::new(),
            qid: String::new(),
            geom,
        }
    }

    #[test]
    fn a_quiz_set_has_every_unit_once() {
        let units = ["AA-1", "AA-2", "AA-3"].map(unit);
        let sets = |west: &[&str], east: &[&str]| {
            let set = |codes: &[&str]| codes.iter().map(|c| c.to_string()).collect();
            let quiz = [("West".to_string(), set(west)), ("East".to_string(), set(east))];
            quiz_sets(&BTreeMap::from(quiz), &units)
        };
        let good = sets(&["AA-1", "AA-3"], &["AA-2"]).unwrap();
        assert_eq!(good, [("East".to_string(), vec![1]), ("West".to_string(), vec![0, 2])]);
        for (west, east, wrong) in [
            (vec!["AA-1"], vec!["AA-2"], "AA-3"),
            (vec!["AA-1", "AA-2"], vec!["AA-2", "AA-3"], "AA-2"),
            (vec!["AA-1", "AA-2"], vec!["AA-3", "AA-9"], "AA-9"),
        ] {
            assert!(sets(&west, &east).unwrap_err().to_string().contains(wrong));
        }
        assert!(quiz_sets(&BTreeMap::new(), &units).unwrap().is_empty(), "most have none");
    }

    #[test]
    fn a_unit_can_have_another_type_than_the_rest() {
        let mut country = read_list(GOOD).unwrap().country.remove("AAA").unwrap();
        country.kinds.insert("AA-2".into(), "city".into());
        assert_eq!(["AA-1", "AA-2"].map(|c| country.kind_of(c).to_string()), ["province", "city"]);
        assert!(counted("AAA", &country, vec![unit("AA-1")]).is_err(), "there is no such unit");
    }

    #[test]
    fn unknown_fields_are_refused() {
        assert!(read_list(&format!("{GOOD}\nlevle = \"4\"")).is_err());
        assert!(read_list(&GOOD.replace("iso =", "levle = \"4\"\niso =")).is_err());
    }

    #[test]
    fn the_real_list_has_the_trial() {
        let list = real_list();
        let counts: Vec<_> = list.country.iter().map(|(k, c)| (k.as_str(), c.count)).collect();
        let expected = [
            ("GBR", 4),
            ("IDN", 38),
            ("LVA", 42),
            ("NOR", 15),
            ("SVN", 212),
            ("UKR", 27),
            ("VNM", 34),
        ];
        assert!(expected.iter().all(|e| counts.contains(e)), "{counts:?}");
    }

    fn real_list() -> List {
        read_list(&std::fs::read_to_string(crate::repo().join("data/subdivisions.toml")).unwrap())
            .unwrap()
    }

    /// How many units OpenStreetMap has where it does not have those of the present law yet.
    fn still_old(key: &str) -> Option<usize> {
        [("CAF", 17), ("COG", 12)].iter().find(|(k, _)| *k == key).map(|(_, count)| *count)
    }

    #[test]
    fn the_bundled_file_has_what_the_list_says() {
        let bytes = std::fs::read(crate::repo().join("assets/subdivisions.ecu")).unwrap();
        let index = atlas_core::subdivisions::index(&bytes).unwrap();
        let list = real_list();
        assert!(list.snapshot.starts_with(&index.date));
        for entry in &index.entries {
            let count = list.country.get(&entry.place).map_or(0, |c| c.count);
            let expected = still_old(&entry.place).unwrap_or(count);
            assert_eq!(entry.units as usize, expected, "{}", entry.place);
            assert!(expected == count || entry.state == State::Unchecked, "{}", entry.place);
            let is_outdated = atlas_core::subdivisions::OUTDATED.contains(&entry.place.as_str());
            assert_eq!(is_outdated, still_old(&entry.place).is_some(), "{}", entry.place);
        }
    }

    #[test]
    fn the_list_can_name_the_wikidata_item() {
        let mut country = read_list(GOOD).unwrap().country.remove("AAA").unwrap();
        country.wikidata.insert("AA-1".into(), "Q7".into());
        let unit = |code: &str| {
            let geom = MultiPolygon(vec![]);
            Unit {
                code: code.into(),
                name: String::new(),
                local: String::new(),
                qid: "Q1".into(),
                geom,
            }
        };
        let units = counted("AAA", &country, vec![unit("AA-1"), unit("AA-2")]).unwrap();
        assert_eq!([&units[0].qid, &units[1].qid], ["Q7", "Q1"]);
        assert!(counted("AAA", &country, vec![unit("AA-2")]).is_err(), "there is no such unit");
    }

    #[test]
    fn a_new_unit_can_be_joined_from_smaller_ones() {
        let mut country = read_list(GOOD).unwrap().country.remove("AAA").unwrap();
        let parts = ["AA-1", "AA-2"].map(String::from).to_vec();
        country.join.insert("AA-xW".into(), parts);
        country.names.insert("AA-xW".into(), "West".into());
        country.wikidata.insert("AA-xW".into(), "Q9".into());
        let square = |code: &str, x: f64| Unit {
            geom: MultiPolygon(vec![geo::Rect::new((x, 0.0), (x + 1.0, 1.0)).to_polygon()]),
            ..unit(code)
        };
        let units = vec![square("AA-1", 0.0), square("AA-2", 1.0), square("AA-3", 2.0)];
        let joined = counted("AAA", &country, units.clone()).unwrap();
        let codes: Vec<&str> = joined.iter().map(|u| u.code.as_str()).collect();
        assert_eq!(codes, ["AA-3", "AA-xW"]);
        assert_eq!((joined[1].geom.0.len(), joined[1].qid.as_str()), (1, "Q9"));
        assert!((geo::Area::unsigned_area(&joined[1].geom) - 2.0).abs() < 1e-9);
        let error = counted("AAA", &country, units[1..].to_vec()).unwrap_err().to_string();
        assert!(error.contains("AA-1"), "{error}");
    }

    #[test]
    fn joining_does_not_depend_on_the_direction_of_lines() {
        let square = |x: f64, is_reversed: bool| {
            let mut ring = geo::Rect::new((x, 0.0), (x + 1.0, 1.0)).to_polygon().exterior().clone();
            if is_reversed {
                ring.0.reverse();
            }
            let geom = MultiPolygon(vec![geo::Polygon::new(ring, vec![])]);
            Unit { geom, ..unit("AA-1") }
        };
        // Neighbours of which one reaches a little into the other.
        let whole = joined_shape(&[square(0.0, false), square(0.9, true)]);
        let size = geo::Area::unsigned_area(&whole);
        assert!((size - 1.9).abs() < 1e-6, "{size}");
    }

    #[test]
    fn what_is_dropped_must_be_there() {
        let mut country = read_list(GOOD).unwrap().country.remove("AAA").unwrap();
        let [code, reason, source] = ["AA-2", "r", "s"].map(String::from);
        country.drop.push(Dropped { code, reason, source });
        let unit = |code: &str| {
            let geom = MultiPolygon(vec![]);
            Unit {
                code: code.into(),
                name: String::new(),
                local: String::new(),
                qid: String::new(),
                geom,
            }
        };
        let left = counted("AAA", &country, vec![unit("AA-1"), unit("AA-2")]).unwrap();
        assert_eq!((left.len(), left[0].code.as_str()), (1, "AA-1"));
        let error = counted("AAA", &country, vec![unit("AA-1")]).unwrap_err().to_string();
        assert!(error.contains("AAA") && error.contains("AA-2"), "{error}");
    }

    #[test]
    #[ignore = "needs the network"]
    fn the_trial_has_the_listed_units() {
        let list = real_list();
        for (key, country) in &list.country {
            let mut units = osm::fetch(key, country, &list.snapshot, crate::cache_dir()).unwrap();
            units = counted(key, country, units).unwrap();
            assert_eq!(units.len(), still_old(key).unwrap_or(country.count), "{key}");
            if key == "UKR" {
                let has = |code: &str| units.iter().any(|u| u.code == code);
                assert!(has("UA-43") && has("UA-40"), "Crimea and Sevastopol");
            }
        }
    }

    #[test]
    #[ignore = "needs the network"]
    fn joined_units_lose_nothing() {
        use geo::Area;
        let list = real_list();
        for (key, country) in list.country.iter().filter(|(_, c)| !c.join.is_empty()) {
            let units = osm::fetch(key, country, &list.snapshot, crate::cache_dir()).unwrap();
            let area = |units: &[Unit]| units.iter().map(|u| u.geom.unsigned_area()).sum::<f64>();
            let joined = counted(key, country, units.clone()).unwrap();
            for (code, parts) in &country.join {
                let parts: Vec<Unit> =
                    units.iter().filter(|u| parts.contains(&u.code)).cloned().collect();
                let whole: Vec<Unit> = joined.iter().filter(|u| u.code == *code).cloned().collect();
                let kept = area(&whole) / area(&parts);
                println!("{code}: {kept:.4}");
                assert!(kept > 0.99, "{code} keeps only {kept} of its parts");
            }
        }
    }

    /// The units of a country that count, and its shape on the map.
    fn real(list: &List, places: &[PlaceDraft], key: &str) -> (Vec<osm::Unit>, MultiPolygon<f64>) {
        let country = &list.country[key];
        let units = osm::fetch(key, country, &list.snapshot, crate::cache_dir()).unwrap();
        let units = counted(key, country, units).unwrap();
        let place = places.iter().find(|p| p.key == key).unwrap();
        (units, place.geom.clone())
    }

    #[test]
    #[ignore = "needs the network"]
    fn real_units_fill_their_country() {
        let (list, places) = (real_list(), crate::world::drafts().unwrap().places);
        let points = [
            ("UKR", "UA-43", (34.10, 44.95), "Simferopol"),
            ("UKR", "UA-40", (33.52, 44.60), "Sevastopol"),
            ("NOR", "NO-03", (10.75, 59.91), "Oslo"),
            ("VNM", "VN-SG", (106.70, 10.78), "Ho Chi Minh City"),
        ];
        let keys: Vec<&String> = list.country.keys().collect();
        crate::http::parallel(&keys, 4, |key| {
            let started = std::time::Instant::now();
            let (units, shape) = real(&list, &places, key);
            let read = started.elapsed();
            let fitted = fit::fit(&shape, &units)?;
            println!(
                "{key}: read {read:.1?}, all {:.1?}, gaps {:.3}%, overlaps {:.3}%",
                started.elapsed(),
                fitted.gaps * 100.0,
                fitted.overlaps * 100.0
            );
            assert!(fit::is_exact(&shape, &fitted, 1e-4), "{key}");
            for (_, code, at, name) in points.iter().filter(|p| p.0 == key.as_str()) {
                let at = geo::Point::from(*at);
                let holds = |i: &usize| fitted.geoms[*i].contains(&at);
                let found: Vec<&str> =
                    (0..units.len()).filter(holds).map(|i| units[i].code.as_str()).collect();
                assert_eq!(found, [*code], "{name}");
            }
            Ok(())
        })
        .unwrap();
    }
}
