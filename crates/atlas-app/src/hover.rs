//! What the hover card says.

use atlas_core::geography::{Fact, Feature, Kind};
use atlas_core::model::{Conflict, Place, Status, World};
use atlas_core::spatial::Hit;
use atlas_core::subdivisions::Unit;

use crate::i18n::{tr, trf};

#[derive(Debug, PartialEq)]
pub struct CardText {
    pub title: String,
    pub lines: Vec<String>,
}

const OUTDATED_AFTER: i64 = 183 * 86_400;

pub fn is_outdated(c: &Conflict, now: i64) -> bool {
    now - c.source_edited > OUTDATED_AFTER
}

pub fn card_text(world: &World, hit: &Hit, now: i64) -> CardText {
    match *hit {
        Hit::Place(id) => {
            let p = &world.places[id.index()];
            let facts = [p.capital().map(String::from), p.facts.population.map(population)];
            let facts: Vec<String> = facts.into_iter().flatten().collect();
            let mut lines = vec![status(world, p)];
            if !facts.is_empty() {
                lines.push(facts.join(" · "));
            }
            if p.has_undated_flag() {
                lines.push(tr("Flag: date uncertain"));
            }
            CardText { title: p.name.clone(), lines }
        }
        Hit::Dispute { id, .. } => {
            let d = &world.disputes[id.index()];
            CardText {
                title: d.name.clone(),
                lines: vec![
                    trf("Disputed: {}", &[&d.claimants.join(", ")]),
                    trf("Controlled by {}", &[&d.controller]),
                ],
            }
        }
        Hit::Control { conflict, area, under } => {
            let c = &world.conflicts[conflict.index()];
            let title = under.map_or(&c.name, |p| &world.places[p.index()].name);
            let mut note = tr("Approximate");
            if is_outdated(c, now) {
                note = format!("{note} · {}", tr("Outdated"));
            }
            CardText { title: title.clone(), lines: vec![holder(c, area), c.name.clone(), note] }
        }
    }
}

pub fn holder(c: &Conflict, area: usize) -> String {
    match c.areas[area].party {
        Some(party) => trf("Held by {}", &[&c.parties[party as usize].name]),
        None => tr("Contested"),
    }
}

/// What a place is, or when it was.
pub fn status(world: &World, p: &Place) -> String {
    if let Some(past) = &p.past {
        let end = past.to.map_or_else(|| tr("today"), year);
        // Translators: the first and last year of a state.
        return trf("{} – {}", &[&year(past.from), &end]);
    }
    match (p.status, p.sovereign) {
        (Status::UnMember, _) => tr("UN member state"),
        (Status::UnObserver, _) => tr("UN observer state"),
        (Status::PartlyRecognised, _) => tr("Partly recognised state"),
        (Status::Unrecognised, _) => tr("Unrecognised state"),
        (Status::Dependency, Some(s)) => trf("Territory of {}", &[&world.places[s.index()].name]),
        (Status::Dependency | Status::Special, _) => tr("Special territory"),
    }
}

/// 1250 BC, AD 117 or 1914.
pub fn year(year: i32) -> String {
    match year {
        // Translators: a year before Christ.
        ..0 => trf("{} BC", &[&year.unsigned_abs().to_string()]),
        // Translators: a year after Christ that could be mistaken for another number.
        0..1000 => trf("AD {}", &[&year.to_string()]),
        _ => year.to_string(),
    }
}

/// What a year with a map stands for in history. Nothing for other years.
pub fn year_note(year: i32) -> String {
    // Translators: each of these explains why there is a map of a year, which is shown next to it.
    match year {
        -1250 => tr("Bronze Age empires, before their collapse"),
        -500 => tr("Before the wars between Persia and Greece"),
        -323 => tr("The death of Alexander the Great"),
        117 => tr("The Roman Empire at its largest"),
        565 => tr("The death of Justinian, before the rise of Islam"),
        800 => tr("Charlemagne is crowned emperor"),
        1279 => tr("The Mongols complete their conquest of China"),
        1492 => tr("Columbus reaches the Americas"),
        1650 => tr("After the Thirty Years' War"),
        1783 => tr("The United States wins its independence"),
        1815 => tr("After the defeat of Napoleon"),
        1880 => tr("Before the Scramble for Africa"),
        1914 => tr("Before the First World War"),
        1938 => tr("Before the Second World War"),
        1989 => tr("Before the collapse of the Soviet Union"),
        _ => String::new(),
    }
}

