//! Seas, lakes, rivers, mountains and famous places, from Natural Earth and a list kept by hand.

use std::collections::{BTreeMap, HashMap};

use anyhow::{Context, Result, bail, ensure};
use atlas_core::continents::Continent;
use atlas_core::geography::{Fact, Feature, FeatureId, Form, Kind, Layer, MAX_RANK, Play};
use atlas_core::model::{Place, Polygon, Pt};
use atlas_core::project::project;
use geo::MultiPolygon;
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::locator::Locator;
use crate::natural_earth::polygon;
use crate::topology::{build_shapes, simplify_line};

/// `data/geography.toml`.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct List {
    /// What to call parts of rivers, before parts with the same name are joined.
    #[serde(default)]
    rivers: HashMap<String, String>,
    #[serde(default)]
    change: Vec<Change>,
    #[serde(default)]
    place: Vec<Listed>,
    /// Areas and rivers by the smallest one that they belong to, of the same layer.
    #[serde(default)]
    parts: BTreeMap<String, Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    name: String,
    kind: Kind,
    /// Longitude and latitude in or near it, to tell namesakes apart.
    near: Option<[f64; 2]>,
    rename: Option<String>,
    rank: Option<u8>,
    /// Longitude and latitude of the middle of its name.
    label: Option<[f64; 2]>,
    #[serde(default)]
    drop: bool,
    height_m: Option<i32>,
    length_km: Option<u32>,
    area_km2: Option<u32>,
    #[serde(default)]
    aliases: Vec<String>,
    /// Instead of those that its position says. Games never ask about a feature that is in none.
    continents: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Listed {
    name: String,
    kind: Kind,
    at: [f64; 2],
    rank: u8,
    height_m: Option<i32>,
    length_km: Option<u32>,
    area_km2: Option<u32>,
    #[serde(default)]
    aliases: Vec<String>,
    /// Instead of those that its position says.
    continents: Option<Vec<String>>,
}

/// The contents of the Natural Earth files.
#[derive(Default)]
pub struct Files {
    pub seas: Vec<u8>,
    pub lakes: Vec<u8>,
    pub rivers: Vec<u8>,
    pub regions: Vec<u8>,
    pub peaks: Vec<u8>,
}

/// `places` are in Equal Earth.
pub fn features(files: &Files, list: List, places: &[Place]) -> Result<Vec<Feature>> {
    let mut drafts = seas(&files.seas)?;
    drafts.extend(lakes(&files.lakes)?);
    drafts.extend(rivers(&files.rivers, &list.rivers)?);
    drafts.extend(regions(&files.regions)?);
    drafts.extend(peaks(&files.peaks)?);
    // The second piece of a lake is drawn, but does not repeat the name.
    for i in 1..drafts.len() {
        let (before, rest) = drafts.split_at_mut(i);
        let d = &mut rest[0];
        let same = |b: &Draft| {
            b.kind == d.kind && b.name == d.name && close(b.geom.bounds(), d.geom.bounds())
        };
        if d.kind.layer() == Layer::Lakes && before.iter().any(same) {
            d.name.clear();
        }
    }
    change(&mut drafts, list.change)?;
    for place in list.place {
        let [lon, lat] = place.at;
        ensure!(lon.abs() <= 180.0 && lat.abs() <= 90.0, "{} is not on Earth", place.name);
        drafts.push(Draft {
            key: format!("place:{}", place.name),
            fact: fact(place.height_m, place.length_km, place.area_km2),
            name: place.name,
            aliases: place.aliases,
            kind: place.kind,
            rank: place.rank,
            label: None,
            geom: Geom::Point(place.at),
            continents: place.continents.map(|ids| continents(&ids)).transpose()?,
        });
    }
    // Only lakes are worth drawing without a name.
    drafts.retain(|d| d.rank <= MAX_RANK && (!d.name.is_empty() || d.kind.layer() == Layer::Lakes));
    // Some ids occur more than once.
    let mut used: HashMap<String, usize> = HashMap::new();
    for d in &mut drafts {
        let count = used.entry(d.key.clone()).or_default();
        *count += 1;
        if *count > 1 {
            d.key = format!("{}:{count}", d.key);
        }
    }
    let locator =
        Locator::new(mainlands(&files.regions)?, places.iter().map(|p| (&*p.key, &p.shape)));
    let mut all = finish(drafts, &locator);
    set_parts(&mut all, &list.parts)?;
    Ok(all)
}

pub fn continents(ids: &[String]) -> Result<Vec<Continent>> {
    let known = |id: &String| Continent::from_id(id).with_context(|| format!("no continent {id}"));
    ids.iter().map(known).collect()
}

/// The outlines of the continents from the downloaded file.
pub fn continent_outlines() -> Result<Vec<(Continent, Polygon)>> {
    mainlands(&crate::sources()?.regions.get(crate::cache_dir())?)
}

/// The outlines of the continents, without most islands.
fn mainlands(json: &[u8]) -> Result<Vec<(Continent, Polygon)>> {
    let mut found = Vec::new();
    for r in read(json)?.into_iter().filter(|r| r.text("featurecla") == "Continent") {
        let name = r.text("name");
        let continent = match name.to_lowercase().replace(' ', "-").as_str() {
            "australia" => Some(Continent::Oceania),
            id => Continent::from_id(id),
        };
        let continent = continent.with_context(|| format!("{name} is not a known continent"))?;
        let parts = match r.geometry {
            Some(Geometry::Polygon(part)) => vec![part],
            Some(Geometry::MultiPolygon(parts)) => parts,
            _ => vec![],
        };
        let ring = |r: Vec<[f64; 2]>| r.iter().map(|p| project(p[0], p[1])).collect();
        let polygon = |rings: Rings| Polygon { rings: rings.into_iter().map(ring).collect() };
        found.extend(parts.into_iter().map(|part| (continent, polygon(part))));
    }
    Ok(found)
}

