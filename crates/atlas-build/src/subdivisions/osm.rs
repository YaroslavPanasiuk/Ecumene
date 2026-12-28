//! Reads borders from OpenStreetMap, © OpenStreetMap contributors, ODbL.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use geo::{Area, Contains, Coord, InteriorPoint, LineString, MultiPolygon, Polygon};
use serde::Deserialize;

use super::Country;
use crate::http;

const SERVER: &str = "https://overpass-api.de/api/interpreter";

/// One subdivision as OpenStreetMap has it. Borders reach into the sea.
#[derive(Clone, Debug)]
pub struct Unit {
    /// ISO 3166-2.
    pub code: String,
    pub name: String,
    /// Empty if there is none.
    pub qid: String,
    /// Longitude and latitude.
    pub geom: MultiPolygon<f64>,
}

#[derive(Deserialize)]
struct Answer {
    /// Says that something went wrong, although the server answers 200.
    remark: Option<String>,
    elements: Vec<Relation>,
}

#[derive(Deserialize)]
struct Relation {
    tags: BTreeMap<String, String>,
    members: Vec<Member>,
}

#[derive(Deserialize)]
struct Member {
    #[serde(rename = "type")]
    kind: String,
    role: String,
    geometry: Option<Vec<Option<Position>>>,
}

#[derive(Deserialize, Clone, Copy)]
struct Position {
    lon: f64,
    lat: f64,
}

pub fn query(iso: &str, levels: &str, snapshot: &str) -> String {
    let levels = levels.split_whitespace().collect::<Vec<_>>().join("|");
    // Units that no longer exist keep their code, but have another kind of boundary.
    format!(
        "[out:json][timeout:170][date:\"{snapshot}\"];\n\
         relation[\"boundary\"=\"administrative\"][\"admin_level\"~\"^({levels})$\"]\
         [\"ISO3166-2\"~\"^{iso}-\"];out geom;"
    )
}

/// The units in the order of their codes.
pub fn parse(json: &[u8]) -> Result<Vec<Unit>> {
    let answer: Answer = serde_json::from_slice(json).context("reading OpenStreetMap's answer")?;
    if let Some(remark) = answer.remark {
        bail!("OpenStreetMap's answer is not complete: {remark}");
    }
    ensure!(!answer.elements.is_empty(), "OpenStreetMap has no such units");
    let mut units = answer.elements.into_iter().map(unit).collect::<Result<Vec<_>>>()?;
    units.sort_by(|a, b| a.code.cmp(&b.code));
    for pair in units.windows(2) {
        ensure!(pair[0].code != pair[1].code, "OpenStreetMap has {} twice", pair[0].code);
    }
    Ok(units)
}

fn unit(relation: Relation) -> Result<Unit> {
    let tag = |key: &str| relation.tags.get(key).cloned();
    let code = tag("ISO3166-2").context("a unit has no code")?;
    let geom = area(&relation.members).with_context(|| format!("the border of {code}"))?;
    let name = tag("name:en").or_else(|| tag("name")).unwrap_or_default();
    Ok(Unit { name, qid: tag("wikidata").unwrap_or_default(), geom, code })
}

/// Joins the lines of a border.
fn area(members: &[Member]) -> Result<MultiPolygon<f64>> {
    let (mut outer, mut inner) = (Vec::new(), Vec::new());
    for member in members.iter().filter(|m| m.kind == "way") {
        let lines = match member.role.as_str() {
            "outer" | "" => &mut outer,
            "inner" => &mut inner,
            role => bail!("a line has the role {role}"),
        };
        let points = member.geometry.iter().flatten().copied().collect::<Option<Vec<_>>>();
        let points = points.filter(|p| p.len() >= 2).context("a line has no points")?;
        lines.push(points.into_iter().map(|p| Coord { x: p.lon, y: p.lat }).collect());
    }
    let mut parts: Vec<Polygon<f64>> =
        rings(outer)?.into_iter().map(|ring| Polygon::new(ring, vec![])).collect();
    ensure!(!parts.is_empty(), "it has no lines");
    // Each hole belongs to the smallest part around it, which is not an island in the hole.
    parts.sort_by(|a, b| a.unsigned_area().total_cmp(&b.unsigned_area()));
    for hole in rings(inner)? {
        let whole = Polygon::new(hole.clone(), vec![]);
        let inside = whole.interior_point().context("a hole is empty")?;
        let is_larger = |p: &Polygon<f64>| p.unsigned_area() > whole.unsigned_area();
        let around = parts.iter_mut().find(|p| is_larger(p) && p.contains(&inside));
        around.context("a hole is outside")?.interiors_push(hole);
    }
    Ok(MultiPolygon(parts))
}

