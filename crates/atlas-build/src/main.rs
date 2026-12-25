//! Builds the Ecumene world file.
#![allow(dead_code)] // Until every stage is wired up.

mod checks;
mod conflicts;
mod corrections;
mod flags;
mod http;
mod leaders;
mod modules;
mod natural_earth;
mod shading;
mod topology;
mod wikidata;
mod world;

use std::path::Path;

use anyhow::{Context, Result, ensure};
use atlas_core::format::{decode, encode};
use atlas_core::model::World;
use checks::Problem;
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
    eprintln!("usage: atlas-build build --out <file> [--previous <file>] [--approve <id>]...");
    std::process::exit(2)
}

/// The value after every `name`.
fn options<'a>(args: &'a [String], name: &'a str) -> impl Iterator<Item = &'a String> {
    args.windows(2).filter(move |w| w[0] == name).map(|w| &w[1])
}

/// Builds, checks against the previous file, and keeps the earlier state of conflicts that fail.
fn checked_build(previous: Option<&World>, approved: &[String]) -> Result<(World, Vec<Problem>)> {
    let (mut world, mut stats) = world::build()?;
    stats.size = encode(&world).len();
    let problems = checks::check(&world, previous, &stats, approved);
    checks::keep_earlier(&mut world, previous, &problems);
    Ok((world, problems))
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(out) = options(&args, "--out").next().filter(|_| args[0] == "build") else { usage() };
    let previous = options(&args, "--previous").next();
    let previous = previous.map(|f| anyhow::Ok(decode(&std::fs::read(f)?)?)).transpose()?;
    let approved: Vec<String> = options(&args, "--approve").cloned().collect();
    let (world, problems) = checked_build(previous.as_ref(), &approved)?;
    for p in &problems {
        println!("{}: {}", p.id(), p.message());
    }
    ensure!(!problems.iter().any(|p| matches!(p, Problem::Fatal { .. })), "nothing was written");
    let bytes = encode(&world);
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