fn set_parts(all: &mut [Feature], parts: &BTreeMap<String, Vec<String>>) -> Result<()> {
    let named = |all: &[Feature], name: &str| -> Vec<usize> {
        let has_extent = |f: &Feature| matches!(f.form, Form::Line(_)) || !f.areas(0).is_empty();
        let fits = |f: &Feature| f.name == name && has_extent(f);
        (0..all.len()).filter(|i| fits(&all[*i])).collect()
    };
    for (whole, names) in parts {
        let [i] = named(all, whole)[..] else {
            bail!("{whole} in the parts of geography.toml does not match one area or river")
        };
        for name in names {
            // Namesakes are all parts of it.
            let mut found = named(all, name);
            found.retain(|part| all[*part].kind.layer() == all[i].kind.layer());
            ensure!(!found.is_empty(), "{name} in the parts of geography.toml matches nothing");
            for part in found {
                let play = all[part].play.get_or_insert_default();
                ensure!(play.part_of.is_none(), "{name} is part of two areas in geography.toml");
                play.part_of = Some(FeatureId(i as u16));
            }
        }
    }
    for f in all.iter() {
        let above = |f: &Feature| f.play.as_ref()?.part_of.map(|id| &all[id.index()]);
        let steps = std::iter::successors(above(f), |f| above(f)).take(all.len()).count();
        ensure!(steps < all.len(), "the parts of {} in geography.toml go in a circle", f.name);
    }
    Ok(())
}

pub fn build(places: &[Place]) -> Result<Vec<Feature>> {
    let sources = crate::sources()?;
    let get = |source: &crate::Source| source.get(crate::cache_dir());
    let files = Files {
        seas: get(&sources.seas)?,
        lakes: get(&sources.lakes)?,
        rivers: get(&sources.rivers)?,
        regions: get(&sources.regions)?,
        peaks: get(&sources.peaks)?,
    };
    features(&files, crate::read_toml(&crate::repo().join("data/geography.toml"))?, places)
}

enum Geom {
    Point([f64; 2]),
    Area(Vec<Rings>),
    Lines(Vec<Vec<[f64; 2]>>),
}

struct Draft {
    key: String,
    name: String,
    aliases: Vec<String>,
    kind: Kind,
    rank: u8,
    fact: Option<Fact>,
    /// Where its name goes, if not where it usually would.
    label: Option<[f64; 2]>,
    geom: Geom,
    /// Set by hand.
    continents: Option<Vec<Continent>>,
}

/// How many points of a feature are enough to tell where it is.
const SAMPLES: usize = 100;

impl Geom {
    /// Some of its points, spread evenly.
    fn samples(&self) -> Vec<Pt> {
        let points = self.points();
        let step = points.len().div_ceil(SAMPLES).max(1);
        points.iter().step_by(step).map(|p| project(p[0], p[1])).collect()
    }

    fn points(&self) -> Vec<[f64; 2]> {
        match self {
            Self::Point(p) => vec![*p],
            Self::Area(a) => a.iter().flatten().flatten().copied().collect(),
            Self::Lines(l) => l.iter().flatten().copied().collect(),
        }
    }

    /// West, south, east, north.
    fn bounds(&self) -> [f64; 4] {
        self.points().iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| {
            [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
        })
    }
}

/// Whether two boxes are at most one degree apart.
fn close(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] <= b[2] + 1.0 && b[0] <= a[2] + 1.0 && a[1] <= b[3] + 1.0 && b[1] <= a[3] + 1.0
}

type Rings = Vec<Vec<[f64; 2]>>;

#[derive(Deserialize)]
struct Collection {
    features: Vec<Record>,
}

#[derive(Deserialize)]
struct Record {
    properties: Map<String, Value>,
    geometry: Option<Geometry>,
}

#[derive(Deserialize)]
#[serde(tag = "type", content = "coordinates")]
enum Geometry {
    Point([f64; 2]),
    LineString(Vec<[f64; 2]>),
    MultiLineString(Vec<Vec<[f64; 2]>>),
    Polygon(Rings),
    MultiPolygon(Vec<Rings>),
}

impl Record {
    fn text(&self, key: &str) -> String {
        let text = self.properties.get(key).and_then(Value::as_str).unwrap_or_default();
        text.trim_matches(['\u{feff}', ' ', '\0']).to_string()
    }

    fn number(&self, key: &str) -> Option<f64> {
        self.properties.get(key)?.as_f64()
    }

    /// The name to show, and the other one if there is one.
    fn names(&self, first: &str, second: &str) -> (String, Vec<String>) {
        let [first, second] = [first, second].map(|key| calm(&self.text(key)));
        if first.is_empty() {
            return (second, vec![]);
        }
        let other = (!second.is_empty() && second != first).then_some(second);
        (first, other.into_iter().collect())
    }

