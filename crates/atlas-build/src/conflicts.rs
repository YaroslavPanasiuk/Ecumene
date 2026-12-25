//! Turns conflict maps into areas of control.

use std::collections::{BTreeSet, HashMap};

use anyhow::{Context, Result};
use atlas_core::model::*;
use atlas_core::project::project;
use geo::MultiPolygon;

use crate::checks::BuildStats;
use crate::corrections::PlaceDraft;
use crate::modules::{self, ConflictConfig, Module, Resolved};
use crate::shading::shade;
use crate::{cache_dir, http};

/// A conflict whose towns are known, but whose areas are not yet.
pub struct Draft {
    config: ConflictConfig,
    resolved: Resolved,
    edited: i64,
}

/// Reads every active conflict's map.
pub fn drafts(places: &[PlaceDraft]) -> Result<Vec<Draft>> {
    let configs: Vec<_> = modules::configs()?.into_iter().filter(|c| c.active).collect();
    let names: BTreeSet<String> = configs.iter().flat_map(|c| c.modules.clone()).collect();
    let texts = modules::fetch(&names.into_iter().collect::<Vec<_>>(), cache_dir())?;
    configs.into_iter().map(|config| draft(config, &texts, places)).collect()
}

/// When the least recently edited of a conflict's maps changed, so that old data never looks new.
fn last_edit(modules: &[String], texts: &HashMap<String, Module>) -> i64 {
    modules.iter().filter_map(|m| texts.get(m)).map(|m| m.edited).min().unwrap_or(0)
}

fn draft(
    config: ConflictConfig,
    texts: &HashMap<String, Module>,
    places: &[PlaceDraft],
) -> Result<Draft> {
    let mut area = MultiPolygon(vec![]);
    for key in &config.places {
        let place = places.iter().find(|p| p.key == *key);
        let place = place.with_context(|| format!("{}: no place {key}", config.key))?;
        area.0.extend(place.geom.0.iter().cloned());
    }
    let sources = config.modules.iter().filter_map(|m| texts.get(m));
    let edited = last_edit(&config.modules, texts);
    let marks = sources.flat_map(|m| modules::parse_marks(&m.text)).collect();
    let others = places.iter().filter(|p| !config.places.contains(&p.key));
    let others: Vec<_> = others.map(|p| &p.geom).collect();
    let resolved = modules::resolve(marks, &config, &area, &others)?;
    Ok(Draft { config, resolved, edited })
}

/// Draws the areas, now that the outlines of the places are final.
pub fn assemble(
    drafts: Vec<Draft>,
    places: &[Place],
    stats: &mut BuildStats,
) -> Result<Vec<Conflict>> {
    for d in &drafts {
        let unknown: usize = d.resolved.unknown.values().sum();
        stats.unknown.insert(d.config.key.clone(), (unknown, unknown + d.resolved.known));
    }
    let mut conflicts = http::parallel(&drafts, 4, |d| Ok(conflict(d, places)))?;
    for (i, c) in conflicts.iter_mut().enumerate() {
        c.id = ConflictId(i as u16);
    }
    Ok(conflicts)
}

fn conflict(d: &Draft, places: &[Place]) -> Conflict {
    let here: Vec<&Place> = places.iter().filter(|p| d.config.places.contains(&p.key)).collect();
    let land = [0, 1, 2].map(|lod| here.iter().flat_map(|p| p.shape.lods[lod].clone()).collect());
    let mut parties: Vec<Party> = d
        .config
        .parties
        .iter()
        .map(|p| Party { name: p.name.clone(), government: p.government, red_shade: p.red_shade })
        .collect();
    let marks = &d.resolved.towns;
    let mut held: Vec<(Pt, Option<u8>)> =
        marks.iter().map(|(m, party)| (project(m.lon, m.lat), *party)).collect();
    drop_unused(&mut parties, &mut held);
    let areas = shade(&held, &land, &parties, d.config.max_distance_km);
    let towns = marks.iter().zip(&held).filter(|((m, _), _)| !m.label.is_empty());
    let page = d.config.modules[0].replace(' ', "_");
    Conflict {
        id: ConflictId(0), // Numbered once all are done.
        key: d.config.key.clone(),
        name: d.config.name.clone(),
        places: here.iter().map(|p| p.id).collect(),
        towns: towns
            .map(|((m, _), (at, party))| Town { name: m.label.clone(), at: *at, party: *party })
            .collect(),
        parties,
        areas,
        source_url: format!("https://en.wikipedia.org/wiki/Module:{page}"),
        source_edited: d.edited,
    }
}

/// Leaves out parties that hold nothing at present.
fn drop_unused(parties: &mut Vec<Party>, towns: &mut [(Pt, Option<u8>)]) {
    let used: BTreeSet<u8> = towns.iter().filter_map(|t| t.1).collect();
    let used: Vec<u8> = used.into_iter().collect();
    for (_, party) in towns {
        *party = party.and_then(|p| used.binary_search(&p).ok()).map(|i| i as u8);
    }
    let mut index = 0;
    parties.retain(|_| {
        index += 1;
        used.contains(&(index - 1))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parties_without_towns_are_dropped() {
        let party = |name: &str| Party { name: name.into(), government: false, red_shade: 0 };
        let mut parties = vec![party("A"), party("B"), party("C")];
        let mut towns = [([0.0, 0.0], Some(2)), ([1.0, 0.0], None), ([2.0, 0.0], Some(0))];
        drop_unused(&mut parties, &mut towns);
        assert_eq!(parties.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["A", "C"]);
        assert_eq!(towns.map(|t| t.1), [Some(1), None, Some(0)]);
    }

    #[test]
    fn a_conflict_is_as_old_as_its_oldest_map() {
        let module = |edited| Module { text: String::new(), edited };
        let texts = HashMap::from([("A".to_string(), module(500)), ("B".to_string(), module(100))]);
        let names = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(last_edit(&names(&["A", "B"]), &texts), 100);
        assert_eq!(last_edit(&names(&["A"]), &texts), 500);
        assert_eq!(last_edit(&names(&["C"]), &texts), 0);
    }
}
