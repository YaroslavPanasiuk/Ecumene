//! Puts the stages together.

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use atlas_core::model::*;
use geo::MultiPolygon;

use crate::corrections::{Assembled, Inputs, apply};
use crate::{cache_dir, natural_earth, read_toml, repo, sources, topology};

pub fn build() -> Result<World> {
    let s = sources()?;
    let input = Inputs {
        countries: natural_earth::parse_countries(&s.countries.get(cache_dir())?)?,
        units: natural_earth::parse_units(&s.units.get(cache_dir())?)?,
        disputed: natural_earth::parse_disputed(&s.disputed.get(cache_dir())?)?,
    };
    let corrections = read_toml(&repo().join("data/corrections.toml"))?;
    let disputes: crate::corrections::Disputes = read_toml(&repo().join("data/disputes.toml"))?;
    let drafts = apply(input, &corrections, disputes.dispute)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64;
    assemble(drafts, now)
}

pub fn assemble(drafts: Assembled, now: i64) -> Result<World> {
    let geoms: Vec<MultiPolygon<f64>> = drafts
        .places
        .iter()
        .map(|p| p.geom.clone())
        .chain(drafts.disputes.iter().map(|d| d.geom.clone()))
        .collect();
    let built = topology::build_shapes(&geoms);
    let mut shapes = built.shapes.into_iter();
    let ids: HashMap<String, PlaceId> =
        drafts.places.iter().enumerate().map(|(i, p)| (p.key.clone(), PlaceId(i as u16))).collect();
    let id = |key: &String| ids.get(key).copied().with_context(|| format!("no place {key}"));

    let count = drafts.places.len();
    let mut places = Vec::with_capacity(count);
    for (i, p) in drafts.places.into_iter().enumerate() {
        let neighbours = built.neighbours[i].iter().filter(|n| **n < count);
        places.push(Place {
            id: PlaceId(i as u16),
            sovereign: p.sovereign.as_ref().map(id).transpose()?,
            neighbours: neighbours.map(|n| PlaceId(*n as u16)).collect(),
            key: p.key,
            qid: p.qid,
            name: p.name,
            aliases: p.aliases,
            status: p.status,
            recognition: p.recognition,
            facts: p.facts,
            flag_png: p.flag_png,
            shape: shapes.next().context("a shape per place")?,
            color: 0,
        });
    }
    colour(&mut places);

    let mut disputes = Vec::new();
    for (i, d) in drafts.disputes.into_iter().enumerate() {
        disputes.push(Dispute {
            id: DisputeId(i as u16),
            places: d.places.iter().map(id).collect::<Result<_>>()?,
            covers: d.covers.as_ref().map(id).transpose()?,
            key: d.key,
            name: d.name,
            claimants: d.claimants,
            controller: d.controller,
            summary: d.summary,
            shape: shapes.next().context("a shape per dispute")?,
        });
    }
    Ok(World { data_version: iso_date(now), built: now, places, disputes, conflicts: vec![] })
}

/// Gives neighbours different palette slots. Dependencies take their sovereign's where they can.
fn colour(places: &mut [Place]) {
    const SLOTS: u8 = 6;
    let mut chosen: Vec<Option<u8>> = vec![None; places.len()];
    let mut used = [0usize; SLOTS as usize];
    let mut order: Vec<usize> = (0..places.len()).collect();
    order.sort_by_key(|i| {
        (places[*i].sovereign.is_some(), std::cmp::Reverse(places[*i].neighbours.len()))
    });
    for i in order {
        let taken: Vec<u8> =
            places[i].neighbours.iter().filter_map(|n| chosen[n.index()]).collect();
        let sovereign = places[i].sovereign.and_then(|s| chosen[s.index()]);
        let free = |c: &u8| !taken.contains(c);
        // Among free slots take the least used, which spreads the colours evenly.
        let slot = sovereign
            .filter(free)
            .or_else(|| (0..SLOTS).filter(free).min_by_key(|c| used[*c as usize]))
            .unwrap_or(0);
        used[slot as usize] += 1;
        chosen[i] = Some(slot);
    }
    for (place, slot) in places.iter_mut().zip(chosen) {
        place.color = slot.unwrap_or(0);
    }
}

/// Days-to-date conversion after Howard Hinnant's `civil_from_days`.
pub fn iso_date(unix: i64) -> String {
    let z = unix.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corrections::{DisputeDraft, PlaceDraft};
    use crate::natural_earth::polygon;

    fn draft(key: &str, x: f64, sovereign: Option<&str>) -> PlaceDraft {
        let ring = vec![[x, 0.0], [x + 1.0, 0.0], [x + 1.0, 1.0], [x, 1.0], [x, 0.0]];
        PlaceDraft {
            key: key.into(),
            qid: String::new(),
            name: key.into(),
            aliases: vec![],
            status: Status::UnMember,
            sovereign: sovereign.map(String::from),
            recognition: None,
            facts: Facts::default(),
            flag_png: None,
            geom: MultiPolygon(vec![polygon(vec![ring])]),
        }
    }

    #[test]
    fn links_and_colours() {
        let places = vec![draft("A", 0.0, None), draft("B", 1.0, None), draft("C", 9.0, Some("B"))];
        let dispute = DisputeDraft {
            key: "D".into(),
            name: "D".into(),
            claimants: vec![],
            controller: String::new(),
            summary: String::new(),
            places: vec!["B".into()],
            covers: Some("B".into()),
            geom: places[1].geom.clone(),
        };
        let w = assemble(Assembled { places, disputes: vec![dispute] }, 86_400 * 365).unwrap();
        assert_eq!(w.data_version, "1971-01-01");
        assert_eq!(w.places[0].neighbours, [PlaceId(1)], "disputes are not neighbours");
        assert_eq!(w.places[2].sovereign, Some(PlaceId(1)));
        assert_ne!(w.places[0].color, w.places[1].color);
        assert_eq!(w.places[2].color, w.places[1].color, "a dependency matches its sovereign");
        assert_eq!(
            (w.disputes[0].covers, &w.disputes[0].places),
            (Some(PlaceId(1)), &vec![PlaceId(1)])
        );
    }

    #[test]
    fn dates() {
        assert_eq!(iso_date(1_798_156_800), "2026-12-25");
        assert_eq!(iso_date(951_782_400), "2000-02-29");
    }
}