    fn draft(self, kind: Kind, names: (String, Vec<String>)) -> Option<Draft> {
        let id = self.number("ne_id").or(self.number("rivernum")).unwrap_or_default();
        let rank = self.number("scalerank").map_or(u8::MAX, |r| r as u8);
        let geom = match self.geometry? {
            Geometry::Point(p) => Geom::Point(p),
            Geometry::LineString(l) => Geom::Lines(vec![l]),
            Geometry::MultiLineString(l) => Geom::Lines(l),
            Geometry::Polygon(p) => Geom::Area(vec![p]),
            Geometry::MultiPolygon(m) => Geom::Area(m),
        };
        let geom = match geom {
            Geom::Lines(mut lines) => {
                lines.retain(|l| l.len() >= 2);
                Geom::Lines(lines)
            }
            Geom::Area(mut parts) => {
                parts.retain(|p| p.first().is_some_and(|ring| ring.len() >= 4));
                Geom::Area(parts)
            }
            point => point,
        };
        let empty = match &geom {
            Geom::Point(_) => false,
            Geom::Lines(l) => l.is_empty(),
            Geom::Area(a) => a.is_empty(),
        };
        let key = format!("{kind:?}:{id}").to_lowercase();
        let (name, aliases) = names;
        (!empty).then_some(Draft {
            key,
            name,
            aliases,
            kind,
            rank,
            fact: None,
            label: None,
            geom,
            continents: None,
        })
    }
}

/// "INDIAN OCEAN" becomes "Indian Ocean". Other names stay as they are.
fn calm(name: &str) -> String {
    if name.chars().any(char::is_lowercase) {
        return name.into();
    }
    let word = |(i, word): (usize, &str)| {
        let lower = word.to_lowercase();
        if i > 0 && ["of", "the", "and", "de", "del", "do", "du", "la"].contains(&lower.as_str()) {
            return lower;
        }
        let mut letters = lower.chars();
        letters.next().map_or(String::new(), |c| c.to_uppercase().chain(letters).collect())
    };
    name.split_whitespace().enumerate().map(word).collect::<Vec<_>>().join(" ")
}

fn read(json: &[u8]) -> Result<Vec<Record>> {
    let all: Collection = serde_json::from_slice(json).context("reading Natural Earth")?;
    let lower = |r: Record| Record {
        // Some files have their property names in capitals.
        properties: r.properties.into_iter().map(|(k, v)| (k.to_lowercase(), v)).collect(),
        ..r
    };
    Ok(all.features.into_iter().map(lower).collect())
}

/// Reads the records whose class has a kind.
fn classed(json: &[u8], kind: impl Fn(&str) -> Option<Kind>) -> Result<Vec<Draft>> {
    let draft = |r: Record| {
        let kind = kind(&r.text("featurecla"))?;
        // The English names of lakes are only "Erie", and both halves of an ocean have the same one.
        let own = kind.layer() == Layer::Lakes || kind == Kind::Ocean;
        let names = if own { r.names("name", "name_en") } else { r.names("name_en", "name") };
        r.draft(kind, names)
    };
    Ok(read(json)?.into_iter().filter_map(draft).collect())
}

fn seas(json: &[u8]) -> Result<Vec<Draft>> {
    classed(json, |class| {
        Some(match class {
            "ocean" => Kind::Ocean,
            "sea" => Kind::Sea,
            "gulf" => Kind::Gulf,
            "bay" => Kind::Bay,
            "strait" | "channel" | "sound" => Kind::Strait,
            _ => return None,
        })
    })
}

fn lakes(json: &[u8]) -> Result<Vec<Draft>> {
    classed(json, |class| Some(if class == "Reservoir" { Kind::Reservoir } else { Kind::Lake }))
}

fn regions(json: &[u8]) -> Result<Vec<Draft>> {
    classed(json, |class| match class {
        "Range/mtn" => Some(Kind::Range),
        "Desert" => Some(Kind::Desert),
        _ => None,
    })
}

fn peaks(json: &[u8]) -> Result<Vec<Draft>> {
    let draft = |r: Record| {
        let height = r.number("elevation").map(|h| Fact::HeightM(h.round() as i32));
        let names = r.names("name_en", "name");
        Some(Draft { fact: height, ..r.draft(Kind::Peak, names)? })
    };
    let mountains = read(json)?.into_iter().filter(|r| r.text("featurecla") == "mountain");
    Ok(mountains.filter_map(draft).collect())
}

/// Rivers come in several records, with others for their way through lakes.
fn rivers(json: &[u8], names: &HashMap<String, String>) -> Result<Vec<Draft>> {
    let mut rivers: Vec<Draft> = Vec::new();
    for part in classed(json, |_| Some(Kind::River))?.into_iter().filter(|d| !d.name.is_empty()) {
        let mut part = part;
        if let Some(name) = names.get(&part.name) {
            let own = std::mem::replace(&mut part.name, name.clone());
            part.aliases.push(own);
        }
        // A new part may connect several that were apart.
        while let Some(i) = rivers
            .iter()
            .position(|r| r.name == part.name && close(r.geom.bounds(), part.geom.bounds()))
        {
            part = join(rivers.remove(i), part);
        }
        rivers.push(part);
    }
    Ok(rivers)
}

fn join(mut a: Draft, b: Draft) -> Draft {
    if let (Geom::Lines(lines), Geom::Lines(more)) = (&mut a.geom, b.geom) {
        lines.extend(more);
    }
    a.aliases.extend(b.aliases);
    a.aliases.sort();
    a.aliases.dedup();
    a.aliases.retain(|alias| *alias != a.name);
    a.rank = a.rank.min(b.rank);
    a
}

