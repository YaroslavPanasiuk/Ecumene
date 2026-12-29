//! Turns what was built into the file of the app.

use std::cmp::Reverse;

use anyhow::{Context, Result};
use atlas_core::model::FILL_COLORS;
use atlas_core::project::project;
use atlas_core::subdivisions::{Unit, Units};

use super::checks::{Check, MOST_AREA_CHANGE, nearest_area};
use super::fit::size;
use super::page::Done;

/// Those of borders and facts, as their licences ask.
pub const CREDITS: [&str; 2] = [
    "Borders of subdivisions: © OpenStreetMap contributors, Open Database License 1.0",
    "Facts about subdivisions: Wikidata, CC0",
];

pub fn units(done: &Done) -> Result<Units> {
    let position = |i: &usize| u16::try_from(*i).context("too many units");
    let colours = colours(&done.neighbours);
    let unit = |i: usize| {
        let unit = &done.units[i];
        let facts = done.facts.get(&unit.qid);
        let (capital, capital_at) = done.capitals[i].clone().unzip();
        // Better no position than one that is probably wrong.
        let is_doubted = done
            .findings
            .iter()
            .any(|f| f.check == Check::Capital && f.unit == unit.code && !f.approved);
        let capital_at = capital_at.flatten().filter(|_| !is_doubted);
        // What Wikidata has may be old or without the sea, but it is what others say.
        let own = size(&unit.geom);
        let area = facts.and_then(|f| nearest_area(f, own));
        let area = area.map(|a| if (own - a).abs() <= a * MOST_AREA_CHANGE { own } else { a });
        let is_other = !unit.local.is_empty() && unit.local != done.names[i];
        Ok(Unit {
            key: unit.code.clone(),
            name: done.names[i].clone(),
            local_name: is_other.then(|| unit.local.clone()),
            kind: done.kinds[i].clone(),
            qid: unit.qid.clone(),
            capital,
            capital_at: capital_at.map(|(lon, lat)| project(lon, lat)),
            population: facts.and_then(|f| f.population),
            area_km2: area.map(rounded),
            neighbours: done.neighbours[i].iter().map(position).collect::<Result<_>>()?,
            shape: done.shapes[i].clone(),
            color: colours[i],
        })
    };
    let units = (0..done.units.len()).map(unit).collect::<Result<_>>()?;
    let set = |(name, units): &(String, Vec<usize>)| {
        Ok((name.clone(), units.iter().map(position).collect::<Result<_>>()?))
    };
    Ok(Units { units, quiz: done.quiz.iter().map(set).collect::<Result<_>>()? })
}

/// Small areas keep a decimal.
fn rounded(area: f64) -> f64 {
    if area < 100.0 { (area * 10.0).round() / 10.0 } else { area.round() }
}

/// A palette slot for each unit that its neighbours do not have. Those with the most neighbours choose first.
pub fn colours(neighbours: &[Vec<usize>]) -> Vec<u8> {
    let mut chosen: Vec<Option<u8>> = vec![None; neighbours.len()];
    let mut used = [0usize; FILL_COLORS as usize];
    let mut order: Vec<usize> = (0..neighbours.len()).collect();
    order.sort_by_key(|i| Reverse(neighbours[*i].len()));
    for i in order {
        let is_free = |c: &u8| neighbours[i].iter().all(|n| chosen[*n] != Some(*c));
        // Among free slots the least used, which spreads the colours evenly.
        let slot = (0..FILL_COLORS).filter(is_free).min_by_key(|c| used[usize::from(*c)]);
        let slot = slot.unwrap_or(0);
        used[usize::from(slot)] += 1;
        chosen[i] = Some(slot);
    }
    chosen.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subdivisions::checks::Finding;
    use crate::subdivisions::page::tests::done;
    use crate::wikidata::Subdivision;
    use std::collections::BTreeSet;

    #[test]
    fn units_have_what_the_app_shows() {
        let mut done = done(vec![]);
        done.units[0].local = "Захід".into();
        done.units[1].local = "East".into();
        done.capitals[0] = Some(("City".into(), Some((0.5, 0.5))));
        done.quiz = vec![("All".into(), vec![0, 1])];
        done.units[0].qid = "Q1".into();
        done.facts
            .insert("Q1".into(), Subdivision { population: Some(7), ..Subdivision::default() });
        let made = units(&done).unwrap();
        let [west, east] = &made.units[..] else { panic!("two") };
        assert_eq!((west.key.as_str(), west.name.as_str()), ("AA-0", "<b>&"));
        assert_eq!((west.kind.as_str(), east.kind.as_str()), ("province", "city"));
        assert_eq!(west.local_name.as_deref(), Some("Захід"));
        assert_eq!(east.local_name, None, "it is the same");
        assert_eq!((west.population, west.qid.as_str()), (Some(7), "Q1"));
        assert_eq!(west.capital.as_deref(), Some("City"));
        assert_eq!(west.capital_at, Some(project(0.5, 0.5)));
        assert_eq!((&west.neighbours, &east.neighbours), (&vec![1], &vec![0]));
        assert_ne!(west.color, east.color);
        assert_eq!(made.quiz, [("All".to_string(), vec![0, 1])]);
    }

    #[test]
    fn a_capital_that_may_be_elsewhere_has_no_position() {
        let position = |approved| {
            let finding = Finding {
                check: Check::Capital,
                unit: "AA-0".into(),
                message: String::new(),
                amount: None,
                approved,
                why: None,
            };
            let mut done = done(vec![finding]);
            done.capitals[0] = Some(("City".into(), Some((9.0, 9.0))));
            done.capitals[1] = Some(("Town".into(), Some((1.5, 0.5))));
            let made = units(&done).unwrap().units;
            assert_eq!(made[0].capital.as_deref(), Some("City"));
            (made[0].capital_at.is_some(), made[1].capital_at.is_some())
        };
        assert_eq!(position(false), (false, true));
        assert_eq!(position(true), (true, true));
    }

    #[test]
    fn the_area_is_ours_only_if_it_fits() {
        let mut done = done(vec![]);
        done.units[0].qid = "Q1".into();
        let own = size(&done.units[0].geom);
        let mut with = |areas: Vec<f64>| {
            done.facts.insert("Q1".into(), Subdivision { areas, ..Subdivision::default() });
            units(&done).unwrap().units[0].area_km2
        };
        assert_eq!(with(vec![own * 1.05]), Some(own.round()));
        assert_eq!(with(vec![own * 2.0]), Some((own * 2.0).round()));
        assert_eq!(with(vec![]), None);
    }

    #[test]
    fn neighbours_differ_in_colour() {
        // A wheel: the last touches all others, which form a ring.
        let mut wheel: Vec<Vec<usize>> =
            (0..5).map(|i| vec![(i + 1) % 5, (i + 4) % 5, 5]).collect();
        wheel.push((0..5).collect());
        let chosen = colours(&wheel);
        assert!(wheel.iter().enumerate().all(|(i, n)| n.iter().all(|n| chosen[*n] != chosen[i])));
        assert!(chosen.iter().all(|c| *c < FILL_COLORS));
        assert_eq!(
            colours(&vec![vec![]; 6]).iter().collect::<BTreeSet<_>>().len(),
            6,
            "all are used"
        );
    }
}
