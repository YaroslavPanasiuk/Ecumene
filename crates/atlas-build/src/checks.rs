//! Decides whether a new build can be trusted.

use std::collections::{BTreeMap, HashMap};

use atlas_core::model::*;

use crate::shading::{EARTH_KM, area_km2};

/// About 20% of the people of a country do not appear or vanish within a month.
const POPULATION_CHANGE: f64 = 0.20;
const AREA_CHANGE: f64 = 0.25;
/// A party with more than this share of the land is also compared by itself.
const LARGE_PARTY: f64 = 0.25;
const HOLDERS_CHANGE: f64 = 0.25;
const TOWN_MOVE_KM: f64 = 50.0;
const UNKNOWN_MARKERS: f64 = 0.05;
const MAX_SIZE: usize = 15 << 20;

#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    /// Nothing may be published.
    Fatal { id: String, message: String },
    /// Only this conflict keeps its earlier state.
    Conflict { key: String, id: String, message: String },
}

impl Problem {
    pub fn id(&self) -> &str {
        match self {
            Self::Fatal { id, .. } | Self::Conflict { id, .. } => id,
        }
    }

    pub fn message(&self) -> &str {
        match self {
            Self::Fatal { message, .. } | Self::Conflict { message, .. } => message,
        }
    }
}

#[derive(Debug, Default)]
pub struct BuildStats {
    /// Of the finished file, in bytes.
    pub size: usize,
    /// Per conflict: unknown markers, and all markers for towns.
    pub unknown: HashMap<String, (usize, usize)>,
}

/// Compares a new build with the one before. Ids in `approved` have been looked at by a person.
pub fn check(
    new: &World,
    old: Option<&World>,
    stats: &BuildStats,
    approved: &[String],
) -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut fatal = |id: String, message: String| problems.push(Problem::Fatal { id, message });
    let by_key: HashMap<&str, &Place> = new.places.iter().map(|p| (p.key.as_str(), p)).collect();
    for p in old.iter().flat_map(|o| &o.places) {
        if !by_key.contains_key(p.key.as_str()) {
            fatal(format!("place-missing:{}", p.key), format!("{} has disappeared.", p.name));
        }
    }
    for p in &new.places {
        if p.name.trim().is_empty() {
            fatal(format!("name-missing:{}", p.key), format!("{} has no name.", p.key));
        }
    }
    let shapes = new.places.iter().map(|p| (&p.key, &p.shape));
    for (key, shape) in shapes.chain(new.disputes.iter().map(|d| (&d.key, &d.shape))) {
        if !is_valid(shape) {
            fatal(format!("invalid-shape:{key}"), format!("The outline of {key} is broken."));
        }
    }
    for old in old.iter().flat_map(|o| &o.places) {
        let new = by_key.get(old.key.as_str()).map(|p| p.facts.population);
        let (Some(new), Some(before)) = (new, old.facts.population) else { continue };
        let now = new.unwrap_or(0);
        if (now as f64 - before as f64).abs() > POPULATION_CHANGE * before as f64 {
            let message = format!("The population of {} went from {before} to {now}.", old.name);
            fatal(format!("population:{}", old.key), message);
        }
    }
    if stats.size > MAX_SIZE {
        fatal("size".into(), format!("The file has {} bytes, over {MAX_SIZE}.", stats.size));
    }

    for c in &new.conflicts {
        let mut problem = |kind: &str, message: String| {
            let id = format!("{kind}:{}", c.key);
            problems.push(Problem::Conflict { key: c.key.clone(), id, message });
        };
        let (unknown, all) = stats.unknown.get(&c.key).copied().unwrap_or_default();
        if unknown as f64 > UNKNOWN_MARKERS * all as f64 {
            let message = format!("{}: {unknown} of {all} markers are not understood.", c.name);
            problem("unknown-markers", message);
        }
        if c.towns.is_empty() {
            problem("too-few-towns", format!("{}: there are no towns.", c.name));
            continue;
        }
        let earlier = old.iter().flat_map(|o| &o.conflicts).find(|o| o.key == c.key);
        let Some(earlier) = earlier else { continue };
        let (now, before) = (c.towns.len(), earlier.towns.len());
        if now * 2 < before {
            problem("too-few-towns", format!("{}: towns fell from {before} to {now}.", c.name));
            continue; // The area then changes too, which would say the same again.
        }
        let moved = moved_towns(earlier, c);
        if !moved.is_empty() {
            let message = format!("{}: towns are now elsewhere: {}.", c.name, moved.join(", "));
            problem("towns-moved", message);
        }
        let (changed, both) = changed_hands(earlier, c);
        if changed as f64 > HOLDERS_CHANGE * both as f64 {
            problem("holders", format!("{}: {changed} of {both} towns changed hands.", c.name));
        }
        if let Some(message) = changed_area(earlier, c) {
            problem("area", format!("{}: {message}", c.name));
        }
    }
    problems.retain(|p| !approved.iter().any(|a| a == p.id()));
    problems
}

