//! Country facts from Wikidata.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result};
use atlas_core::model::{Facts, Pt};
use atlas_core::project::project;
use serde::Deserialize;

use crate::http;

/// Its name, longitude and latitude.
pub type Capital = (String, Option<(f64, f64)>);

/// What Wikidata says about one place.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entity {
    pub facts: Facts,
    /// Where `facts.capital` is, in Equal Earth.
    pub capital_at: Option<Pt>,
    /// All that are as good as `facts.capital`, each with its longitude and latitude.
    pub capitals: Vec<Capital>,
    /// The flag's file name on Wikimedia Commons.
    pub flag: Option<String>,
}

const PROPERTIES: &str = "P1448 P36 P1082 P2046 P122 P35 P6 P37 P38 P2131 P474 P78 P421 P41";
const BATCH: usize = 45;

pub fn fetch(qids: &[String], cache: &Path) -> Result<HashMap<String, Entity>> {
    let batches: Vec<&[String]> = qids.chunks(BATCH).collect();
    let answers = http::parallel(&batches, 3, |batch| {
        let query = query(batch);
        let json = http::daily(&query, cache, || ask(&query))?;
        parse(&json)
    })?;
    Ok(answers.into_iter().flatten().collect())
}

pub fn ask(query: &str) -> Result<Vec<u8>> {
    http::send(|| {
        http::agent()
            .post("https://query.wikidata.org/sparql")
            .header("Accept", "application/sparql-results+json")
            .send_form([("query", query)])
    })
    .context("asking Wikidata")
}

fn query(qids: &[String]) -> String {
    let list = |ids: &mut dyn Iterator<Item = &str>| {
        ids.map(|id| format!("wd:{id}")).collect::<Vec<_>>().join(" ")
    };
    let items = list(&mut qids.iter().map(String::as_str));
    let properties = list(&mut PROPERTIES.split(' '));
    // Areas come in many units, so ask for the normalised value, which is in square metres.
    format!(
        "SELECT ?item ?p ?v ?vLabel ?rank ?time ?end ?at WHERE {{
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
  OPTIONAL {{ ?st ps:P36/wdt:P625 ?at }}
  SERVICE wikibase:label {{ bd:serviceParam wikibase:language \"en,mul\". }}
}}"
    )
}

/// What Wikidata says about a part of a country.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Subdivision {
    /// In English, or empty.
    pub name: String,
    /// In km², each that is stated of the whole or of its land and has not ended, the smallest first.
    pub areas: Vec<f64>,
    pub population: Option<u64>,
    /// All that are equally good, each with its longitude and latitude.
    pub capitals: Vec<Capital>,
    pub ended: bool,
}

pub fn subdivisions(qids: &[String], cache: &Path) -> Result<HashMap<String, Subdivision>> {
    let entities = fetch(qids, cache)?;
    let batches: Vec<&[String]> = qids.chunks(BATCH).collect();
    let basics = http::parallel(&batches, 3, |batch| {
        let query = basics_query(batch);
        parse_basics(&http::daily(&query, cache, || ask(&query))?)
    })?;
    Ok(join(basics.into_iter().flatten().collect(), &entities))
}

/// Those of the items that no longer exist, or have a date on which they end.
pub fn ended(qids: &[String], cache: &Path) -> Result<HashSet<String>> {
    let batches: Vec<&[String]> = qids.chunks(500).collect();
    let found = http::parallel(&batches, 1, |batch| {
        let items: Vec<String> = batch.iter().map(|id| format!("wd:{id}")).collect();
        let items = items.join(" ");
        let query =
            format!("SELECT ?item ?end WHERE {{ VALUES ?item {{ {items} }} ?item wdt:P576 ?end }}");
        parse_basics(&http::daily(&query, cache, || ask(&query))?)
    })?;
    Ok(found.into_iter().flatten().filter(|(_, s)| s.ended).map(|(qid, _)| qid).collect())
}

