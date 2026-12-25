//! Reads who holds which town from Wikipedia's conflict map modules. They are Lua programs, but are
//! only ever read as text, never run.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use geo::{Contains, Distance, Euclidean, MultiPolygon, Point};
use serde::Deserialize;

use crate::{http, repo};

#[derive(Clone, Debug, PartialEq)]
pub struct RawMark {
    pub lat: f64,
    pub lon: f64,
    pub mark: String,
    pub label: String,
    pub size: f64,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct ConflictConfig {
    pub key: String,
    pub name: String,
    /// Wikipedia module names. Earlier ones win where two mark the same town.
    pub modules: Vec<String>,
    pub active: bool,
    /// Keys of the places it is fought over.
    pub places: Vec<String>,
    pub parties: Vec<PartyConfig>,
    pub markers: BTreeMap<String, MarkerUse>,
    /// How far from a town its holder is assumed to hold land.
    #[serde(default = "default_distance")]
    pub max_distance_km: f64,
}

fn default_distance() -> f64 {
    60.0
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct PartyConfig {
    pub name: String,
    #[serde(default)]
    pub government: bool,
    #[serde(default)]
    pub red_shade: u8,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(from = "String")]
pub enum MarkerUse {
    Party(String),
    Contested,
    Ignore,
}

impl From<String> for MarkerUse {
    fn from(text: String) -> Self {
        match text.as_str() {
            "contested" => Self::Contested,
            "ignore" => Self::Ignore,
            _ => Self::Party(text),
        }
    }
}

#[derive(Debug)]
pub struct Resolved {
    /// Each town with the index of the party holding it, or `None` if contested.
    pub towns: Vec<(RawMark, Option<u8>)>,
    /// How many markers for towns were understood.
    pub known: usize,
    pub unknown: BTreeMap<String, usize>,
    pub outside: usize,
}

/// Symbols for things other than towns. Bases, peaks and wells say little about the land around them,
/// and arcs show from which side a town is under pressure.
const NOT_TOWNS: [&str; 15] = [
    "fighter jet",
    "helicopter",
    "abm",
    "map peak",
    "map arc",
    "mountain pass",
    "anchor pictogram",
    "bsicon",
    "icon nuclearpowerplant",
    "gota",
    "3x3dot",
    "4x4dot",
    "arch dam",
    "situation in",
    "3 fold rotation axis",
];
/// Two-coloured symbols: towns that are fought over or held by several sides.
const CONTESTED: [&str; 2] = ["80x80", "map ctl2"];
/// Marks closer than this, in degrees, are for the same town.
const SAME_TOWN: f64 = 0.003;
/// Outlines are simplified, so ports may lie a little outside them, in degrees.
const SHORE: f64 = 0.1;

pub fn resolve(
    marks: Vec<RawMark>,
    c: &ConflictConfig,
    area: &MultiPolygon<f64>,
    others: &[&MultiPolygon<f64>],
) -> Result<Resolved> {
    let mut uses: BTreeMap<String, Option<Option<u8>>> = BTreeMap::new();
    for (marker, usage) in &c.markers {
        let meaning = match usage {
            MarkerUse::Ignore => None,
            MarkerUse::Contested => Some(None),
            MarkerUse::Party(name) => {
                let party = c.parties.iter().position(|p| p.name == *name);
                let party =
                    party.with_context(|| format!("{}: {marker} is for unknown {name}", c.key))?;
                Some(Some(party as u8))
            }
        };
        uses.insert(normalised(marker), meaning);
    }
    let mut out = Resolved { towns: vec![], known: 0, unknown: BTreeMap::new(), outside: 0 };
    for mark in marks {
        let name = normalised(&mark.mark);
        let known = uses.get(&name).copied();
        if known == Some(None) || (known.is_none() && is_not_town(&name, &mark.mark)) {
            continue;
        }
        let point = Point::new(mark.lon, mark.lat);
        let over_border = || others.iter().any(|o| o.contains(&point));
        if !area.contains(&point) && (Euclidean.distance(area, &point) > SHORE || over_border()) {
            out.outside += 1;
            continue;
        }
        let party = match known.flatten() {
            Some(party) => party,
            None if CONTESTED.iter().any(|p| name.starts_with(p)) => None,
            None => {
                *out.unknown.entry(mark.mark).or_default() += 1;
                continue;
            }
        };
        out.known += 1;
        let same = |t: &&mut (RawMark, Option<u8>)| {
            (t.0.lat - mark.lat).abs() < SAME_TOWN && (t.0.lon - mark.lon).abs() < SAME_TOWN
        };
        match out.towns.iter_mut().find(same) {
            Some(town) if party.is_none() => town.1 = None,
            Some(_) => {}
            None => out.towns.push((mark, party)),
        }
    }
    Ok(out)
}

fn is_not_town(normalised: &str, mark: &str) -> bool {
    // The Ukrainian modules call their arcs mk.rNE, mk.uSW and so on.
    let arc = mark.strip_prefix("mk.").is_some_and(|m| {
        m.len() == 3 && m.starts_with(['r', 'u']) && m[1..].bytes().all(|b| b.is_ascii_uppercase())
    });
    let roads = normalised.contains("roadmap") || normalised.contains("overlay");
    arc || roads || NOT_TOWNS.iter().any(|p| normalised.starts_with(p))
}

/// File names treat spaces and underscores alike, and authors mix capitals.
fn normalised(marker: &str) -> String {
    let name = marker.trim();
    let name = [".svg", ".png", ".gif"].iter().find_map(|e| name.strip_suffix(e)).unwrap_or(name);
    let name = name.to_lowercase().replace(['_', '-'], " ");
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A module's text and when it was last edited.
#[derive(Clone, Debug, PartialEq)]
pub struct Module {
    pub text: String,
    pub edited: i64,
}

/// Fetches modules by name, all in one request.
pub fn fetch(names: &[String], cache: &Path) -> Result<HashMap<String, Module>> {
    let titles = names.iter().map(|n| format!("Module:{n}")).collect::<Vec<_>>().join("|");
    let json = http::daily(&format!("modules {titles}"), cache, || {
        http::send(|| {
            http::agent().post("https://en.wikipedia.org/w/api.php").send_form([
                ("action", "query"),
                ("format", "json"),
                ("formatversion", "2"),
                ("prop", "revisions"),
                ("rvprop", "timestamp|content"),
                ("rvslots", "main"),
                ("titles", titles.as_str()),
            ])
        })
        .context("asking Wikipedia for conflict maps")
    })?;
    // One that is gone gives a conflict without towns, which the checks then catch.
    parse_answer(&json)
}

fn parse_answer(json: &[u8]) -> Result<HashMap<String, Module>> {
    let answer: serde_json::Value =
        serde_json::from_slice(json).context("reading Wikipedia's answer")?;
    let pages = answer["query"]["pages"].as_array().context("Wikipedia's answer has no pages")?;
    let module = |page: &serde_json::Value| {
        let revision = &page["revisions"][0];
        let name = page["title"].as_str()?.strip_prefix("Module:")?.to_string();
        let text = revision["slots"]["main"]["content"].as_str()?.to_string();
        let edited = unix_time(revision["timestamp"].as_str()?)?;
        Some((name, Module { text, edited }))
    };
    Ok(pages.iter().filter_map(module).collect())
}

/// "2026-12-04T05:17:31Z" in Unix seconds.
fn unix_time(text: &str) -> Option<i64> {
    let mut parts =
        text.trim_end_matches('Z').split(['-', 'T', ':']).map(|p| p.parse::<i64>().ok());
    let mut part = || parts.next().flatten();
    let (year, month, day) = (part()?, part()?, part()?);
    let (hour, minute, second) = (part()?, part()?, part()?);
    // Counts from March, so that the leap day comes last.
    let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + day - 1 - 719_468;
    Some(days * 86_400 + hour * 3600 + minute * 60 + second)
}

/// Every conflict in the repository.
pub fn configs() -> Result<Vec<ConflictConfig>> {
    let mut files: Vec<_> = std::fs::read_dir(repo().join("data/conflicts"))?
        .map(|entry| Ok(entry?.path()))
        .collect::<Result<_>>()?;
    files.sort();
    let read = |file: &PathBuf| {
        let text = std::fs::read_to_string(file)?;
        toml::from_str(&text).with_context(|| file.display().to_string())
    };
    files.iter().filter(|f| f.extension().is_some_and(|e| e == "toml")).map(read).collect()
}

/// Finds every table that has a latitude, a longitude and a mark.
pub fn parse_marks(lua: &str) -> Vec<RawMark> {
    let mut marks = Vec::new();
    // The tables that are open, innermost last.
    let mut open: Vec<BTreeMap<String, String>> = Vec::new();
    let mut tokens = Tokens { rest: lua }.peekable();
    while let Some(token) = tokens.next() {
        match token {
            Token::Symbol('{') => open.push(BTreeMap::new()),
            Token::Symbol('}') => marks.extend(open.pop().and_then(|t| to_mark(&t))),
            Token::Word(key) if tokens.next_if_eq(&Token::Symbol('=')).is_some() => {
                if let Some(Token::Word(value) | Token::Text(value)) =
                    tokens.next_if(|t| !matches!(t, Token::Symbol(_)))
                    && let Some(table) = open.last_mut()
                {
                    table.insert(key.into(), value.into());
                }
            }
            _ => {}
        }
    }
    marks
}

fn to_mark(table: &BTreeMap<String, String>) -> Option<RawMark> {
    let number = |key: &str| table.get(key)?.trim().parse::<f64>().ok().filter(|n| n.is_finite());
    let (lat, lon) = (number("lat")?, number("long")?);
    (lat.abs() <= 90.0 && lon.abs() <= 180.0).then_some(())?;
    Some(RawMark {
        lat,
        lon,
        mark: table.get("mark")?.clone(),
        label: table.get("label").map(|l| without_links(l)).unwrap_or_default(),
        size: number("marksize").unwrap_or(0.0),
    })
}

/// "[[Target|Label]]" becomes "Label".
fn without_links(text: &str) -> String {
    let text = text.replace("[[", "").replace("]]", "");
    text.rsplit('|').next().unwrap_or_default().trim().to_string()
}

#[derive(Debug, PartialEq)]
enum Token<'a> {
    /// A name, a dotted name or a number.
    Word(&'a str),
    /// The inside of a quoted string.
    Text(&'a str),
    Symbol(char),
}

struct Tokens<'a> {
    rest: &'a str,
}

impl<'a> Tokens<'a> {
    fn take(&mut self, length: usize) -> &'a str {
        let (taken, rest) = self.rest.split_at(length);
        self.rest = rest;
        taken
    }

    /// Takes everything up to and including `end`, or all that is left.
    fn take_past(&mut self, end: &str) -> &'a str {
        let found = self.rest.find(end);
        let inside = self.take(found.unwrap_or(self.rest.len()));
        self.take(if found.is_some() { end.len() } else { 0 });
        inside
    }

    /// Takes the inside of a string whose opening quote has been taken.
    fn quoted(&mut self, quote: char) -> &'a str {
        let mut escaped = false;
        let end = self.rest.find(|c| {
            let ends = !escaped && (c == quote || c == '\n');
            escaped = !escaped && c == '\\';
            ends
        });
        let inside = self.take(end.unwrap_or(self.rest.len()));
        if self.rest.starts_with(quote) {
            self.take(1);
        }
        inside
    }
}

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        loop {
            self.rest = self.rest.trim_start();
            if self.rest.starts_with("--[[") {
                self.take_past("]]");
            } else if self.rest.starts_with("--") {
                self.take_past("\n");
            } else {
                break;
            }
        }
        if self.rest.starts_with("[[") {
            self.take(2);
            return Some(Token::Text(self.take_past("]]")));
        }
        let first = self.rest.chars().next()?;
        if first == '"' || first == '\'' {
            self.take(1);
            return Some(Token::Text(self.quoted(first)));
        }
        let in_word = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
        let sign = usize::from(first == '-');
        let word = self.rest[sign.min(first.len_utf8())..]
            .find(|c| !in_word(c))
            .map_or(self.rest.len(), |end| end + sign);
        if word > sign {
            return Some(Token::Word(self.take(word)));
        }
        self.take(first.len_utf8());
        Some(Token::Symbol(first))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::{LineString, Polygon};

    /// Real lines from the modules, one or two for each way of writing them.
    const UKRAINE: &str = r##"
