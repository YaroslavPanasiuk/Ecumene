//! Puts the stages together.

use std::collections::{BTreeSet, HashMap};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, ensure};
use atlas_core::model::*;
use geo::MultiPolygon;

use crate::checks::BuildStats;
use crate::corrections::{Assembled, Inputs, PlaceDraft, apply};
use crate::leaders::{self, Leaders};
use crate::{
    cache_dir, conflicts, flags, geography, natural_earth, read_toml, repo, sources, topology,
    wikidata,
};

/// Places and disputes with their borders, before facts are added.
pub fn drafts() -> Result<Assembled> {
    let s = sources()?;
    let input = Inputs {
        countries: natural_earth::parse_countries(&s.countries.get(cache_dir())?)?,
        units: natural_earth::parse_units(&s.units.get(cache_dir())?)?,
        disputed: natural_earth::parse_disputed(&s.disputed.get(cache_dir())?)?,
    };
    let corrections = read_toml(&repo().join("data/corrections.toml"))?;
    let disputes: crate::corrections::Disputes = read_toml(&repo().join("data/disputes.toml"))?;
    apply(input, &corrections, disputes.dispute)
}

pub fn build() -> Result<(World, BuildStats)> {
    let mut drafts = drafts()?;
    let credits = add_facts(&mut drafts)?;
    let conflicts = conflicts::drafts(&drafts.places)?;
    let mut world = assemble(drafts, now())?;
    let mut stats = BuildStats::default();
    world.conflicts = conflicts::assemble(conflicts, &world.places, &mut stats)?;
    world.credits = credits;
    world.features = geography::build(&world.places)?;
    Ok((world, stats))
}

/// The current time in Unix seconds.
pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Fills in facts and flags, and returns the credits that the flags need.
fn add_facts(drafts: &mut Assembled) -> Result<Vec<String>> {
    let qids: Vec<String> =
        drafts.places.iter().map(|p| p.qid.clone()).filter(|q| q.starts_with('Q')).collect();
    let mut entities = wikidata::fetch(&qids, cache_dir())?;
    let files: Vec<String> = entities.values().filter_map(|e| e.flag.clone()).collect();
    let flags = flags::fetch(&files, cache_dir())?;
    let mut credits = Vec::new();
    let mut corrections = Vec::new();
    for p in &mut drafts.places {
        let entity = entities.remove(&p.qid).unwrap_or_default();
        corrections.push(std::mem::replace(&mut p.facts, entity.facts));
        p.capital_at = entity.capital_at;
        if p.facts.official_name.is_none() && !p.formal.is_empty() {
            p.facts.official_name = Some(p.formal.clone());
        }
        if let Some(flag) = entity.flag.and_then(|f| flags.get(&f)) {
            p.flag_png = Some(flag.png.clone());
            credits.extend(flag.credit.as_ref().map(|c| format!("Flag of {}: {c}", p.name)));
        }
    }
    set_leaders(&mut drafts.places, &leaders::fetch(cache_dir())?)?;
    for (p, correction) in drafts.places.iter_mut().zip(corrections) {
        p.capital_at = p.capital_at.filter(|_| keeps_capital(&correction, &p.facts));
        p.facts = merge(correction, std::mem::take(&mut p.facts));
    }
    Ok(credits)
}

/// Puts the listed leaders in place of what Wikidata says, and gives territories the head of state
/// of the country they belong to.
fn set_leaders(places: &mut [PlaceDraft], listed: &HashMap<String, Leaders>) -> Result<()> {
    let mut heads = HashMap::new();
    let mut missing = Vec::new();
    for p in places.iter_mut() {
        let mut names = std::iter::once(&p.name).chain(&p.aliases);
        if let Some(leaders) = names.find_map(|n| listed.get(n)) {
            p.facts.head_of_state = leaders.state.clone();
            p.facts.head_of_government = leaders.government.clone();
            heads.insert(p.key.clone(), leaders.state.clone());
        } else if matches!(p.status, Status::UnMember | Status::UnObserver) {
            missing.push(format!("{} {}", p.key, p.name));
        }
    }
    ensure!(
        missing.is_empty(),
        "not in Wikipedia's list of leaders, so add the name used there as an alias: {}",
        missing.join(", ")
    );
    for p in places.iter_mut().filter(|p| !heads.contains_key(&p.key)) {
        p.facts.head_of_state = None;
        if let Some(head) = p.sovereign.as_ref().and_then(|s| heads.get(s)) {
            p.facts.head_of_state = head.clone();
        }
    }
    Ok(())
}

/// Whether the capital, and so its position, is still the one that Wikidata names.
fn keeps_capital(correction: &Facts, wikidata: &Facts) -> bool {
    correction.capital.is_none() || correction.capital == wikidata.capital
}

