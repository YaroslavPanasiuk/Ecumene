//! First-level subdivisions of countries: what each country should have, and how that is built.

mod checks;
mod fit;
mod osm;

use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

/// What `data/subdivisions.toml` says, keyed like the places of the app.
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct List {
    /// The date at which OpenStreetMap is read.
    pub snapshot: String,
    pub country: BTreeMap<String, Country>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Country {
    /// ISO 3166-1 alpha-2, with which the codes of its units begin.
    pub iso: String,
    /// OpenStreetMap's administrative levels, separated by spaces.
    pub level: String,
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
    /// Words for the type of a unit, which names lose.
    #[serde(default)]
    pub strip: Vec<String>,
    pub second: Second,
    #[serde(default)]
    pub approve: Vec<Approved>,
    pub reason: String,
    pub source: String,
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
}

pub fn read_list(text: &str) -> Result<List> {
    let list: List = toml::from_str(text).context("reading the list of subdivisions")?;
    for (key, c) in &list.country {
        let explained = |what: &str, reason: &str, source: &str| {
            let is_there = !reason.trim().is_empty() && !source.trim().is_empty();
            ensure!(is_there, "{key}{what} needs a reason and a source");
            Ok(())
        };
        explained("", &c.reason, &c.source)?;
        for d in &c.drop {
            explained(&format!(": dropping {}", d.code), &d.reason, &d.source)?;
        }
        for a in &c.approve {
            explained(&format!(": approving {} {}", a.check, a.unit), &a.reason, &a.source)?;
        }
    }
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corrections::PlaceDraft;
    use geo::{Contains, MultiPolygon};

    const GOOD: &str = r#"
snapshot = "2026-12-01T00:00:00Z"

[country.AAA]
iso = "AA"
level = "4"
count = 2
reason = "Eastern half"
source = "https://example.org/list"
[country.AAA.second]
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
        assert_eq!(counts, expected);
    }

    fn real_list() -> List {
        read_list(&std::fs::read_to_string(crate::repo().join("data/subdivisions.toml")).unwrap())
            .unwrap()
    }

    #[test]
    #[ignore = "needs the network"]
    fn the_trial_has_the_listed_units() {
        let list = real_list();
        for (key, country) in &list.country {
            let mut units = osm::fetch(key, country, &list.snapshot, crate::cache_dir()).unwrap();
            for dropped in &country.drop {
                assert!(
                    units.iter().any(|u| u.code == dropped.code),
                    "{} is not there",
                    dropped.code
                );
            }
            units.retain(|u| country.drop.iter().all(|d| d.code != u.code));
            assert_eq!(units.len(), country.count, "{key}");
            if key == "UKR" {
                let has = |code: &str| units.iter().any(|u| u.code == code);
                assert!(has("UA-43") && has("UA-40"), "Crimea and Sevastopol");
            }
        }
    }

    /// The units of a country that count, and its shape on the map.
    fn real(list: &List, places: &[PlaceDraft], key: &str) -> (Vec<osm::Unit>, MultiPolygon<f64>) {
        let country = &list.country[key];
        let mut units = osm::fetch(key, country, &list.snapshot, crate::cache_dir()).unwrap();
        units.retain(|u| country.drop.iter().all(|d| d.code != u.code));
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
