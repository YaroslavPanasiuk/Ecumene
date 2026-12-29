//! Proposes entries for the list where ISO 3166-2 and OpenStreetMap have the same units.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use super::{List, osm, read_list};
use crate::{Sources, cache_dir, http, repo, sources};

/// ISO's countries and the codes of their units.
pub struct Iso {
    /// The first level of each country, by its two letters.
    pub units: BTreeMap<String, Vec<Code>>,
    /// Those that have units below others.
    pub has_two_levels: BTreeSet<String>,
    /// Three letters for two.
    keys: BTreeMap<String, String>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Code {
    pub code: String,
    #[serde(rename = "type")]
    pub kind: String,
    parent: Option<String>,
}

#[derive(Deserialize)]
struct Countries {
    #[serde(rename = "3166-1")]
    all: Vec<CountryCode>,
}

#[derive(Deserialize)]
struct CountryCode {
    alpha_2: String,
    alpha_3: String,
}

#[derive(Deserialize)]
struct Codes {
    #[serde(rename = "3166-2")]
    all: Vec<Code>,
}

impl Iso {
    pub fn read(countries: &[u8], units: &[u8]) -> Result<Self> {
        let countries: Countries =
            serde_json::from_slice(countries).context("reading ISO 3166-1")?;
        let codes: Codes = serde_json::from_slice(units).context("reading ISO 3166-2")?;
        let keys = countries.all.into_iter().map(|c| (c.alpha_2, c.alpha_3)).collect();
        let (mut units, mut has_two_levels) = (BTreeMap::new(), BTreeSet::new());
        for code in codes.all {
            let (country, _) = code.code.split_once('-').context("a code has no country")?;
            if code.parent.is_some() {
                has_two_levels.insert(country.to_string());
            } else {
                units.entry(country.to_string()).or_insert_with(Vec::new).push(code);
            }
        }
        Ok(Self { units, has_two_levels, keys })
    }

