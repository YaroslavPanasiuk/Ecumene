//! Reports what changed in the sources since the list was made. It never changes the data.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;

use anyhow::{Context, Result};
use atlas_core::subdivisions::{State, decode, index};

use super::propose::{self, Tagged};
use super::{Country, List, osm, read_list};
use crate::{cache_dir, http, repo, wikidata};

/// Sentences for the report. `known` has the codes of the finished file by place, `now` is OpenStreetMap today, and
/// `ended` has the codes of units that no longer exist according to Wikidata.
pub fn changes(
    list: &List,
    known: &BTreeMap<String, Vec<String>>,
    now: &[Tagged],
    ended: &[String],
) -> Vec<String> {
    let mut lines = Vec::new();
    for (key, country) in &list.country {
        let codes = known.get(key).map_or(&[][..], Vec::as_slice);
        let expected = expected(country, codes);
        let is_named = |u: &&Tagged| country.relations.values().any(|id| *id == u.relation);
        let mut found: BTreeMap<&str, &str> = BTreeMap::new();
        for unit in now.iter().filter(|u| is_of(country, u) && !is_named(u)) {
            // Another relation with the code does not count, as when the borders are read.
            if !country.relations.contains_key(&unit.code) {
                found.insert(&unit.code, &unit.name);
            }
        }
        for (code, id) in &country.relations {
            if let Some(unit) = now.iter().find(|u| u.relation == *id) {
                found.insert(code, &unit.name);
            }
        }
        for (code, name) in found.iter().filter(|(code, _)| !expected.contains(*code)) {
            lines.push(format!("{key}: OpenStreetMap has a new unit, {code} ({name})"));
        }
        for code in expected.iter().filter(|code| !found.contains_key(*code)) {
            lines.push(format!("{key}: OpenStreetMap no longer has {code}"));
        }
        let is_decided =
            |code: &str| country.approve.iter().any(|a| a.check == "date" && a.unit == code);
        for code in codes.iter().filter(|code| ended.contains(code) && !is_decided(code)) {
            lines.push(format!("{key}: {code} has ended according to Wikidata"));
        }
    }
    lines
}

/// The codes that OpenStreetMap should have: those of the file, but parts instead of what they join, and what the
/// list drops.
fn expected<'a>(country: &'a Country, codes: &'a [String]) -> BTreeSet<&'a str> {
    let own = codes.iter().filter(|code| !country.join.contains_key(*code));
    let parts = country.join.values().flatten();
    let dropped = country.drop.iter().map(|d| &d.code);
    own.chain(parts).chain(dropped).map(String::as_str).collect()
}

/// Whether a unit is of the levels that the list reads.
fn is_of(country: &Country, unit: &Tagged) -> bool {
    let is_coded = unit.code.split('-').next() == Some(&country.iso);
    is_coded && country.level.split_whitespace().any(|level| level == unit.level)
}

/// What the report gets, which is nothing without changes. The monthly job looks for the heading.
fn section(changes: &[String]) -> String {
    if changes.is_empty() {
        return String::new();
    }
    let mut out =
        "\n## Subdivisions\n\nThe sources changed since `data/subdivisions.toml` was made. \
                   Nothing was changed in the app.\n\n"
            .to_string();
    for change in changes {
        let _ = writeln!(out, "- {change}");
    }
    out
}