/// Coordinates have seven decimals.
fn key(c: Coord<f64>) -> [i64; 2] {
    [(c.x * 1e7).round() as i64, (c.y * 1e7).round() as i64]
}

/// Joins lines at their ends. Rings that touch in a point stay apart.
fn rings(mut lines: Vec<Vec<Coord<f64>>>) -> Result<Vec<LineString<f64>>> {
    let mut at: HashMap<[i64; 2], Vec<usize>> = HashMap::new();
    for (i, line) in lines.iter().enumerate() {
        at.entry(key(line[0])).or_default().push(i);
        at.entry(key(line[line.len() - 1])).or_default().push(i);
    }
    let mut used = vec![false; lines.len()];
    let mut rings = Vec::new();
    for first in 0..lines.len() {
        if used[first] {
            continue;
        }
        // Lines walked so far, each from its first point to its last.
        let mut path: Vec<usize> = Vec::new();
        let mut on_path: HashSet<[i64; 2]> = HashSet::new();
        let mut here = key(lines[first][0]);
        let mut next = Some(first);
        while let Some(i) = next {
            used[i] = true;
            if key(lines[i][0]) != here {
                lines[i].reverse();
            }
            on_path.insert(here);
            path.push(i);
            here = key(lines[i][lines[i].len() - 1]);
            if on_path.contains(&here) {
                let start = path.iter().rposition(|i| key(lines[*i][0]) == here).unwrap_or(0);
                let mut ring: Vec<Coord<f64>> = Vec::new();
                for i in path.drain(start..) {
                    on_path.remove(&key(lines[i][0]));
                    ring.extend(&lines[i]);
                }
                ring.dedup();
                rings.push(LineString(ring));
            }
            next = at[&here].iter().copied().find(|i| !used[*i]).filter(|_| !path.is_empty());
        }
        if let Some(last) = path.last() {
            let end = lines[*last][lines[*last].len() - 1];
            bail!("it is open at {}, {}", end.x, end.y);
        }
    }
    Ok(rings)
}

/// Of the units only, as the rest of an answer says when it was asked.
pub fn checksum(json: &[u8]) -> Result<String> {
    let mut answer: serde_json::Value = serde_json::from_slice(json)?;
    Ok(http::sha256_hex(answer["elements"].take().to_string().as_bytes()))
}

fn ask(query: &str) -> Result<Vec<u8>> {
    http::send(|| {
        let request = http::agent().post(SERVER).config();
        let request = request.timeout_global(Some(Duration::from_secs(180))).build();
        request.send_form([("data", query)])
    })
    .context("asking OpenStreetMap")
}

/// All units that the source has, also those that the list drops.
pub fn fetch(key: &str, country: &Country, snapshot: &str, cache: &Path) -> Result<Vec<Unit>> {
    fetch_with(key, country, snapshot, cache, ask)
}

