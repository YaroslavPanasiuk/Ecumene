//! First-level subdivisions of today's countries: a file that is read only when it is needed.
//! The file: magic, format version, then compressed sections: the index, then the units of each country that has
//! any, in the order of the index.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::format::{
    FormatError, corrupt, parse_section, read_section, split_section, write_section,
};
use crate::model::{FILL_COLORS, Pt, Shape};

const MAGIC: &[u8] = b"ECUSUBD\0";
const VERSION: u32 = 1;

/// Places whose units are those from before a reform, as the sources do not have the new ones yet.
pub const OUTDATED: [&str; 2] = ["CAF", "COG"];

/// How far the data about a place can be trusted.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Every check passed or was approved.
    Checked,
    /// It has units, but something about them is open.
    Unchecked,
    None,
    /// Its units are among those of another place, by key.
    Within(String),
}

impl State {
    fn has_units(&self) -> bool {
        matches!(self, Self::Checked | Self::Unchecked)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Entry {
    /// The key of a place.
    pub place: String,
    pub state: State,
    pub units: u32,
}

/// What is known without unpacking a country.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Index {
    /// The day whose borders these are.
    pub date: String,
    /// Every place of the map once.
    pub entries: Vec<Entry>,
    pub credits: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Unit {
    /// ISO 3166-2, or a code with an x after the country. It never changes its meaning.
    pub key: String,
    pub name: String,
    /// Only if it differs from the name.
    pub local_name: Option<String>,
    /// Such as "province".
    pub kind: String,
    /// Empty if Wikidata has none.
    pub qid: String,
    pub capital: Option<String>,
    /// In Equal Earth, like the shape.
    pub capital_at: Option<Pt>,
    pub population: Option<u64>,
    pub area_km2: Option<f64>,
    /// Positions among the units of the country.
    pub neighbours: Vec<u16>,
    pub shape: Shape,
    /// Palette slot, 0..=5.
    pub color: u8,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Units {
    pub units: Vec<Unit>,
    /// Larger units for the quiz, with the positions of those that they join. Most countries have none.
    pub quiz: Vec<(String, Vec<u16>)>,
}

/// `countries` are those of the entries that have units, in their order.
pub fn encode(index: &Index, countries: &[Units]) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend(VERSION.to_le_bytes());
    write_section(&mut out, index);
    for units in countries {
        write_section(&mut out, units);
    }
    out
}

/// The index and the countries, still compressed.
fn sections(bytes: &[u8]) -> Result<(Index, Vec<&[u8]>), FormatError> {
    let rest = bytes.strip_prefix(MAGIC).ok_or(FormatError::NotEcumene)?;
    let (version, mut rest) = rest.split_first_chunk().ok_or_else(|| corrupt("no version"))?;
    let found = u32::from_le_bytes(*version);
    if found != VERSION {
        return Err(FormatError::Unsupported { found });
    }
    let index: Index = read_section(&mut rest)?;
    let with_units = index.entries.iter().filter(|e| e.state.has_units());
    let countries = with_units.map(|_| split_section(&mut rest)).collect::<Result<_, _>>()?;
    if !rest.is_empty() {
        return Err(corrupt("something is after the last country"));
    }
    Ok((index, countries))
}

/// Unpacks no country.
pub fn index(bytes: &[u8]) -> Result<Index, FormatError> {
    sections(bytes).map(|(index, _)| index)
}

/// Unpacks only the asked place.
pub fn decode(bytes: &[u8], place: &str) -> Result<Units, FormatError> {
    let (index, countries) = sections(bytes)?;
    let entry = index.entries.iter().find(|e| e.place == place);
    let entry = entry.ok_or_else(|| corrupt(format!("{place} is missing")))?;
    match &entry.state {
        State::None => return Err(corrupt(format!("{place} has no subdivisions"))),
        State::Within(other) => {
            return Err(corrupt(format!("the subdivisions of {place} are among those of {other}")));
        }
        State::Checked | State::Unchecked => {}
    }
    let before = index.entries.iter().take_while(|e| e.place != place);
    let at = before.filter(|e| e.state.has_units()).count();
    let packed = countries.get(at).ok_or_else(|| corrupt(format!("{place} is missing")))?;
    let units: Units = parse_section(packed)?;
    if units.units.len() != entry.units as usize {
        return Err(corrupt(format!("the number of units of {place} is wrong")));
    }
    units.validate().map_err(corrupt)?;
    Ok(units)
}

impl Units {
    /// The unit that a point is in, by its number.
    pub fn at(&self, p: Pt) -> Option<u16> {
        let holds = |unit: &Unit| {
            let [left, bottom, right, top] = unit.shape.bbox;
            let is_near = p[0] >= left && p[0] <= right && p[1] >= bottom && p[1] <= top;
            is_near && unit.shape.lods[2].iter().any(|polygon| polygon.contains(p))
        };
        self.units.iter().position(holds).map(|i| i as u16)
    }

    /// Checks that everything one unit says about another holds.
    pub fn validate(&self) -> Result<(), String> {
        let ensure = |ok: bool, what: &str, key: &str| {
            if ok { Ok(()) } else { Err(format!("{what} of {key} is wrong")) }
        };
        let mut keys = BTreeSet::new();
        for (i, u) in self.units.iter().enumerate() {
            let is_other = |n: &u16| usize::from(*n) < self.units.len() && usize::from(*n) != i;
            ensure(keys.insert(&u.key), "the key", &u.key)?;
            ensure(u.neighbours.iter().all(is_other), "a neighbour", &u.key)?;
            ensure(u.color < FILL_COLORS, "the colour", &u.key)?;
            ensure(u.shape.is_sound(), "the outline", &u.key)?;
            let mut at = u.capital_at.iter().flatten();
            ensure(at.all(|x| x.is_finite()), "the capital", &u.key)?;
        }
        if !self.quiz.is_empty() {
            let mut all: Vec<u16> =
                self.quiz.iter().flat_map(|(_, units)| units).copied().collect();
            all.sort_unstable();
            let is_whole = all.iter().map(|i| usize::from(*i)).eq(0..self.units.len());
            ensure(is_whole, "the parts", "the quiz sets")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{shape, square};
    use crate::model::Polygon;
    use crate::project::{Projection, locate};

    fn unit(key: &str, x: f32, neighbour: u16) -> Unit {
        Unit {
            key: key.into(),
            name: format!("Name of {key}"),
            local_name: Some("Ім'я".into()),
            kind: "province".into(),
            qid: "Q1".into(),
            capital: Some("City".into()),
            capital_at: Some([x + 0.5, 0.5]),
            population: Some(1000),
            area_km2: Some(12.5),
            neighbours: vec![neighbour],
            shape: shape(vec![Polygon { rings: vec![square(x, 0.0, x + 1.0, 1.0)] }]),
            color: neighbour as u8,
        }
    }

    fn units(country: &str) -> Units {
        let units =
            vec![unit(&format!("{country}-1"), 0.0, 1), unit(&format!("{country}-2"), 1.0, 0)];
        Units { units, quiz: vec![("All".into(), vec![0, 1])] }
    }

    fn entry(place: &str, state: State, units: u32) -> Entry {
        Entry { place: place.into(), state, units }
    }

    fn the_index() -> Index {
        Index {
            date: "2026-12-01".into(),
            entries: vec![
                entry("AAA", State::Checked, 2),
                entry("BBB", State::None, 0),
                entry("CCC", State::Unchecked, 2),
                entry("DDD", State::Within("AAA".into()), 0),
            ],
            credits: vec!["© Somebody".into()],
        }
    }

    fn file() -> Vec<u8> {
        encode(&the_index(), &[units("AA"), units("CC")])
    }

    fn says(result: Result<Units, FormatError>) -> String {
        result.unwrap_err().to_string()
    }

    #[test]
    fn what_is_encoded_is_decoded_again() {
        let bytes = file();
        assert_eq!(index(&bytes).unwrap(), the_index());
        assert_eq!(decode(&bytes, "AAA").unwrap(), units("AA"));
        assert_eq!(decode(&bytes, "CCC").unwrap(), units("CC"));
    }

    #[test]
    fn units_move_with_their_projection() {
        let to = Projection::Mercator;
        let moved = units("AA").into_projection(to);
        for (unit, old) in moved.units.iter().zip(units("AA").units) {
            let near = |a: Pt, b: Pt| {
                let (lon, lat) = locate(b);
                let want = to.project(lon, lat);
                (a[0] - want[0]).abs() < 1e-4 && (a[1] - want[1]).abs() < 1e-4
            };
            assert!(near(unit.shape.label_at, old.shape.label_at));
            assert!(near(unit.capital_at.unwrap(), old.capital_at.unwrap()));
        }
        assert_eq!(units("AA").into_projection(Projection::EqualEarth), units("AA"));
    }

    #[test]
    fn a_point_is_in_one_unit() {
        let units = units("AA");
        assert_eq!(units.at([0.5, 0.5]), Some(0));
        assert_eq!(units.at([1.5, 0.5]), Some(1));
        assert_eq!(units.at([5.0, 5.0]), None);
        assert_eq!(units.at([f32::NAN, 0.0]), None);
    }

    #[test]
    fn the_index_unpacks_no_country() {
        let mut bytes = file();
        let end = bytes.len();
        bytes[end - 20..].fill(0xff);
        assert_eq!(index(&bytes).unwrap(), the_index());
        assert!(matches!(decode(&bytes, "CCC"), Err(FormatError::Corrupt(_))));
        assert_eq!(decode(&bytes, "AAA").unwrap(), units("AA"), "others may be damaged");
    }

    #[test]
    fn a_place_without_units_of_its_own_is_an_error_that_says_so() {
        let bytes = file();
        assert!(says(decode(&bytes, "BBB")).contains("BBB has no subdivisions"));
        let within = says(decode(&bytes, "DDD"));
        assert!(within.contains("DDD") && within.contains("AAA"), "{within}");
        assert!(says(decode(&bytes, "EEE")).contains("EEE"));
    }

    #[test]
    fn every_part_of_a_file_is_an_error() {
        let bytes = file();
        for n in 0..bytes.len() {
            assert!(index(&bytes[..n]).is_err(), "length {n}");
            assert!(decode(&bytes[..n], "AAA").is_err(), "length {n}");
        }
        let longer = [bytes, vec![0]].concat();
        assert!(index(&longer).is_err(), "too much is wrong too");
    }

    #[test]
    fn other_files_and_versions_are_refused() {
        assert!(matches!(index(b"not a file"), Err(FormatError::NotEcumene)));
        let mut later = file();
        later[8] = 2;
        assert!(matches!(index(&later), Err(FormatError::Unsupported { found: 2 })));
        assert!(matches!(decode(&later, "AAA"), Err(FormatError::Unsupported { found: 2 })));
    }

    #[test]
    fn units_that_do_not_fit_together_are_refused() {
        type Damage = (&'static str, fn(&mut Units));
        let broken: [Damage; 9] = [
            ("a neighbour", |u| u.units[0].neighbours.push(2)),
            ("itself as a neighbour", |u| u.units[0].neighbours = vec![0]),
            ("the outline", |u| u.units[0].shape.lods[1][0].rings[0].truncate(2)),
            ("the colour", |u| u.units[1].color = 6),
            ("a capital that is no place", |u| u.units[1].capital_at = Some([f32::NAN, 0.0])),
            ("a key that is there twice", |u| u.units[1].key = u.units[0].key.clone()),
            ("a quiz set out of range", |u| u.quiz[0].1 = vec![0, 2]),
            ("a quiz set without a unit", |u| u.quiz[0].1 = vec![0]),
            ("the number of units", |u| {
                u.units.pop();
                u.units[0].neighbours.clear();
                u.quiz.clear();
            }),
        ];
        for (what, damage) in broken {
            let mut damaged = units("AA");
            damage(&mut damaged);
            let bytes = encode(&the_index(), &[damaged, units("CC")]);
            assert!(matches!(decode(&bytes, "AAA"), Err(FormatError::Corrupt(_))), "{what}");
            assert!(decode(&bytes, "CCC").is_ok(), "{what}");
        }
        let mut without = units("AA");
        without.quiz.clear();
        assert!(decode(&encode(&the_index(), &[without, units("CC")]), "AAA").is_ok());
    }
}
