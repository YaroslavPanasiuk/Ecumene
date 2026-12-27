//! What states of earlier years were, in the first two sentences of their articles in the English Wikipedia.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::http;

/// By the title of the article.
pub type Texts = BTreeMap<String, Text>;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Text {
    pub text: String,
    /// Of the article, when it was read.
    pub revision: u64,
    /// Whether somebody changed the text by hand.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub edited: bool,
}

/// How many articles one request may ask for.
const BATCH: usize = 20;
const PAUSE: Duration = Duration::from_secs(5);
const SENTENCES: usize = 2;

/// Adds the articles that `texts` lacks, and saves after every request.
fn complete(
    articles: &[String],
    texts: &mut Texts,
    mut ask: impl FnMut(&[String]) -> Result<Vec<u8>>,
    mut save: impl FnMut(&Texts) -> Result<()>,
) -> Result<()> {
    let lacking: Vec<String> =
        articles.iter().filter(|a| !texts.contains_key(*a)).cloned().collect();
    for titles in lacking.chunks(BATCH) {
        texts.extend(parse(&ask(titles)?, titles)?);
        save(texts)?;
        println!("{} articles", texts.len());
    }
    Ok(())
}

/// Asks Wikipedia for the introductions, slowly.
fn ask(titles: &[String]) -> Result<Vec<u8>> {
    let titles = titles.join("|");
    let json = http::send(|| {
        http::agent().post("https://en.wikipedia.org/w/api.php").send_form([
            ("action", "query"),
            ("prop", "extracts|revisions"),
            ("exintro", "1"),
            ("explaintext", "1"),
            ("exlimit", "20"),
            ("rvprop", "ids"),
            ("redirects", "1"),
            ("format", "json"),
            ("titles", &titles),
        ])
    })
    .context("asking Wikipedia; what came before is kept, so run this again later")?;
    std::thread::sleep(PAUSE);
    Ok(json)
}

/// Fetches the descriptions that `data/descriptions.toml` lacks. All others stay as they are.
pub fn fetch() -> Result<()> {
    let file = crate::repo().join("data/descriptions.toml");
    let mut texts: Texts = crate::read_toml(&file)?;
    complete(&crate::history::articles()?, &mut texts, ask, |texts| save(texts, &file))
}

const HEADER: &str = "\
# What states of earlier years were: the first two sentences of their articles in the English Wikipedia,
# CC BY-SA 4.0, by the title of the article. `atlas-build descriptions` adds what is missing.
# Mark a text changed by hand with `edited = true`.

";

fn save(texts: &Texts, file: &Path) -> Result<()> {
    std::fs::write(file, format!("{HEADER}{}", toml::to_string(texts)?))
        .with_context(|| file.display().to_string())
}

#[derive(Deserialize)]
struct Answer {
    query: Query,
}

#[derive(Deserialize)]
struct Query {
    #[serde(default)]
    normalized: Vec<Renamed>,
    #[serde(default)]
    redirects: Vec<Renamed>,
    #[serde(default)]
    pages: HashMap<String, Page>,
}

#[derive(Deserialize)]
struct Renamed {
    from: String,
    to: String,
}

#[derive(Deserialize, Clone)]
pub struct Page {
    title: String,
    #[serde(default)]
    extract: String,
    #[serde(default)]
    revisions: Vec<Revision>,
}

#[derive(Deserialize, Clone)]
struct Revision {
    revid: u64,
    /// The source, if it was asked for.
    #[serde(default)]
    slots: Slots,
}

#[derive(Deserialize, Clone, Default)]
struct Slots {
    #[serde(default)]
    main: Slot,
}

#[derive(Deserialize, Clone, Default)]
struct Slot {
    #[serde(rename = "*", default)]
    text: String,
}

impl Page {
    /// Its revision and the source of that. Pages that exist have one.
    pub fn source(&self) -> (u64, &str) {
        self.revisions.first().map_or((0, ""), |r| (r.revid, &r.slots.main.text))
    }
}