fn holder(c: &Conflict, party: Option<u8>) -> &str {
    party.map_or("contested", |p| &c.parties[p as usize].name)
}

/// How many towns have another holder than before, and how many are in both versions.
fn changed_hands(old: &Conflict, new: &Conflict) -> (usize, usize) {
    let at = |t: &Town| t.at.map(f32::to_bits);
    let before: HashMap<_, _> = old.towns.iter().map(|t| (at(t), holder(old, t.party))).collect();
    let both = new.towns.iter().filter_map(|t| Some((*before.get(&at(t))?, holder(new, t.party))));
    both.fold((0, 0), |(changed, all), (a, b)| (changed + usize::from(a != b), all + 1))
}

/// Towns that a mistyped coordinate may have sent elsewhere.
fn moved_towns<'a>(old: &'a Conflict, new: &'a Conflict) -> Vec<&'a str> {
    // Names that occur more than once say nothing.
    let unique = |c: &'a Conflict| {
        let mut found: HashMap<&str, Option<Pt>> = HashMap::new();
        for t in &c.towns {
            found.entry(&t.name).and_modify(|at| *at = None).or_insert(Some(t.at));
        }
        found
    };
    let before = unique(old);
    let mut moved: Vec<&str> = unique(new)
        .into_iter()
        .filter_map(|(name, now)| {
            let (now, was) = (now?, (*before.get(name)?)?);
            let km = f64::from((now[0] - was[0]).hypot(now[1] - was[1])) * EARTH_KM;
            (km > TOWN_MOVE_KM).then_some(name)
        })
        .collect();
    moved.sort_unstable();
    moved
}

/// Says what changed when the land held against the government, or by a large party, did so a lot.
fn changed_area(old: &Conflict, new: &Conflict) -> Option<String> {
    let by_holder = |c: &Conflict| {
        let mut held: BTreeMap<String, f64> = BTreeMap::new();
        for a in &c.areas {
            *held.entry(holder(c, a.party).to_string()).or_default() += area_km2(&a.bands[1]);
        }
        held
    };
    let (before, now) = (by_holder(old), by_holder(new));
    let (all_before, all_now): (f64, f64) = (before.values().sum(), now.values().sum());
    let too_much = |before: f64, now: f64| (now - before).abs() > AREA_CHANGE * before;
    if too_much(all_before, all_now) {
        return Some(format!(
            "the area not held by the government went from {all_before:.0} to {all_now:.0} km²."
        ));
    }
    before.iter().find_map(|(name, before)| {
        let now = now.get(name).copied().unwrap_or(0.0);
        let large = *before > LARGE_PARTY * all_before;
        let message = || format!("the area of {name} went from {before:.0} to {now:.0} km².");
        (large && too_much(*before, now)).then(message)
    })
}

fn is_valid(shape: &Shape) -> bool {
    shape.is_sound() && shape.lods.iter().all(|polygons| !polygons.is_empty())
}