/// Compares the list and the file of the app with the sources of today, and appends what changed to a report.
pub fn write(report: &Path) -> Result<()> {
    let list = read_list(&std::fs::read_to_string(repo().join("data/subdivisions.toml"))?)?;
    let file = repo().join("assets/subdivisions.ecu");
    let bytes = std::fs::read(&file).with_context(|| file.display().to_string())?;
    let (mut known, mut qids) = (BTreeMap::new(), BTreeMap::new());
    for entry in index(&bytes)?.entries {
        if matches!(entry.state, State::Checked | State::Unchecked) {
            let units = decode(&bytes, &entry.place)?.units;
            let ids = units.iter().filter(|u| wikidata::is_id(&u.qid));
            qids.extend(ids.map(|u| (u.key.clone(), u.qid.clone())));
            known.insert(entry.place, units.into_iter().map(|u| u.key).collect::<Vec<_>>());
        }
    }
    let relations = list.country.values().flat_map(|c| c.relations.values().copied()).collect();
    let query = propose::query(None, &relations);
    let json = http::daily(&query, cache_dir(), || {
        let json = osm::ask(&query)?;
        propose::parse(&json)?;
        Ok(json)
    })?;
    let gone = wikidata::ended(&qids.values().cloned().collect::<Vec<_>>(), cache_dir())?;
    let ended: Vec<String> =
        qids.into_iter().filter(|(_, qid)| gone.contains(qid)).map(|(code, _)| code).collect();
    let changes = changes(&list, &known, &propose::parse(&json)?, &ended);
    println!("{} changes of subdivisions", changes.len());
    let text = section(&changes);
    print!("{text}");
    let mut out = std::fs::OpenOptions::new().create(true).append(true).open(report)?;
    out.write_all(text.as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::read_list;
    use super::*;

    const LIST: &str = r#"
snapshot = "2026-12-01T00:00:00Z"
[country.AAA]
iso = "AA"
level = "4"
kind = "province"
count = 3
relations = { AA-xC = 77 }
join = { AA-xW = ["AA-1", "AA-2"] }
reason = "r"
source = "s"
[[country.AAA.drop]]
code = "AA-9"
reason = "Overseas"
source = "s"
[[country.AAA.approve]]
check = "date"
unit = "AA-3"
reason = "It goes on"
source = "s"
"#;

    fn unit(relation: u64, code: &str, level: &str) -> Tagged {
        let [code, level] = [code, level].map(String::from);
        Tagged { relation, code, level, name: "Name".into(), qid: String::new() }
    }

    /// OpenStreetMap as it was when the list was made.
    fn same() -> Vec<Tagged> {
        vec![
            unit(1, "AA-1", "4"),
            unit(2, "AA-2", "4"),
            unit(3, "AA-3", "4"),
            unit(9, "AA-9", "4"),
            unit(77, "", "5"),
            unit(50, "AA-50", "6"),
            unit(60, "BB-1", "4"),
        ]
    }

    fn found(now: &[Tagged], ended: &[&str]) -> Vec<String> {
        let codes = ["AA-3", "AA-xC", "AA-xW"].map(String::from).to_vec();
        let ended: Vec<String> = ended.iter().map(|c| c.to_string()).collect();
        changes(&read_list(LIST).unwrap(), &[("AAA".to_string(), codes)].into(), now, &ended)
    }

    fn one(lines: &[String], code: &str) {
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].contains("AAA") && lines[0].contains(code), "{lines:?}");
    }

    #[test]
    fn no_change_and_decided_differences_give_nothing() {
        assert_eq!(found(&same(), &[]), [""; 0]);
        assert_eq!(found(&same(), &["AA-3"]), [""; 0], "that it ended is approved as wrong");
    }

    #[test]
    fn a_new_code_is_reported() {
        let mut now = same();
        now.push(unit(4, "AA-4", "4"));
        one(&found(&now, &[]), "AA-4");
    }

    #[test]
    fn a_code_that_is_gone_is_reported() {
        for (gone, code) in [(3, "AA-3"), (1, "AA-1"), (77, "AA-xC"), (9, "AA-9")] {
            let now: Vec<_> = same().into_iter().filter(|u| u.relation != gone).collect();
            one(&found(&now, &[]), code);
        }
    }

    #[test]
    fn a_unit_that_ended_is_reported() {
        one(&found(&same(), &["AA-xW"]), "AA-xW");
    }

    #[test]
    fn a_relation_that_replaces_another_with_its_code_is_no_change() {
        let list = LIST.replace("AA-xC = 77", "AA-3 = 77");
        let mut now = same();
        now[4].code = "AA-3".into();
        let codes = ["AA-3", "AA-xW"].map(String::from).to_vec();
        let known = [("AAA".to_string(), codes)].into();
        assert_eq!(changes(&read_list(&list).unwrap(), &known, &now, &[]), [""; 0]);
        now.remove(4);
        one(&changes(&read_list(&list).unwrap(), &known, &now, &[]), "AA-3");
    }

    #[test]
    fn the_report_gets_a_section_only_if_something_changed() {
        assert_eq!(section(&[]), "");
        let text = section(&["AAA: new".to_string()]);
        assert!(
            text.starts_with("\n## Subdivisions\n") && text.ends_with("- AAA: new\n"),
            "{text}"
        );
    }
}
