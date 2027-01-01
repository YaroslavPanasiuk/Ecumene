//! The world file: magic, format version, then compressed sections: the base, conflicts, where capitals
//! are, geographical features, and what games need to know about those. Files from before the last three
//! were added end without them, and apps from then ignore them.
//! Conflicts are separate because their source licence (CC BY-SA) differs.

use std::borrow::Cow;
use std::io::Read;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::geography::{Feature, Play, are_sound};
use crate::model::{Dispute, Place, Pt, World};

const MAGIC: &[u8] = b"ECUMENE\0";
pub const FORMAT_VERSION: u32 = 1;

#[derive(Debug)]
pub enum FormatError {
    NotEcumene,
    Unsupported { found: u32 },
    Corrupt(String),
}

impl std::fmt::Display for FormatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotEcumene => write!(f, "not an Ecumene world file"),
            Self::Unsupported { found } => write!(f, "unsupported world file format {found}"),
            Self::Corrupt(why) => write!(f, "damaged world file: {why}"),
        }
    }
}

impl std::error::Error for FormatError {}

#[derive(Serialize, Deserialize)]
struct Base<'a> {
    data_version: Cow<'a, str>,
    built: i64,
    credits: Cow<'a, [String]>,
    places: Cow<'a, [Place]>,
    disputes: Cow<'a, [Dispute]>,
}

pub fn encode(w: &World) -> Vec<u8> {
    let base = Base {
        data_version: Cow::Borrowed(&w.data_version),
        built: w.built,
        credits: Cow::Borrowed(&w.credits),
        places: Cow::Borrowed(&w.places),
        disputes: Cow::Borrowed(&w.disputes),
    };
    let mut out = MAGIC.to_vec();
    out.extend(FORMAT_VERSION.to_le_bytes());
    write_section(&mut out, &base);
    write_section(&mut out, &w.conflicts);
    let capitals: Vec<Option<Pt>> = w.places.iter().map(|p| p.capital_at).collect();
    write_section(&mut out, &capitals);
    write_section(&mut out, &w.features);
    let plays: Option<Vec<&Play>> = w.features.iter().map(|f| f.play.as_ref()).collect();
    if let Some(plays) = plays {
        write_section(&mut out, &plays);
    }
    out
}

pub fn decode(bytes: &[u8]) -> Result<World, FormatError> {
    let rest = bytes.strip_prefix(MAGIC).ok_or(FormatError::NotEcumene)?;
    let (version, mut rest) = rest.split_first_chunk().ok_or_else(|| corrupt("no version"))?;
    let found = u32::from_le_bytes(*version);
    if found != FORMAT_VERSION {
        return Err(FormatError::Unsupported { found });
    }
    let base: Base = read_section(&mut rest)?;
    let conflicts = read_section(&mut rest)?;
    let mut world = World {
        data_version: base.data_version.into_owned(),
        built: base.built,
        credits: base.credits.into_owned(),
        places: base.places.into_owned(),
        disputes: base.disputes.into_owned(),
        conflicts,
        features: vec![],
        old: None,
        plain: vec![],
        parts: None,
    };
    if !rest.is_empty() {
        let capitals: Vec<Option<Pt>> = read_section(&mut rest)?;
        if capitals.len() != world.places.len() {
            return Err(corrupt("the number of capitals is wrong"));
        }
        for (place, at) in world.places.iter_mut().zip(capitals) {
            place.capital_at = at;
        }
    }
    if !rest.is_empty() {
        // Later files may have kinds that this version does not know. The countries still count.
        let features: Vec<Feature> = parse_section(split_section(&mut rest)?).unwrap_or_default();
        if features.iter().all(Feature::is_sound) {
            world.features = features;
        }
    }
    if !rest.is_empty() {
        let plays: Vec<Play> = parse_section(split_section(&mut rest)?).unwrap_or_default();
        if are_sound(&plays, &world.features) {
            for (feature, play) in world.features.iter_mut().zip(plays) {
                feature.play = Some(play);
            }
        }
    }
    world.validate().map_err(corrupt)?;
    Ok(world)
}

/// What the newest published data is. Older apps must be able to read `format` for ever.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Manifest {
    pub format: u32,
    pub data_version: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

/// Reads only the data version, which is quick.
pub fn peek_version(bytes: &[u8]) -> Option<String> {
    // The version is the first field: its length in one byte, then the text.
    let packed = bytes.strip_prefix(MAGIC)?.get(4 + 8..)?;
    let mut plain = zstd::Decoder::new(packed).ok()?;
    let mut len = [0];
    plain.read_exact(&mut len).ok()?;
    let mut text = vec![0; usize::from(len[0] & 0x7f)];
    plain.read_exact(&mut text).ok()?;
    String::from_utf8(text).ok()
}