/// Puts back the earlier state of every conflict with a problem, or leaves it out if there is none.
pub fn keep_earlier(new: &mut World, old: Option<&World>, problems: &[Problem]) {
    let troubled = |c: &Conflict| {
        problems.iter().any(|p| matches!(p, Problem::Conflict { key, .. } if *key == c.key))
    };
    let ids: HashMap<&str, PlaceId> = new.places.iter().map(|p| (p.key.as_str(), p.id)).collect();
    let conflicts = std::mem::take(&mut new.conflicts);
    for c in conflicts {
        if !troubled(&c) {
            new.conflicts.push(c);
            continue;
        }
        let earlier = old.and_then(|o| Some((o, o.conflicts.iter().find(|e| e.key == c.key)?)));
        if let Some((old, earlier)) = earlier {
            // Places may be numbered differently now.
            let places = earlier.places.iter();
            let places =
                places.filter_map(|id| ids.get(old.places[id.index()].key.as_str()).copied());
            new.conflicts.push(Conflict { places: places.collect(), ..earlier.clone() });
        }
    }
    for (i, c) in new.conflicts.iter_mut().enumerate() {
        c.id = ConflictId(i as u16);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_core::fixtures::{shape, square, tiny_world};

    fn ids(new: &World, old: &World, stats: &BuildStats, approved: &[&str]) -> Vec<String> {
        let approved: Vec<String> = approved.iter().map(|s| s.to_string()).collect();
        check(new, Some(old), stats, &approved).iter().map(|p| p.id().to_string()).collect()
    }

    fn found(new: &World) -> Vec<String> {
        ids(new, &tiny_world(), &BuildStats::default(), &[])
    }

    fn unknown(unknown: usize, all: usize) -> BuildStats {
        BuildStats { size: 0, unknown: [("redwar".to_string(), (unknown, all))].into() }
    }

    #[test]
    fn an_unchanged_world_is_fine() {
        assert_eq!(found(&tiny_world()), [""; 0]);
        assert_eq!(check(&tiny_world(), None, &BuildStats::default(), &[]).len(), 0);
    }

    #[test]
    fn missing_places_and_names_are_fatal() {
        let mut w = tiny_world();
        w.places.pop();
        w.places[0].name = " ".into();
        assert_eq!(found(&w), ["place-missing:SPLITLAND", "name-missing:BIGLAND"]);
        let problems = check(&w, Some(&tiny_world()), &BuildStats::default(), &[]);
        assert!(problems.iter().all(|p| matches!(p, Problem::Fatal { .. })));
    }

    #[test]
    fn invalid_shapes() {
        let mut w = tiny_world();
        w.places[0].shape.lods[2].clear();
        w.places[1].shape.lods[0][0].rings[0][0] = [f32::NAN, 0.0];
        assert_eq!(found(&w), ["invalid-shape:BIGLAND", "invalid-shape:ENCLAVIA"]);
    }

    #[test]
    fn population_may_change_by_a_fifth() {
        let mut w = tiny_world();
        w.places[0].facts.population = Some(900_000 * 119 / 100);
        assert_eq!(found(&w), [""; 0]);
        w.places[0].facts.population = Some(900_000 * 79 / 100);
        assert_eq!(found(&w), ["population:BIGLAND"]);
        assert_eq!(
            ids(&w, &tiny_world(), &BuildStats::default(), &["population:BIGLAND"]),
            [""; 0]
        );
        w.places[0].facts.population = None;
        assert_eq!(found(&w), ["population:BIGLAND"]);
    }

    #[test]
    fn the_file_must_stay_small() {
        let w = tiny_world();
        let size = |size| BuildStats { size, ..BuildStats::default() };
        assert_eq!(ids(&w, &w, &size(15 << 20), &[]), [""; 0]);
        assert_eq!(ids(&w, &w, &size((15 << 20) + 1), &[]), ["size"]);
    }

    fn rebels_up_to(x: f32) -> World {
        let mut w = tiny_world();
        let band = shape(vec![Polygon { rings: vec![square(0.2, 0.0, x, 1.0)] }]);
        w.conflicts[0].areas[0].bands = [band.clone(), band.clone(), band];
        w
    }

    #[test]
    fn held_area_may_change_by_a_quarter() {
        // Rebels hold 0.15 wide at first.
        assert_eq!(found(&rebels_up_to(0.386)), [""; 0]);
        assert_eq!(found(&rebels_up_to(0.389)), ["area:redwar"]);
        assert_eq!(found(&rebels_up_to(0.31)), ["area:redwar"]);
    }

    #[test]
    fn one_marker_in_twenty_may_be_unknown() {
        let w = tiny_world();
        assert_eq!(ids(&w, &w, &unknown(5, 100), &[]), [""; 0]);
        assert_eq!(ids(&w, &w, &unknown(6, 100), &[]), ["unknown-markers:redwar"]);
    }

    #[test]
    fn half_the_towns_must_remain() {
        let mut old = tiny_world();
        let town = old.conflicts[0].towns[0].clone();
        old.conflicts[0].towns = vec![town.clone(); 10];
        let mut new = old.clone();
        new.conflicts[0].towns = vec![town.clone(); 5];
        assert_eq!(ids(&new, &old, &BuildStats::default(), &[]), [""; 0]);
        new.conflicts[0].towns = vec![town; 4];
        assert_eq!(ids(&new, &old, &BuildStats::default(), &[]), ["too-few-towns:redwar"]);
        new.conflicts[0].towns.clear();
        assert_eq!(ids(&new, &old, &BuildStats::default(), &[]), ["too-few-towns:redwar"]);
    }

    #[test]
    fn a_blanked_map_keeps_the_earlier_conflict_while_the_rest_updates() {
        let old = tiny_world();
        let mut new = tiny_world();
        // Another order of places, so that numbers differ between the two.
        new.places.swap(0, 3);
        new.places[0].id = PlaceId(0);
        new.places[3].id = PlaceId(3);
        new.places[3].facts.capital = Some("New City".into());
        new.conflicts[0].places = vec![PlaceId(3)];
        new.conflicts[0].areas.clear();
        new.conflicts[0].towns.clear();
        new.conflicts[0].source_edited += 1000;
        let problems = check(&new, Some(&old), &BuildStats::default(), &[]);
        keep_earlier(&mut new, Some(&old), &problems);
        assert_eq!(new.conflicts.len(), 1);
        assert_eq!(new.conflicts[0].towns, old.conflicts[0].towns);
        assert_eq!(new.conflicts[0].source_edited, old.conflicts[0].source_edited);
        assert_eq!(new.conflicts[0].places, [PlaceId(3)], "Bigland's new number");
        assert_eq!(new.places[3].facts.capital.as_deref(), Some("New City"));
    }

    #[test]
    fn a_new_conflict_with_problems_waits() {
        let mut old = tiny_world();
        old.conflicts.clear();
        let mut new = tiny_world();
        let problems = check(&new, Some(&old), &unknown(50, 100), &[]);
        keep_earlier(&mut new, Some(&old), &problems);
        assert!(new.conflicts.is_empty());
    }

    /// Redwar with ten towns, all held by the rebels.
    fn ten_towns() -> World {
        let mut w = tiny_world();
        let town =
            |i: usize| Town { name: format!("T{i}"), at: [0.3, i as f32 / 10.0], party: Some(1) };
        w.conflicts[0].towns = (0..10).map(town).collect();
        w
    }

    #[test]
    fn a_quarter_of_the_towns_may_change_hands() {
        let old = ten_towns();
        let with = |n: usize, party| {
            let mut w = ten_towns();
            w.conflicts[0].towns[..n].iter_mut().for_each(|t| t.party = party);
            ids(&w, &old, &BuildStats::default(), &[])
        };
        assert_eq!(with(2, None), [""; 0]);
        assert_eq!(with(3, None), ["holders:redwar"], "contested");
        assert_eq!(with(3, Some(0)), ["holders:redwar"], "government");
        // Parties are compared by name, because their numbers may shift.
        let mut w = ten_towns();
        let first = w.conflicts[0].parties[0].clone();
        w.conflicts[0].parties.insert(0, first);
        w.conflicts[0].towns.iter_mut().for_each(|t| t.party = Some(2));
        w.conflicts[0].areas[0].party = Some(2);
        assert_eq!(ids(&w, &old, &BuildStats::default(), &[]), [""; 0]);
    }

    #[test]
    fn a_large_party_may_not_lose_its_area_to_another() {
        let mut new = tiny_world();
        let other = Party { name: "Others".into(), government: false, red_shade: 1 };
        new.conflicts[0].parties.push(other);
        new.conflicts[0].areas[0].party = Some(2);
        assert_eq!(found(&new), ["area:redwar"]);
    }

    #[test]
    fn a_town_does_not_jump_across_the_country() {
        let old = ten_towns();
        let moved = |by_km: f32| {
            let mut w = ten_towns();
            w.conflicts[0].towns[4].at[0] += by_km / 6371.0;
            ids(&w, &old, &BuildStats::default(), &[])
        };
        assert_eq!(moved(40.0), [""; 0]);
        assert_eq!(moved(60.0), ["towns-moved:redwar"]);
        // Two places of one name cannot be told apart.
        let mut old = ten_towns();
        old.conflicts[0].towns[5].name = "T4".into();
        let mut new = old.clone();
        new.conflicts[0].towns[4].at[0] += 0.1;
        assert_eq!(ids(&new, &old, &BuildStats::default(), &[]), [""; 0]);
    }
}