/// The pages of an answer by the titles that were asked for, without those that do not exist.
pub fn pages(json: &[u8], asked: &[String]) -> Result<HashMap<String, Page>> {
    let query = serde_json::from_slice::<Answer>(json).context("reading Wikipedia's answer")?.query;
    let follow = |title: &str, renamed: &[Renamed]| {
        renamed.iter().find(|r| r.from == title).map_or(title.to_string(), |r| r.to.clone())
    };
    let page = |title: &String| {
        let found = follow(&follow(title, &query.normalized), &query.redirects);
        let page = query.pages.values().find(|p| p.title == found && !p.revisions.is_empty())?;
        Some((title.clone(), page.clone()))
    };
    Ok(asked.iter().filter_map(page).collect())
}

/// Reads an answer to a request for some titles.
fn parse(json: &[u8], asked: &[String]) -> Result<Texts> {
    let pages = pages(json, asked)?;
    let mut texts = Texts::new();
    let mut missing = Vec::new();
    for title in asked {
        let Some(page) = pages.get(title).filter(|p| !p.extract.is_empty()) else {
            missing.push(title.as_str());
            continue;
        };
        let text = first_sentences(&tidy(&page.extract), SENTENCES).to_string();
        texts.insert(title.clone(), Text { text, revision: page.source().0, edited: false });
    }
    ensure!(missing.is_empty(), "Wikipedia has no article for: {}", missing.join(", "));
    Ok(texts)
}

/// Removes what is left where the extract omitted something, such as "( )", and line breaks.
fn tidy(text: &str) -> String {
    let mut text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    loop {
        let before = text.len();
        for (from, to) in [
            ("( ", "("),
            ("(;", "("),
            ("(,", "("),
            (" )", ")"),
            (";)", ")"),
            (",)", ")"),
            (" ()", ""),
            ("()", ""),
            (" ,", ","),
            (" ;", ";"),
            (";;", ";"),
            (",;", ";"),
            ("  ", " "),
        ] {
            text = text.replace(from, to);
        }
        if text.len() == before {
            return text;
        }
    }
}

const ABBREVIATIONS: [&str; 21] = [
    "c", "ca", "r", "fl", "lit", "d", "b", "St", "Mt", "Dr", "No", "vs", "Jr", "Sr", "approx",
    "e.g", "i.e", "cf", "pl", "sing", "U.S",
];

