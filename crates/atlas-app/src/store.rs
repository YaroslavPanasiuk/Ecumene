//! Finds and loads world files.

use std::path::PathBuf;

use anyhow::{Context, Result};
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
}

/// Where the packaged data lives, or the repository's copy when run from there.
fn bundled_path() -> PathBuf {
    match option_env!("ECUMENE_DATADIR") {
        Some(dir) => PathBuf::from(dir).join("world.ecu"),
        None => PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/world.ecu")),
    }
}

/// The data that came with the app, or nothing if the file is missing.
pub fn bundled() -> Vec<u8> {
    std::fs::read(bundled_path()).unwrap_or_default()
}

/// The newest data on this computer.
pub fn load(projection: Projection) -> Result<Atlas> {
    // Downloaded data still works if the packaged file is missing.
    let world =
        load_best(&data_dir(), &bundled()).with_context(|| bundled_path().display().to_string())?;
    Ok(Atlas::new(world, projection))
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
    use atlas_core::fixtures::tiny_world;
    use atlas_core::model::{ConflictId, DisputeId};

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
