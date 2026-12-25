//! Finds and loads world files.

use std::path::PathBuf;

use anyhow::{Context, Result};
use atlas_core::format::decode;
use atlas_core::model::World;
use atlas_core::search::SearchIndex;
use atlas_core::spatial::SpatialIndex;

/// A world with everything needed to look things up in it.
pub struct Atlas {
    pub world: World,
    pub index: SpatialIndex,
    pub search: SearchIndex,
}

impl Atlas {
    pub fn new(world: World) -> Self {
        let index = SpatialIndex::new(&world);
        let search = SearchIndex::new(&world);
        Self { world, index, search }
    }
}

/// Where the packaged data lives, or the repository's copy when run from there.
fn bundled_path() -> PathBuf {
    match option_env!("ECUMENE_DATADIR") {
        Some(dir) => PathBuf::from(dir).join("world.ecu"),
        None => PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/world.ecu")),
    }
}

pub fn load_bundled() -> Result<Atlas> {
    let path = bundled_path();
    let bytes = std::fs::read(&path).with_context(|| path.display().to_string())?;
    Ok(Atlas::new(decode(&bytes)?))
}