// Serialising plain data into memory cannot fail, so failures here are bugs.
pub(crate) fn write_section(out: &mut Vec<u8>, value: &impl Serialize) {
    let plain = postcard::to_stdvec(value).expect("world data serialises");
    let packed = zstd::encode_all(&plain[..], 19).expect("in-memory compression");
    out.extend((packed.len() as u64).to_le_bytes());
    out.extend(packed);
}

pub(crate) fn read_section<T: DeserializeOwned>(rest: &mut &[u8]) -> Result<T, FormatError> {
    parse_section(split_section(rest)?)
}

/// Takes the next section, still compressed.
pub(crate) fn split_section<'a>(rest: &mut &'a [u8]) -> Result<&'a [u8], FormatError> {
    let (len, tail) = rest.split_first_chunk().ok_or_else(|| corrupt("no section length"))?;
    let len = usize::try_from(u64::from_le_bytes(*len)).map_err(corrupt)?;
    let (packed, tail) = tail.split_at_checked(len).ok_or_else(|| corrupt("short section"))?;
    *rest = tail;
    Ok(packed)
}

pub(crate) fn parse_section<T: DeserializeOwned>(packed: &[u8]) -> Result<T, FormatError> {
    let plain = zstd::decode_all(packed).map_err(corrupt)?;
    postcard::from_bytes(&plain).map_err(corrupt)
}