/// Takes each field from `first` where it has one, otherwise from `second`.
fn merge(first: Facts, second: Facts) -> Facts {
    let list = |a: Vec<String>, b: Vec<String>| if a.is_empty() { b } else { a };
    Facts {
        official_name: first.official_name.or(second.official_name),
        capital: first.capital.or(second.capital),
        population: first.population.or(second.population),
        area_km2: first.area_km2.or(second.area_km2),
        government: first.government.or(second.government),
        head_of_state: first.head_of_state.or(second.head_of_state),
        head_of_government: first.head_of_government.or(second.head_of_government),
        languages: list(first.languages, second.languages),
        currencies: list(first.currencies, second.currencies),
        gdp_usd: first.gdp_usd.or(second.gdp_usd),
        calling_code: first.calling_code.or(second.calling_code),
        tld: first.tld.or(second.tld),
        time_zones: list(first.time_zones, second.time_zones),
    }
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
            capital_at: p.capital_at,
            past: None,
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
    Ok(World {
        data_version: iso_date(now),
        built: now,
        credits: vec![],
        places,
        disputes,
        conflicts: vec![],
        features: vec![],
        old: None,
        plain: vec![],
        parts: None,
    })
}

/// Gives neighbours different palette slots. Dependencies take their sovereign's where they can, so a
/// country also differs from those beside its dependencies.
fn colour(places: &mut [Place]) {
    const SLOTS: u8 = 6;
    let mut chosen: Vec<Option<u8>> = vec![None; places.len()];
    let mut used = [0usize; SLOTS as usize];
    let top = |place: &Place| {
        let mut at = place;
        // No chain is longer than this, unless it goes in circles.
        for _ in 0..places.len() {
            at = at.sovereign.map_or(at, |s| &places[s.index()]);
        }
        at.id
    };
    let mut beside: Vec<BTreeSet<PlaceId>> =
        places.iter().map(|p| p.neighbours.iter().copied().collect()).collect();
    for p in places.iter() {
        let own = top(p);
        let others = p.neighbours.iter().map(|n| top(&places[n.index()])).filter(|n| *n != own);
        beside[own.index()].extend(others);
    }
    let mut order: Vec<usize> = (0..places.len()).collect();
    order.sort_by_key(|i| (places[*i].sovereign.is_some(), std::cmp::Reverse(beside[*i].len())));
    for i in order {
        let taken: Vec<u8> = beside[i].iter().filter_map(|n| chosen[n.index()]).collect();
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
            formal: String::new(),
            aliases: vec![],
            status: Status::UnMember,
            sovereign: sovereign.map(String::from),
            recognition: None,
            facts: Facts::default(),
            capital_at: None,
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
    fn listed_leaders_replace_others_and_territories_share_the_head_of_state() {
        let person = |s: &str| Some(s.to_string());
        let mut mainland = draft("AAA", 0.0, None);
        mainland.aliases = vec!["Aland".into()];
        mainland.facts.head_of_government = person("Stale");
        let mut island = draft("BBB", 5.0, Some("AAA"));
        island.status = Status::Dependency;
        island.facts.head_of_state = person("Stale");
        island.facts.head_of_government = person("Premier");
        let mut places = vec![island, mainland];
        let listed = Leaders { state: person("Queen"), government: None };
        set_leaders(&mut places, &HashMap::from([("Aland".to_string(), listed)])).unwrap();
        assert_eq!(places[0].facts.head_of_state, person("Queen"));
        assert_eq!(places[0].facts.head_of_government, person("Premier"));
        assert_eq!(places[1].facts.head_of_government, None);
        assert!(set_leaders(&mut places, &HashMap::new()).is_err(), "a UN member must be listed");
    }

    #[test]
    fn corrections_win_over_wikidata() {
        let capital = |s: &str| Facts { capital: Some(s.into()), ..Facts::default() };
        let wikidata = Facts { population: Some(5), ..capital("Old") };
        assert!(!keeps_capital(&capital("New"), &wikidata));
        assert!(keeps_capital(&capital("Old"), &wikidata));
        assert!(keeps_capital(&Facts::default(), &wikidata));
        let merged = merge(capital("New"), wikidata);
        assert_eq!((merged.capital.as_deref(), merged.population), (Some("New"), Some(5)));
    }

    #[test]
    fn dates() {
        assert_eq!(iso_date(1_798_156_800), "2026-12-25");
        assert_eq!(iso_date(951_782_400), "2000-02-29");
    }

    /// A list of countries may join French Guiana to France, which then lies beside Suriname.
    #[test]
    fn a_country_has_another_colour_than_the_neighbours_of_its_territories() {
        let shape = atlas_core::fixtures::tiny_world().places[0].shape.clone();
        let place = |i| atlas_core::fixtures::place(i, "Land", shape.clone());
        // The second to sixth use up the other colours before the seventh has its turn.
        let mut places: Vec<Place> = (0..8).map(place).collect();
        places[0].neighbours = vec![PlaceId(7)];
        places[7].neighbours = vec![PlaceId(0)];
        places[7].sovereign = Some(PlaceId(6));
        colour(&mut places);
        assert_ne!(places[6].color, places[0].color);
        assert_eq!(places[7].color, places[6].color);
    }
}
