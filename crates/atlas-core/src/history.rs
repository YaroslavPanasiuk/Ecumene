//! The world of earlier years: a file with the states of each, and turning one into a `World`.
//! The file: magic, format version, then compressed sections: the years, the index,
//! then the states of each year.

use serde::{Deserialize, Serialize};

use crate::continents::Continent;
use crate::format::{
    FormatError, corrupt, parse_section, read_section, split_section, write_section,
};
use crate::model::{FILL_COLORS, Facts, Old, Past, Place, PlaceId, Shape, Status, World};

const MAGIC: &[u8] = b"ECUHIST\0";
const VERSION: u32 = 2;

/// The years that have a map. Years BC are negative; there is no year 0.
pub const YEARS: [i32; 15] =
    [-1250, -500, -323, 117, 565, 800, 1279, 1492, 1650, 1783, 1815, 1880, 1914, 1938, 1989];

/// Those whose states are sorted into continents. Older maps have too few, or too little of the world.
pub const YEARS_WITH_CONTINENTS: [i32; 6] = [1783, 1815, 1880, 1914, 1938, 1989];

/// What the game menu needs: the continents of each state of each year, in order.
pub type Index = Vec<(i32, Vec<Vec<Continent>>)>;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct State {
    pub name: String,
    pub qid: String,
    /// The title of its article in the English Wikipedia.
    pub article: String,
    pub from: i32,
    /// `None` if it still exists.
    pub to: Option<i32>,
    /// Position among the states of the year.
    pub ruler: Option<PlaceId>,
    pub description: String,
    pub neighbours: Vec<PlaceId>,
    /// Reaches a little past the coast.
    pub shape: Shape,
    /// Palette slot, 0..=5.
    pub color: u8,
    /// Where at least a twentieth of its land is. Empty outside of `YEARS_WITH_CONTINENTS`.
    pub continents: Vec<Continent>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Era {
    pub year: i32,
    pub states: Vec<State>,
}

pub fn encode(eras: &[Era]) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend(VERSION.to_le_bytes());
    let years: Vec<i32> = eras.iter().map(|era| era.year).collect();
    write_section(&mut out, &years);
    let homes = |era: &Era| era.states.iter().map(|s| s.continents.clone()).collect();
    let index: Index = eras.iter().map(|era| (era.year, homes(era))).collect();
    write_section(&mut out, &index);
    for era in eras {
        write_section(&mut out, &era.states);
    }
    out
}

/// What is after the format version.
fn sections(bytes: &[u8]) -> Result<&[u8], FormatError> {
    let rest = bytes.strip_prefix(MAGIC).ok_or(FormatError::NotEcumene)?;
    let (version, rest) = rest.split_first_chunk().ok_or_else(|| corrupt("no version"))?;
    let found = u32::from_le_bytes(*version);
    if found != VERSION {
        return Err(FormatError::Unsupported { found });
    }
    Ok(rest)
}

/// Unpacks no map.
pub fn index(bytes: &[u8]) -> Result<Index, FormatError> {
    let mut rest = sections(bytes)?;
    split_section(&mut rest)?;
    read_section(&mut rest)
}

/// Unpacks only the asked year.
pub fn decode(bytes: &[u8], year: i32) -> Result<Era, FormatError> {
    let mut rest = sections(bytes)?;
    let years: Vec<i32> = read_section(&mut rest)?;
    let at = years.iter().position(|y| *y == year);
    let at = at.ok_or_else(|| corrupt(format!("the year {year} is missing")))?;
    // The index comes before the maps.
    for _ in 0..=at {
        split_section(&mut rest)?;
    }
    let era = Era { year, states: parse_section(split_section(&mut rest)?)? };
    era.validate().map_err(corrupt)?;
    Ok(era)
}

impl Era {
    /// Checks that everything one state says about another holds.
    pub fn validate(&self) -> Result<(), String> {
        let ensure = |ok: bool, what: &str, name: &str| {
            if ok { Ok(()) } else { Err(format!("{what} of {name} in {} is wrong", self.year)) }
        };
        let is_state = |id: &PlaceId| id.index() < self.states.len();
        for (i, s) in self.states.iter().enumerate() {
            let ruler = s.ruler.iter().all(|r| is_state(r) && r.index() != i);
            ensure(ruler, "the ruler", &s.name)?;
            ensure(s.neighbours.iter().all(is_state), "a neighbour", &s.name)?;
            ensure(s.color < FILL_COLORS, "the colour", &s.name)?;
            ensure(s.shape.is_sound(), "the outline", &s.name)?;
        }
        Ok(())
    }

