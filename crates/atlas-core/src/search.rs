//! Accent-insensitive search over places and disputes.

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::model::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    Place(PlaceId),
    Dispute(DisputeId),
}

struct Entry {
    found: Found,
    name: String,
    aliases: Vec<String>,
}

pub struct SearchIndex {
    // In alphabetical order, so that a stable sort by rank keeps ties alphabetical.
    entries: Vec<Entry>,
}

impl SearchIndex {
    pub fn new(w: &World) -> Self {
        let places = w.places.iter().map(|p| Entry {
            found: Found::Place(p.id),
            name: normalise(&p.name),
            aliases: p
                .aliases
                .iter()
                .chain(&p.facts.official_name)
                .chain(&p.facts.capital)
                .map(|a| normalise(a))
                .collect(),
        });
        let disputes = w.disputes.iter().map(|d| Entry {
            found: Found::Dispute(d.id),
            name: normalise(&d.name),
            aliases: vec![],
        });
        let mut entries: Vec<_> = places.chain(disputes).collect();
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Self { entries }
    }

    pub fn find(&self, query: &str, limit: usize) -> Vec<Found> {
        let query = normalise(query);
        if query.is_empty() {
            return vec![];
        }
        let mut ranked: Vec<_> =
            self.entries.iter().filter_map(|e| Some((rank(e, &query)?, e.found))).collect();
        ranked.sort_by_key(|(rank, _)| *rank);
        ranked.into_iter().take(limit).map(|(_, found)| found).collect()
    }
}

fn rank(e: &Entry, query: &str) -> Option<u8> {
    let word_prefix = |s: &str| s.split(' ').any(|word| word.starts_with(query));
    if e.name == query {
        Some(0)
    } else if e.name.starts_with(query) {
        Some(1)
    } else if word_prefix(&e.name) {
        Some(2)
    } else if e.aliases.iter().any(|a| a.starts_with(query) || word_prefix(a)) {
        Some(3)
    } else if e.name.contains(query) || e.aliases.iter().any(|a| a.contains(query)) {
        Some(4)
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
    out.split_whitespace().collect::<Vec<_>>().join(" ")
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
    fn blank_finds_nothing() {
        assert!(names("").is_empty() && names("  ").is_empty() && names("'").is_empty());
    }

    #[test]
    fn respects_limit() {
        let w = world();
        assert_eq!(SearchIndex::new(&w).find("land", 2).len(), 2);
    }
}