local marks = {
	{ lat = "48.536", long = "37.831", mark = mk.rEE, marksize = 5 },
	{ lat = "48.241", long = "36.992", mark = mk.con, marksize = 5--[[1,633]], position = lp.l, label = "[[Udachne]]", label_size = 50, link = "Territorial control#Udachne" },
	--{ lat = "47.200", long = "33.134", mark = mk.con, marksize = 6, label = "[[Bilohirka, Kherson Oblast|Bilohirka]]", label_size = 0 },
	{ lat = "49.444", long = "32.059", mark = mk.ukr, marksize = 20, label = "[[Cherkasy]]" },
	{ lat = "47.097", long = "37.543", mark = mk.rus, marksize = 24, label = "[[Mariupol]]" },
	--[[ { lat = "1", long = "1", mark = mk.rus },
	{ lat = "2", long = "2", mark = mk.rus }, ]]
}
TableTools = require('Module:TableTools')
TableTools.extend(m.marks, marks)
return m"##;
    const YEMEN: &str = r#"{ lat = "14.679", long = "45.6", mark = "Map-peak-lime.svg", marksize = "9", label = "[[Aqabat Al-Qanza' Mount]]", label_size = "0" },"#;
    const SYRIA: &str = r#"{lat= 35.721, long= -36.218, mark= "Map-dot-grey-68a.svg", marksize=4, label= "[[Tal Malik (Heights 1146)]]", label_size=0},"#;
    const LIBYA: &str = r#"{ lat = "24.966", long = "10.184", mark = "Dot_green_ff4.svg", marksize = "10", label = "[[Ghat, Libya|Ghat]]", link = "Ghat,_Libya" },"#;

    fn names(marks: &[RawMark]) -> Vec<(&str, &str)> {
        marks.iter().map(|m| (m.label.as_str(), m.mark.as_str())).collect()
    }

    #[test]
    fn reads_every_way_of_writing_marks() {
        let marks = parse_marks(UKRAINE);
        let expected =
            [("", "mk.rEE"), ("Udachne", "mk.con"), ("Cherkasy", "mk.ukr"), ("Mariupol", "mk.rus")];
        assert_eq!(names(&marks), expected);
        assert_eq!((marks[1].lat, marks[1].lon, marks[1].size), (48.241, 36.992, 5.0));
        let yemen = &parse_marks(YEMEN)[0];
        assert_eq!(
            (yemen.lon, yemen.size, yemen.label.as_str()),
            (45.6, 9.0, "Aqabat Al-Qanza' Mount")
        );
        let syria = &parse_marks(SYRIA)[0];
        assert_eq!((syria.lat, syria.lon, syria.size), (35.721, -36.218, 4.0));
        assert_eq!(names(&parse_marks(LIBYA)), [("Ghat", "Dot_green_ff4.svg")]);
    }

    #[test]
    fn broken_text_gives_what_can_be_read() {
        for text in [
            "",
            "return",
            "{ lat = ",
            "{ lat = \"1\", long = \"2",
            "--[[ never closed",
            "}}}}",
            "{{{{",
            "'\\",
        ] {
            assert_eq!(parse_marks(text), [], "{text:?}");
        }
        for end in 0..UKRAINE.len() {
            parse_marks(UKRAINE.get(..end).unwrap_or_default());
        }
        let missing_mark =
            r#"{ lat = "1", long = "2" }, { lat = "north", long = "2", mark = "x" }"#;
        assert_eq!(parse_marks(missing_mark), []);
    }

    fn config(markers: &str) -> ConflictConfig {
        toml::from_str(&format!(
            r#"
            key = "test"
            name = "Test war"
            modules = ["Test"]
            active = true
            places = ["AAA"]
            [[parties]]
            name = "Government"
            government = true
            [[parties]]
            name = "Rebels"
            [markers]
            {markers}
            "#
        ))
        .unwrap()
    }

    fn area() -> MultiPolygon<f64> {
        let ring = vec![(0.0, 0.0), (50.0, 0.0), (50.0, 50.0), (0.0, 50.0), (0.0, 0.0)];
        MultiPolygon(vec![Polygon::new(LineString::from(ring), vec![])])
    }

    fn mark(mark: &str, lat: f64, lon: f64) -> RawMark {
        RawMark { lat, lon, mark: mark.into(), label: String::new(), size: 5.0 }
    }

    #[test]
    fn markers_become_parties() {
        let c = config(
            "\"Location dot red\" = \"Government\"\n\"Dot green ff4\" = \"Rebels\"\n\"Location dot black\" = \"ignore\"\n\"Location dot white\" = \"contested\"",
        );
        let marks = vec![
            mark("Location dot red.svg", 1.0, 1.0),
            mark("Dot_green_ff4.svg", 2.0, 1.0),
            mark(" location_dot red.svg", 3.0, 1.0),
            mark("Location dot black.svg", 4.0, 1.0),
            mark("Location dot white.svg", 5.0, 1.0),
            mark("80x80-red-green-anim.gif", 6.0, 1.0),
        ];
        let r = resolve(marks, &c, &area(), &[]).unwrap();
        let parties: Vec<_> = r.towns.iter().map(|t| t.1).collect();
        assert_eq!(parties, [Some(0), Some(1), Some(0), None, None]);
        assert_eq!((r.known, r.outside, r.unknown.len()), (5, 0, 0));
    }

    #[test]
    fn unknown_markers_are_counted_and_not_guessed() {
        let marks =
            vec![mark("Location dot pink.svg", 1.0, 1.0), mark("Location dot pink.svg", 2.0, 1.0)];
        let r = resolve(marks, &config(""), &area(), &[]).unwrap();
        assert!(r.towns.is_empty());
        assert_eq!(r.unknown, BTreeMap::from([("Location dot pink.svg".to_string(), 2)]));
    }

    #[test]
    fn symbols_that_are_not_towns_are_ignored() {
        let marks = [
            "Fighter-jet-red-icon.svg",
            "Abm-red+icon.png",
            "Map-peak-lime.svg",
            "Mountain pass 12x12 n.svg",
            "anchor pictogram red.svg",
            "BSicon STR+r red.svg",
            "Icon_NuclearPowerPlant-grey.svg",
            "Helicopter-grey-icon.svg",
            "gota01.svg",
            "4x4dot-red.svg",
            "Mali Roadmap Transparency.png",
            "Israel road-network-overlay.png",
            "Syria location map road overlay.svg",
            "Map-arcSE-red.svg",
            "mk.rEE",
            "mk.uSW",
        ];
        let marks = marks.map(|m| mark(m, 1.0, 1.0)).to_vec();
        let r = resolve(marks, &config(""), &area(), &[]).unwrap();
        assert_eq!((r.towns.len(), r.known, r.unknown.len()), (0, 0, 0));
    }

    #[test]
    fn towns_outside_the_area_are_dropped_and_counted() {
        let c = config("\"Location dot red\" = \"Rebels\"");
        let dot = |lat, lon| mark("Location dot red.svg", lat, lon);
        // The last one is on the shore, which the outline follows only roughly.
        let r = resolve(vec![dot(10.0, 10.0), dot(80.0, 10.0), dot(20.0, 50.05)], &c, &area(), &[])
            .unwrap();
        assert_eq!((r.towns.len(), r.outside), (2, 1));
    }

    #[test]
    fn a_siege_ring_marks_its_town_as_contested() {
        let c = config("\"Location dot red\" = \"Rebels\"\n\"Map circle black\" = \"contested\"");
        let mut town = mark("Location dot red.svg", 10.0, 10.0);
        town.label = "Town".into();
        let r = resolve(vec![town, mark("Map-circle-black.svg", 10.001, 10.0)], &c, &area(), &[])
            .unwrap();
        assert_eq!(r.towns.len(), 1);
        assert_eq!((r.towns[0].0.label.as_str(), r.towns[0].1), ("Town", None));
    }

    #[test]
    fn a_marker_for_nobody_is_an_error() {
        let c = config("\"Location dot red\" = \"Rebls\"");
        assert!(resolve(vec![], &c, &area(), &[]).unwrap_err().to_string().contains("Rebls"));
    }

    #[test]
    fn reads_text_and_edit_date() {
        let json = r#"{"query":{"pages":[
            {"title":"Module:Some map","revisions":[{"timestamp":"2026-12-04T05:17:31Z","slots":{"main":{"content":"return {}"}}}]},
            {"title":"Module:Gone","missing":true}]}}"#;
        let found = parse_answer(json.as_bytes()).unwrap();
        let module = Module { text: "return {}".into(), edited: 1_796_361_451 };
        assert_eq!(found, HashMap::from([("Some map".to_string(), module)]));
        assert_eq!(unix_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(unix_time("2024-02-29T12:00:00Z"), Some(1_709_208_000));
        assert_eq!(unix_time("yesterday"), None);
    }

    #[test]
    fn every_config_is_sound() {
        let configs = configs().unwrap();
        assert_eq!(configs.len(), 11);
        for c in &configs {
            resolve(vec![], c, &area(), &[]).unwrap();
            assert!(c.parties.iter().any(|p| p.government), "{} has no government", c.key);
            assert!(c.parties.iter().all(|p| p.red_shade < 4), "{} has an unknown shade", c.key);
        }
    }

    #[test]
    #[ignore = "needs the network"]
    fn live_modules_are_understood() {
        let configs = configs().unwrap();
        let mut names: Vec<String> = configs.iter().flat_map(|c| c.modules.clone()).collect();
        names.sort();
        names.dedup();
        let modules = fetch(&names, crate::cache_dir()).unwrap();
        let places = crate::world::drafts().unwrap().places;
        for c in &configs {
            let here = places.iter().filter(|p| c.places.contains(&p.key));
            let area = MultiPolygon(here.flat_map(|p| p.geom.0.clone()).collect());
            let others = places.iter().filter(|p| !c.places.contains(&p.key));
            let others: Vec<_> = others.map(|p| &p.geom).collect();
            let marks = c.modules.iter().flat_map(|m| parse_marks(&modules[m].text)).collect();
            let r = resolve(marks, c, &area, &others).unwrap();
            let unknown: usize = r.unknown.values().sum();
            println!(
                "{}: {} towns, {} outside, unknown {:?}",
                c.key,
                r.towns.len(),
                r.outside,
                r.unknown
            );
            for (i, p) in c.parties.iter().enumerate() {
                let held = r.towns.iter().filter(|t| t.1 == Some(i as u8)).count();
                println!("    {held:5} {}", p.name);
            }
            println!("    {:5} contested", r.towns.iter().filter(|t| t.1.is_none()).count());
            assert!(r.towns.len() >= 20, "{} has too few towns", c.key);
            assert!(unknown * 20 < r.known + unknown, "{} has unknown markers", c.key);
        }
    }

    #[test]
    fn towns_just_over_a_land_border_are_dropped() {
        let c = config("\"Location dot red\" = \"Rebels\"");
        let near = mark("Location dot red.svg", 20.0, 50.05);
        let ring = vec![(50.0, 0.0), (90.0, 0.0), (90.0, 50.0), (50.0, 50.0), (50.0, 0.0)];
        let neighbour = MultiPolygon(vec![Polygon::new(LineString::from(ring), vec![])]);
        let r = resolve(vec![near], &c, &area(), &[&neighbour]).unwrap();
        assert_eq!((r.towns.len(), r.outside), (0, 1));
    }

    #[test]
    fn animated_two_colour_markers_are_contested() {
        let marks = parse_marks(
            r#"{ lat = "17.594", long = "35.183", mark = "80x80-red-green-anim.gif", marksize = "6", label = "[[Lemyethna Township|Lemyethna]]" },"#,
        );
        let r = resolve(marks, &config(""), &area(), &[]).unwrap();
        assert_eq!(r.towns.iter().map(|t| t.1).collect::<Vec<_>>(), [None]);
    }
}