fn change(drafts: &mut Vec<Draft>, changes: Vec<Change>) -> Result<()> {
    let mut wrong = Vec::new();
    for c in changes {
        let near = |d: &Draft| {
            c.near.is_none_or(|[x, y]| {
                let b = d.geom.bounds();
                (b[0] - 0.05..=b[2] + 0.05).contains(&x) && (b[1] - 0.05..=b[3] + 0.05).contains(&y)
            })
        };
        let fits = |d: &Draft| d.name == c.name && d.kind == c.kind && near(d);
        let found: Vec<usize> = (0..drafts.len()).filter(|i| fits(&drafts[*i])).collect();
        let [i] = found[..] else {
            wrong.push(format!("{} ({:?}) matches {}", c.name, c.kind, found.len()));
            continue;
        };
        if c.drop {
            drafts.remove(i);
            continue;
        }
        let d = &mut drafts[i];
        if let Some(name) = c.rename {
            let old = std::mem::replace(&mut d.name, name);
            d.aliases.retain(|a| *a != d.name);
            d.aliases.insert(0, old);
        }
        d.aliases.extend(c.aliases);
        d.rank = c.rank.unwrap_or(d.rank);
        d.label = c.label.or(d.label);
        d.fact = fact(c.height_m, c.length_km, c.area_km2).or(d.fact);
        if let Some(ids) = c.continents {
            d.continents = Some(continents(&ids)?);
        }
    }
    ensure!(
        wrong.is_empty(),
        "every change in geography.toml must match one feature: {}",
        wrong.join(", ")
    );
    Ok(())
}

fn fact(height: Option<i32>, length: Option<u32>, area: Option<u32>) -> Option<Fact> {
    let height = height.map(Fact::HeightM);
    height.or(length.map(Fact::LengthKm)).or(area.map(Fact::AreaKm2))
}

/// The longest step along an edge, in degrees.
const STEP: f64 = 2.0;

/// Adds points to long edges, as the straight lines of the source are curves on most maps.
fn curved(ring: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    let mut out = Vec::with_capacity(ring.len());
    for edge in ring.windows(2) {
        // From the same end for both neighbours, so that they get the same points.
        let is_turned = edge[0] > edge[1];
        let (a, b) = if is_turned { (edge[1], edge[0]) } else { (edge[0], edge[1]) };
        let [dx, dy] = [b[0] - a[0], b[1] - a[1]];
        let steps = (dx.abs().max(dy.abs()) / STEP).ceil().max(1.0) as usize;
        let at = |i: usize| {
            let t = i as f64 / steps as f64;
            [a[0] + dx * t, a[1] + dy * t]
        };
        out.push(edge[0]);
        out.extend((1..steps).map(|i| at(if is_turned { steps - i } else { i })));
    }
    out.extend(ring.last());
    out
}

fn finish(drafts: Vec<Draft>, locator: &Locator) -> Vec<Feature> {
    // Rings that touch are simplified together, so that parts of a lake keep fitting.
    let areas: Vec<MultiPolygon<f64>> = drafts
        .iter()
        .filter_map(|d| match &d.geom {
            Geom::Area(parts) => {
                let curved = |rings: Rings| rings.into_iter().map(curved).collect();
                Some(parts.iter().cloned().map(|rings| polygon(curved(rings))).collect())
            }
            _ => None,
        })
        .collect();
    let mut shapes = build_shapes(&areas).shapes.into_iter();
    drafts
        .into_iter()
        .filter_map(|d| {
            let is_sea = d.kind.layer() == Layer::Seas;
            let mut play = Play {
                continents: d.continents.unwrap_or_else(|| {
                    let points = if is_sea { d.geom.points() } else { vec![] };
                    let points: Vec<Pt> = points.iter().map(|p| project(p[0], p[1])).collect();
                    if is_sea {
                        locator.of_sea(&points)
                    } else {
                        locator.of_land(&d.geom.samples())
                    }
                }),
                ..Play::default()
            };
            let (label_at, bbox, form) = match d.geom {
                Geom::Point([lon, lat]) => {
                    let at @ [x, y] = project(lon, lat);
                    (at, [x, y, x, y], Form::Point)
                }
                Geom::Area(_) => {
                    let shape = shapes.next()?;
                    match d.kind.layer() {
                        Layer::Lakes => (shape.label_at, shape.bbox, Form::Area(shape.lods)),
                        // Oceans go around the globe, so only their largest part is brought into view.
                        _ => {
                            let bbox = shape.main_part();
                            play.outline = shape.lods;
                            (shape.label_at, bbox, Form::Name)
                        }
                    }
                }
                Geom::Lines(lines) => river(&lines)?,
            };
            let label_at = d.label.map_or(label_at, |[lon, lat]| project(lon, lat));
            Some(Feature {
                key: d.key,
                name: d.name,
                aliases: d.aliases,
                kind: d.kind,
                rank: d.rank,
                label_at,
                bbox,
                fact: d.fact,
                form,
                play: Some(play),
            })
        })
        .collect()
}

fn river(lines: &[Vec<[f64; 2]>]) -> Option<(Pt, [f32; 4], Form)> {
    let lines: Vec<Vec<Pt>> =
        lines.iter().map(|l| l.iter().map(|p| project(p[0], p[1])).collect()).collect();
    let longest = lines.iter().max_by(|a, b| length(a).total_cmp(&length(b)))?;
    let label_at = middle(longest);
    let bbox = lines.iter().flatten().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| {
        [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
    });
    let mut lods = [vec![], vec![], vec![]];
    for line in &lines {
        for (lod, simple) in lods.iter_mut().zip(simplify_line(line)) {
            lod.push(simple);
        }
    }
    Some((label_at, bbox, Form::Line(lods)))
}

fn length(line: &[Pt]) -> f32 {
    line.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum()
}

