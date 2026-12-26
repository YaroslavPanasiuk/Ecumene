//! Accent-insensitive search over places, disputes and geographical features.

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::geography::FeatureId;
use crate::model::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    Place(PlaceId),
    Dispute(DisputeId),
    Feature(FeatureId),
}

struct Entry {
    found: Found,
    /// Of those that match equally well, a lower one comes first.
    order: u8,
    name: Text,
    aliases: Vec<Text>,
    /// Only searched when nothing else matches.
    summary: String,
}

/// Something to search in, also without its spaces: "cote d ivoire" is "cotedivoire".
struct Text {
    spaced: String,
    joined: String,
}

impl Text {
    fn new(s: &str) -> Self {
        let spaced = normalise(s);
        Self { joined: spaced.replace(' ', ""), spaced }
    }
}

pub struct SearchIndex {
    // In alphabetical order, so that a stable sort by rank keeps ties alphabetical.
    entries: Vec<Entry>,
}

impl SearchIndex {
    pub fn new(w: &World) -> Self {
        let places = w.places.iter().map(|p| Entry {
            found: Found::Place(p.id),
            order: 0,
            name: Text::new(&p.name),
            aliases: p
                .aliases
                .iter()
                .chain(&p.facts.official_name)
                .chain(&p.facts.capital)
                .map(|a| Text::new(a))
                .collect(),
            summary: String::new(),
        });
        let disputes = w.disputes.iter().map(|d| Entry {
            found: Found::Dispute(d.id),
            order: 0,
            name: Text::new(&d.name),
            aliases: vec![],
            summary: normalise(&d.summary),
        });
        let named = w.features.iter().enumerate().filter(|(_, f)| !f.name.is_empty());
        let features = named.map(|(i, f)| Entry {
            found: Found::Feature(FeatureId(i as u16)),
            order: 1 + f.rank,
            name: Text::new(&f.name),
            aliases: f.aliases.iter().map(|a| Text::new(a)).collect(),
            summary: String::new(),
        });
        let mut entries: Vec<_> = places.chain(disputes).chain(features).collect();
        entries.sort_by(|a, b| a.name.spaced.cmp(&b.name.spaced));
        Self { entries }
    }

    pub fn find(&self, query: &str, limit: usize) -> Vec<Found> {
        let query = Text::new(query);
        if query.joined.is_empty() {
            return vec![];
        }
        let ranked = self.entries.iter().filter_map(|e| Some((key(e, rank(e, &query)?), e.found)));
        let mut ranked: Vec<_> = ranked.collect();
        ranked.sort_by_key(|(rank, _)| *rank);
        ranked.into_iter().take(limit).map(|(_, found)| found).collect()
    }
}

/// What to sort a match by. This is a political map, so a feature comes after every country and
/// dispute that matches about as well.
fn key(e: &Entry, rank: u8) -> (u8, bool, u8, u8) {
    let is_feature = matches!(e.found, Found::Feature(_));
    let about = match rank {
        0 => 0,
        1 if !is_feature => 0,
        1..=4 => 1,
        5 => 2,
        _ => 3,
    };
    (about, is_feature, rank, e.order)
}

/// How well an entry matches. Lower is better.
fn rank(e: &Entry, query: &Text) -> Option<u8> {
    let (spaced, joined) = (query.spaced.as_str(), query.joined.as_str());
    let word_starts = |s: &str| s.split(' ').any(|word| word.starts_with(spaced));
    let any_alias = |matches: &dyn Fn(&Text) -> bool| e.aliases.iter().any(matches);
    let within = |t: &Text| t.joined.contains(joined);
    if e.name.spaced == spaced {
        Some(0)
    } else if any_alias(&|a| a.spaced == spaced) {
        Some(1)
    } else if e.name.spaced.starts_with(spaced) {
        Some(2)
    } else if word_starts(&e.name.spaced) {
        Some(3)
    } else if any_alias(&|a| a.spaced.starts_with(spaced) || word_starts(&a.spaced)) {
        Some(4)
    } else if within(&e.name) || any_alias(&within) {
        Some(5)
    } else if joined.len() > 3 && word_starts(&e.summary) {
        Some(6)
    } else {
        None
    }
}

