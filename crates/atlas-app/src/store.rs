//! Finds and loads world files.

use std::path::PathBuf;

use anyhow::{Context, Result};
use atlas_core::history;
use atlas_core::model::{Conflict, ControlArea, PlaceId, World};
use atlas_core::project::Projection;
use atlas_core::search::SearchIndex;
use atlas_core::spatial::{Hit, SpatialIndex};

use crate::updater::{data_dir, load_best};

/// A world with everything needed to look things up in it.
pub struct Atlas {
    pub world: World,
    pub projection: Projection,
    pub index: SpatialIndex,
    pub search: SearchIndex,
}

impl Atlas {
    /// Takes a world as it comes from its file.
    pub fn new(world: World, projection: Projection) -> Self {
        let world = world.into_projection(projection);
        let index = SpatialIndex::new(&world);
        let search = SearchIndex::new(&world);
        Self { world, projection, index, search }
    }

    /// The year that it shows, or nothing for today.
    pub fn year(&self) -> Option<i32> {
        self.world.old.as_ref().map(|old| old.year)
    }
}

const WORLD: &str = "world.ecu";
const HISTORY: &str = "history.ecu";

/// Where a packaged file lives, or the repository's copy when run from there.
fn bundled_path(name: &str) -> PathBuf {
    let dir = option_env!("ECUMENE_DATADIR");
    PathBuf::from(dir.unwrap_or(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets"))).join(name)
}

/// Whether there are maps of earlier years.
pub fn has_history() -> bool {
    bundled_path(HISTORY).is_file()
}

/// The data that came with the app, or nothing if the file is missing.
pub fn bundled() -> Vec<u8> {
    std::fs::read(bundled_path(WORLD)).unwrap_or_default()
}

/// The newest data on this computer, or an earlier year on the land of that data.
pub fn load(projection: Projection, year: Option<i32>) -> Result<Atlas> {
    // Downloaded data still works if the packaged file is missing.
    let mut world = load_best(&data_dir(), &bundled())
        .with_context(|| bundled_path(WORLD).display().to_string())?;
    if let Some(year) = year {
        let path = bundled_path(HISTORY);
        let bytes = std::fs::read(&path).with_context(|| path.display().to_string())?;
        world = old_world(&bytes, year, world).with_context(|| path.display().to_string())?;
    }
    Ok(Atlas::new(world, projection))
}

/// Turns today's world into that of an earlier year.
fn old_world(bytes: &[u8], year: i32, today: World) -> Result<World> {
    Ok(history::decode(bytes, year)?.into_world(today))
}

/// Finds what was selected in a newer world, where everything may be numbered differently.
pub fn same_in(hit: Hit, old: &World, new: &World) -> Option<Hit> {
    let place = |id: PlaceId| {
        let key = &old.places[id.index()].key;
        new.places.iter().find(|p| p.key == *key).map(|p| p.id)
    };
    Some(match hit {
        Hit::Place(id) => Hit::Place(place(id)?),
        Hit::Dispute { id, under } => {
            let key = &old.disputes[id.index()].key;
            let id = new.disputes.iter().find(|d| d.key == *key)?.id;
            Hit::Dispute { id, under: under.and_then(place) }
        }
        Hit::Control { conflict, area, under } => {
            let before = &old.conflicts[conflict.index()];
            let holder = |c: &Conflict, area: &ControlArea| {
                area.party.map(|p| c.parties[p as usize].name.clone())
            };
            let held_by = holder(before, &before.areas[area]);
            let after = new.conflicts.iter().find(|c| c.key == before.key)?;
            let area = after.areas.iter().position(|a| holder(after, a) == held_by)?;
            Hit::Control { conflict: after.id, area, under: under.and_then(place) }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_core::fixtures::{tiny_era, tiny_world};
    use atlas_core::history::encode;
    use atlas_core::model::{ConflictId, DisputeId};
    use atlas_core::search::Found;

    #[test]
    fn an_old_atlas_keeps_the_version_of_its_land() {
        let world = old_world(&encode(&[tiny_era()]), 1914, tiny_world()).unwrap();
        let atlas = Atlas::new(world, Projection::Mercator);
        assert_eq!(atlas.world.data_version, tiny_world().data_version);
        assert_eq!((atlas.year(), atlas.world.places.len()), (Some(1914), 2));
        let found = atlas.search.find("oldland col", 5);
        assert_eq!(found, [Found::Place(PlaceId(1))], "search finds its states");
        assert!(atlas.search.find("bigland", 5).is_empty(), "and no countries of today");
        assert_eq!(Atlas::new(tiny_world(), Projection::Mercator).year(), None);
    }

    #[test]
    fn a_damaged_history_file_is_an_error_and_not_a_panic() {
        let bytes = encode(&[tiny_era()]);
        for damaged in [&bytes[..0], &bytes[..bytes.len() / 2], b"something else"] {
            assert!(old_world(damaged, 1914, tiny_world()).is_err());
        }
        assert!(old_world(&bytes, 800, tiny_world()).is_err(), "a year that is not there");
    }

    #[test]
    fn a_selection_is_found_again_by_key() {
        let old = tiny_world();
        let mut new = tiny_world();
        new.places.reverse();
        new.places.iter_mut().zip(0..).for_each(|(p, i)| p.id = PlaceId(i));
        let last = PlaceId(new.places.len() as u16 - 1);
        assert_eq!(same_in(Hit::Place(PlaceId(0)), &old, &new), Some(Hit::Place(last)));
        let dispute = Hit::Dispute { id: DisputeId(0), under: Some(PlaceId(0)) };
        let expected = Hit::Dispute { id: DisputeId(0), under: Some(last) };
        assert_eq!(same_in(dispute, &old, &new), Some(expected));
        let area = Hit::Control { conflict: ConflictId(0), area: 0, under: None };
        assert_eq!(same_in(area, &old, &new), Some(area));
        new.conflicts[0].areas.clear();
        assert_eq!(same_in(area, &old, &new), None, "that party holds nothing any more");
        new.places.pop();
        assert_eq!(same_in(Hit::Place(PlaceId(0)), &old, &new), None);
    }
}