pub fn population(n: u64) -> String {
    let short = |v: f64, digits: usize| {
        let text = format!("{v:.digits$}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    match n {
        0..500_000 => grouped(n),
        500_000..1_000_000_000 => trf("{} million", &[&short(n as f64 / 1e6, 1)]),
        _ => trf("{} billion", &[&short(n as f64 / 1e9, 2)]),
    }
}

/// What the card says about a subdivision of a country.
pub fn unit_text(country: &str, unit: &Unit) -> CardText {
    let mut lines = vec![format!("{} · {country}", capitalised(&unit.kind))];
    let facts = [unit.capital.clone(), unit.population.map(population)];
    let facts: Vec<String> = facts.into_iter().flatten().collect();
    if !facts.is_empty() {
        lines.push(facts.join(" · "));
    }
    CardText { title: unit.name.clone(), lines }
}

pub fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// What the card says about a geographical feature.
pub fn feature_text(f: &Feature) -> CardText {
    let line = match f.fact {
        Some(known) => format!("{} · {}", kind(f.kind), fact(known)),
        None => kind(f.kind),
    };
    CardText { title: f.name.clone(), lines: vec![line] }
}

pub fn kind(kind: Kind) -> String {
    match kind {
        Kind::Ocean => tr("Ocean"),
        Kind::Sea => tr("Sea"),
        Kind::Gulf => tr("Gulf"),
        Kind::Bay => tr("Bay"),
        Kind::Strait => tr("Strait"),
        Kind::Lake => tr("Lake"),
        Kind::Reservoir => tr("Reservoir"),
        Kind::River => tr("River"),
        Kind::Peak => tr("Peak"),
        Kind::Range => tr("Mountain range"),
        Kind::Desert => tr("Desert"),
        Kind::Canyon => tr("Canyon"),
        Kind::Waterfall => tr("Waterfall"),
        Kind::Cape => tr("Cape"),
        Kind::Island => tr("Island"),
        // Translators: a famous natural place that is none of the other kinds.
        Kind::Sight => tr("Natural sight"),
    }
}

/// The height, length or area of a feature.
pub fn fact(fact: Fact) -> String {
    match fact {
        // Below the sea, as the shore of the Dead Sea is.
        Fact::HeightM(m) if m < 0 => trf("−{} m", &[&grouped(m.unsigned_abs().into())]),
        Fact::HeightM(m) => trf("{} m", &[&grouped(m.unsigned_abs().into())]),
        Fact::LengthKm(km) => trf("{} km", &[&grouped(km.into())]),
        Fact::AreaKm2(km2) => trf("{} km²", &[&grouped(km2.into())]),
    }
}

/// 56600 becomes "56,600".
pub fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use atlas_core::fixtures::{tiny_era, tiny_world};
    use atlas_core::history::YEARS;
    use atlas_core::model::*;

    const DAY: i64 = 86_400;

    #[test]
    fn place_card() {
        let w = tiny_world();
        let c = card_text(&w, &Hit::Place(PlaceId(0)), w.built);
        assert_eq!(c.title, "Bigland");
        assert_eq!(c.lines, ["UN member state", "Bigland City · 0.9 million"]);
    }

    #[test]
    fn a_state_says_when_it_was() {
        let mut w = tiny_era().into_world(tiny_world());
        let card = |w: &World| card_text(w, &Hit::Place(PlaceId(1)), w.built);
        assert_eq!(card(&w).title, "Oldland Colony");
        assert_eq!(card(&w).lines, ["1801 – 1922"]);
        let past = w.places[1].past.as_mut().unwrap();
        (past.from, past.to) = (-27, Some(395));
        assert_eq!(card(&w).lines, ["27 BC – AD 395"]);
        w.places[1].past.as_mut().unwrap().to = None;
        assert_eq!(card(&w).lines, ["27 BC – today"]);
        let old = card_text(&w, &Hit::Place(PlaceId(0)), w.built);
        assert_eq!(old.lines, ["1801 – 1922", "Old City"]);
        w.places[0].past.as_mut().unwrap().flag_undated = true;
        let old = card_text(&w, &Hit::Place(PlaceId(0)), w.built);
        assert_eq!(old.lines, ["1801 – 1922", "Old City", "Flag: date uncertain"]);
    }

    #[test]
    fn missing_facts_are_left_out() {
        let mut w = tiny_world();
        w.places[0].facts = Facts::default();
        w.places[1].facts.capital = None;
        w.places[1].status = Status::Dependency;
        w.places[1].sovereign = Some(PlaceId(0));
        assert_eq!(card_text(&w, &Hit::Place(PlaceId(0)), 0).lines, ["UN member state"]);
        let c = card_text(&w, &Hit::Place(PlaceId(1)), 0);
        assert_eq!(c.lines, ["Territory of Bigland", "0.9 million"]);
    }

    #[test]
    fn unit_card() {
        let mut unit = crate::map::units::fixtures::unit("Lviv", 0.0);
        let text = unit_text("Ukraine", &unit);
        assert_eq!(
            (text.title.as_str(), &text.lines[..]),
            ("Lviv", &["Oblast · Ukraine".into()][..])
        );
        unit.capital = Some("Lviv".into());
        unit.population = Some(2_478_133);
        assert_eq!(unit_text("Ukraine", &unit).lines, ["Oblast · Ukraine", "Lviv · 2.5 million"]);
    }

    #[test]
    fn dispute_card() {
        let w = tiny_world();
        let c = card_text(&w, &Hit::Dispute { id: DisputeId(0), under: None }, 0);
        assert_eq!(c.title, "Greyzone");
        assert_eq!(c.lines, ["Disputed: Bigland, Splitland", "Controlled by Bigland"]);
    }

    #[test]
    fn control_card_turns_outdated_after_183_days() {
        let mut w = tiny_world();
        let hit = Hit::Control { conflict: ConflictId(0), area: 0, under: Some(PlaceId(0)) };
        let edited = w.conflicts[0].source_edited;
        let fresh = card_text(&w, &hit, edited + 182 * DAY);
        assert_eq!(fresh.title, "Bigland");
        assert_eq!(fresh.lines, ["Held by Rebels", "Redwar", "Approximate"]);
        let old = card_text(&w, &hit, edited + 184 * DAY);
        assert_eq!(old.lines.last().unwrap(), "Approximate · Outdated");
        w.conflicts[0].areas[0].party = None;
        assert_eq!(card_text(&w, &hit, edited).lines[0], "Contested");
    }

    #[test]
    fn feature_cards() {
        let w = tiny_world();
        let card = |i: usize| feature_text(&w.features[i]);
        assert_eq!(card(0).title, "Lake Blue");
        assert_eq!(card(0).lines, ["Lake · 59,947 km²"]);
        assert_eq!(card(2).lines, ["River · 6,400 km"]);
        assert_eq!(card(3).lines, ["Peak · 8,849 m"]);
        let mut sea = w.features[0].clone();
        (sea.kind, sea.fact) = (Kind::Sea, None);
        assert_eq!(feature_text(&sea).lines, ["Sea"]);
    }

    #[test]
    fn facts_have_units() {
        assert_eq!(fact(Fact::HeightM(8849)), "8,849 m");
        assert_eq!(fact(Fact::HeightM(-430)), "−430 m");
        assert_eq!(fact(Fact::LengthKm(6400)), "6,400 km");
        assert_eq!(fact(Fact::AreaKm2(59947)), "59,947 km²");
    }

    #[test]
    fn years_are_written_as_people_do() {
        for (n, text) in [
            (-1250, "1250 BC"),
            (-1, "1 BC"),
            (117, "AD 117"),
            (999, "AD 999"),
            (1000, "1000"),
            (1914, "1914"),
        ] {
            assert_eq!(year(n), text);
        }
    }

    #[test]
    fn every_year_with_a_map_says_what_it_stands_for() {
        let notes: Vec<String> = YEARS.iter().map(|y| year_note(*y)).collect();
        assert!(notes.iter().all(|note| !note.is_empty()));
        assert_eq!(notes.iter().collect::<BTreeSet<_>>().len(), YEARS.len(), "each has its own");
        assert_eq!(year_note(1938), "Before the Second World War");
        assert_eq!(year_note(1989), "Before the collapse of the Soviet Union");
        assert_eq!(year_note(2000), "");
    }

    #[test]
    fn numbers_read_naturally() {
        for (n, text) in [
            (0, "0"),
            (825, "825"),
            (56_600, "56,600"),
            (900_000, "0.9 million"),
            (38_940_000, "38.9 million"),
            (1_425_000_000, "1.43 billion"),
        ] {
            assert_eq!(population(n), text);
        }
    }
}
