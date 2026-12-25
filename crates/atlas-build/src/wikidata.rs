//! Country facts from Wikidata.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use anyhow::{Context, Result};
use atlas_core::model::Facts;
use serde::Deserialize;

use crate::http;

/// What Wikidata says about one place.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entity {
    pub facts: Facts,
    /// The flag's file name on Wikimedia Commons.
    pub flag: Option<String>,
}

const PROPERTIES: &str = "P1448 P36 P1082 P2046 P122 P35 P6 P37 P38 P2131 P474 P78 P421 P41";
const BATCH: usize = 45;

pub fn fetch(qids: &[String], cache: &Path) -> Result<HashMap<String, Entity>> {
    let batches: Vec<&[String]> = qids.chunks(BATCH).collect();
    let answers = http::parallel(&batches, 3, |batch| {
        let query = query(batch);
        let json = http::daily(&query, cache, || {
            http::retry(|| {
                let mut reply = http::agent()
                    .post("https://query.wikidata.org/sparql")
                    .header("Accept", "application/sparql-results+json")
                    .send_form([("query", query.as_str())])?;
                Ok(reply.body_mut().with_config().limit(50 << 20).read_to_vec()?)
            })
            .context("asking Wikidata")
        })?;
        parse(&json)
    })?;
    Ok(answers.into_iter().flatten().collect())
}

fn query(qids: &[String]) -> String {
    let list = |ids: &mut dyn Iterator<Item = &str>| {
        ids.map(|id| format!("wd:{id}")).collect::<Vec<_>>().join(" ")
    };
    let items = list(&mut qids.iter().map(String::as_str));
    let properties = list(&mut PROPERTIES.split(' '));
    // Areas come in many units, so ask for the normalised value, which is in square metres.
    format!(
        "SELECT ?item ?p ?v ?vLabel ?rank ?time ?end WHERE {{
  VALUES ?item {{ {items} }}
  VALUES ?p {{ {properties} }}
  ?p wikibase:claim ?c ; wikibase:statementProperty ?s .
  ?item ?c ?st . ?st wikibase:rank ?rank .
  FILTER(?rank != wikibase:DeprecatedRank)
  ?st ?s ?raw .
  OPTIONAL {{ ?st psn:P2046/wikibase:quantityAmount ?square_metres }}
  BIND(COALESCE(?square_metres, ?raw) AS ?v)
  OPTIONAL {{ ?st pq:P585|pq:P580 ?time }}
  OPTIONAL {{ ?st pq:P582 ?end }}
  SERVICE wikibase:label {{ bd:serviceParam wikibase:language \"en,mul\". }}
}}"
    )
}

#[derive(Deserialize)]
struct Answer {
    results: Bindings,
}

#[derive(Deserialize)]
struct Bindings {
    bindings: Vec<Row>,
}

#[derive(Deserialize)]
struct Row {
    item: Value,
    p: Value,
    v: Value,
    #[serde(rename = "vLabel")]
    label: Option<Value>,
    rank: Value,
    time: Option<Value>,
    end: Option<Value>,
}

#[derive(Deserialize)]
struct Value {
    value: String,
    #[serde(rename = "xml:lang")]
    lang: Option<String>,
}

struct Statement {
    value: String,
    label: String,
    lang: Option<String>,
    preferred: bool,
    time: String,
}

fn id(uri: &str) -> &str {
    uri.rsplit('/').next().unwrap_or(uri)
}