fn normalise(s: &str) -> String {
    let mut out = String::new();
    for c in s.nfkd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase) {
        match c {
            'ı' => out.push('i'),
            'ø' => out.push('o'),
            'ł' => out.push('l'),
            'đ' | 'ð' => out.push('d'),
            'æ' => out.push_str("ae"),
            'ß' => out.push_str("ss"),
            c if c.is_alphanumeric() => out.push(c),
            c if c.is_whitespace() || c == '-' => out.push(' '),
            _ => {}
        }
    }
    let mut words: Vec<&str> = out.split_whitespace().collect();
    // At the end, "st" may be the start of a longer word.
    let last = words.len().saturating_sub(1);
    words[..last].iter_mut().filter(|w| **w == "st").for_each(|w| *w = "saint");
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{place, tiny_world};

    fn world() -> World {
        let mut w = tiny_world();
        for (name, capital, aliases) in [
            ("Côte d'Ivoire", "Yamoussoukro", vec!["Ivory Coast"]),
            ("Türkiye", "Ankara", vec!["Turkey"]),
            ("Ukraine", "Kyiv", vec!["Kiev"]),
            ("Nigeria", "Abuja", vec![]),
            ("Niger", "Niamey", vec![]),
            ("São Tomé and Príncipe", "São Tomé", vec![]),
        ] {
            let mut p = place(w.places.len() as u16, name, w.places[0].shape.clone());
            p.facts.capital = Some(capital.into());
            p.aliases = aliases.into_iter().map(String::from).collect();
            w.places.push(p);
        }
        w
    }

    fn names(query: &str) -> Vec<String> {
        let w = world();
        let found = SearchIndex::new(&w).find(query, 5);
        found
            .iter()
            .map(|f| match f {
                Found::Place(id) => w.places[id.index()].name.clone(),
                Found::Dispute(id) => w.disputes[id.index()].name.clone(),
                Found::Feature(id) => w.features[id.index()].name.clone(),
            })
            .collect()
    }

    #[test]
    fn accents_punctuation_and_old_names_do_not_matter() {
        for (query, expected) in [
            ("cote divoire", "Côte d'Ivoire"),
            ("Côte d’Ivoire", "Côte d'Ivoire"),
            ("ivory", "Côte d'Ivoire"),
            ("Turkey", "Türkiye"),
            ("turkiye", "Türkiye"),
            ("Kiev", "Ukraine"),
            ("kyiv", "Ukraine"),
            ("sao tome", "São Tomé and Príncipe"),
            ("principe", "São Tomé and Príncipe"),
        ] {
            assert_eq!(names(query).first().map(String::as_str), Some(expected), "{query}");
        }
    }

    #[test]
    fn exact_name_ranks_above_longer_one() {
        assert_eq!(names("niger")[..2], ["Niger", "Nigeria"]);
    }

    #[test]
    fn finds_disputes() {
        assert_eq!(names("greyz"), ["Greyzone"]);
    }

    #[test]
    fn finds_features_after_countries() {
        assert_eq!(names("mount h"), ["Mount High"]);
        assert_eq!(names("dovha"), ["Long River"]);
        let mut w = world();
        let mut river = w.features[2].clone();
        (river.name, river.rank) = ("Niger".into(), 1);
        w.features[0].name = "Niger Lake".into();
        w.features[0].rank = 0;
        w.features.push(river);
        let found = SearchIndex::new(&w).find("niger", 5);
        let [Found::Place(country), Found::Feature(river), Found::Place(_), Found::Feature(lake)] =
            found[..]
        else {
            panic!("{found:?}")
        };
        assert_eq!(w.places[country.index()].name, "Niger");
        assert_eq!((river.0, lake.0), (4, 0));
    }

    #[test]
    fn a_country_comes_before_a_feature_unless_that_has_the_very_name() {
        let mut w = world();
        w.features[0].name = "Splitland Strait".into();
        w.features[2].name = "Land".into();
        w.places[3].name = "North Splitland".into();
        let first = |w: &World, query| SearchIndex::new(w).find(query, 1)[0];
        assert_eq!(first(&w, "splitl"), Found::Place(PlaceId(3)));
        w.places[3].name = "North Land".into();
        assert_eq!(first(&w, "land"), Found::Feature(FeatureId(2)));
        w.features[2].name = "Land River".into();
        w.features[2].aliases = vec!["Land".into()];
        assert_eq!(first(&w, "land"), Found::Place(PlaceId(3)));
    }

    #[test]
    fn features_without_a_name_are_not_found() {
        let w = tiny_world();
        let all = SearchIndex::new(&w).entries.len();
        assert_eq!(all, w.places.len() + w.disputes.len() + 3);
    }

    #[test]
    fn blank_finds_nothing() {
        assert!(names("").is_empty() && names("  ").is_empty() && names("'").is_empty());
    }

    #[test]
    fn respects_limit() {
        let w = world();
        assert_eq!(SearchIndex::new(&w).find("land", 2).len(), 2);
    }

    #[test]
    fn short_forms_and_spacing_do_not_matter() {
        let mut w = world();
        for (name, aliases) in
            [("Saint Lucia", vec![]), ("United Kingdom", vec!["UK"]), ("Stanland", vec![])]
        {
            let mut p = place(w.places.len() as u16, name, w.places[0].shape.clone());
            p.aliases = aliases.into_iter().map(String::from).collect();
            w.places.push(p);
        }
        w.disputes[0].summary = "Also called the Liancourt Rocks.".into();
        let first = |query: &str| match SearchIndex::new(&w).find(query, 1)[..] {
            [Found::Place(id)] => w.places[id.index()].name.clone(),
            [Found::Dispute(id)] => w.disputes[id.index()].name.clone(),
            _ => "nothing".into(),
        };
        for (query, expected) in [
            ("st lucia", "Saint Lucia"),
            ("St. Lucia", "Saint Lucia"),
            ("st", "Stanland"),
            ("uk", "United Kingdom"),
            ("ukr", "Ukraine"),
            ("cote d ivoire", "Côte d'Ivoire"),
            ("liancourt", "Greyzone"),
        ] {
            assert_eq!(first(query), expected, "{query}");
        }
    }
}
