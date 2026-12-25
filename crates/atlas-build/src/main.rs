//! Builds the Ecumene world file.
#![allow(dead_code)] // Until every stage is wired up.

mod http;
mod natural_earth;
mod topology;

use std::path::Path;

use anyhow::{Context, Result};
use serde::Deserialize;

#[derive(Deserialize)]
struct Source {
    url: String,
    sha256: String,
}

impl Source {
    fn get(&self, cache: &Path) -> Result<Vec<u8>> {
        http::cached_get(&self.url, Some(&self.sha256), cache)
    }
}

#[derive(Deserialize)]
struct Sources {
    countries: Source,
    disputed: Source,
    units: Source,
}

fn repo() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

fn cache_dir() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.cache"))
}

fn sources() -> Result<Sources> {
    read_toml(&repo().join("data/sources.toml"))
}

fn read_toml<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let text = std::fs::read_to_string(path).with_context(|| path.display().to_string())?;
    toml::from_str(&text).with_context(|| path.display().to_string())
}

fn main() -> Result<()> {
    let s = sources()?;
    let c = natural_earth::parse_countries(&s.countries.get(cache_dir())?)?;
    let d = natural_earth::parse_disputed(&s.disputed.get(cache_dir())?)?;
    let geoms: Vec<_> = c.iter().chain(&d).map(|a| a.geom.clone()).collect();
    let t = std::time::Instant::now();
    let built = topology::build_shapes(&geoms);
    println!("built in {:?}", t.elapsed());
    for lod in 0..3 {
        let polys = built.shapes[..c.len()].iter().flat_map(|s| &s.lods[lod]);
        let (n, pts) = polys
            .fold((0, 0), |(n, k), p| (n + 1, k + p.rings.iter().map(Vec::len).sum::<usize>()));
        println!("lod {lod}: {n} polygons, {pts} points");
    }
    let bad = |s: &&atlas_core::model::Shape| !s.lods[2].iter().any(|p| p.contains(s.label_at));
    println!("labels outside: {}", built.shapes.iter().filter(bad).count());
    for k in ["FRA", "UKR", "LSO", "PSX"] {
        let i = c.iter().position(|a| a.key == k).unwrap();
        let n: Vec<_> =
            built.neighbours[i].iter().filter(|j| **j < c.len()).map(|j| &c[*j].key).collect();
        println!("{k}: {n:?}");
    }
    let find = |k: &str| d.iter().position(|a| a.key == k).unwrap() + c.len();
    for k in ["B51", "C04", "B56"] {
        println!("{k} bbox {:?}", built.shapes[find(k)].bbox);
    }
    let belize = c.iter().position(|a| a.key == "BLZ").unwrap();
    println!("BLZ bbox {:?}", built.shapes[belize].bbox);
    Ok(())
}