/// Whether a label is just an identifier, which means there is no name to show.
fn is_id(label: &str) -> bool {
    let digits = label.strip_prefix('Q');
    digits.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

pub fn parse(json: &[u8]) -> Result<HashMap<String, Entity>> {
    let answer: Answer = serde_json::from_slice(json).context("reading Wikidata's answer")?;
    let mut entities: HashMap<String, BTreeMap<String, Vec<Statement>>> = HashMap::new();
    for row in answer.results.bindings {
        if row.end.is_some() {
            continue;
        }
        let statement = Statement {
            label: row.label.map(|l| l.value).unwrap_or_default(),
            value: row.v.value,
            lang: row.v.lang,
            preferred: row.rank.value.ends_with("PreferredRank"),
            time: row.time.map(|t| t.value).unwrap_or_default(),
        };
        let properties = entities.entry(id(&row.item.value).into()).or_default();
        properties.entry(id(&row.p.value).into()).or_default().push(statement);
    }
    Ok(entities.into_iter().map(|(qid, p)| (qid, entity(p))).collect())
}

fn entity(mut properties: BTreeMap<String, Vec<Statement>>) -> Entity {
    // Names are filtered first, or a preferred French one would hide the English one.
    if let Some(names) = properties.get_mut("P1448") {
        names.retain(|n| n.lang.as_deref() == Some("en"));
    }
    if let Some(zones) = properties.get_mut("P421") {
        zones.retain(|z| z.label.starts_with("UTC"));
    }
    // Preferred statements if there are any, newest first, then alphabetical to stay stable.
    let best = |p: &str| {
        let mut all: Vec<&Statement> = properties.get(p).into_iter().flatten().collect();
        if all.iter().any(|s| s.preferred) {
            all.retain(|s| s.preferred);
        }
        all.sort_by(|a, b| b.time.cmp(&a.time).then(a.label.cmp(&b.label)));
        all
    };
    // Wikidata keeps many former office holders, so only count those known to have started lately.
    let day = |ago: i64| crate::world::iso_date(crate::world::now() - ago * 86_400);
    let (earliest, today) = (day(5 * 365), day(0));
    let leader = |p: &str| {
        let mut all: Vec<&Statement> = properties.get(p).into_iter().flatten().collect();
        all.retain(|s| s.time.get(..10).is_some_and(|d| d >= &*earliest && d <= &*today));
        all.sort_by(|a, b| b.time.cmp(&a.time).then(a.label.cmp(&b.label)));
        all.into_iter().map(|s| s.label.clone()).find(|l| !l.is_empty() && !is_id(l))
    };
    let labels = |p: &str| {
        let mut out: Vec<String> = Vec::new();
        for s in best(p) {
            if !s.label.is_empty() && !is_id(&s.label) && !out.contains(&s.label) {
                out.push(s.label.clone());
            }
        }
        out
    };
    let label = |p: &str| labels(p).into_iter().next();
    let number = |p: &str| best(p).first().and_then(|s| s.value.parse::<f64>().ok());
    let some_labels = |p: &str, limit: usize| {
        let mut all = labels(p);
        all.sort();
        all.truncate(limit);
        all
    };
    let mut time_zones = labels("P421");
    time_zones.sort_by_key(|z| offset_minutes(z));
    let government = some_labels("P122", 2).join(", ");
    Entity {
        facts: Facts {
            official_name: best("P1448")
                .first()
                .map(|s| s.value.trim_start_matches("the ").to_string()),
            capital: label("P36"),
            population: number("P1082").map(|n| n as u64),
            area_km2: number("P2046").map(|m2| m2 / 1e6),
            government: (!government.is_empty()).then_some(government),
            head_of_state: leader("P35"),
            head_of_government: leader("P6"),
            languages: some_labels("P37", 6),
            currencies: some_labels("P38", 3),
            gdp_usd: number("P2131"),
            calling_code: label("P474"),
            tld: label("P78"),
            time_zones,
        },
        flag: best("P41").first().map(|s| id(&s.value).to_string()),
    }
}

/// "UTC−03:30" becomes -210.
fn offset_minutes(zone: &str) -> i32 {
    let digits = zone.trim_start_matches("UTC");
    let sign = if digits.starts_with(['−', '-']) { -1 } else { 1 };
    let mut parts = digits.trim_start_matches(['−', '-', '+', '±']).split(':');
    let mut part = || parts.next().and_then(|p| p.parse::<i32>().ok()).unwrap_or(0);
    sign * (part() * 60 + part())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// property, value, label, rank, date, end
    type Row<'a> = (&'a str, &'a str, &'a str, &'a str, &'a str, &'a str);

    fn facts(rows: &[Row]) -> Facts {
        let uri = |s: &str| json!({"type": "uri", "value": s});
        let rows: Vec<Value> = rows
            .iter()
            .map(|(p, v, label, rank, time, end)| {
                let mut row = json!({
                    "item": uri("http://www.wikidata.org/entity/Q1"),
                    "p": uri(&format!("http://www.wikidata.org/entity/{p}")),
                    "v": {"type": "literal", "value": v},
                    "vLabel": {"type": "literal", "value": label},
                    "rank": uri(&format!("http://wikiba.se/ontology#{rank}Rank")),
                });
                if *p == "P1448" {
                    row["v"]["xml:lang"] = json!(label);
                }
                for (key, text) in [("time", time), ("end", end)] {
                    if !text.is_empty() {
                        row[key] = json!({"type": "literal", "value": format!("{text}T00:00:00Z")});
                    }
                }
                row
            })
            .collect();
        let all = parse(json!({"results": {"bindings": rows}}).to_string().as_bytes()).unwrap();
        all.get("Q1").map(|e| e.facts.clone()).unwrap_or_default()
    }

    #[test]
    fn only_leaders_known_to_be_recent_are_kept() {
        let day = |ago: i64| crate::world::iso_date(crate::world::now() - ago * 86_400);
        let (old, recent, future) = (day(3000), day(400), day(-30));
        let leader = |rows: &[Row]| facts(rows).head_of_government;
        let ended = ("P6", "a", "Ended", "Preferred", recent.as_str(), "2026-01-01");
        let current = ("P6", "b", "Current", "Normal", recent.as_str(), "");
        let stale = ("P6", "c", "Stale", "Preferred", old.as_str(), "");
        let undated = ("P6", "d", "Undated", "Normal", "", "");
        let coming = ("P6", "e", "Coming", "Normal", future.as_str(), "");
        assert_eq!(leader(&[ended, current, stale, undated, coming]).as_deref(), Some("Current"));
        assert_eq!(leader(&[ended, stale, undated, coming]), None);
    }

    #[test]
    fn preferred_beats_newer_and_newest_wins_otherwise() {
        let f = facts(&[
            ("P1082", "100", "100", "Normal", "2024-01-01", ""),
            ("P1082", "90", "90", "Normal", "2020-01-01", ""),
            ("P2131", "5", "5", "Preferred", "2022-01-01", ""),
            ("P2131", "7", "7", "Normal", "2025-01-01", ""),
        ]);
        assert_eq!((f.population, f.gdp_usd), (Some(100), Some(5.0)));
    }

    #[test]
    fn lists_keep_every_value_once() {
        let f = facts(&[
            ("P38", "a", "peso", "Normal", "", ""),
            ("P38", "b", "dollar", "Normal", "", ""),
            ("P38", "b", "dollar", "Normal", "", ""),
        ]);
        assert_eq!(f.currencies, ["dollar", "peso"]);
    }

    #[test]
    fn unlabelled_and_missing_values_are_dropped() {
        let f = facts(&[("P36", "x", "Q12345", "Normal", "", "")]);
        assert_eq!(f, Facts::default());
    }

    #[test]
    fn names_zones_areas_and_domains() {
        let f = facts(&[
            ("P1448", "République", "fr", "Preferred", "", ""),
            ("P1448", "the Republic of X", "en", "Normal", "", ""),
            ("P421", "a", "UTC+03:00", "Normal", "", ""),
            ("P421", "b", "UTC−02:00", "Normal", "", ""),
            ("P421", "c", "Europe/Kyiv", "Normal", "", ""),
            ("P2046", "603628000000", "603628000000", "Normal", "", ""),
            ("P78", "x", ".ua", "Preferred", "", ""),
            ("P78", "y", ".укр", "Normal", "", ""),
        ]);
        assert_eq!(f.official_name.as_deref(), Some("Republic of X"));
        assert_eq!(f.time_zones, ["UTC−02:00", "UTC+03:00"]);
        assert_eq!((f.area_km2, f.tld.as_deref()), (Some(603_628.0), Some(".ua")));
    }
}