    fn fetch() -> Result<Self> {
        let Sources { iso_countries, iso_units, .. } = sources()?;
        Self::read(&iso_countries.get(cache_dir())?, &iso_units.get(cache_dir())?)
    }
}

/// What OpenStreetMap says about a unit, without its border.
#[derive(Clone, Debug, PartialEq)]
pub struct Tagged {
    pub relation: u64,
    pub code: String,
    pub level: String,
    pub name: String,
    /// Empty if there is none.
    pub qid: String,
}

#[derive(Deserialize)]
struct Answer {
    remark: Option<String>,
    elements: Vec<Relation>,
}

#[derive(Deserialize)]
struct Relation {
    id: u64,
    tags: BTreeMap<String, String>,
}

pub fn parse(json: &[u8]) -> Result<Vec<Tagged>> {
    let answer: Answer = serde_json::from_slice(json).context("reading OpenStreetMap's answer")?;
    if let Some(remark) = answer.remark {
        bail!("OpenStreetMap's answer is not complete: {remark}");
    }
    let read = |r: Relation| {
        let tag = |key: &str| r.tags.get(key).cloned().unwrap_or_default();
        let (code, level) = (tag("ISO3166-2"), tag("admin_level"));
        Tagged { relation: r.id, code, level, name: tag("name"), qid: tag("wikidata") }
    };
    Ok(answer.elements.into_iter().map(read).collect())
}

/// All units with a code, and the relations with these ids, at a date or now.
pub fn query(snapshot: Option<&str>, relations: &BTreeSet<u64>) -> String {
    let date = snapshot.map_or(String::new(), |date| format!("[date:\"{date}\"]"));
    let coded = "relation[\"boundary\"=\"administrative\"][\"admin_level\"][\"ISO3166-2\"];";
    if relations.is_empty() {
        return format!("[out:json][timeout:170]{date};{coded}out tags;");
    }
    let ids: Vec<String> = relations.iter().map(u64::to_string).collect();
    format!("[out:json][timeout:170]{date};({coded}relation(id:{}););out tags;", ids.join(","))
}

/// An entry that both sources agree on.
#[derive(Clone, Debug)]
pub struct Proposal {
    pub key: String,
    pub iso: String,
    pub level: String,
    pub count: usize,
    pub kind: String,
    pub kinds: BTreeMap<String, String>,
    pub strip: Vec<String>,
}

impl Proposal {
    pub fn entry(&self) -> String {
        let Self { key, iso, level, count, kind, kinds, strip } = self;
        let mut out =
            format!("[country.{key}]\niso = \"{iso}\"\nlevel = \"{level}\"\nkind = {kind:?}\n");
        if !kinds.is_empty() {
            let kinds: Vec<_> = kinds.iter().map(|(c, k)| format!("{c:?} = {k:?}")).collect();
            let _ = writeln!(out, "kinds = {{ {} }}", kinds.join(", "));
        }
        let _ = writeln!(
            out,
            "count = {count}\nstrip = {strip:?}\nreason = \"ISO 3166-2 and OpenStreetMap have the same \
             units at one level\"\nsource = \"https://en.wikipedia.org/wiki/ISO_3166-2:{iso}\""
        );
        out
    }
}

/// Entries for countries that the list says nothing about.
pub fn propose(iso: &Iso, osm: &[Tagged], known: &List) -> Vec<Proposal> {
    let is_known = |key: &String| {
        known.country.contains_key(key) || known.none.iter().any(|w| w.places.contains(key))
    };
    let mut found = Vec::new();
    for (country, units) in iso.units.iter().filter(|(c, _)| !iso.has_two_levels.contains(*c)) {
        let Some(key) = iso.keys.get(country).filter(|key| !is_known(key)) else { continue };
        let expected: BTreeSet<&str> = units.iter().map(|u| u.code.as_str()).collect();
        let Some((level, _)) = levels(osm, country).into_iter().find(|(_, codes)| {
            codes.len() == expected.len() && codes.iter().all(|c| expected.contains(c))
        }) else {
            continue;
        };
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for unit in units {
            *counts.entry(&unit.kind).or_default() += 1;
        }
        let Some((most, _)) = counts.iter().max_by_key(|(_, count)| **count) else { continue };
        let others = units.iter().filter(|u| u.kind != *most);
        found.push(Proposal {
            key: key.clone(),
            iso: country.clone(),
            level: level.into(),
            count: units.len(),
            kind: most.to_lowercase(),
            kinds: others.map(|u| (u.code.clone(), u.kind.to_lowercase())).collect(),
            strip: vec![format!(" {most}"), format!("{most} of ")],
        });
    }
    found.sort_by(|a, b| a.key.cmp(&b.key));
    found
}

/// The codes that a country has at each level, some perhaps twice.
fn levels<'a>(osm: &'a [Tagged], country: &str) -> BTreeMap<&'a str, Vec<&'a str>> {
    let mut levels: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for unit in osm.iter().filter(|u| u.code.split('-').next() == Some(country)) {
        levels.entry(&unit.level).or_default().push(&unit.code);
    }
    levels
}