fn fetch_with(
    key: &str,
    country: &Country,
    snapshot: &str,
    cache: &Path,
    ask: impl Fn(&str) -> Result<Vec<u8>>,
) -> Result<Vec<Unit>> {
    let query = query(&country.iso, &country.level, snapshot);
    let verify = |json: &[u8]| {
        let found = checksum(json)?;
        if country.sha256.is_empty() {
            println!("{key}: sha256 = \"{found}\"");
        } else {
            let expected = &country.sha256;
            ensure!(
                found == *expected,
                "checksum mismatch for {key}: expected {expected}, got {found}"
            );
        }
        anyhow::Ok(())
    };
    let json = http::kept(&query, cache, || {
        let json = ask(&query)?;
        parse(&json)?;
        // Before it is kept, as an answer can be cut short and still look right.
        verify(&json)?;
        Ok(json)
    });
    let json = json.with_context(|| format!("the subdivisions of {key}"))?;
    verify(&json)?;
    parse(&json).with_context(|| format!("the subdivisions of {key}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::Area;
    use serde_json::{Value, json};

    /// A border relation of lines, each with its role.
    fn relation(code: &str, lines: &[(&str, &[[f64; 2]])]) -> Value {
        let member = |(role, points): &(&str, &[[f64; 2]])| {
            let geometry: Vec<_> =
                points.iter().map(|[x, y]| json!({"lon": x, "lat": y})).collect();
            json!({"type": "way", "ref": 1, "role": role, "geometry": geometry})
        };
        let mut members: Vec<Value> = lines.iter().map(member).collect();
        members.push(json!({"type": "node", "ref": 2, "role": "admin_centre", "lat": 0, "lon": 0}));
        json!({"type": "relation", "id": 1, "members": members,
            "tags": {"ISO3166-2": code, "name": "Ein", "name:en": "One", "wikidata": "Q1"}})
    }

    fn answer(relations: &[Value]) -> Vec<u8> {
        json!({"version": 0.6, "elements": relations}).to_string().into_bytes()
    }

    fn square(x: f64, size: f64) -> [[f64; 2]; 5] {
        [[x, 0.0], [x + size, 0.0], [x + size, size], [x, size], [x, 0.0]]
    }

    fn error(relations: &[Value]) -> String {
        format!("{:#}", parse(&answer(relations)).unwrap_err())
    }

    #[test]
    fn lines_in_any_order_and_direction_become_rings() {
        let lines: [(&str, &[[f64; 2]]); 3] = [
            ("outer", &[[0.0, 0.0], [1.0, 0.0]]),
            ("outer", &[[0.0, 0.0], [0.0, 1.0]]),
            ("outer", &[[1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]),
        ];
        let units = parse(&answer(&[relation("AA-1", &lines)])).unwrap();
        assert_eq!(units[0].geom.unsigned_area(), 1.0);
    }

    #[test]
    fn inner_rings_are_holes_and_several_outer_rings_are_parts() {
        let hole = [[1.0, 1.0], [2.0, 1.0], [2.0, 2.0], [1.0, 2.0], [1.0, 1.0]];
        let lines: [(&str, &[[f64; 2]]); 3] =
            [("inner", &hole), ("outer", &square(0.0, 4.0)), ("", &square(9.0, 1.0))];
        let units = parse(&answer(&[relation("AA-1", &lines)])).unwrap();
        assert_eq!((units[0].geom.unsigned_area(), units[0].geom.0.len()), (16.0, 2));
    }

    #[test]
    fn a_hole_with_an_island_stays_in_the_land_around_it() {
        let hole = [[2.0, 2.0], [8.0, 2.0], [8.0, 8.0], [2.0, 8.0], [2.0, 2.0]];
        let island = [[4.0, 4.0], [6.0, 4.0], [6.0, 6.0], [4.0, 6.0], [4.0, 4.0]];
        let lines: [(&str, &[[f64; 2]]); 3] =
            [("outer", &square(0.0, 10.0)), ("inner", &hole), ("outer", &island)];
        let units = parse(&answer(&[relation("AA-1", &lines)])).unwrap();
        assert_eq!(units[0].geom.unsigned_area(), 68.0);
    }

    #[test]
    fn a_line_with_an_unknown_role_is_an_error() {
        let lines: [(&str, &[[f64; 2]]); 2] =
            [("outer", &square(0.0, 1.0)), ("exclave", &square(3.0, 1.0))];
        let error = error(&[relation("AA-1", &lines)]);
        assert!(error.contains("AA-1") && error.contains("exclave"), "{error}");
    }

    #[test]
    fn former_units_are_not_asked_for() {
        assert!(query("SI", "8", "x").contains("\"boundary\"=\"administrative\""));
    }

    #[test]
    fn rings_that_touch_in_a_point_stay_apart() {
        let lines: [(&str, &[[f64; 2]]); 4] = [
            ("outer", &[[1.0, 1.0], [0.0, 1.0], [0.0, 0.0]]),
            ("outer", &[[1.0, 1.0], [2.0, 1.0], [2.0, 2.0]]),
            ("outer", &[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]),
            ("outer", &[[2.0, 2.0], [1.0, 2.0], [1.0, 1.0]]),
        ];
        let units = parse(&answer(&[relation("AA-1", &lines)])).unwrap();
        assert_eq!((units[0].geom.unsigned_area(), units[0].geom.0.len()), (2.0, 2));
    }

    #[test]
    fn an_open_ring_is_an_error() {
        let open = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]];
        assert!(error(&[relation("AA-1", &[("outer", &open)])]).contains("AA-1"));
        assert!(error(&[relation("AA-2", &[])]).contains("AA-2"), "no lines at all");
    }

    #[test]
    fn a_line_without_its_points_is_an_error() {
        let mut broken = relation("AA-1", &[("outer", &square(0.0, 1.0))]);
        broken["members"][0]["geometry"][1] = Value::Null;
        assert!(error(&[broken]).contains("AA-1"));
        let mut missing =
            relation("AA-1", &[("outer", &square(0.0, 1.0)), ("outer", &square(3.0, 1.0))]);
        missing["members"][1].as_object_mut().unwrap().remove("geometry");
        assert!(error(&[missing]).contains("AA-1"));
    }

    #[test]
    fn a_code_that_is_there_twice_is_an_error() {
        let one = relation("AA-1", &[("outer", &square(0.0, 1.0))]);
        assert!(error(&[one.clone(), one]).contains("AA-1"));
    }

    #[test]
    fn an_answer_with_a_remark_is_refused() {
        let late = br#"{"remark":"runtime error: Query timed out","elements":[]}"#;
        assert!(parse(late).unwrap_err().to_string().contains("timed out"));
        assert!(parse(br#"{"elements":[]}"#).is_err());
        assert!(parse(b"<html>busy</html>").is_err());
    }

    #[test]
    fn a_short_answer_is_refused_and_not_kept() {
        let units = ["AA-1", "AA-2"].map(|c| relation(c, &[("outer", &square(0.0, 1.0))]));
        let (whole, short) = (answer(&units), answer(&units[..1]));
        let text = format!(
            "snapshot = \"x\"\n[country.AAA]\niso = \"AA\"\nlevel = \"4\"\nkind = \"k\"\ncount = 2\nsha256 = \"{}\"\n\
             second = []\nreason = \"r\"\nsource = \"s\"",
            checksum(&whole).unwrap()
        );
        let country = &crate::subdivisions::read_list(&text).unwrap().country["AAA"];
        let cache = tempfile::tempdir().unwrap();
        let fetch =
            |json: &[u8]| fetch_with("AAA", country, "x", cache.path(), |_| Ok(json.to_vec()));
        assert!(format!("{:#}", fetch(&short).unwrap_err()).contains("checksum mismatch"));
        assert_eq!(fetch(&whole).unwrap().len(), 2, "it is asked for again");
        assert_eq!(fetch(&short).unwrap().len(), 2, "what is right is kept");
    }

    #[test]
    fn names_prefer_english() {
        let mut relations =
            ["AA-2", "AA-1"].map(|code| relation(code, &[("outer", &square(0.0, 1.0))]));
        let tags = relations[0]["tags"].as_object_mut().unwrap();
        tags.remove("name:en");
        tags.remove("wikidata");
        let units = parse(&answer(&relations)).unwrap();
        let found: Vec<_> =
            units.iter().map(|u| (u.code.as_str(), u.name.as_str(), u.qid.as_str())).collect();
        assert_eq!(found, [("AA-1", "One", "Q1"), ("AA-2", "Ein", "")]);
    }

    #[test]
    fn the_query_names_the_date_the_level_and_the_country() {
        let query = query("SI", "7 8", "2026-12-01T00:00:00Z");
        for part in ["[date:\"2026-12-01T00:00:00Z\"]", "\"^(7|8)$\"", "\"^SI-\"", "out geom;"] {
            assert!(query.contains(part), "{part} in {query}");
        }
    }

    #[test]
    fn the_checksum_ignores_when_it_was_asked() {
        let at = |time: &str| format!(r#"{{"osm3s":{{"timestamp":"{time}"}},"elements":[1]}}"#);
        let sums = ["a", "b"].map(|time| checksum(at(time).as_bytes()).unwrap());
        assert_eq!(sums[0], sums[1]);
        assert_ne!(sums[0], checksum(br#"{"elements":[2]}"#).unwrap());
    }
}