/// The point half way along a line.
fn middle(line: &[Pt]) -> Pt {
    let mut left = length(line) / 2.0;
    for w in line.windows(2) {
        let step = length(w);
        if step >= left && step > 0.0 {
            let t = left / step;
            return [w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t];
        }
        left -= step;
    }
    line[line.len() / 2]
}

#[cfg(test)]
mod tests {
    use super::*;
    use Continent::*;
    use atlas_core::fixtures::{place, shape};
    use atlas_core::model::Polygon;

    fn features(files: &Files, list: List) -> Result<Vec<Feature>> {
        super::features(files, list, &[])
    }

    fn file(features: &[(&str, &str)]) -> Vec<u8> {
        let one = |(properties, geometry): &(&str, &str)| {
            format!(r#"{{"type":"Feature","properties":{{{properties}}},"geometry":{geometry}}}"#)
        };
        let all: Vec<String> = features.iter().map(one).collect();
        format!(r#"{{"type":"FeatureCollection","features":[{}]}}"#, all.join(",")).into_bytes()
    }

    fn empty() -> Files {
        let none = || file(&[]);
        Files { seas: none(), lakes: none(), rivers: none(), regions: none(), peaks: none() }
    }

    const SQUARE: &str =
        r#"{"type":"Polygon","coordinates":[[[10,10],[20,10],[20,20],[10,20],[10,10]]]}"#;

    fn line(from: f64, to: f64) -> String {
        let middle = (from + to) / 2.0;
        format!(
            r#"{{"type":"MultiLineString","coordinates":[[[{from},10],[{middle},11],[{to},10]]]}}"#
        )
    }

    fn list(text: &str) -> List {
        toml::from_str(text).unwrap()
    }

    fn names(files: &Files, text: &str) -> Vec<(String, Kind)> {
        let all = features(files, list(text)).unwrap();
        all.into_iter().map(|f| (f.name, f.kind)).collect()
    }

    #[test]
    fn classes_become_kinds() {
        let sea = |class: &str| {
            format!(r#""featurecla":"{class}","name":"{class}","scalerank":1,"ne_id":1"#)
        };
        let classes =
            ["ocean", "sea", "gulf", "bay", "strait", "channel", "sound", "river", "reef"].map(sea);
        let seas: Vec<_> = classes.iter().map(|c| (c.as_str(), SQUARE)).collect();
        let region = |class: &str| {
            format!(r#""FEATURECLA":"{class}","NAME":"Africa","SCALERANK":1,"NE_ID":2"#)
        };
        let classes = ["Range/mtn", "Desert", "Continent", "Geoarea"].map(region);
        let regions: Vec<_> = classes.iter().map(|c| (c.as_str(), SQUARE)).collect();
        let files = Files { seas: file(&seas), regions: file(&regions), ..empty() };
        let kinds: Vec<Kind> = names(&files, "").into_iter().map(|(_, kind)| kind).collect();
        use Kind::*;
        assert_eq!(kinds, [Ocean, Sea, Gulf, Bay, Strait, Strait, Strait, Range, Desert]);
    }

    #[test]
    fn keys_are_unique_even_where_the_ids_are_not() {
        let gulf = r#""featurecla":"gulf","name":"Gulf","scalerank":1,"ne_id":1"#;
        let files = Files { seas: file(&[(gulf, SQUARE), (gulf, SQUARE)]), ..empty() };
        let all = features(&files, list("")).unwrap();
        assert_eq!([&all[0].key, &all[1].key], ["gulf:1", "gulf:1:2"]);
    }

    #[test]
    fn a_lake_in_two_pieces_is_named_once() {
        let lake = r#""featurecla":"Lake","name":"Twin","scalerank":1,"ne_id":1"#;
        let files = Files { lakes: file(&[(lake, SQUARE), (lake, SQUARE)]), ..empty() };
        let all = features(&files, list("")).unwrap();
        assert_eq!([&all[0].name, &all[1].name], ["Twin", ""]);
    }

    #[test]
    fn names_are_complete_and_not_shouted() {
        let files = Files {
            seas: file(&[(
                r#""featurecla":"ocean","name":"INDIAN OCEAN","name_en":null,"scalerank":0,"ne_id":1"#,
                SQUARE,
            )]),
            lakes: file(&[
                (
                    r#""featurecla":"Lake","name":"Lake Erie","name_en":"Erie","scalerank":0,"ne_id":2"#,
                    SQUARE,
                ),
                (r#""featurecla":"Reservoir","name":null,"scalerank":3,"ne_id":3"#, SQUARE),
            ]),
            ..empty()
        };
        let all = features(&files, list("")).unwrap();
        assert_eq!(all[0].name, "Indian Ocean");
        let half = r#""featurecla":"ocean","name":"South Pacific Ocean","name_en":"Pacific Ocean","scalerank":0,"ne_id":1"#;
        let files = Files { seas: file(&[(half, SQUARE)]), ..empty() };
        assert_eq!(features(&files, list("")).unwrap()[0].name, "South Pacific Ocean");
        assert_eq!(
            (all[1].name.as_str(), &all[1].aliases[..]),
            ("Lake Erie", &["Erie".into()][..])
        );
        assert_eq!((all[2].name.as_str(), all[2].kind), ("", Kind::Reservoir), "still drawn");
        assert!(matches!(all[0].form, Form::Name) && matches!(all[1].form, Form::Area(_)));
        assert!(all[1].bbox[0] < project(11.0, 15.0)[0] && all[1].bbox[2] > project(19.0, 15.0)[0]);
    }

    #[test]
    fn peaks_have_heights_and_need_names() {
        let point = r#"{"type":"Point","coordinates":[86.9,28.0]}"#;
        let peak = |class: &str, name: &str, rank: u8| {
            format!(
                r#""featurecla":"{class}","name":{name},"elevation":8848,"scalerank":{rank},"ne_id":{rank}"#
            )
        };
        let all = [
            peak("mountain", r#""Mount Everest""#, 1),
            peak("mountain", "null", 2),
            peak("spot elevation", r#""Spot""#, 3),
            peak("mountain", r#""Minor""#, 7),
        ];
        let peaks: Vec<_> = all.iter().map(|p| (p.as_str(), point)).collect();
        let files = Files { peaks: file(&peaks), ..empty() };
        let found = features(&files, list("")).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].fact, &found[0].form), (Some(Fact::HeightM(8848)), &Form::Point));
        assert_eq!(found[0].label_at, project(86.9, 28.0));
        let raised = "[[change]]\nname = \"Minor\"\nkind = \"peak\"\nrank = 2\n";
        assert_eq!(features(&files, list(raised)).unwrap().len(), 2, "raised from rank 7");
    }

    fn rivers() -> Files {
        let river = |name: &str, en: &str, class: &str, rank: f64, number: u32| {
            format!(
                r#""featurecla":"{class}","name":"{name}","name_en":"{en}","scalerank":{rank:?},"rivernum":{number}"#
            )
        };
        let rivers = [
            (river("Donau", "Danube", "River", 3.0, 38), line(10.0, 18.0)),
            (river("Danube", "Danube", "Lake Centerline", 2.0, 25), line(18.5, 28.0)),
            (river("Colorado", "Colorado", "River", 5.0, 163), line(-114.0, -106.0)),
            (river("Colorado", "Colorado", "River", 5.0, 192), line(-102.0, -96.0)),
            (
                river("Hollow", "Hollow", "River", 1.0, 7),
                r#"{"type":"MultiLineString","coordinates":[]}"#.into(),
            ),
        ];
        let rivers: Vec<_> = rivers.iter().map(|(p, g)| (p.as_str(), g.as_str())).collect();
        Files { rivers: file(&rivers), ..empty() }
    }

    #[test]
    fn parts_of_a_river_are_joined_and_namesakes_are_not() {
        let all = features(&rivers(), list("")).unwrap();
        let names: Vec<&str> = all.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Danube", "Colorado", "Colorado"]);
        assert_eq!((all[0].rank, &all[0].aliases[..]), (2, &["Donau".to_string()][..]));
        let Form::Line(lods) = &all[0].form else { panic!() };
        assert!(lods.iter().all(|l| l.len() == 2));
        // The middle of the longer part.
        let middle = project(23.25, 11.0);
        assert!((all[0].label_at[0] - middle[0]).abs() < 0.01, "{:?}", all[0].label_at);
        assert_ne!(all[1].key, all[2].key);
    }

    #[test]
    fn a_river_that_changes_its_name_is_one() {
        let mut files = rivers();
        let text = String::from_utf8(files.rivers).unwrap();
        files.rivers = text.replacen("\"name_en\":\"Danube\"", "\"name_en\":\"Donau\"", 1).into();
        let count = |text| features(&files, list(text)).unwrap().len();
        assert_eq!((count(""), count("[rivers]\nDonau = \"Danube\"\n")), (4, 3));
    }

    #[test]
    fn the_list_changes_and_drops() {
        let text = r#"
            [[change]]
            name = "Colorado"
            kind = "river"
            near = [-110, 10]
            rename = "Colorado River"
            rank = 3
            length_km = 2334
            label = [-108, 10]
            aliases = ["Río Colorado"]
            [[change]]
            name = "Colorado"
            kind = "river"
            near = [-100, 10]
            drop = true
        "#;
        let all = features(&rivers(), list(text)).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!((all[1].name.as_str(), all[1].rank), ("Colorado River", 3));
        assert_eq!(all[1].fact, Some(Fact::LengthKm(2334)));
        assert_eq!(all[1].aliases, ["Colorado", "Río Colorado"]);
        assert_eq!(all[1].label_at, project(-108.0, 10.0));
    }

    #[test]
    fn a_change_must_match_exactly_one_feature() {
        for name in ["Colorado", "Colorodo"] {
            let text = format!("[[change]]\nname = \"{name}\"\nkind = \"river\"\nrank = 1\n");
            let error = features(&rivers(), list(&text)).unwrap_err().to_string();
            assert!(error.contains(name), "{error}");
        }
    }

    #[test]
    fn listed_places_are_points() {
        let place = |lon: f64| {
            list(&format!(
                "[[place]]\nname = \"Angel Falls\"\nkind = \"waterfall\"\nat = [{lon:?}, 5.97]\nrank = 2\nheight_m = 979\n"
            ))
        };
        let all = features(&empty(), place(-62.536)).unwrap();
        assert_eq!((all[0].kind, all[0].fact), (Kind::Waterfall, Some(Fact::HeightM(979))));
        assert_eq!(all[0].label_at, project(-62.536, 5.97));
        assert!(features(&empty(), place(200.0)).unwrap_err().to_string().contains("Angel Falls"));
    }

    fn quad(x0: f64, y0: f64, x1: f64, y1: f64) -> String {
        format!(
            r#"{{"type":"Polygon","coordinates":[[[{x0},{y0}],[{x1},{y0}],[{x1},{y1}],[{x0},{y1}],[{x0},{y0}]]]}}"#
        )
    }

    /// Africa from 0 to 30 degrees east and Asia from 30 to 60, both from 0 to 30 degrees north. Kenya is an
    /// island at 20 degrees west. Russia, which is also in Europe, is an island at 70 degrees east.
    fn located(files: Files, text: &str) -> Vec<(String, Vec<Continent>)> {
        let continent = |name: &str| {
            format!(r#""FEATURECLA":"Continent","NAME":"{name}","SCALERANK":0,"NE_ID":1"#)
        };
        let (africa, asia) = (continent("AFRICA"), continent("ASIA"));
        let (west, east) = (quad(0.0, 0.0, 30.0, 30.0), quad(30.0, 0.0, 60.0, 30.0));
        let regions = file(&[(&africa, &west), (&asia, &east)]);
        let island = |id, key: &str, x: f64| {
            let corners = [(x, 0.0), (x + 5.0, 0.0), (x + 5.0, 5.0), (x, 5.0)];
            let ring = corners.map(|(lon, lat)| project(lon, lat)).to_vec();
            let mut p = place(id, "Island", shape(vec![Polygon { rings: vec![ring] }]));
            p.key = key.into();
            p
        };
        let places = [island(0, "KEN", -20.0), island(1, "RUS", 70.0)];
        let all = super::features(&Files { regions, ..files }, list(text), &places).unwrap();
        all.into_iter().map(|f| (f.name, f.play.unwrap().continents)).collect()
    }

    fn lake_at(x: f64) -> Files {
        let lake = r#""featurecla":"Lake","name":"Lake","scalerank":1,"ne_id":1"#;
        Files { lakes: file(&[(lake, &quad(x, 1.0, x + 1.0, 2.0))]), ..empty() }
    }

    #[test]
    fn a_lake_is_in_the_continent_around_it() {
        let of = |x| located(lake_at(x), "").remove(0).1;
        assert_eq!(of(10.0), [Africa]);
        assert_eq!(of(40.0), [Asia]);
        assert_eq!(of(29.5), [Africa, Asia]);
        assert_eq!(of(-18.0), [Africa], "on an island of one continent");
        assert_eq!(of(72.0), [Asia], "on an island of a country in two");
        assert_eq!(of(-40.0), [Africa], "nowhere, but nearest to it");
    }

    #[test]
    fn a_river_needs_a_twentieth_in_a_continent() {
        let river = |beyond: usize| {
            let points: Vec<String> = (0..30)
                .map(|i| {
                    format!("[{},10]", if i < 30 - beyond { 5.0 } else { 35.0 } + i as f64 / 10.0)
                })
                .collect();
            let line = format!(r#"{{"type":"LineString","coordinates":[{}]}}"#, points.join(","));
            let river = r#""featurecla":"River","name":"Long","scalerank":1,"rivernum":1"#;
            located(Files { rivers: file(&[(river, &line)]), ..empty() }, "").remove(0).1
        };
        assert_eq!(river(1), [Africa]);
        assert_eq!(river(3), [Africa, Asia]);
    }

    fn sea(name: &str) -> String {
        format!(r#""featurecla":"sea","name":"{name}","scalerank":1,"ne_id":1"#)
    }

    #[test]
    fn a_sea_is_in_every_continent_that_it_touches() {
        let touching = |quad: String| {
            located(Files { seas: file(&[(&sea("Sea"), &quad)]), ..empty() }, "").remove(0).1
        };
        assert_eq!(touching(quad(0.0, 30.0, 60.0, 40.0)), [Africa, Asia]);
        assert_eq!(touching(quad(-30.0, 0.0, -20.0, 5.0)), [Africa], "an island");
        assert_eq!(touching(quad(60.0, 0.0, 65.0, 30.0)), [Asia]);
    }

    #[test]
    fn continents_can_be_set_by_hand() {
        let change = "[[change]]\nname = \"Lake\"\nkind = \"lake\"\ncontinents = [\"oceania\"]\n";
        assert_eq!(located(lake_at(10.0), change)[0].1, [Oceania]);
        let wrong = list(&change.replace("oceania", "atlantis"));
        let error = features(&lake_at(10.0), wrong).unwrap_err().to_string();
        assert!(error.contains("atlantis"), "{error}");
    }

    #[test]
    fn seas_have_outlines_and_lakes_keep_theirs() {
        let files = Files { seas: file(&[(&sea("Sea"), SQUARE)]), ..lake_at(1.0) };
        let all = features(&files, list("")).unwrap();
        let outline = |i: usize| all[i].play.as_ref().unwrap().outline[2].len();
        assert_eq!((outline(0), outline(1)), (1, 0));
        assert!(all.iter().all(|f| f.areas(2).len() == 1));
    }

    #[test]
    fn long_edges_follow_the_curve_of_the_globe() {
        let (west, east) = (quad(120.0, 0.0, 150.0, 60.0), quad(150.0, 0.0, 180.0, 60.0));
        let (a, b) = (sea("West Sea"), sea("East Sea"));
        let files = Files { seas: file(&[(&a, &west), (&b, &east)]), ..empty() };
        let all = features(&files, list("")).unwrap();
        let on_edge = |i: usize, lon: f64| {
            let ring = &all[i].areas(2)[0].rings[0];
            let near = |p: &&Pt| {
                let lat = (0..=600).map(|l| project(lon, f64::from(l) / 10.0));
                lat.map(|q| (p[0] - q[0]).hypot(p[1] - q[1])).fold(f32::MAX, f32::min) < 1e-3
            };
            ring.iter().filter(near).count()
        };
        assert!(on_edge(1, 180.0) > 8, "{} points", on_edge(1, 180.0));
        assert_eq!(on_edge(0, 150.0), on_edge(1, 150.0), "neighbours keep the same border");
    }

    #[test]
    fn parts_name_their_whole() {
        let names = ["Middle Sea", "East Sea", "Gulf Sea"].map(sea);
        let twins = [&names[0], &names[1], &names[2], &names[2]].map(|n| (n.as_str(), SQUARE));
        let parts = |seas: &[(&str, &str)], text: &str| {
            let files = Files { seas: file(seas), ..empty() };
            features(&files, list(&format!("[parts]\n{text}")))
        };
        let chain = "\"Middle Sea\" = [\"East Sea\"]\n\"East Sea\" = [\"Gulf Sea\"]";
        let all = parts(&twins[..3], chain).unwrap();
        let wholes: Vec<_> = all.iter().map(|f| f.play.as_ref().unwrap().part_of).collect();
        assert_eq!(wholes, [None, Some(FeatureId(0)), Some(FeatureId(1))]);
        let wrong = [
            (&twins[..3], "\"Middle Sea\" = [\"Lost Sea\"]", "Lost Sea"),
            (&twins[..], "\"Gulf Sea\" = [\"East Sea\"]", "Gulf Sea"),
            (
                &twins[..3],
                "\"Middle Sea\" = [\"East Sea\"]\n\"East Sea\" = [\"Middle Sea\"]",
                "circle",
            ),
            (
                &twins[..3],
                "\"Middle Sea\" = [\"Gulf Sea\"]\n\"East Sea\" = [\"Gulf Sea\"]",
                "Gulf Sea",
            ),
        ];
        let both = parts(&twins[..], "\"Middle Sea\" = [\"Gulf Sea\"]").unwrap();
        let wholes: Vec<_> = both.iter().map(|f| f.play.as_ref().unwrap().part_of).collect();
        assert_eq!(wholes, [None, None, Some(FeatureId(0)), Some(FeatureId(0))], "namesakes");
        for (seas, text, named) in wrong {
            let error = parts(seas, text).unwrap_err().to_string();
            assert!(error.contains(named), "{text}: {error}");
        }
    }

    #[test]
    fn lakes_have_parts_too_but_not_seas() {
        let lake = |name| format!(r#""featurecla":"Lake","name":"{name}","scalerank":1,"ne_id":1"#);
        let (big, arm, sea) = (lake("Big"), lake("Arm"), sea("Sea"));
        let files = Files {
            lakes: file(&[(&big, SQUARE), (&arm, SQUARE)]),
            seas: file(&[(&sea, SQUARE)]),
            ..empty()
        };
        let all = features(&files, list("[parts]\nBig = ['Arm']")).unwrap();
        let of = |name: &str| all.iter().position(|f| f.name == name).unwrap();
        let whole = all[of("Arm")].play.as_ref().unwrap().part_of;
        assert_eq!(whole, Some(FeatureId(of("Big") as u16)));
        let error = features(&files, list("[parts]\nBig = ['Sea']")).unwrap_err().to_string();
        assert!(error.contains("Sea"), "{error}");
    }

    #[test]
    fn rivers_have_parts_too() {
        let mut files = rivers();
        let text = String::from_utf8(files.rivers).unwrap();
        files.rivers = text.replacen("Colorado", "Upper", 2).into();
        let all = features(&files, list("[parts]\nDanube = ['Upper']")).unwrap();
        let of = |name: &str| all.iter().position(|f| f.name == name).unwrap();
        let whole = all[of("Upper")].play.as_ref().unwrap().part_of;
        assert_eq!(whole, Some(FeatureId(of("Danube") as u16)));
    }

    #[test]
    fn a_feature_in_no_continent_is_kept() {
        let change = "[[change]]\nname = 'Danube'\nkind = 'river'\ncontinents = []";
        let all = features(&rivers(), list(change)).unwrap();
        assert_eq!(all[0].play.as_ref().unwrap().continents, []);
    }

    /// Run in release mode.
    #[test]
    #[ignore = "needs the downloaded Natural Earth files"]
    fn the_real_list_fits_the_real_files() {
        let file = std::fs::read(crate::repo().join("assets/world.ecu")).unwrap();
        let all = build(&atlas_core::format::decode(&file).unwrap().places).unwrap();
        assert!(all.iter().all(Feature::is_sound));
        for layer in Layer::ALL {
            let count = all.iter().filter(|f| f.kind.layer() == layer).count();
            assert!(count >= 40, "{layer:?} has {count}");
        }
        let mut names: HashMap<&str, Vec<&str>> = HashMap::new();
        all.iter().for_each(|f| names.entry(&f.key).or_default().push(&f.name));
        names.retain(|_, names| names.len() > 1);
        assert!(names.is_empty(), "keys are not unique: {names:?}");
        let named: Vec<&Feature> = all.iter().filter(|f| !f.name.is_empty()).collect();
        let near = |a: &Feature, b: &Feature| {
            let d = [0, 1].map(|i| a.label_at[i] - b.label_at[i]);
            d[0].hypot(d[1]) < 0.02 // About 130 km.
        };
        let mut twins = Vec::new();
        for (i, a) in named.iter().enumerate() {
            let same = |b: &&&Feature| b.name == a.name && b.kind == a.kind && near(a, b);
            twins.extend(named[i + 1..].iter().find(same).map(|b| (&a.name, a.rank, b.rank)));
        }
        assert!(twins.is_empty(), "there twice: {twins:?}");
    }
}