    /// The world of that year. Both must be in Equal Earth. What is not about countries stays as today.
    pub fn into_world(self, today: World) -> World {
        let states = self.states.into_iter().enumerate();
        let places = states.map(|(i, s)| Place {
            id: PlaceId(i as u16),
            key: s.name.clone(),
            qid: s.qid,
            name: s.name,
            aliases: vec![],
            status: Status::Special,
            sovereign: s.ruler,
            recognition: None,
            facts: Facts::default(),
            neighbours: s.neighbours,
            flag_png: None,
            shape: s.shape,
            capital_at: None,
            past: Some(Past {
                from: s.from,
                to: s.to,
                article: s.article,
                description: s.description,
                continents: s.continents,
            }),
            color: s.color,
        });
        let places = places.collect();
        let land = today.places.into_iter().map(|p| p.shape).collect();
        World {
            places,
            disputes: vec![],
            conflicts: vec![],
            old: Some(Old { year: self.year, land }),
            ..today
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{tiny_era, tiny_world};

    /// Two years, of which the second is `tiny_era`.
    fn file() -> Vec<u8> {
        let mut early = tiny_era();
        early.year = 800;
        early.states.truncate(1);
        encode(&[early, tiny_era()])
    }

    #[test]
    fn round_trip() {
        assert_eq!(decode(&file(), 1914).unwrap(), tiny_era());
        assert_eq!(decode(&file(), 800).unwrap().states.len(), 1);
    }

    #[test]
    fn the_index_needs_no_maps() {
        let mut bytes = file();
        let homes = vec![vec![Continent::Europe], vec![Continent::Africa, Continent::Asia]];
        let expected = vec![(800, vec![vec![Continent::Europe]]), (1914, homes)];
        assert_eq!(index(&bytes).unwrap(), expected);
        let whole = bytes.len();
        bytes[whole - 200..].fill(0xff);
        assert!(decode(&bytes, 1914).is_err());
        assert_eq!(index(&bytes).unwrap(), expected);
        assert!(matches!(index(&bytes[..30]), Err(FormatError::Corrupt(_))));
    }

    #[test]
    fn a_file_of_the_first_version_is_refused() {
        let mut first = file();
        first[8] = 1;
        assert!(matches!(index(&first), Err(FormatError::Unsupported { found: 1 })));
        assert!(matches!(decode(&first, 1914), Err(FormatError::Unsupported { found: 1 })));
    }

    #[test]
    fn a_year_that_is_not_in_the_file_is_corrupt() {
        assert!(matches!(decode(&file(), 1938), Err(FormatError::Corrupt(_))));
    }

    #[test]
    fn other_files_and_versions_are_refused() {
        assert!(matches!(decode(b"not a file", 1914), Err(FormatError::NotEcumene)));
        let mut newer = file();
        newer[8] = 3;
        assert!(matches!(decode(&newer, 1914), Err(FormatError::Unsupported { found: 3 })));
    }

    #[test]
    fn other_years_may_be_damaged() {
        let mut bytes = file();
        let after =
            |at: usize| at + 8 + u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap()) as usize;
        let first = after(after(12)) + 8;
        bytes[first..first + 20].fill(0xff);
        assert!(matches!(decode(&bytes, 800), Err(FormatError::Corrupt(_))));
        assert_eq!(decode(&bytes, 1914).unwrap(), tiny_era());
    }

    #[test]
    fn truncated_is_corrupt_not_panic() {
        let bytes = file();
        for n in 8..bytes.len() {
            assert!(
                matches!(decode(&bytes[..n], 1914), Err(FormatError::Corrupt(_))),
                "length {n}"
            );
        }
        assert!(decode(&bytes[..5], 1914).is_err());
    }

    #[test]
    fn states_that_do_not_fit_together_are_refused() {
        type Damage = (&'static str, fn(&mut Era));
        let broken: [Damage; 5] = [
            ("ruler", |e| e.states[1].ruler = Some(PlaceId(2))),
            ("own ruler", |e| e.states[1].ruler = Some(PlaceId(1))),
            ("neighbour", |e| e.states[0].neighbours.push(PlaceId(2))),
            ("outline", |e| e.states[0].shape.lods[1][0].rings[0].truncate(2)),
            ("colour", |e| e.states[0].color = 6),
        ];
        assert_eq!(tiny_era().validate(), Ok(()));
        for (what, damage) in broken {
            let mut era = tiny_era();
            damage(&mut era);
            assert!(era.validate().is_err(), "{what}");
            let read = decode(&encode(&[era]), 1914);
            assert!(matches!(read, Err(FormatError::Corrupt(_))), "{what}");
        }
    }

    #[test]
    fn states_take_the_place_of_todays_countries() {
        let today = tiny_world();
        let w = tiny_era().into_world(tiny_world());
        assert_eq!(w.validate(), Ok(()));
        assert_eq!(w.places.len(), 2);
        assert!(w.disputes.is_empty() && w.conflicts.is_empty());
        assert_eq!((&w.data_version, w.built), (&today.data_version, today.built));
        assert_eq!((&w.credits, &w.features), (&today.credits, &today.features));
        let old = w.old.unwrap();
        assert_eq!((old.year, old.land.len()), (1914, today.places.len()));
        let colony = &w.places[1];
        assert_eq!((colony.key.as_str(), colony.sovereign), ("Oldland Colony", Some(PlaceId(0))));
        assert_eq!(colony.facts, Facts::default());
        let past = colony.past.as_ref().unwrap();
        assert_eq!((past.from, past.to), (1801, Some(1922)));
        assert_eq!(past.description, "Oldland Colony was a state.");
        assert_eq!(past.continents, [Continent::Africa, Continent::Asia]);
    }
}