fn basics_query(qids: &[String]) -> String {
    let items: Vec<String> = qids.iter().map(|id| format!("wd:{id}")).collect();
    format!(
        "SELECT ?item ?label ?end ?area WHERE {{
  VALUES ?item {{ {} }}
  OPTIONAL {{ ?item rdfs:label ?en FILTER(LANG(?en) = \"en\") }}
  OPTIONAL {{ ?item rdfs:label ?any FILTER(LANG(?any) = \"mul\") }}
  BIND(COALESCE(?en, ?any) AS ?label)
  OPTIONAL {{ ?item wdt:P576 ?end }}
  OPTIONAL {{
    ?item p:P2046 ?st . ?st wikibase:rank ?rank ; psn:P2046/wikibase:quantityAmount ?area .
    FILTER(?rank != wikibase:DeprecatedRank)
    FILTER NOT EXISTS {{ ?st pq:P582 ?until }}
    FILTER(NOT EXISTS {{ ?st pq:P518 ?part }} || EXISTS {{
      ?st pq:P518/rdfs:label ?of
      FILTER(LANG(?of) = \"en\" && STR(?of) IN (\"whole\", \"land\", \"landmass\"))
    }})
  }}
}}",
        items.join(" ")
    )
}

#[derive(Deserialize)]
struct Basics {
    results: BasicRows,
}

#[derive(Deserialize)]
struct BasicRows {
    bindings: Vec<BasicRow>,
}

#[derive(Deserialize)]
struct BasicRow {
    item: Value,
    label: Option<Value>,
    end: Option<Value>,
    area: Option<Value>,
}

/// Only what `basics_query` asks for.
fn parse_basics(json: &[u8]) -> Result<HashMap<String, Subdivision>> {
    let answer: Basics = serde_json::from_slice(json).context("reading Wikidata's answer")?;
    let mut found: HashMap<String, Subdivision> = HashMap::new();
    for row in answer.results.bindings {
        let part = found.entry(id(&row.item.value).into()).or_default();
        part.name = row.label.map(|l| l.value).unwrap_or_default();
        part.ended |= row.end.is_some();
        // Normalised areas are in square metres.
        part.areas.extend(row.area.and_then(|a| a.value.parse::<f64>().ok()).map(|m2| m2 / 1e6));
    }
    for part in found.values_mut() {
        part.areas.sort_by(f64::total_cmp);
        part.areas.dedup();
    }
    Ok(found)
}

fn join(
    mut basics: HashMap<String, Subdivision>,
    entities: &HashMap<String, Entity>,
) -> HashMap<String, Subdivision> {
    for (qid, part) in &mut basics {
        if let Some(entity) = entities.get(qid) {
            part.population = entity.facts.population;
            part.capitals = entity.capitals.clone();
        }
    }
    basics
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
    /// Where the capital is.
    at: Option<Value>,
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
    at: Option<(f64, f64)>,
}

pub fn id(uri: &str) -> &str {
    uri.rsplit('/').next().unwrap_or(uri)
}

/// Whether a label is just an identifier, which means there is no name to show.
pub fn is_id(label: &str) -> bool {
    let digits = label.strip_prefix('Q');
    digits.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Reads "Point(30.5 50.4)".
pub fn lon_lat(point: &str) -> Option<(f64, f64)> {
    let (lon, lat) = point.strip_prefix("Point(")?.strip_suffix(')')?.split_once(' ')?;
    let (lon, lat): (f64, f64) = (lon.parse().ok()?, lat.parse().ok()?);
    (lon.abs() <= 180.0 && lat.abs() <= 90.0).then_some((lon, lat))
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
            at: row.at.and_then(|at| lon_lat(&at.value)),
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
    // A city may have several positions, and answers come in any order.
    let position = |name: &String| {
        let all = best("P36").into_iter().filter(|s| s.label == *name).filter_map(|s| s.at);
        all.min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)))
    };
    let capitals: Vec<Capital> =
        labels("P36").into_iter().map(|c| (c.clone(), position(&c))).collect();
    let (capital, capital_at) = capitals.first().cloned().unzip();
    let capital_at = capital_at.flatten();
    let government = some_labels("P122", 2).join(", ");
    Entity {
        facts: Facts {
            official_name: best("P1448")
                .first()
                .map(|s| s.value.trim_start_matches("the ").to_string()),
            capital,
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
        capital_at: capital_at.map(|(lon, lat)| project(lon, lat)),
        capitals,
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
    fn the_position_is_that_of_the_named_capital() {
        let row = |label: &str, rank: &str, at: &str| {
            json!({
                "item": {"value": "http://www.wikidata.org/entity/Q1"},
                "p": {"value": "http://www.wikidata.org/entity/P36"},
                "v": {"value": "x"},
                "vLabel": {"value": label},
                "rank": {"value": format!("http://wikiba.se/ontology#{rank}Rank")},
                "at": {"value": at},
            })
        };
        let entity = |rows: &[Value]| {
            let json = json!({"results": {"bindings": rows}}).to_string();
            parse(json.as_bytes()).unwrap().remove("Q1").unwrap()
        };
        let old = row("Almaty", "Normal", "Point(76.9 43.2)");
        let new = row("Astana", "Preferred", "Point(71.4 51.1)");
        let again = row("Astana", "Preferred", "Point(71.5 51.2)");
        for rows in [[old.clone(), new.clone(), again.clone()], [again, new, old]] {
            let e = entity(&rows);
            assert_eq!(e.facts.capital.as_deref(), Some("Astana"));
            assert_eq!(e.capital_at, Some(project(71.4, 51.1)));
        }
        for bad in ["", "Point(1)", "Point(200 10)", "<http://moon> Point(1 2)", "Point(NaN 1)"] {
            assert_eq!(entity(&[row("Astana", "Normal", bad)]).capital_at, None, "{bad}");
        }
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

    #[test]
    fn a_subdivision_has_its_label_and_whether_it_ended() {
        let row = |id: &str, more: Value| {
            let mut row =
                json!({"item": {"value": format!("http://www.wikidata.org/entity/{id}")}});
            row.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            row
        };
        let rows = [
            row("Q1", json!({"label": {"value": "West"}, "area": {"value": "9000000"}})),
            row("Q1", json!({"label": {"value": "West"}, "area": {"value": "7000000"}})),
            row("Q2", json!({"label": {"value": "Old"}, "end": {"value": "2025-07-01T00:00:00Z"}})),
            row("Q3", json!({})),
        ];
        let json = json!({"results": {"bindings": rows}}).to_string();
        let facts = Facts { area_km2: Some(5.0), capital: Some("C".into()), ..Facts::default() };
        let capitals = vec![("C".into(), Some((30.5, 50.4)))];
        let entity = Entity { facts, capitals, ..Entity::default() };
        let found =
            join(parse_basics(json.as_bytes()).unwrap(), &[("Q1".to_string(), entity)].into());
        let (lon, lat) = found["Q1"].capitals[0].1.unwrap();
        assert!((lon - 30.5).abs() < 1e-3 && (lat - 50.4).abs() < 1e-3);
        assert_eq!((found["Q1"].name.as_str(), &found["Q1"].areas[..]), ("West", &[7.0, 9.0][..]));
        assert_eq!(["Q1", "Q2", "Q3"].map(|id| found[id].ended), [false, true, false]);
        assert_eq!(found["Q3"].name, "");
    }

    #[test]
    #[ignore = "needs the network"]
    fn areas_of_the_whole_and_the_land_are_asked_for() {
        // Østfold also has areas of its forests, its sea and more.
        let query = basics_query(&["Q50614".into()]);
        let areas = &parse_basics(&ask(&query).unwrap()).unwrap()["Q50614"].areas;
        assert!(areas.iter().any(|a| (4100.0..4300.0).contains(a)), "the land: {areas:?}");
        assert!(areas.iter().all(|a| *a > 4000.0), "no forest: {areas:?}");
    }

    #[test]
    #[ignore = "needs the network"]
    fn areas_from_before_a_reform_do_not_count() {
        // Gia Lai had 15,510 km² until it was merged with another province in 2025.
        let query = basics_query(&["Q36662".into()]);
        let areas = &parse_basics(&ask(&query).unwrap()).unwrap()["Q36662"].areas;
        assert!(areas.iter().any(|a| (21_000.0..22_000.0).contains(a)), "{areas:?}");
        assert!(areas.iter().all(|a| *a > 20_000.0), "{areas:?}");
    }
}
