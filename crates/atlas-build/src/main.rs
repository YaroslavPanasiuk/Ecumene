//! Builds the Ecumene world file.
#![allow(dead_code)] // Until every stage is wired up.

mod corrections;
mod flags;
mod http;
mod leaders;
mod modules;
mod natural_earth;
mod topology;
mod wikidata;
mod world;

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

fn usage() -> ! {
    eprintln!("usage: atlas-build build --out <file>");
    std::process::exit(2)
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["build", "--out", out] => {
            let world = world::build()?;
            let bytes = atlas_core::format::encode(&world);
            std::fs::write(out, &bytes)?;
            println!(
                "{out}: {} places, {} disputes, {} conflicts, {:.1} MB",
                world.places.len(),
                world.disputes.len(),
                world.conflicts.len(),
                bytes.len() as f64 / 1e6
            );
            Ok(())
        }
        _ => usage(),
    }
}
