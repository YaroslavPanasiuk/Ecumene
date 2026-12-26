//! Finds and loads world files.

use std::path::PathBuf;

use anyhow::{Context, Result};
use atlas_core::history;
use atlas_core::lists::CountryList;
use atlas_core::model::{Conflict, ControlArea, PlaceId, World};
use atlas_core::project::Projection;
use atlas_core::search::SearchIndex;
use atlas_core::setup::Catalog;
use atlas_core::spatial::{Hit, SpatialIndex};

use crate::updater::{data_dir, load_best};

/// A world with everything needed to look things up in it.
pub struct Atlas {
    pub world: World,
    pub projection: Projection,
    /// Which of today's places it has. Those of an earlier year are all there.
    pub list: CountryList,
    pub index: SpatialIndex,
    pub search: SearchIndex,
    /// What games can ask about today's places, whatever the list. Also there for an old map.
    pub catalog: Catalog,
}

impl Atlas {
    /// Takes a world as it comes from its file.
    pub fn new(world: World, projection: Projection, list: CountryList) -> Self {
        let world = world.into_projection(projection);
        let (catalog, world) = match world.old {
            None => (Catalog::new(&world), world.showing(list)),
            Some(_) => (Catalog::default(), world),
        };
        let index = SpatialIndex::new(&world);
        let search = SearchIndex::new(&world);
        Self { world, projection, list, index, search, catalog }
    }

    /// The year that it shows, or nothing for today.
    pub fn year(&self) -> Option<i32> {
        self.world.old.as_ref().map(|old| old.year)
    }

    /// Whether games with a list can be played on it as it is.
    pub fn suits(&self, list: CountryList) -> bool {
        self.year().is_none() && self.list == list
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
pub fn load(projection: Projection, list: CountryList, year: Option<i32>) -> Result<Atlas> {
    // Downloaded data still works if the packaged file is missing.
    let world = load_best(&data_dir(), &bundled())
        .with_context(|| bundled_path(WORLD).display().to_string())?;
    if let Some(year) = year {
        let path = bundled_path(HISTORY);
        let bytes = std::fs::read(&path).with_context(|| path.display().to_string())?;
        return old_atlas(&bytes, year, world, projection, list)
            .with_context(|| path.display().to_string());
    }
    Ok(Atlas::new(world, projection, list))
}

fn old_atlas(
    bytes: &[u8],
    year: i32,
    today: World,
    projection: Projection,
    list: CountryList,
) -> Result<Atlas> {
    let catalog = Catalog::new(&today);
    Ok(Atlas { catalog, ..Atlas::new(old_world(bytes, year, today)?, projection, list) })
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
    use atlas_core::continents::Continent;
    use atlas_core::fixtures::{tiny_era, tiny_world};
    use atlas_core::history::encode;
    use atlas_core::model::{ConflictId, DisputeId, Status};
    use atlas_core::search::Found;
    use atlas_core::setup::{Setup, Topic};
    use atlas_core::spatial::Areas;

    #[test]
    fn an_old_atlas_keeps_the_version_of_its_land() {
        let world = old_world(&encode(&[tiny_era()]), 1914, tiny_world()).unwrap();
        let atlas = Atlas::new(world, Projection::Mercator, CountryList::Iso);
        assert_eq!(atlas.world.data_version, tiny_world().data_version);
        assert_eq!((atlas.year(), atlas.world.places.len()), (Some(1914), 2));
        let found = atlas.search.find("oldland col", 5);
        assert_eq!(found, [Found::Place(PlaceId(1))], "search finds its states");
        assert!(atlas.search.find("bigland", 5).is_empty(), "and no countries of today");
        let today = Atlas::new(tiny_world(), Projection::Mercator, CountryList::Iso);
        assert_eq!(today.year(), None);
    }

    #[test]
    fn a_game_needs_todays_map_with_its_list() {
        let atlas = Atlas::new(tiny_world(), Projection::Mercator, CountryList::UnMembers);
        assert!(atlas.suits(CountryList::UnMembers));
        assert!(!atlas.suits(CountryList::Iso));
        let bytes = encode(&[tiny_era()]);
        let list = CountryList::UnMembers;
        let old = old_atlas(&bytes, 1914, tiny_world(), Projection::Mercator, list).unwrap();
        assert!(!old.suits(list), "an old map");
    }

    #[test]
    fn the_catalog_is_of_today_and_has_every_list() {
        let mut world = tiny_world();
        world.places[3].key = "KOS".into();
        world.places[3].status = Status::PartlyRecognised;
        let count = |atlas: &Atlas, list| {
            atlas.catalog.available(&Setup {
                topics: vec![Topic::Location],
                list,
                continents: vec![Continent::Europe],
                limit: None,
                gray_out: true,
            })
        };
        let list = CountryList::UnMembers;
        let bytes = encode(&[tiny_era()]);
        let old = old_atlas(&bytes, 1914, world.clone(), Projection::Mercator, list).unwrap();
        let today = Atlas::new(world, Projection::Mercator, list);
        for atlas in [today, old] {
            assert_eq!(
                [CountryList::UnMembers, CountryList::States].map(|l| count(&atlas, l)),
                [0, 1]
            );
        }
    }

    #[test]
    fn a_list_applies_to_today_only() {
        let mut world = tiny_world();
        world.places[3].status = Status::Unrecognised;
        let year = old_world(&encode(&[tiny_era()]), 1914, world.clone()).unwrap();
        let atlas = |world, list| Atlas::new(world, Projection::Mercator, list);
        let old = atlas(year, CountryList::UnMembers).world;
        assert_eq!((old.places.len(), old.plain.len()), (2, 0));
        let today = atlas(world, CountryList::UnMembers);
        assert_eq!((today.world.places.len(), today.world.plain.len()), (3, 1));
        assert!(today.search.find("splitland", 5).is_empty());
        let at = today.world.plain[0].main_part();
        let middle = [(at[0] + at[2]) / 2.0, (at[1] + at[3]) / 2.0];
        assert_eq!(today.index.hit(&today.world, middle, 0.0, Areas::ALL), None);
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