pub(crate) fn corrupt(why: impl ToString) -> FormatError {
    FormatError::Corrupt(why.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{playable_world, tiny_world};
    use crate::geography::{FeatureId, Form, Play};
    use crate::model::PlaceId;

    #[test]
    fn round_trip() {
        let w = tiny_world();
        assert_eq!(decode(&encode(&w)).unwrap(), w);
        let w = playable_world();
        assert_eq!(decode(&encode(&w)).unwrap(), w);
    }

    #[test]
    fn rejects_other_files() {
        assert!(matches!(decode(b"not a world"), Err(FormatError::NotEcumene)));
    }

    #[test]
    fn reports_newer_format() {
        let mut b = encode(&tiny_world());
        b[8..12].copy_from_slice(&2u32.to_le_bytes());
        assert!(matches!(decode(&b), Err(FormatError::Unsupported { found: 2 })));
    }

    #[test]
    fn truncated_is_corrupt_not_panic() {
        let b = encode(&playable_world());
        // Ending right before the capitals, the features or what games need is fine; see below.
        let fine = [2, 3, 4].map(|count| sections(&b, count).len());
        for n in (12..b.len()).filter(|n| !fine.contains(n)) {
            assert!(matches!(decode(&b[..n]), Err(FormatError::Corrupt(_))), "length {n}");
        }
    }

    /// The file as it was when it had fewer sections: two before capitals, three before features,
    /// four before what games need.
    fn sections(file: &[u8], count: usize) -> &[u8] {
        let mut end = 12;
        for _ in 0..count {
            let len = u64::from_le_bytes(file[end..end + 8].try_into().unwrap());
            end += 8 + len as usize;
        }
        &file[..end]
    }

    #[test]
    fn files_from_before_capitals_can_be_read() {
        let mut w = tiny_world();
        let bytes = encode(&w);
        w.places.iter_mut().for_each(|p| p.capital_at = None);
        w.features.clear();
        assert_eq!(decode(sections(&bytes, 2)).unwrap(), w);
    }

    #[test]
    fn files_from_before_geography_can_be_read() {
        let mut w = tiny_world();
        let bytes = encode(&w);
        w.features.clear();
        assert_eq!(decode(sections(&bytes, 3)).unwrap(), w);
    }

    fn without_play(mut w: World) -> World {
        w.features.iter_mut().for_each(|f| f.play = None);
        w
    }

    #[test]
    fn files_from_before_nature_games_can_be_read() {
        let w = playable_world();
        assert_eq!(decode(sections(&encode(&w), 4)).unwrap(), without_play(w));
    }

    #[test]
    fn what_games_need_does_not_change_the_rest() {
        let (w, plain) = (playable_world(), without_play(playable_world()));
        assert_eq!(sections(&encode(&w), 4), sections(&encode(&plain), 4));
        assert_eq!(decode(&encode(&plain)).unwrap(), plain, "a file without it is complete");
    }

    #[test]
    fn broken_play_is_left_out_and_the_rest_stays() {
        let before = sections(&encode(&playable_world()), 4).to_vec();
        let plays = || -> Vec<Play> {
            playable_world().features.into_iter().map(|f| f.play.unwrap()).collect()
        };
        type Damage = fn(&mut Vec<Play>);
        let broken: [Damage; 5] = [
            |p| p.truncate(3),
            |p| p[5].part_of = Some(FeatureId(99)),
            |p| p[4].part_of = Some(FeatureId(6)),
            |p| p[4].part_of = Some(FeatureId(4)),
            |p| p[4].outline[1][0].rings[0].truncate(2),
        ];
        for (i, damage) in broken.into_iter().enumerate() {
            let (mut file, mut plays) = (before.clone(), plays());
            damage(&mut plays);
            write_section(&mut file, &plays);
            assert_eq!(decode(&file).unwrap(), without_play(playable_world()), "{i}");
        }
        let mut file = before;
        let packed = zstd::encode_all(&[0xff; 40][..], 3).unwrap();
        file.extend((packed.len() as u64).to_le_bytes());
        file.extend(packed);
        assert_eq!(decode(&file).unwrap(), without_play(playable_world()), "from the future");
    }

    #[test]
    fn a_section_from_the_future_counts_as_missing() {
        let mut w = tiny_world();
        let mut file = sections(&encode(&w), 3).to_vec();
        w.features.clear();
        let packed = zstd::encode_all(&[0xff; 40][..], 3).unwrap();
        file.extend((packed.len() as u64).to_le_bytes());
        file.extend(packed);
        assert_eq!(decode(&file).unwrap(), w);
    }

    #[test]
    fn broken_features_are_left_out_together() {
        type Damage = fn(&mut World);
        let broken: [Damage; 5] = [
            |w| w.features[0].rank = 7,
            |w| w.features[3].label_at[0] = f32::NAN,
            |w| w.features[3].bbox[2] = f32::INFINITY,
            |w| {
                let Form::Area(lods) = &mut w.features[1].form else { panic!() };
                lods[0][0].rings[0].truncate(2);
            },
            |w| {
                let Form::Line(lods) = &mut w.features[2].form else { panic!() };
                lods[2][1].truncate(1);
            },
        ];
        for (i, damage) in broken.into_iter().enumerate() {
            let mut w = tiny_world();
            damage(&mut w);
            let read = decode(&encode(&w)).unwrap();
            assert!(read.features.is_empty() && read.places == w.places, "{i}");
        }
    }

    #[test]
    fn one_capital_too_few_is_refused() {
        let bytes = encode(&tiny_world());
        let mut short = sections(&bytes, 2).to_vec();
        write_section(&mut short, &vec![None::<Pt>; 3]);
        assert!(matches!(decode(&short), Err(FormatError::Corrupt(_))));
    }

    #[test]
    fn the_version_can_be_read_alone() {
        let w = tiny_world();
        let bytes = encode(&w);
        assert_eq!(peek_version(&bytes), Some(w.data_version));
        assert_eq!(peek_version(&bytes[..20]), None);
        assert_eq!(peek_version(b"not a world"), None);
    }

    #[test]
    fn files_that_do_not_fit_together_are_refused() {
        type Damage = (&'static str, fn(&mut World));
        let broken: [Damage; 13] = [
            ("capital", |w| w.places[0].capital_at = Some([f32::NAN, 0.0])),
            ("place number", |w| w.places[1].id = PlaceId(9)),
            ("sovereign", |w| w.places[1].sovereign = Some(PlaceId(4))),
            ("neighbour", |w| w.places[0].neighbours.push(PlaceId(4))),
            ("colour", |w| w.places[0].color = 6),
            ("place outline", |w| w.places[0].shape.lods[1][0].rings[0].truncate(2)),
            ("dispute place", |w| w.disputes[0].places.push(PlaceId(4))),
            ("covered place", |w| w.disputes[0].covers = Some(PlaceId(4))),
            ("conflict place", |w| w.conflicts[0].places.push(PlaceId(4))),
            ("holder", |w| w.conflicts[0].areas[0].party = Some(2)),
            ("town holder", |w| w.conflicts[0].towns[0].party = Some(2)),
            ("shade", |w| w.conflicts[0].parties[1].red_shade = 4),
            ("area outline", |w| {
                w.conflicts[0].areas[0].bands[2].lods[0][0].rings[0][0][1] = f32::NAN
            }),
        ];
        for (what, damage) in broken {
            let mut w = tiny_world();
            damage(&mut w);
            assert!(matches!(decode(&encode(&w)), Err(FormatError::Corrupt(_))), "{what}");
        }
    }
}
