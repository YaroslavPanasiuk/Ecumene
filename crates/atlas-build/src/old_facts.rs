//! Capitals and flags of states of earlier years: the list checked by hand, and proposals for it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write;

use anyhow::{Context, Result, bail, ensure};
use atlas_core::history::{Era, State, YEARS, YEARS_WITH_CONTINENTS};
use atlas_core::project::{project, unproject};
use atlas_core::setup::Topic;
use serde::{Deserialize, Serialize};

use crate::descriptions::pages;
use crate::flags::{Flag, file_name};
use crate::http;
use crate::wikidata::{id, is_id, lon_lat};

/// `data/old_facts.toml`.
#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct List {
    #[serde(default, skip_serializing_if = "Complete::is_empty")]
    complete: Complete,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    capital: Vec<Capital>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    flag: Vec<Banner>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    none: Vec<Nothing>,
}

/// The years whose states all have an entry or a reason for having none.
#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Complete {
    #[serde(default)]
    capital: Vec<i32>,
    #[serde(default)]
    flag: Vec<i32>,
}

impl Complete {
    fn is_empty(&self) -> bool {
        self.capital.is_empty() && self.flag.is_empty()
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Capital {
    /// The name on the map.
    of: String,
    years: Vec<i32>,
    name: String,
    /// Longitude and latitude, only for the checks.
    at: [f64; 2],
    /// Of the Wikipedia article that it was checked against.
    revision: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Banner {
    of: String,
    years: Vec<i32>,
    /// On Wikimedia Commons.
    file: String,
    /// Of the file that was looked at, to notice when it is replaced.
    #[serde(default)]
    sha1: String,
    revision: u64,
    /// Nothing says that it was in use in these years, but also not that it is from another time.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    undated: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {
    of: String,
    /// "capital" or "flag".
    topic: String,
    years: Vec<i32>,
    why: String,
}

pub fn read() -> Result<List> {
    crate::read_toml(&crate::repo().join("data/old_facts.toml"))
}

impl List {
    /// The names of all files, to fetch them.
    pub fn files(&self) -> Vec<String> {
        let files: BTreeSet<&String> = self.flag.iter().map(|f| &f.file).collect();
        files.into_iter().cloned().collect()
    }

    /// What every entry is about: the state, the topic and the years.
    fn subjects(&self) -> Vec<(&str, &str, &[i32])> {
        let capitals = self.capital.iter().map(|c| (&c.of[..], "capital", &c.years[..]));
        let flags = self.flag.iter().map(|f| (&f.of[..], "flag", &f.years[..]));
        let none = self.none.iter().map(|n| (&n.of[..], &n.topic[..], &n.years[..]));
        capitals.chain(flags).chain(none).collect()
    }

    fn has(&self, of: &str, topic: &str, year: i32) -> bool {
        self.subjects().iter().any(|(o, t, y)| (*o, *t) == (of, topic) && y.contains(&year))
    }
}

/// How far from the outline of its state a capital may be, as old outlines are coarse.
const NEAR_KM: f64 = 50.0;
/// Capitals closer than this are one city.
const SAME_CITY_KM: f64 = 15.0;
/// Except these, on two sides of a river.
const TWO_CITIES: [&str; 2] = ["Brazzaville", "Kinshasa"];
/// Of files that show no flag that was in use.
const INVENTED: [&str; 4] = ["fictitious", "alleged", "proposed", "hypothetical"];

/// Checks the list against the states and fills them in. Returns the credits.
pub fn apply(eras: &mut [Era], list: &List, flags: &HashMap<String, Flag>) -> Result<Vec<String>> {
    let wrong = mistakes(eras, list, flags);
    ensure!(wrong.is_empty(), "the list of capitals and flags is wrong:\n{}", wrong.join("\n"));
    let mut credits = Vec::new();
    for era in eras.iter_mut() {
        let year = era.year;
        for state in &mut era.states {
            if list.complete.capital.contains(&year) {
                let own = |c: &&Capital| c.of == state.name && c.years.contains(&year);
                let found = list.capital.iter().find(own);
                state.capital = found.map(|c| c.name.clone());
                state.capital_at = found.map(|c| project(c.at[0], c.at[1]));
            }
            if list.complete.flag.contains(&year) {
                let own = |f: &&Banner| f.of == state.name && f.years.contains(&year);
                let found = list.flag.iter().find(own);
                state.flag_png = found.and_then(|f| flags.get(&f.file)).map(|f| f.png.clone());
                state.flag_undated = found.is_some_and(|f| f.undated);
            }
        }
    }
    for entry in &list.flag {
        let shown = entry.years.iter().filter(|y| list.complete.flag.contains(y));
        let years: Vec<String> = shown.map(i32::to_string).collect();
        let credit = flags.get(&entry.file).and_then(|f| f.credit.as_ref());
        if let (Some(credit), false) = (credit, years.is_empty()) {
            credits.push(format!("Flag of {}, {}: {credit}", entry.of, years.join(", ")));
        }
    }
    credits.sort();
    Ok(credits)
}

/// Everything that is wrong with the list, each with its state and year.
fn mistakes(eras: &[Era], list: &List, flags: &HashMap<String, Flag>) -> Vec<String> {
    let mut wrong = Vec::new();
    let state = |name: &str, year: i32| {
        eras.iter().find(|e| e.year == year)?.states.iter().find(|s| s.name == name)
    };
    let mut seen = BTreeSet::new();
    for (of, topic, years) in list.subjects() {
        if years.is_empty() {
            wrong.push(format!("the {topic} of {of} has no year"));
        }
        if !["capital", "flag"].contains(&topic) {
            wrong.push(format!("{of} lacks a {topic}, which nothing asks about"));
        }
        for year in years {
            if state(of, *year).is_none() {
                wrong.push(format!("{of} is not on the map of {year}"));
            }
            if topic == "flag" && !YEARS_WITH_CONTINENTS.contains(year) {
                wrong.push(format!("{of} has a flag in {year}, which has none"));
            }
            if !seen.insert((of, topic, *year)) {
                wrong.push(format!("the {topic} of {of} is there twice in {year}"));
            }
        }
    }
    for (topic, complete, possible) in [
        ("capital", &list.complete.capital, &YEARS[..]),
        ("flag", &list.complete.flag, &YEARS_WITH_CONTINENTS[..]),
    ] {
        for year in complete {
            let era = eras.iter().find(|e| e.year == *year && possible.contains(year));
            let Some(era) = era else {
                wrong.push(format!("{year} cannot be complete for the topic {topic}"));
                continue;
            };
            let lacking = era.states.iter().filter(|s| !list.has(&s.name, topic, *year));
            wrong.extend(lacking.map(|s| format!("{} has no {topic} in {year}", s.name)));
        }
    }
    for n in list.none.iter().filter(|n| n.why.trim().is_empty()) {
        wrong.push(format!("no reason why {} has no {} in {:?}", n.of, n.topic, n.years));
    }
    for c in &list.capital {
        if c.name.trim().is_empty() || c.revision == 0 {
            wrong.push(format!("the capital of {} in {:?} has no name or revision", c.of, c.years));
        }
        for year in &c.years {
            let far = state(&c.of, *year).map(|s| km_from(s, c.at)).filter(|km| *km > NEAR_KM);
            if let Some(km) = far {
                wrong.push(format!("{} is {km:.0} km from {} in {year}", c.name, c.of));
            }
        }
    }
    for (i, a) in list.capital.iter().enumerate() {
        for b in &list.capital[i + 1..] {
            let both = a.years.iter().find(|y| b.years.contains(y));
            let are_two = [a, b].iter().all(|c| TWO_CITIES.contains(&&*c.name));
            if let Some(year) = both.filter(|_| a.name != b.name && !are_two)
                && length(local(a.at, b.at)) < SAME_CITY_KM
            {
                let (a, b) = ((&a.name, &a.of), (&b.name, &b.of));
                wrong.push(format!(
                    "{} of {} and {} of {} are one city in {year}",
                    a.0, a.1, b.0, b.1
                ));
            }
        }
    }
    for f in &list.flag {
        let name = f.file.to_lowercase();
        if INVENTED.iter().any(|word| name.contains(word)) || f.revision == 0 {
            wrong.push(format!("{} of {} in {:?} was not checked", f.file, f.of, f.years));
        }
        let (file, of, years) = (&f.file, &f.of, &f.years);
        match flags.get(file) {
            None => wrong.push(format!("{file} of {of} in {years:?} is not free or not there")),
            Some(now) if now.sha1 != f.sha1 => wrong.push(format!(
                "{file} of {of} in {years:?} is not the picture that was checked, its sha1 is now {}",
                now.sha1
            )),
            Some(_) => {}
        }
    }
    wrong
}

/// Kilometres to the east and north from one place to another that is not far away.
fn local(from: [f64; 2], to: [f64; 2]) -> [f64; 2] {
    let km = 111.2;
    let east = (to[0] - from[0] + 540.0).rem_euclid(360.0) - 180.0;
    [east * from[1].to_radians().cos() * km, (to[1] - from[1]) * km]
}

fn length(v: [f64; 2]) -> f64 {
    v[0].hypot(v[1])
}

/// How far a place is from a state, which is 0 inside.
fn km_from(state: &State, at: [f64; 2]) -> f64 {
    let p = project(at[0], at[1]);
    let areas = &state.shape.lods[2];
    if areas.iter().any(|a| a.contains(p)) {
        return 0.0;
    }
    let mut least = f64::MAX;
    for ring in areas.iter().flat_map(|a| &a.rings) {
        let corner = |p| unproject(p).map(|(lon, lat)| local(at, [lon, lat]));
        let corners: Vec<[f64; 2]> = ring.iter().filter_map(|p| corner(*p)).collect();
        for (i, b) in corners.iter().enumerate() {
            let a = corners[(i + corners.len() - 1) % corners.len()];
            least = least.min(from_line(a, *b));
        }
    }
    least
}

/// How far the origin is from a line between two points.
fn from_line(a: [f64; 2], b: [f64; 2]) -> f64 {
    let along = [b[0] - a[0], b[1] - a[1]];
    let squared = along[0] * along[0] + along[1] * along[1];
    let t = if squared == 0.0 { 0.0 } else { -(a[0] * along[0] + a[1] * along[1]) / squared };
    let t = t.clamp(0.0, 1.0);
    length([a[0] + along[0] * t, a[1] + along[1] * t])
}

/// A statement of Wikidata.
#[derive(Clone, Debug, PartialEq)]
struct Candidate {
    value: String,
    at: Option<(f64, f64)>,
    from: Option<i32>,
    to: Option<i32>,
}

/// How many states one request may ask about.
const BATCH: usize = 45;
/// Articles come whole, so fewer of them.
const ARTICLES: usize = 10;

/// Prints an entry for every state that has none, for somebody to check.
pub fn propose(year: i32, topic: &str) -> Result<()> {
    let topic = match topic {
        "capital" => Topic::Capital,
        "flag" => Topic::Flag,
        _ => bail!("the topic is capital or flag"),
    };
    ensure!(YEARS.contains(&year), "there is no map of {year}");
    ensure!(topic == Topic::Capital || YEARS_WITH_CONTINENTS.contains(&year), "no flags in {year}");
    let list = read()?;
    let mut states = crate::history::subjects(year)?;
    states.retain(|s| !list.has(&s.name, topic.id(), year));
    let qids: BTreeSet<&str> = states.iter().map(|s| s.qid.as_str()).filter(|q| is_id(q)).collect();
    let qids: Vec<&str> = qids.into_iter().collect();
    let mut found = HashMap::new();
    for batch in qids.chunks(BATCH) {
        found.extend(statements(&ask_wikidata(batch, topic)?, year)?);
    }
    let titles: BTreeSet<&String> = states.iter().map(|s| &s.article).collect();
    let titles: Vec<String> = titles.into_iter().cloned().collect();
    let mut articles = BTreeMap::new();
    for batch in titles.chunks(ARTICLES) {
        articles.extend(pages(&ask_wikipedia(batch)?, batch)?);
    }
    let fields: &[&str] =
        if topic == Topic::Capital { &["capital"] } else { &["image_flag", "flag"] };
    for s in &states {
        let article = articles.get(&s.article);
        let article = article.with_context(|| format!("no article {}", s.article))?;
        let (revision, text) = article.source();
        let known = found.get(&s.qid).map_or(&[][..], Vec::as_slice);
        println!("{}", proposal(topic, &s.name, year, known, &infobox(text, fields), revision));
    }
    Ok(())
}

fn ask_wikidata(qids: &[&str], topic: Topic) -> Result<Vec<u8>> {
    let items: Vec<String> = qids.iter().map(|q| format!("wd:{q}")).collect();
    let p = if topic == Topic::Capital { "P36" } else { "P41" };
    let query = format!(
        "SELECT ?item ?v ?vLabel ?start ?end ?at WHERE {{
  VALUES ?item {{ {} }}
  ?item p:{p} ?st . ?st ps:{p} ?v ; wikibase:rank ?rank .
  FILTER(?rank != wikibase:DeprecatedRank)
  OPTIONAL {{ ?st pq:P580 ?start }}
  OPTIONAL {{ ?st pq:P582 ?end }}
  OPTIONAL {{ ?v wdt:P625 ?at }}
  SERVICE wikibase:label {{ bd:serviceParam wikibase:language \"en,mul\". }}
}}",
        items.join(" ")
    );
    http::daily(&query, crate::cache_dir(), || crate::wikidata::ask(&query))
}

fn ask_wikipedia(titles: &[String]) -> Result<Vec<u8>> {
    let titles = titles.join("|");
    http::daily(&format!("wikitext of {titles}"), crate::cache_dir(), || {
        http::send(|| {
            http::agent().post("https://en.wikipedia.org/w/api.php").send_form([
                ("action", "query"),
                ("prop", "revisions"),
                ("rvprop", "ids|content"),
                ("rvslots", "main"),
                ("redirects", "1"),
                ("format", "json"),
                ("titles", &titles),
            ])
        })
        .context("asking Wikipedia")
    })
}

#[derive(Deserialize)]
struct Answer {
    results: Bindings,
}

#[derive(Deserialize)]
struct Bindings {
    bindings: Vec<Row>,
}

#[derive(Deserialize)]
struct Row {
    item: Value,
    v: Value,
    #[serde(rename = "vLabel")]
    label: Option<Value>,
    start: Option<Value>,
    end: Option<Value>,
    at: Option<Value>,
}

#[derive(Deserialize)]
struct Value {
    value: String,
}

/// The year of a date as "-0499-01-01T00:00:00Z", in which the year 0 is 1 BC.
fn year_of(date: &str) -> Option<i32> {
    let (sign, digits) = date.strip_prefix('-').map_or((1, date), |rest| (-1, rest));
    let year = sign * digits.split_once('-')?.0.parse::<i32>().ok()?;
    Some(if year <= 0 { year - 1 } else { year })
}

/// By state, what fits the year, in the order of the values.
fn statements(json: &[u8], year: i32) -> Result<HashMap<String, Vec<Candidate>>> {
    let answer: Answer = serde_json::from_slice(json).context("reading Wikidata's answer")?;
    let mut found: HashMap<String, Vec<Candidate>> = HashMap::new();
    for row in answer.results.bindings {
        let value = match row.v.value.split_once("Special:FilePath/") {
            Some((_, file)) => file_name(file),
            None => row.label.map(|l| l.value).filter(|l| !is_id(l)).unwrap_or_default(),
        };
        let date = |date: Option<Value>| date.and_then(|d| year_of(&d.value));
        let (from, to) = (date(row.start), date(row.end));
        let fits = from.is_none_or(|from| from <= year) && to.is_none_or(|to| year <= to);
        if value.is_empty() || !fits {
            continue;
        }
        let at = row.at.and_then(|at| lon_lat(&at.value));
        found.entry(id(&row.item.value).into()).or_default().push(Candidate {
            value,
            at,
            from,
            to,
        });
    }
    for all in found.values_mut() {
        // A city may have several positions, and answers come in any order.
        let key = |c: &Candidate| (c.value.clone(), c.from, c.to);
        let place = |c: &Candidate| c.at.unwrap_or((f64::MAX, f64::MAX));
        all.sort_by(|a, b| {
            let (p, q) = (place(a), place(b));
            key(a).cmp(&key(b)).then(p.0.total_cmp(&q.0)).then(p.1.total_cmp(&q.1))
        });
        all.dedup_by_key(|c| key(c));
    }
    Ok(found)
}

/// An entry to paste into the list, below a comment that says how sure it is.
fn proposal(
    topic: Topic,
    of: &str,
    year: i32,
    known: &[Candidate],
    article: &[String],
    revision: u64,
) -> String {
    let values: BTreeSet<&str> = known.iter().map(|c| c.value.as_str()).collect();
    let is_agreed = article.len() == 1 && values.iter().eq([article[0].as_str()].iter());
    let mut text = if is_agreed { "# agree".to_string() } else { "# choose:".to_string() };
    if !is_agreed {
        for c in known {
            let date = |year: Option<i32>| year.map(|y| y.to_string()).unwrap_or_default();
            let at = c.at.map(|(lon, lat)| format!(" at {lon:.2}, {lat:.2}")).unwrap_or_default();
            let (from, to) = (date(c.from), date(c.to));
            write!(text, " {} ({from} to {to}{at}, Wikidata);", c.value).ok();
        }
        for value in article {
            write!(text, " {value} (Wikipedia);").ok();
        }
        if known.is_empty() && article.is_empty() {
            text += " nothing found";
        }
    }
    let first = known.iter().find(|c| article.contains(&c.value)).or(known.first());
    let value = first.map(|c| &c.value).or(article.first()).cloned();
    let (of, years) = (of.to_string(), vec![year]);
    let round = |x: f64| (x * 100.0).round() / 100.0;
    let mut list = List::default();
    match (value, topic) {
        (None, _) => {
            let topic = topic.id().into();
            list.none.push(Nothing { of, topic, years, why: String::new() });
        }
        (Some(file), Topic::Flag) => {
            // The build says which it is, once somebody has looked at the picture.
            let sha1 = String::new();
            list.flag.push(Banner { of, years, file, sha1, revision, undated: false });
        }
        (Some(name), _) => {
            // Without a position it is refused, unless the state is there.
            let (lon, lat) = first.and_then(|c| c.at).unwrap_or_default();
            let at = [round(lon), round(lat)];
            list.capital.push(Capital { of, years, name, at, revision });
        }
    }
    format!("{text}\n{}", toml::to_string(&list).unwrap_or_default())
}

/// The values of the first of some fields that an article's infobox has. Of flags, only names of files.
fn infobox(text: &str, fields: &[&str]) -> Vec<String> {
    let text = without(&without(text, "<!--", "-->"), "<ref", "</ref>");
    let lower = text.to_ascii_lowercase();
    let Some(start) = lower.find("{{infobox") else { return vec![] };
    let parts = split(&text[start + 2..]);
    let field = |name: &&str| {
        let values = parts.iter().filter_map(|part| part.split_once('='));
        let (_, value) = values.into_iter().find(|(key, _)| key.trim() == *name)?;
        let mut values = values_of(value);
        if *name != "capital" {
            values.retain(|v| {
                let v = v.to_lowercase();
                [".svg", ".png", ".jpg", ".gif"].iter().any(|end| v.ends_with(end))
            });
            values.iter_mut().for_each(|v| *v = file_name(v));
        }
        (!values.is_empty()).then_some(values)
    };
    fields.iter().find_map(field).unwrap_or_default()
}

/// Leaves out everything between two marks, or a tag that closes itself.
fn without(text: &str, from: &str, to: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find(from) {
        out += &rest[..start];
        let tail = &rest[start..];
        let closed = tail.find('>').filter(|i| from == "<ref" && tail[..*i].ends_with('/'));
        let end = closed.map(|i| i + 1).or_else(|| tail.find(to).map(|i| i + to.len()));
        rest = end.map_or("", |end| &tail[end..]);
    }
    out + rest
}

/// The parts of a template, given from behind its opening braces, that are divided by `|`.
fn split(text: &str) -> Vec<&str> {
    let (mut parts, mut from, mut depth) = (Vec::new(), 0, 0usize);
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match (bytes[i], bytes.get(i + 1)) {
            (b'{', Some(b'{')) | (b'[', Some(b'[')) => {
                depth += 1;
                i += 1;
            }
            (b'}', Some(b'}')) | (b']', Some(b']')) => {
                if depth == 0 {
                    break;
                }
                depth -= 1;
                i += 1;
            }
            (b'|', _) if depth == 0 => {
                parts.push(&text[from..i]);
                from = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    parts.push(&text[from..i.min(text.len())]);
    parts
}

/// Beginnings of the names of templates that are footnotes.
const NOTES: [&str; 5] = ["efn", "sfn", "refn", "cite", "notetag"];

/// The lines of a field without its markup.
fn values_of(field: &str) -> Vec<String> {
    let mut text = field.to_string();
    // From the inside to the outside.
    while let Some(open) = text.rfind("{{") {
        let inner = &text[open + 2..];
        let end = inner.find("}}").unwrap_or(inner.len());
        let after = inner.get(end + 2..).unwrap_or_default().to_string();
        let parts = split(&inner[..end]);
        let name = parts[0].trim().to_lowercase();
        let is_list =
            ["plainlist", "ubl", "unbulleted list", "plain list", "hlist"].contains(&&*name);
        let kept: Vec<&str> = parts[1..].iter().copied().filter(|p| !is_named(p)).collect();
        let is_note = NOTES.iter().any(|note| name.starts_with(note));
        let kept = if is_note { vec![] } else { kept };
        let kept = kept.join(if is_list { "\n" } else { " " });
        text = format!("{}{kept}{after}", &text[..open]);
    }
    while let Some(open) = text.rfind("[[") {
        let inner = &text[open + 2..];
        let end = inner.find("]]").unwrap_or(inner.len());
        let after = inner.get(end + 2..).unwrap_or_default().to_string();
        let link = &inner[..end];
        let is_file = ["file:", "image:"].iter().any(|p| link.to_lowercase().starts_with(p));
        let shown = if is_file {
            link.split('|').next().and_then(|l| l.split_once(':')).map_or(link, |(_, name)| name)
        } else {
            link.rsplit('|').next().unwrap_or(link)
        };
        text = format!("{}{shown}{after}", &text[..open]);
    }
    let mut plain = String::new();
    let mut rest = text.as_str();
    while let Some(open) = rest.find('<') {
        plain += &rest[..open];
        let tail = &rest[open..];
        let end = tail.find('>').map_or(tail.len(), |i| i + 1);
        if tail[..end].to_lowercase().starts_with("<br") {
            plain.push('\n');
        }
        rest = &tail[end..];
    }
    plain += rest;
    let plain = plain.replace("&nbsp;", " ").replace("'''", "").replace("''", "");
    let lines = plain.lines().map(|line| line.trim().trim_start_matches('*').trim());
    lines.filter(|line| !line.is_empty()).map(String::from).collect()
}

/// Whether a part of a template is an option such as `style=x`.
fn is_named(part: &str) -> bool {
    part.split_once('=').is_some_and(|(key, _)| {
        let key = key.trim();
        !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_core::fixtures::{shape, tiny_era};
    use atlas_core::model::Polygon;

    /// Westland has longitudes 0 to 10 and Eastland 10 to 20, both on the equator.
    fn eras() -> Vec<Era> {
        let model = tiny_era().states.remove(0);
        let state = |name: &str, from: f64| {
            let corners = [(from, 0.0), (from + 10.0, 0.0), (from + 10.0, 10.0), (from, 10.0)];
            let ring = corners.map(|(lon, lat)| project(lon, lat)).to_vec();
            let shape = shape(vec![Polygon { rings: vec![ring] }]);
            State {
                name: name.into(),
                shape,
                capital: None,
                capital_at: None,
                flag_png: None,
                ..model.clone()
            }
        };
        let states = vec![state("Westland", 0.0), state("Eastland", 10.0)];
        [1492, 1914].map(|year| Era { year, states: states.clone() }).to_vec()
    }

    fn flags() -> HashMap<String, Flag> {
        let flag = |byte: u8, credit: Option<&str>| Flag {
            png: vec![byte],
            credit: credit.map(Into::into),
            sha1: format!("sum{byte}"),
        };
        let west = flag(1, Some("Ann, CC BY-SA 3.0"));
        [("West.svg", west), ("East.svg", flag(2, None)), ("Proposed flag.svg", flag(3, None))]
            .map(|(name, flag)| (name.to_string(), flag))
            .into()
    }

    const WEST: &str = "[[capital]]\nof = 'Westland'\nyears = [1914]\nname = 'Weston'\nat = [5, 5]\nrevision = 1\n";
    const EAST: &str = "[[capital]]\nof = 'Eastland'\nyears = [1914]\nname = 'Easton'\nat = [15, 5]\nrevision = 1\n";
    const FLAGS: &str =
        "[[flag]]\nof = 'Westland'\nyears = [1914]\nfile = 'West.svg'\nsha1 = 'sum1'\nrevision = 1\n
        [[flag]]\nof = 'Eastland'\nyears = [1914]\nfile = 'East.svg'\nsha1 = 'sum2'\nrevision = 1\n";

    fn run(list: &str) -> Result<(Vec<Era>, Vec<String>)> {
        let mut eras = eras();
        let credits = apply(&mut eras, &toml::from_str(list)?, &flags())?;
        Ok((eras, credits))
    }

    /// Both words of `expected` are in the error.
    fn refused(list: &str, expected: [&str; 2]) {
        let error = run(list).map(|_| ()).unwrap_err().to_string();
        assert!(expected.iter().all(|word| error.contains(word)), "{error}");
    }

    #[test]
    fn a_complete_year_is_filled_in() {
        let list = format!("[complete]\ncapital = [1914]\nflag = [1914]\n{WEST}{EAST}{FLAGS}");
        let (eras, credits) = run(&list).unwrap();
        let [west, east] = &eras[1].states[..] else { panic!() };
        assert_eq!((west.capital.as_deref(), &west.flag_png), (Some("Weston"), &Some(vec![1])));
        assert_eq!((east.capital.as_deref(), &east.flag_png), (Some("Easton"), &Some(vec![2])));
        assert!(eras[0].states.iter().all(|s| s.capital.is_none() && s.flag_png.is_none()));
        assert_eq!(
            (west.capital_at, eras[0].states[0].capital_at),
            (Some(project(5.0, 5.0)), None)
        );
        assert_eq!(credits, ["Flag of Westland, 1914: Ann, CC BY-SA 3.0"]);
    }

    #[test]
    fn a_flag_without_a_year_is_marked() {
        let flags = FLAGS.replacen("revision = 1", "revision = 1\nundated = true", 1);
        let (eras, _) = run(&format!("[complete]\nflag = [1914]\n{flags}")).unwrap();
        let [west, east] = &eras[1].states[..] else { panic!() };
        assert_eq!((west.flag_undated, east.flag_undated), (true, false));
        assert!(west.flag_png.is_some());
    }

    #[test]
    fn an_incomplete_year_writes_nothing_but_is_checked() {
        let (built, credits) = run(&format!("{WEST}{FLAGS}")).unwrap();
        assert_eq!((built, credits.len()), (eras(), 0));
        refused(&WEST.replace("Westland", "Noland"), ["Noland", "1914"]);
    }

    #[test]
    fn entries_are_about_states_of_their_years() {
        refused(&WEST.replace("Westland", "Noland"), ["Noland", "1914"]);
        refused(&WEST.replace("[1914]", "[1914, 1915]"), ["Westland", "1915"]);
    }

    #[test]
    fn every_state_has_one_entry_for_a_topic_and_year() {
        refused(&format!("{WEST}{}", WEST.replace("Weston", "Other")), ["Westland", "1914"]);
        let none = "[[none]]\nof = 'Westland'\ntopic = 'capital'\nyears = [1914]\nwhy = 'x'\n";
        refused(&format!("{WEST}{none}"), ["Westland", "1914"]);
        assert!(run(&format!("{none}{FLAGS}")).is_ok(), "another topic");
    }

    #[test]
    fn a_complete_year_needs_every_state() {
        let complete = "[complete]\ncapital = [1914]\n";
        refused(&format!("{complete}{WEST}"), ["Eastland", "1914"]);
        let none =
            "[[none]]\nof = 'Eastland'\ntopic = 'capital'\nyears = [1914]\nwhy = 'It had none.'\n";
        let (eras, _) = run(&format!("{complete}{WEST}{none}")).unwrap();
        assert_eq!(eras[1].states[1].capital, None);
        let empty = none.replace("It had none.", " ");
        refused(&format!("{complete}{WEST}{empty}"), ["Eastland", "1914"]);
        refused("[complete]\ncapital = [1915]", ["1915", "capital"]);
    }

    #[test]
    fn flags_are_only_for_recent_years() {
        refused(&FLAGS.replace("1914", "1492"), ["Westland", "1492"]);
        refused("[complete]\nflag = [1492]", ["1492", "flag"]);
    }

    #[test]
    fn capitals_lie_in_their_state_or_close_by() {
        let at = |at: &str| WEST.replace("[5, 5]", at);
        assert!(run(&at("[-0.4, 5]")).is_ok(), "45 km");
        assert!(run(&at("[5, 10.4]")).is_ok(), "45 km");
        refused(&at("[-0.5, 5]"), ["Westland", "1914"]);
        refused(&at("[15, 5]"), ["Westland", "1914"]);
    }

    #[test]
    fn one_city_has_one_name() {
        let near = EAST.replace("[15, 5]", "[10.05, 5]");
        let west = WEST.replace("[5, 5]", "[9.95, 5]");
        let next = EAST.replace("[15, 5]", "[10.11, 5]");
        assert!(run(&format!("{west}{next}")).is_ok(), "two towns, 18 km apart");
        let [brazzaville, kinshasa] =
            [west.replace("Weston", "Brazzaville"), near.replace("Easton", "Kinshasa")];
        assert!(run(&format!("{brazzaville}{kinshasa}")).is_ok(), "two cities on one river");
        refused(&format!("{west}{near}"), ["Weston", "Easton"]);
        assert!(run(&format!("{west}{}", near.replace("Easton", "Weston"))).is_ok());
        assert!(run(&format!("{west}{}", near.replace("1914", "1492"))).is_ok(), "names change");
    }

    #[test]
    fn a_file_that_is_gone_or_not_free_is_an_error() {
        refused(&FLAGS.replace("East.svg", "Gone.svg"), ["Eastland", "Gone.svg"]);
    }

    #[test]
    fn a_file_that_was_replaced_is_an_error() {
        refused(&FLAGS.replace("sum2", "sum9"), ["Eastland", "sum2"]);
        refused(&FLAGS.replace("sha1 = 'sum2'\n", ""), ["Eastland", "sum2"]);
    }

    #[test]
    fn invented_flags_are_refused() {
        refused(&FLAGS.replace("East.svg", "Proposed flag.svg"), ["Eastland", "Proposed"]);
    }

    #[test]
    fn all_mistakes_are_shown_together() {
        let list = WEST.replace("Westland", "Noland") + &EAST.replace("[15, 5]", "[50, 5]");
        refused(&list, ["Noland", "Eastland"]);
    }

    /// Value, position, start and end.
    type Row = (&'static str, Option<&'static str>, Option<&'static str>, Option<&'static str>);

    fn answer(rows: &[Row]) -> Vec<u8> {
        let value = |v: &str| serde_json::json!({"value": v});
        let rows = rows.iter().map(|(name, at, start, end)| {
            let mut row = serde_json::json!({
                "item": value("http://www.wikidata.org/entity/Q1"),
                "v": value("http://www.wikidata.org/entity/Q2"), "vLabel": value(name)});
            for (key, given) in [("at", at), ("start", start), ("end", end)] {
                if let Some(given) = given {
                    row[key] = value(given);
                }
            }
            row
        });
        let rows: Vec<_> = rows.collect();
        serde_json::json!({"results": {"bindings": rows}}).to_string().into_bytes()
    }

    fn values(found: &[Candidate]) -> Vec<&str> {
        found.iter().map(|c| c.value.as_str()).collect()
    }

    #[test]
    fn statements_of_other_years_are_not_proposed() {
        let json = answer(&[
            ("Old", None, None, Some("1912-05-01T00:00:00Z")),
            ("Then", None, Some("1912-05-01T00:00:00Z"), Some("1914-09-01T00:00:00Z")),
            ("Later", None, Some("1920-01-01T00:00:00Z"), None),
            ("Always", None, None, None),
        ]);
        assert_eq!(values(&statements(&json, 1914).unwrap()["Q1"]), ["Always", "Then"]);
    }

    #[test]
    fn years_bc_have_no_year_0() {
        let json = answer(&[("Susa", None, Some("-0499-01-01T00:00:00Z"), None)]);
        assert!(statements(&json, -501).unwrap().is_empty());
        assert_eq!(values(&statements(&json, -500).unwrap()["Q1"]), ["Susa"]);
    }

    #[test]
    fn a_value_that_both_sources_have_is_marked() {
        let json = answer(&[("Weston", Some("Point(5.123 5)"), None, None)]);
        let found = statements(&json, 1914).unwrap().remove("Q1").unwrap();
        let text = proposal(Topic::Capital, "Westland", 1914, &found, &["Weston".into()], 77);
        assert!(text.starts_with("# agree\n[[capital]]\n"), "{text}");
        let list: List = toml::from_str(&text).unwrap();
        let entry = &list.capital[0];
        assert_eq!(
            (&*entry.of, &*entry.name, entry.at, entry.revision),
            ("Westland", "Weston", [5.12, 5.0], 77)
        );
        assert_eq!(entry.years, [1914]);
        let text = proposal(Topic::Capital, "Westland", 1914, &found, &[], 77);
        assert!(text.starts_with("# choose:"), "one source is not enough: {text}");
    }

    #[test]
    fn several_values_are_left_to_the_reader() {
        let json = answer(&[("Vienna", None, None, None), ("Budapest", None, None, None)]);
        let found = statements(&json, 1914).unwrap().remove("Q1").unwrap();
        let text = proposal(Topic::Capital, "Westland", 1914, &found, &["Vienna".into()], 77);
        let first = text.lines().next().unwrap();
        assert!(first.starts_with("# choose:"));
        assert!(first.contains("Vienna") && first.contains("Budapest"), "{first}");
        assert!(first.contains("Wikidata") && first.contains("Wikipedia"), "{first}");
        assert!(toml::from_str::<List>(&text).is_ok(), "{text}");
    }

    #[test]
    fn a_state_that_nobody_knows_about_needs_a_reason() {
        let text = proposal(Topic::Flag, "Westland", 1914, &[], &[], 77);
        assert!(text.contains("[[none]]") && text.contains("topic = \"flag\""), "{text}");
        assert!(run(&text).is_err(), "it has to be written first");
    }

    #[test]
    fn an_infobox_is_read() {
        let of = |field: &str| {
            let text = format!(
                "{{{{About|x}}}}\n{{{{Infobox former country\n| name = [[A|B]]\n{field}\n| today = X\n}}}}\nText | capital = No"
            );
            (infobox(&text, &["capital"]), infobox(&text, &["image_flag", "flag"]))
        };
        let capitals = |field: &str| of(field).0;
        assert_eq!(capitals("| capital = [[Saint Petersburg|Petrograd]]"), ["Petrograd"]);
        assert_eq!(
            capitals(
                "|capital={{plainlist|\n* [[Vienna]]\n* [[Budapest]]<ref>{{cite|a=b}}</ref>\n}}"
            ),
            ["Vienna", "Budapest"]
        );
        assert_eq!(
            capitals("| capital = [[Bursa]] (1335–1363)<br>[[Edirne]]<br />{{small|(1363–1453)}}"),
            ["Bursa (1335–1363)", "Edirne", "(1363–1453)"]
        );
        assert_eq!(capitals("| capital = {{ubl|[[A]]|B<!-- or C -->}}"), ["A", "B"]);
        assert_eq!(capitals("| capital = [[A]]{{efn|name=x|[[B]] later.}}{{sfn|C|1990}}"), ["A"]);
        assert_eq!(capitals("| capital = "), [] as [&str; 0]);
        assert_eq!(of("| image_flag = Flag_of_A.svg").1, ["Flag of A.svg"]);
        assert_eq!(of("| flag = Flag of A").1, [] as [&str; 0], "the name of an article");
        assert!(infobox("No box", &["capital"]).is_empty());
    }
}
