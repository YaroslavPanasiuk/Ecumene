//! Reads Natural Earth GeoJSON.

use anyhow::{Context, Result};
use geo::{Coord, LineString, MultiPolygon, Polygon};
use serde::Deserialize;

#[derive(Clone, Debug)]
pub struct RawArea {
    pub key: String,
    pub qid: String,
    pub name: String,
    /// The formal name, which may be empty.
    pub formal: String,
    pub sovereign_key: String,
    /// Longitude and latitude.
    pub geom: MultiPolygon<f64>,
}

#[derive(Deserialize)]
struct Collection {
    features: Vec<Feature>,
}

#[derive(Deserialize)]
struct Feature {
    properties: serde_json::Map<String, serde_json::Value>,
    geometry: Geometry,
}

type Rings = Vec<Vec<[f64; 2]>>;

#[derive(Deserialize)]
#[serde(tag = "type", content = "coordinates")]
pub enum Geometry {
    Polygon(Rings),
    MultiPolygon(Vec<Rings>),
}

impl From<Geometry> for MultiPolygon<f64> {
    fn from(geometry: Geometry) -> Self {
        let polygons = match geometry {
            Geometry::Polygon(p) => vec![p],
            Geometry::MultiPolygon(m) => m,
        };
        polygons.into_iter().map(polygon).collect()
    }
}

/// Keyed by `ADM0_A3`.
pub fn parse_countries(json: &[u8]) -> Result<Vec<RawArea>> {
    parse(json, "ADM0_A3", "NAME_LONG")
}

/// Keyed by `GU_A3`.
pub fn parse_units(json: &[u8]) -> Result<Vec<RawArea>> {
    parse(json, "GU_A3", "GEOUNIT")
}

/// Keyed by `BRK_A3`.
pub fn parse_disputed(json: &[u8]) -> Result<Vec<RawArea>> {
    parse(json, "BRK_A3", "BRK_NAME")
}

fn parse(json: &[u8], key: &str, name: &str) -> Result<Vec<RawArea>> {
    let all: Collection = serde_json::from_slice(json).context("reading GeoJSON")?;
    all.features
        .into_iter()
        .map(|f| {
            let text = |k: &str| {
                let v = f.properties.get(k).and_then(|v| v.as_str()).unwrap_or_default();
                v.trim_matches(['\u{feff}', ' ', '\0']).to_string()
            };
            let area = RawArea {
                key: text(key),
                qid: text("WIKIDATAID"),
                name: text(name),
                formal: text("FORMAL_EN"),
                sovereign_key: text("SOV_A3"),
                geom: f.geometry.into(),
            };
            anyhow::ensure!(!area.key.is_empty(), "an area has no {key}");
            Ok(area)
        })
        .collect()
}

pub fn polygon(rings: Rings) -> Polygon<f64> {
    let line = |r: Vec<[f64; 2]>| LineString(r.into_iter().map(|[x, y]| Coord { x, y }).collect());
    let mut rings = rings.into_iter().map(line);
    Polygon::new(rings.next().unwrap_or(LineString(vec![])), rings.collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::Contains;

    #[test]
    fn reads_both_geometry_kinds() {
        let json = r#"{"type":"FeatureCollection","features":[
            {"type":"Feature","properties":{"BRK_A3":"B96","BRK_NAME":"\ufeffVukovar Island","WIKIDATAID":null,"SOV_A3":"SRB"},
             "geometry":{"type":"Polygon","coordinates":[[[0,0],[1,0],[1,1],[0,0]]]}},
            {"type":"Feature","properties":{"BRK_A3":"B20","BRK_NAME":"N. Cyprus","WIKIDATAID":"Q23681","SOV_A3":"CYN"},
             "geometry":{"type":"MultiPolygon","coordinates":[[[[0,0],[1,0],[1,1],[0,0]]],[[[5,5],[6,5],[6,6],[5,5]]]]}}]}"#;
        let a = parse_disputed(json.as_bytes()).unwrap();
        assert_eq!((a[0].name.as_str(), a[0].qid.as_str()), ("Vukovar Island", ""));
        assert_eq!((a[1].key.as_str(), a[1].geom.0.len()), ("B20", 2));
    }

    #[test]
    #[ignore = "needs the downloaded Natural Earth files"]
    fn natural_earth_base_follows_recognised_borders() {
        let sources = crate::sources().unwrap();
        let areas = parse_countries(&sources.countries.get(crate::cache_dir()).unwrap()).unwrap();
        let at = |x, y| {
            let p = geo::Point::new(x, y);
            areas.iter().filter(|a| a.geom.contains(&p)).map(|a| a.key.as_str()).collect::<Vec<_>>()
        };
        assert_eq!(at(34.10, 44.95), ["UKR"], "Simferopol");
        assert_eq!(at(41.05, 43.01), ["GEO"], "Sukhumi");
        assert_eq!(at(21.16, 42.66), ["SRB"], "Pristina");
        assert_eq!(at(44.06, 9.56), ["SOM"], "Hargeisa");
        assert_eq!(at(35.20, 31.90), ["PSX"], "Ramallah");
    }
}