/// Writes the entries to a file, and prints why the other countries have none.
pub fn write(out: &Path) -> Result<()> {
    let list = read_list(&std::fs::read_to_string(repo().join("data/subdivisions.toml"))?)?;
    let iso = Iso::fetch()?;
    let query = query(Some(&list.snapshot), &BTreeSet::new());
    let json = http::kept(&query, cache_dir(), || {
        let json = osm::ask(&query)?;
        parse(&json)?;
        Ok(json)
    })?;
    let osm = parse(&json)?;
    let proposals = propose(&iso, &osm, &list);
    let entries: Vec<String> = proposals.iter().map(Proposal::entry).collect();
    std::fs::write(out, entries.join("\n"))?;
    println!("{} proposals in {}", proposals.len(), out.display());
    for (country, units) in &iso.units {
        let key = iso.keys.get(country).map_or(country.as_str(), String::as_str);
        let is_done = list.country.contains_key(key) || proposals.iter().any(|p| p.key == key);
        if is_done || list.none.iter().any(|w| w.places.iter().any(|p| p == key)) {
            continue;
        }
        let two = if iso.has_two_levels.contains(country) { ", two levels" } else { "" };
        println!("{key} {country}: ISO has {}{two}", units.len());
        let expected: BTreeSet<&str> = units.iter().map(|u| u.code.as_str()).collect();
        for (level, codes) in levels(&osm, country) {
            let is: BTreeSet<&str> = codes.iter().copied().collect();
            let list = |codes: Vec<&&str>| {
                let more = if codes.len() > 12 { " …" } else { "" };
                let codes: Vec<&str> = codes.into_iter().take(12).copied().collect();
                codes.join(" ") + more
            };
            println!(
                "  level {level}: {}; missing: {}; extra: {}",
                codes.len(),
                list(expected.difference(&is).collect()),
                list(is.difference(&expected).collect()),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Codes with their type. Those with an `*` are below another unit.
    fn iso(units: &[(&str, &str)]) -> Iso {
        let countries = serde_json::json!({"3166-1": [{"alpha_2": "AA", "alpha_3": "AAA"}, {"alpha_2": "BB", "alpha_3": "BBB"}]});
        let unit = |(code, kind): &(&str, &str)| match code.strip_suffix('*') {
            Some(code) => serde_json::json!({"code": code, "type": kind, "parent": "AA-1"}),
            None => serde_json::json!({"code": code, "type": kind}),
        };
        let units: Vec<_> = units.iter().map(unit).collect();
        let units = serde_json::json!({ "3166-2": units });
        Iso::read(countries.to_string().as_bytes(), units.to_string().as_bytes()).unwrap()
    }

    fn osm(units: &[(&str, &str)]) -> Vec<Tagged> {
        let unit = |(i, (code, level)): (usize, &(&str, &str))| {
            serde_json::json!({"type": "relation", "id": i, "tags":
                {"ISO3166-2": code, "admin_level": level, "name": "x", "wikidata": "Q1"}})
        };
        let units: Vec<_> = units.iter().enumerate().map(unit).collect();
        parse(serde_json::json!({ "elements": units }).to_string().as_bytes()).unwrap()
    }

    fn list(rest: &str) -> List {
        read_list(&format!("snapshot = \"x\"\n{rest}")).unwrap()
    }

    const EMPTY: &str = "[country]";

    #[test]
    fn the_level_with_exactly_the_iso_units_is_proposed() {
        let iso = iso(&[("AA-1", "Province"), ("AA-2", "Province"), ("BB-1", "State")]);
        // The first country has the same units at one level and only some at another. The second has one more.
        let osm = osm(&[("AA-1", "4"), ("AA-2", "4"), ("AA-1", "6"), ("BB-1", "4"), ("BB-2", "4")]);
        let found = propose(&iso, &osm, &list(EMPTY));
        assert_eq!(found.len(), 1);
        let p = &found[0];
        assert_eq!(
            (p.key.as_str(), p.iso.as_str(), p.level.as_str(), p.count),
            ("AAA", "AA", "4", 2)
        );
        let entry = format!("snapshot = \"x\"\n{}", p.entry());
        assert_eq!(read_list(&entry).unwrap().country["AAA"].count, 2, "it can be read");
    }

    #[test]
    fn two_levels_in_iso_are_not_proposed() {
        let iso = iso(&[("AA-1", "Region"), ("AA-2*", "Province")]);
        assert!(propose(&iso, &osm(&[("AA-1", "4"), ("AA-2", "6")]), &list(EMPTY)).is_empty());
        assert!(propose(&iso, &osm(&[("AA-1", "4"), ("AA-2", "4")]), &list(EMPTY)).is_empty());
    }

    #[test]
    fn a_country_in_the_list_is_not_proposed() {
        let (iso, osm) = (iso(&[("AA-1", "Province")]), osm(&[("AA-1", "4")]));
        assert_eq!(propose(&iso, &osm, &list(EMPTY)).len(), 1);
        let entry = "[country.AAA]\niso = \"AA\"\nlevel = \"4\"\nkind = \"x\"\ncount = 1\nreason = \"r\"\nsource = \"s\"";
        assert!(propose(&iso, &osm, &list(entry)).is_empty());
        let none = "[[none]]\nplaces = [\"AAA\"]\nreason = \"r\"\nsource = \"s\"\n[country]";
        assert!(propose(&iso, &osm, &list(none)).is_empty());
    }

    #[test]
    fn the_most_frequent_type_is_the_kind() {
        let units = [("AA-1", "City"), ("AA-2", "Province"), ("AA-3", "Province")];
        let found = propose(&iso(&units), &osm(&units.map(|(c, _)| (c, "4"))), &list(EMPTY));
        assert_eq!(found[0].kind, "province");
        assert_eq!(found[0].kinds, [("AA-1".to_string(), "city".to_string())].into());
        assert_eq!(found[0].strip, [" Province", "Province of "]);
    }
}
