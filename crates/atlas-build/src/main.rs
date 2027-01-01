//! Builds the Ecumene world file.

mod borders;
mod checks;
mod conflicts;
mod corrections;
mod descriptions;
mod flags;
mod geography;
mod history;
mod http;
mod leaders;
mod locator;
mod modules;
mod natural_earth;
mod old_facts;
mod publish;
mod shading;
mod subdivisions;
mod topology;
mod wikidata;
mod world;

use std::path::Path;
use std::process::ExitCode;

use anyhow::{Context, Result};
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
    seas: Source,
    lakes: Source,
    rivers: Source,
    regions: Source,
    peaks: Source,
    history: Source,
    iso_countries: Source,
    iso_units: Source,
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

const USAGE: &str = "usage:
  atlas-build build --out <file> [--previous <file>] [--approve <id>]...
  atlas-build monthly --out-dir <dir> --previous <file> [--approve <id>]...
  atlas-build geography --into <file>
  atlas-build history --out <file>
  atlas-build descriptions
  atlas-build proposals --year <year> --topic capital|flag
  atlas-build subdivisions --out <file>
  atlas-build subdivisions --trial <dir> [--only <country>]...
  atlas-build subdivisions --propose <file>
  atlas-build subdivisions --watch <report>

`geography` replaces only the seas, lakes, rivers, mountains and famous places of a file.
`history` writes the maps of earlier years.
`descriptions` asks Wikipedia about the states of earlier years that have no description yet.
`proposals` prints entries for data/old_facts.toml about the states of a year that have none, to be checked.
`subdivisions` builds the countries of data/subdivisions.toml. With --trial it writes pages with pictures and
what their checks found, and exits with 1 if a country could not be built. With --propose it writes entries for countries
that the list lacks and on which the sources agree, to be checked. With --watch it appends to a report what changed in
the sources since assets/subdivisions.ecu was built.
`monthly` writes world.ecu, manifest.json and report.md. It exits with 0 to publish, 3 to publish
although some conflicts kept their earlier state, and 1 not to publish.";

/// The value after every `name`.
fn options<'a>(args: &'a [String], name: &'a str) -> impl Iterator<Item = &'a String> {
    args.windows(2).filter(move |w| w[0] == name).map(|w| &w[1])
}

/// Builds, checks against the previous file, and keeps the earlier state of conflicts that fail.
fn checked_build(previous: Option<&World>, approved: &[String]) -> Result<(World, Vec<Problem>)> {
    let (mut world, mut stats) = world::build()?;
    let before = previous.map(|p| p.data_version.as_str());
    world.data_version = publish::next_version(before, &world.data_version);
    stats.size = encode(&world).len();
    let problems = checks::check(&world, previous, &stats, approved);
    checks::keep_earlier(&mut world, previous, &problems);
    Ok((world, problems))
}

fn build(out: &str, previous: Option<&World>, approved: &[String]) -> Result<u8> {
    let (world, problems) = checked_build(previous, approved)?;
    print!("{}", publish::report(&world, &problems));
    let code = publish::exit_code(&problems);
    if code != publish::DO_NOT_PUBLISH {
        std::fs::write(out, encode(&world))?;
    }
    Ok(code)
}

fn monthly(dir: &Path, previous: &World, approved: &[String]) -> Result<u8> {
    std::fs::create_dir_all(dir)?;
    let (world, problems) = match checked_build(Some(previous), approved) {
        Ok(built) => built,
        Err(error) => {
            let report = format!("The build failed, so nothing was published:\n\n    {error:#}\n");
            std::fs::write(dir.join("report.md"), report)?;
            return Err(error);
        }
    };
    let bytes = encode(&world);
    let manifest = publish::manifest(&bytes, &world.data_version);
    std::fs::write(dir.join("world.ecu"), &bytes)?;
    std::fs::write(dir.join("manifest.json"), serde_json::to_vec_pretty(&manifest)?)?;
    let report = publish::report(&world, &problems);
    std::fs::write(dir.join("report.md"), &report)?;
    print!("{report}");
    Ok(publish::exit_code(&problems))
}

fn replace_geography(file: &str) -> Result<u8> {
    let mut world = decode(&std::fs::read(file).with_context(|| file.to_string())?)?;
    world.features = geography::build(&world.places)?;
    world.validate().map_err(anyhow::Error::msg)?;
    std::fs::write(file, encode(&world))?;
    Ok(0)
}

fn main() -> Result<ExitCode> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let option = |name| options(&args, name).next();
    let read = |file: &String| {
        let bytes = std::fs::read(file).with_context(|| file.clone())?;
        anyhow::Ok(decode(&bytes)?)
    };
    let previous = option("--previous").map(read).transpose()?;
    let approved: Vec<String> = options(&args, "--approve").cloned().collect();
    let command = args.first().map(String::as_str);
    let code = match (command, option("--out"), option("--out-dir"), &previous) {
        (Some("build"), Some(out), None, previous) => build(out, previous.as_ref(), &approved)?,
        (Some("monthly"), None, Some(dir), Some(previous)) => {
            monthly(Path::new(dir), previous, &approved)?
        }
        (Some("geography"), None, None, None) if option("--into").is_some() => {
            replace_geography(option("--into").context(USAGE)?)?
        }
        (Some("history"), Some(out), None, None) => {
            let (eras, credits) = history::build()?;
            std::fs::write(out, atlas_core::history::encode(&eras, &credits))?;
            0
        }
        (Some("descriptions"), None, None, None) => {
            descriptions::fetch()?;
            0
        }
        (Some("proposals"), None, None, None) => {
            let year = option("--year").context(USAGE)?;
            let year = year.parse().context("the year is no number")?;
            old_facts::propose(year, option("--topic").context(USAGE)?)?;
            0
        }
        (Some("subdivisions"), Some(out), None, None) => {
            subdivisions::write(Path::new(out))?;
            0
        }
        (Some("subdivisions"), None, None, None) if option("--propose").is_some() => {
            subdivisions::propose::write(Path::new(option("--propose").context(USAGE)?))?;
            0
        }
        (Some("subdivisions"), None, None, None) if option("--watch").is_some() => {
            subdivisions::watch::write(Path::new(option("--watch").context(USAGE)?))?;
            0
        }
        (Some("subdivisions"), None, None, None) => {
            let dir = option("--trial").context(USAGE)?;
            let only: Vec<String> = options(&args, "--only").cloned().collect();
            u8::from(!subdivisions::trial(Path::new(dir), &only)?)
        }
        _ => {
            eprintln!("{USAGE}");
            2
        }
    };
    Ok(code.into())
}