/// Sentences end at a full stop outside brackets that is not part of an abbreviation or an initial.
fn first_sentences(text: &str, count: usize) -> &str {
    let (mut depth, mut found) = (0i32, 0);
    for (i, c) in text.char_indices() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            '.' | '!' | '?' if depth <= 0 => {
                let rest = text[i + 1..].trim_start_matches(['"', '”', '\'']);
                let word = text[..i].rsplit([' ', '(', '"']).next().unwrap_or_default();
                // Rulers have such numbers, and initials rarely are one of them.
                let letter = word.len() == 1 && word.starts_with(char::is_alphabetic);
                let initial = letter && !["I", "V", "X"].contains(&word);
                let short = c == '.' && (initial || ABBREVIATIONS.contains(&word));
                if short || !(rest.is_empty() || rest.starts_with(' ')) {
                    continue;
                }
                found += 1;
                if found == count {
                    return &text[..text.len() - rest.len()];
                }
            }
            _ => {}
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANSWER: &str = r#"{"query": {
        "normalized": [{"from": "old_land", "to": "Old land"}],
        "redirects": [{"from": "Old land", "to": "Oldland"}],
        "pages": {
            "7": {"title": "Oldland", "extract": "Oldland ( ) was a land. It was old. It fell.",
                  "revisions": [{"revid": 12, "parentid": 11}]},
            "8": {"title": "Newland", "extract": "Newland is a land.", "revisions": [{"revid": 13}]}
        }}}"#;

    fn titles(titles: &[&str]) -> Vec<String> {
        titles.iter().map(|t| t.to_string()).collect()
    }

    fn text(text: &str, revision: u64) -> Text {
        Text { text: text.into(), revision, edited: false }
    }

    #[test]
    fn redirects_lead_back_to_the_asked_title() {
        let texts = parse(ANSWER.as_bytes(), &titles(&["old_land", "Newland"])).unwrap();
        assert_eq!(texts["old_land"], text("Oldland was a land. It was old.", 12));
        assert_eq!(texts["Newland"], text("Newland is a land.", 13));
        assert_eq!(texts.len(), 2);
    }

    #[test]
    fn a_missing_article_is_named_in_the_error() {
        let error = parse(ANSWER.as_bytes(), &titles(&["Newland", "Noland"])).unwrap_err();
        assert!(error.to_string().contains("Noland") && !error.to_string().contains("Newland"));
        let gone = r#"{"query": {"pages": {"-1": {"title": "Noland", "missing": ""}}}}"#;
        assert!(parse(gone.as_bytes(), &titles(&["Noland"])).is_err());
    }

    #[test]
    fn empty_brackets_go() {
        assert_eq!(tidy("Rome ( ) was  big.\nVery big."), "Rome was big. Very big.");
        assert_eq!(tidy("Rome (; Latin: Roma) was (, ) big ()."), "Rome (Latin: Roma) was big.");
        assert_eq!(tidy("Rome (753 BC) was."), "Rome (753 BC) was.");
    }

    #[test]
    fn sentences_do_not_end_at_abbreviations() {
        let two = |text| first_sentences(text, 2);
        assert_eq!(two("It rose c. 900. It fell. Then."), "It rose c. 900. It fell.");
        assert_eq!(
            two("King A. Bee (r. 1. One) won. He died. X."),
            "King A. Bee (r. 1. One) won. He died."
        );
        assert_eq!(
            two("It lay in St. Lucia. It was 1.5 km long. X."),
            "It lay in St. Lucia. It was 1.5 km long."
        );
        assert_eq!(two("Only one."), "Only one.");
        assert_eq!(two("It was (\"Old\"). It fell. X."), "It was (\"Old\"). It fell.");
        assert_eq!(
            two("It followed the first U.S. occupation. It fell. X."),
            "It followed the first U.S. occupation. It fell."
        );
    }

    #[test]
    fn edited_texts_are_kept() {
        let mine = Text { edited: true, ..text("Mine.", 1) };
        let mut texts = Texts::from([("Mineland".to_string(), mine.clone())]);
        let (mut asked, mut saved) = (Vec::new(), 0);
        complete(
            &titles(&["Mineland", "Newland", "old_land"]),
            &mut texts,
            |titles| {
                asked.push(titles.to_vec());
                Ok(ANSWER.into())
            },
            |_| {
                saved += 1;
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(asked, [titles(&["Newland", "old_land"])]);
        assert_eq!((&texts["Mineland"], texts.len(), saved), (&mine, 3, 1));
    }

    #[test]
    fn what_was_read_before_a_refusal_is_saved() {
        let articles: Vec<String> = (0..25).map(|i| format!("Land {i}")).collect();
        let mut kept = 0;
        let answer = |titles: &[String]| {
            ensure!(titles.len() == BATCH, "refused");
            let page = |t: &String| serde_json::json!({"title": t, "extract": "A land.", "revisions": [{"revid": 1}]});
            let pages: BTreeMap<&String, _> = titles.iter().map(|t| (t, page(t))).collect();
            Ok(serde_json::json!({"query": {"pages": pages}}).to_string().into_bytes())
        };
        let done = complete(&articles, &mut Texts::new(), answer, |t| {
            kept = t.len();
            Ok(())
        });
        assert!(done.is_err());
        assert_eq!(kept, BATCH);
    }
}
