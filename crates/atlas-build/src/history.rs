//! States of earlier years, from Cliopatria and a list kept by hand.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;

use anyhow::{Context, Result, bail, ensure};
use atlas_core::continents::Continent;
use atlas_core::history::{Era, State, YEARS, YEARS_WITH_CONTINENTS};
use atlas_core::model::{FILL_COLORS, PlaceId, Pt, Shape};
use geo::orient::Direction;
use geo::{
    Area, BooleanOps, BoundingRect, Buffer, ChamberlainDuquetteArea, Contains, Coord, Distance,
    Euclidean, Intersects, LineString, MultiPolygon, Orient, Polygon, Rect, Simplify, unary_union,
};
use rstar::RTree;
use rstar::primitives::{GeomWithData, Line};
use serde::Deserialize;

use crate::borders::{Today, grow, without_hairs};
use crate::descriptions::Texts;
use crate::locator::Locator;
use crate::natural_earth::Geometry;
use crate::topology::build_shapes;

type Areas = MultiPolygon<f64>;
/// Today's places by key.
type Land = Vec<(String, Areas)>;

/// `data/history.toml`.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct List {
    /// Which state rules the members of a group.
    #[serde(default)]
    rulers: BTreeMap<String, String>,
    #[serde(default)]
    change: Vec<Change>,
    #[serde(default)]
    add: Vec<Added>,
    /// By year, the keys of today's places that rightly have no state.
    #[serde(default)]
    gaps: BTreeMap<String, Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    /// As in the source.
    name: String,
    /// Every year that has the name if there are none.
    years: Option<Vec<i32>>,
    /// Empty for none.
    ruler: Option<String>,
    /// States that end up with the same name become one.
    rename: Option<String>,
    article: Option<String>,
    qid: Option<String>,
    from: Option<i32>,
    /// `TODAY` if it still exists.
    to: Option<i32>,
    /// Keys of today's places that it has besides its outline in the source.
    #[serde(default)]
    places: Vec<String>,
    /// Smaller parts are mistakes of the source, and go to the state around them.
    least_km2: Option<f64>,
    /// Instead of those that its land says.
    continents: Option<Vec<String>>,
    #[serde(default)]
    drop: bool,
}

/// A state that the source lacks. It takes its land from the others.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Added {
    name: String,
    years: Vec<i32>,
    article: String,
    qid: String,
    from: i32,
    to: Option<i32>,
    ruler: Option<String>,
    /// Either the outline of a state of the source,
    like: Option<Like>,
    /// or keys of today's places.
    #[serde(default)]
    places: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Like {
    name: String,
    year: i32,
}

pub fn eras(
    source: &[u8],
    list: &List,
    land: &[(String, Areas)],
    texts: &Texts,
) -> Result<Vec<Era>> {
    let drafts = all_drafts(source, list, land)?;
    let named = drafts.iter().flat_map(|(_, all)| all).map(|d| &d.article);
    let lacking: BTreeSet<&str> =
        named.filter(|a| !texts.contains_key(*a)).map(String::as_str).collect();
    let lacking: Vec<&str> = lacking.into_iter().collect();
    ensure!(lacking.is_empty(), "no descriptions from the articles: {}", lacking.join(", "));
    let coast = Coast::new(land);
    // The latest first, as they take the longest.
    let latest_first: Vec<_> = drafts.iter().rev().collect();
    let mut eras = crate::http::parallel(&latest_first, 6, |(year, drafts)| {
        finish(*year, drafts, &coast, texts).with_context(|| format!("the year {year}"))
    })?;
    eras.reverse();
    Ok(eras)
}

/// The states of every year with the corrections, before their shapes are finished.
fn all_drafts(
    source: &[u8],
    list: &List,
    land: &[(String, Areas)],
) -> Result<Vec<(i32, Vec<Draft>)>> {
    let records = read(source)?;
    let mut drafts = Vec::new();
    for year in YEARS {
        drafts.push((year, drafts_of(&records, list, land, year)?));
    }
    check_list(&records, list, &drafts)?;
    Ok(drafts)
}

#[derive(Deserialize)]
struct Collection {
    features: Vec<Feature>,
}

#[derive(Deserialize)]
struct Feature {
    properties: Record,
    geometry: Geometry,
}

/// A state during some years.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Record {
    name: String,
    from_year: i32,
    to_year: i32,
    #[serde(rename = "Type")]
    kind: String,
    #[serde(default)]
    wikipedia: String,
    #[serde(default)]
    wikidata: String,
    #[serde(default)]
    member_of: String,
    #[serde(skip, default = "nothing")]
    geom: Areas,
}

fn nothing() -> Areas {
    MultiPolygon(vec![])
}

impl Record {
    fn covers(&self, year: i32) -> bool {
        (self.from_year..=self.to_year).contains(&year)
    }

    fn groups(&self) -> impl Iterator<Item = &str> {
        self.member_of.split(';').map(str::trim)
    }
}

/// The last year of the source, which stands for today.
const TODAY: i32 = 2024;

/// Every state of the source, without the groups and relations that lie over them.
fn read(source: &[u8]) -> Result<Vec<Record>> {
    let all: Collection = serde_json::from_slice(source).context("reading the states")?;
    let records = all.features.into_iter();
    let records = records.map(|f| Record { geom: f.geometry.into(), ..f.properties });
    Ok(records.filter(|r| !r.name.starts_with('(') && r.kind != "RELATION").collect())
}

/// A state before its shape is finished.
#[derive(Clone)]
struct Draft {
    name: String,
    article: String,
    qid: String,
    from: i32,
    to: Option<i32>,
    ruler: Option<String>,
    geom: Areas,
    /// Only if the list says so.
    continents: Vec<Continent>,
}

/// The states of a year in the order of their names, with the corrections.
fn drafts_of(
    records: &[Record],
    list: &List,
    land: &[(String, Areas)],
    year: i32,
) -> Result<Vec<Draft>> {
    let mut found: BTreeMap<&str, Vec<&Record>> = BTreeMap::new();
    for r in records.iter().filter(|r| r.covers(year)) {
        found.entry(&r.name).or_default().push(r);
    }
    let mut drafts: BTreeMap<String, Draft> = BTreeMap::new();
    let mut given: Vec<(String, Vec<&String>)> = Vec::new();
    let mut specks = Vec::new();
    for (name, parts) in found {
        let namesakes = || records.iter().filter(|r| r.name == name);
        let last = namesakes().map(|r| r.to_year).max().unwrap_or(year);
        let ruler = parts.iter().flat_map(|r| r.groups()).find_map(|g| list.rulers.get(g));
        let mut draft = Draft {
            name: name.into(),
            article: parts[0].wikipedia.clone(),
            qid: parts[0].wikidata.clone(),
            from: namesakes().map(|r| r.from_year).min().unwrap_or(year),
            to: (last < TODAY).then_some(last),
            ruler: ruler.cloned(),
            geom: join(parts.iter().map(|r| &r.geom)),
            continents: vec![],
        };
        let mut dropped = false;
        let mut places_of: Vec<&String> = Vec::new();
        for c in list.change.iter().filter(|c| c.name == name && c.applies(year)) {
            dropped |= c.drop;
            c.apply(&mut draft);
            if let Some(ids) = &c.continents {
                draft.continents = crate::geography::continents(ids)?;
                ensure!(!ids.is_empty(), "{} must be in a continent", c.name);
            }
            if let Some(least) = c.least_km2 {
                let (keep, small): (Vec<_>, Vec<_>) =
                    draft.geom.0.into_iter().partition(|p| km2(p) >= least);
                draft.geom = MultiPolygon(keep);
                specks.extend(small);
            }
            places_of.extend(&c.places);
        }
        if dropped {
            continue;
        }
        // Under the last name, as another correction may change it.
        if !places_of.is_empty() {
            given.push((draft.name.clone(), places_of));
        }
        match drafts.get_mut(&draft.name) {
            Some(same) => {
                same.geom = same.geom.union(&draft.geom);
                same.from = same.from.min(draft.from);
                same.continents.extend(draft.continents);
                same.to = same.to.zip(draft.to).map(|(a, b)| a.max(b));
            }
            None => _ = drafts.insert(draft.name.clone(), draft),
        }
    }
    for speck in specks {
        let near = MultiPolygon(vec![speck.clone()]).buffer(SPECK_REACH);
        let shared = |d: &Draft| d.geom.intersection(&near).unsigned_area();
        let around = drafts.values_mut().filter(|d| meet(&d.geom, &near));
        let around = around.map(|d| (shared(d), d)).filter(|(area, _)| *area > 0.0);
        if let Some((_, d)) = around.max_by(|a, b| a.0.total_cmp(&b.0)) {
            d.geom = d.geom.union(&MultiPolygon(vec![speck]));
        }
    }
    let take = |drafts: &mut BTreeMap<String, Draft>, taken: &Areas| {
        for other in drafts.values_mut().filter(|d| meet(&d.geom, taken)) {
            other.geom = other.geom.difference(taken);
        }
    };
    for (name, keys) in given {
        let geom = places(land, &keys)?;
        take(&mut drafts, &around(land, &keys, &geom));
        if let Some(d) = drafts.get_mut(&name) {
            d.geom = d.geom.union(&geom);
        }
    }
    for a in list.add.iter().filter(|a| a.years.contains(&year)) {
        let (draft, taken) = a.draft(records, land)?;
        take(&mut drafts, &taken);
        let known = drafts.insert(a.name.clone(), draft);
        ensure!(known.is_none(), "{} is already there in {year}", a.name);
    }
    // A group rules its members only while its ruler exists, and the ruler not itself.
    let names: BTreeSet<String> = drafts.keys().cloned().collect();
    for d in drafts.values_mut() {
        d.ruler = d.ruler.take().filter(|r| *r != d.name && names.contains(r));
    }
    Ok(drafts.into_values().collect())
}

/// Several areas as one. `unary_union` loses those whose rings run another way than the first one's.
pub fn join<'a>(areas: impl IntoIterator<Item = &'a Areas>) -> Areas {
    let areas: Vec<Areas> = areas.into_iter().map(|a| a.orient(Direction::Default)).collect();
    unary_union(&areas)
}

/// Some of today's places as one area.
fn places(land: &[(String, Areas)], keys: &[&String]) -> Result<Areas> {
    for key in keys {
        ensure!(land.iter().any(|(k, _)| k == *key), "there is no place {key}");
    }
    Ok(join(land.iter().filter(|(key, _)| keys.contains(&key)).map(|(_, g)| g)))
}

/// Places of today with the water in front of them, where coarse outlines of others would otherwise remain.
fn around(land: &[(String, Areas)], keys: &[&String], places: &Areas) -> Areas {
    let around = places.buffer(REACH);
    let others = land.iter().filter(|(key, _)| !keys.contains(&key)).map(|(_, g)| g);
    around.difference(&join(others.filter(|g| meet(g, &around))))
}

impl Change {
    fn applies(&self, year: i32) -> bool {
        self.years.as_ref().is_none_or(|years| years.contains(&year))
    }

    fn apply(&self, d: &mut Draft) {
        let set = |to: &mut String, from: &Option<String>| {
            if let Some(from) = from {
                to.clone_from(from);
            }
        };
        set(&mut d.name, &self.rename);
        set(&mut d.article, &self.article);
        set(&mut d.qid, &self.qid);
        if let Some(ruler) = &self.ruler {
            d.ruler = Some(ruler.clone()).filter(|r| !r.is_empty());
        }
        d.from = self.from.unwrap_or(d.from);
        d.to = self.to.or(d.to).filter(|to| *to < TODAY);
    }
}

impl Added {
    /// The state, and what no other state may keep.
    fn draft(&self, records: &[Record], land: &[(String, Areas)]) -> Result<(Draft, Areas)> {
        let (geom, taken) = match (&self.like, &self.places[..]) {
            (Some(like), []) => {
                let same = |r: &&Record| r.name == like.name && r.covers(like.year);
                let geom = join(records.iter().filter(same).map(|r| &r.geom));
                (geom.clone(), geom)
            }
            (None, keys @ [_, ..]) => {
                let keys: Vec<&String> = keys.iter().collect();
                let geom = places(land, &keys)?;
                let taken = around(land, &keys, &geom);
                (geom, taken)
            }
            _ => bail!("{} needs either `like` or `places`", self.name),
        };
        ensure!(!geom.0.is_empty(), "nothing is like {}", self.name);
        let draft = Draft {
            name: self.name.clone(),
            article: self.article.clone(),
            qid: self.qid.clone(),
            from: self.from,
            to: self.to,
            ruler: self.ruler.clone(),
            geom,
            continents: vec![],
        };
        Ok((draft, taken))
    }
}

/// Refuses corrections that match nothing.
fn check_list(records: &[Record], list: &List, drafts: &[(i32, Vec<Draft>)]) -> Result<()> {
    let mut wrong = Vec::new();
    let has = |year: i32, name: &str| {
        drafts.iter().any(|(y, all)| *y == year && all.iter().any(|d| d.name == name))
    };
    let shown = |r: &&Record| YEARS.iter().any(|y| r.covers(*y));
    for (group, ruler) in &list.rulers {
        if !records.iter().filter(shown).any(|r| r.groups().any(|g| g == group)) {
            wrong.push(format!("no state is in the group {group}"));
        }
        if !YEARS.iter().any(|y| has(*y, ruler)) {
            wrong.push(format!("{ruler}, the ruler of {group}, is never there"));
        }
    }
    for c in &list.change {
        let exists = |y: &i32| records.iter().any(|r| r.name == c.name && r.covers(*y));
        let years = match &c.years {
            Some(years) => years.clone(),
            None => YEARS.into_iter().filter(exists).collect(),
        };
        if years.is_empty() || !years.iter().all(|y| YEARS.contains(y) && exists(y)) {
            wrong.push(format!("{} is not there in every year to change", c.name));
        }
        let matters = |y: &i32| YEARS_WITH_CONTINENTS.contains(y);
        if c.continents.is_some() && !years.iter().any(matters) {
            wrong.push(format!("the continents of {} matter in no year", c.name));
        }
        if let Some(ruler) = c.ruler.as_ref().filter(|r| !r.is_empty()) {
            let absent = years.iter().filter(|y| !has(**y, ruler));
            wrong.extend(absent.map(|y| format!("{ruler}, to rule {}, is absent in {y}", c.name)));
        }
    }
    for a in &list.add {
        if a.years.is_empty() || !a.years.iter().all(|y| YEARS.contains(y)) {
            wrong.push(format!("{} is added to years without a map", a.name));
        }
        if let Some(ruler) = &a.ruler {
            let absent = a.years.iter().filter(|y| !has(**y, ruler));
            wrong.extend(absent.map(|y| format!("{ruler}, to rule {}, is absent in {y}", a.name)));
        }
    }
    ensure!(wrong.is_empty(), "the list of states is wrong:\n{}", wrong.join("\n"));
    Ok(())
}

/// How far states reach past the coast, in degrees. The outlines of the source miss today's coast by less.
const REACH: f64 = 0.3;
/// The years whose islands all belonged to somebody.
const MODERN: [i32; 3] = [1914, 1938, 1989];
const SMALL_ISLAND_KM2: f64 = 5_000.0;
/// How far around a speck to look for its state, in degrees.
const SPECK_REACH: f64 = 0.1;
/// How far an island may be from its state, in degrees.
const ISLAND_REACH: f64 = 1.0;

/// How far apart the outlines of neighbours may be in the source, in degrees.
const GAP: f64 = 0.15;

struct Coast {
    /// Today's land.
    land: Areas,
    /// Today's land without a strip along the coast.
    inland: Areas,
    islands: Vec<Polygon<f64>>,
    today: Today,
}

impl Coast {
    fn new(places: &[(String, Areas)]) -> Self {
        let land = join(places.iter().map(|(_, g)| g));
        let small = |p: &&Polygon<f64>| km2(p) < SMALL_ISLAND_KM2;
        Self {
            // Little islands vanish anyway, and the strip need not be exact.
            inland: land.simplify(REACH / 20.0).buffer(-REACH),
            islands: land.0.iter().filter(small).cloned().collect(),
            today: Today::new(places),
            land,
        }
    }
}

fn finish(year: i32, drafts: &[Draft], coast: &Coast, texts: &Texts) -> Result<Era> {
    let mut geoms: Vec<Areas> = drafts.iter().map(|d| d.geom.clone()).collect();
    separate(&mut geoms);
    coast.today.follow(&mut geoms);
    for (geom, d) in geoms.iter().zip(drafts) {
        ensure!(!geom.0.is_empty(), "nothing is left of {}", d.name);
    }
    if MODERN.contains(&year) {
        fill_islands(&mut geoms, &coast.islands);
    }
    // Only for how far apart they are, which need not be exact.
    let before: Vec<Areas> = geoms.iter().map(|g| g.simplify(GAP / 20.0)).collect();
    reach_out(&mut geoms, &coast.inland);
    let mut built = build_shapes(&geoms);
    // Names belong on land, where they can be clicked, and not on what reaches past the coast.
    let cut: Vec<Areas> = geoms.iter().map(|g| g.intersection(&near(&coast.land, g))).collect();
    for (shape, on_land) in built.shapes.iter_mut().zip(build_shapes(&cut).shapes) {
        if !on_land.lods[2].is_empty() {
            shape.label_at = on_land.label_at;
        }
    }
    let position = |name: &String| drafts.iter().position(|d| d.name == *name);
    let rulers: Vec<Option<usize>> =
        drafts.iter().map(|d| d.ruler.as_ref().and_then(position)).collect();
    let colors = colours(&built.neighbours, &rulers);
    let id = |i: usize| PlaceId(i as u16);
    // Those that only meet at sea, once they reach past their coasts, are no neighbours.
    let on_land = |i: usize| {
        let near = |n: &usize| Euclidean.distance(&before[i], &before[*n]) < GAP;
        built.neighbours[i].iter().copied().filter(near).collect::<Vec<_>>()
    };
    let states = drafts.iter().zip(built.shapes).enumerate().map(|(i, (d, shape))| State {
        name: d.name.clone(),
        qid: d.qid.clone(),
        article: d.article.clone(),
        from: d.from,
        to: d.to,
        ruler: rulers[i].map(id),
        description: texts.get(&d.article).map(|t| t.text.clone()).unwrap_or_default(),
        neighbours: on_land(i).into_iter().map(id).collect(),
        shape,
        color: colors[i],
        continents: d.continents.clone(),
        capital: None,
        capital_at: None,
        flag_png: None,
        flag_undated: false,
    });
    let era = Era { year, states: states.collect() };
    era.validate().map_err(anyhow::Error::msg)?;
    Ok(era)
}

/// About how many points to look at in every state.
const SAMPLES: f32 = 2_000.0;

/// Where states are, unless the list has said so.
fn set_continents(eras: &mut [Era], locator: &Locator) -> Result<()> {
    for era in eras {
        let matters = YEARS_WITH_CONTINENTS.contains(&era.year);
        for s in &mut era.states {
            if !matters {
                s.continents.clear();
            } else if s.continents.is_empty() {
                s.continents = locator.of_land(&on_land(&s.shape, locator));
                ensure!(!s.continents.is_empty(), "{} is in no continent in {}", s.name, era.year);
            }
        }
    }
    Ok(())
}

/// Points spread evenly over the land of a state. The projection keeps areas.
fn on_land(shape: &Shape, locator: &Locator) -> Vec<Pt> {
    let boxes: Vec<_> = shape.lods[2].iter().map(|p| (p.bbox(), p)).collect();
    let size = |[x0, y0, x1, y1]: [f32; 4]| (x1 - x0) * (y1 - y0);
    let step = (boxes.iter().map(|(b, _)| size(*b)).sum::<f32>() / SAMPLES).sqrt();
    let along = |from: f32, to: f32| {
        // On one grid for all parts, so that islands smaller than a step count by chance and not always.
        let first = (from / step).ceil() as i32;
        (first..).map(move |i| i as f32 * step).take_while(move |x| *x <= to)
    };
    let mut points = Vec::new();
    for ([x0, y0, x1, y1], polygon) in boxes {
        for x in along(x0, x1) {
            points.extend(along(y0, y1).map(|y| [x, y]).filter(|p| polygon.contains(*p)));
        }
    }
    points.retain(|p| locator.is_land(*p));
    if points.is_empty() {
        points.push(shape.label_at);
    }
    points
}

fn km2(p: &Polygon<f64>) -> f64 {
    p.chamberlain_duquette_unsigned_area() / 1e6
}

/// Whether the boxes around two areas meet.
pub fn meet(a: &Areas, b: &Areas) -> bool {
    a.bounding_rect().zip(b.bounding_rect()).is_some_and(|(a, b)| a.intersects(&b))
}

/// Positions from the smallest area to the largest.
fn by_size(geoms: &[Areas]) -> Vec<usize> {
    let sizes: Vec<f64> = geoms.iter().map(Area::unsigned_area).collect();
    let mut order: Vec<usize> = (0..geoms.len()).collect();
    order.sort_by(|a, b| sizes[*a].total_cmp(&sizes[*b]));
    order
}

/// Where states overlap, the smaller one keeps the land.
fn separate(geoms: &mut [Areas]) {
    let order = by_size(geoms);
    for (n, &big) in order.iter().enumerate() {
        for &small in &order[..n] {
            if meet(&geoms[big], &geoms[small]) {
                geoms[big] = geoms[big].difference(&geoms[small]);
            }
        }
    }
}

/// Gives small islands that no state touches to the nearest one.
fn fill_islands(geoms: &mut [Areas], islands: &[Polygon<f64>]) {
    let edges = geoms.iter().enumerate().flat_map(|(i, geom)| {
        let lines = geom.0.iter().flat_map(|p| {
            std::iter::once(p.exterior()).chain(p.interiors()).flat_map(|ring| ring.lines())
        });
        lines.map(move |l| {
            GeomWithData::new(Line::new([l.start.x, l.start.y], [l.end.x, l.end.y]), i)
        })
    });
    let edges = RTree::bulk_load(edges.collect());
    let mut found: Vec<Vec<Polygon<f64>>> = vec![vec![]; geoms.len()];
    for island in islands {
        let area = MultiPolygon(vec![island.clone()]);
        if geoms.iter().any(|g| meet(g, &area) && g.intersects(island)) {
            continue;
        }
        let nearest = island
            .exterior()
            .0
            .iter()
            .filter_map(|c| edges.nearest_neighbor_iter_with_distance_2([c.x, c.y]).next());
        let nearest = nearest.min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((edge, distance2)) = nearest
            && distance2 <= ISLAND_REACH * ISLAND_REACH
        {
            found[edge.data].push(island.clone());
        }
    }
    for (geom, islands) in geoms.iter_mut().zip(found) {
        geom.0.extend(islands);
    }
}

/// How much of its surroundings `near` keeps, in degrees.
const MARGIN: f64 = 0.1;

/// What `land` has in the box around `area`, as comparing with whole continents takes long. What leaves
/// the box may run back and forth along its edge, so this is only for comparing it with `area`.
pub fn near(land: &Areas, area: &Areas) -> Areas {
    let Some(bounds) = area.bounding_rect() else { return MultiPolygon(vec![]) };
    let margin = Coord { x: MARGIN, y: MARGIN };
    let bounds = Rect::new(bounds.min() - margin, bounds.max() + margin);
    let crop = |p: &Polygon<f64>| {
        let around = p.bounding_rect().filter(|r| r.intersects(&bounds))?;
        if bounds.contains(&around) {
            return Some(p.clone());
        }
        let holes = p.interiors().iter().map(|ring| crop_ring(ring, bounds));
        Some(Polygon::new(crop_ring(p.exterior(), bounds), holes.collect()))
    };
    let cropped = land.0.iter().filter_map(crop);
    cropped.filter(|p| !p.exterior().0.is_empty()).collect()
}

/// Cuts a ring at each side of a box in turn.
fn crop_ring(ring: &LineString<f64>, bounds: Rect<f64>) -> LineString<f64> {
    let (low, high) = (bounds.min(), bounds.max());
    let mut points = ring.0.clone();
    // How far inside of each side a point is.
    let sides: [&dyn Fn(Coord<f64>) -> f64; 4] =
        [&|c| c.x - low.x, &|c| high.x - c.x, &|c| c.y - low.y, &|c| high.y - c.y];
    for inside in sides {
        let mut out = Vec::new();
        for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
            let (from, to) = (inside(*a), inside(*b));
            if from >= 0.0 {
                out.push(*a);
            }
            if (from >= 0.0) != (to >= 0.0) {
                out.push(*a + (*b - *a) * (from / (from - to)));
            }
        }
        points = out;
    }
    LineString(points)
}

/// Lets states reach past the coast, so that they can be cut exactly there. The larger ones go first.
fn reach_out(geoms: &mut [Areas], inland: &Areas) {
    let world = Rect::new((-180.0, -90.0), (180.0, 90.0)).to_polygon();
    for i in by_size(geoms).into_iter().rev() {
        // The outline itself stays exact, and how far it reaches need not be.
        let mut more = grow(&geoms[i], REACH).intersection(&world);
        more = more.difference(&near(inland, &more));
        let others = geoms.iter().enumerate().filter(|(j, _)| *j != i);
        let others: Areas = others.flat_map(|(_, other)| near(other, &more)).collect();
        // Hairs along the others would multiply with every state.
        more = without_hairs(more.difference(&others));
        geoms[i] = geoms[i].union(&more);
    }
}

const ORDERS: usize = 1_000;

/// A colour for every state. Those with the same topmost ruler share one, and neighbours of different
/// rulers differ where possible.
fn colours(neighbours: &[Vec<usize>], rulers: &[Option<usize>]) -> Vec<u8> {
    let count = neighbours.len();
    let top = |mut i: usize| {
        // No more steps than states, in case some rule each other.
        for _ in 0..count {
            i = rulers[i].unwrap_or(i);
        }
        i
    };
    let family: Vec<usize> = (0..count).map(top).collect();
    let mut near: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); count];
    for (i, all) in neighbours.iter().enumerate() {
        near[family[i]].extend(all.iter().map(|n| family[*n]).filter(|f| *f != family[i]));
    }
    let mut order: Vec<usize> = (0..count).filter(|i| family[*i] == *i).collect();
    order.sort_by_key(|i| std::cmp::Reverse(near[*i].len()));
    let mut random = 0x9e37_79b9_7f4a_7c15u64;
    let mut best: Option<(usize, Vec<u8>)> = None;
    for _ in 0..ORDERS {
        let chosen = greedy(&order, &near, count);
        let clashes = clashes(&near, &chosen);
        if best.as_ref().is_none_or(|(least, _)| clashes < *least) {
            best = Some((clashes, chosen));
        }
        if clashes == 0 {
            break;
        }
        for i in (1..order.len()).rev() {
            // Xorshift, which is random enough here and the same every time.
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            order.swap(i, (random % (i as u64 + 1)) as usize);
        }
    }
    let chosen = best.map(|(_, chosen)| chosen).unwrap_or_default();
    family.iter().map(|f| chosen[*f]).collect()
}

/// Takes the least used colour that no neighbour has, or else the one that the fewest have.
fn greedy(order: &[usize], near: &[BTreeSet<usize>], count: usize) -> Vec<u8> {
    let mut chosen: Vec<Option<u8>> = vec![None; count];
    let mut used = [0usize; FILL_COLORS as usize];
    for &i in order {
        let taken = |c: u8| near[i].iter().filter(|n| chosen[**n] == Some(c)).count();
        let slot = (0..FILL_COLORS).min_by_key(|c| (taken(*c), used[*c as usize])).unwrap_or(0);
        used[slot as usize] += 1;
        chosen[i] = Some(slot);
    }
    chosen.into_iter().map(|c| c.unwrap_or(0)).collect()
}

/// How many pairs of neighbours have the same colour.
fn clashes(near: &[BTreeSet<usize>], chosen: &[u8]) -> usize {
    let same = |(i, all): (usize, &BTreeSet<usize>)| {
        all.iter().filter(|n| **n > i && chosen[**n] == chosen[i]).count()
    };
    near.iter().enumerate().map(same).sum()
}

fn unzip(archive: &[u8]) -> Result<Vec<u8>> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(archive))?;
    let names: Vec<String> = archive.file_names().map(String::from).collect();
    let wanted = |n: &&String| n.ends_with(".geojson") && !n.starts_with("__MACOSX");
    let name = names.iter().find(wanted).context("the archive has no GeoJSON")?;
    let mut out = Vec::new();
    archive.by_name(name)?.read_to_end(&mut out)?;
    Ok(out)
}

/// The source, the list, and today's places.
fn inputs() -> Result<(Vec<u8>, List, Land)> {
    let source = unzip(&crate::sources()?.history.get(crate::cache_dir())?)?;
    let list = crate::read_toml(&crate::repo().join("data/history.toml"))?;
    let places = crate::world::drafts()?.places;
    Ok((source, list, places.into_iter().map(|p| (p.key, p.geom)).collect()))
}

/// What to ask about a state of a year.
pub struct Subject {
    pub name: String,
    pub article: String,
    pub qid: String,
}

/// The states of a year, in order.
pub fn subjects(year: i32) -> Result<Vec<Subject>> {
    let (source, list, land) = inputs()?;
    let all = all_drafts(&source, &list, &land)?.into_iter().filter(|(y, _)| *y == year);
    let subject = |d: Draft| Subject { name: d.name, article: d.article, qid: d.qid };
    Ok(all.flat_map(|(_, drafts)| drafts).map(subject).collect())
}

/// The titles of the articles about all states.
pub fn articles() -> Result<Vec<String>> {
    let (source, list, land) = inputs()?;
    let drafts = all_drafts(&source, &list, &land)?;
    let titles = drafts.into_iter().flat_map(|(_, all)| all).map(|d| d.article);
    let titles: BTreeSet<String> = titles.collect();
    Ok(titles.into_iter().collect())
}

/// All years from the downloaded files and the lists, with a report of each. Then the credits of flags.
pub fn build() -> Result<(Vec<Era>, Vec<String>)> {
    let (source, list, land) = inputs()?;
    let texts: Texts = crate::read_toml(&crate::repo().join("data/descriptions.toml"))?;
    let mut eras = eras(&source, &list, &land, &texts)?;
    let geoms: Vec<Areas> = land.iter().map(|(_, g)| g.clone()).collect();
    let shapes = build_shapes(&geoms).shapes;
    let places = land.iter().zip(&shapes).map(|((key, _), shape)| (&key[..], shape));
    set_continents(&mut eras, &Locator::new(crate::geography::continent_outlines()?, places))?;
    let facts = crate::old_facts::read()?;
    let flags = crate::flags::fetch(&facts.files(), crate::cache_dir())?;
    let credits = crate::old_facts::apply(&mut eras, &facts, &flags)?;
    let labels = shapes.iter().map(|s| s.label_at);
    let middles: Vec<(String, Pt)> = land.into_iter().map(|(key, _)| key).zip(labels).collect();
    let mut wrong = Vec::new();
    for era in &eras {
        println!("{}", report(era));
        if YEARS_WITH_CONTINENTS.contains(&era.year) {
            println!("  continents: {}", homes(era));
        }
        if MODERN.contains(&era.year) {
            println!("  today's places: {}", holders(era, &middles));
            wrong.extend(unexplained(era, &middles, &list));
        }
    }
    ensure!(wrong.is_empty(), "today's places without a state:\n{}", wrong.join("\n"));
    Ok((eras, credits))
}

fn holder(era: &Era, p: Pt) -> Option<&State> {
    era.states.iter().find(|s| s.shape.lods[2].iter().any(|polygon| polygon.contains(p)))
}

/// Who has the middle of each of today's places, to be read through.
fn holders(era: &Era, middles: &[(String, Pt)]) -> String {
    let mut by_state: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (key, at) in middles {
        by_state.entry(holder(era, *at).map_or("nobody", |s| &s.name)).or_default().push(key);
    }
    let lines: Vec<String> =
        by_state.iter().map(|(name, keys)| format!("{name}: {}", keys.join(" "))).collect();
    lines.join("; ")
}

/// The states of each continent, or of several, to be read through.
fn homes(era: &Era) -> String {
    let mut by_home: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for s in &era.states {
        let ids: Vec<&str> = s.continents.iter().map(|c| c.id()).collect();
        by_home.entry(ids.join("+")).or_default().push(&s.name);
    }
    let lines: Vec<String> =
        by_home.iter().map(|(ids, names)| format!("{ids}: {}", names.join(", "))).collect();
    lines.join("; ")
}

fn report(era: &Era) -> String {
    let ruled = era.states.iter().filter_map(|s| {
        s.ruler.map(|r| format!("{} under {}", s.name, era.states[r.index()].name))
    });
    let ruled: Vec<String> = ruled.collect();
    let top = |mut i: usize| {
        for _ in 0..era.states.len() {
            i = era.states[i].ruler.map_or(i, PlaceId::index);
        }
        i
    };
    let mut same = Vec::new();
    for (i, s) in era.states.iter().enumerate() {
        for n in s.neighbours.iter().map(|n| n.index()).filter(|n| *n > i) {
            if era.states[n].color == s.color && top(n) != top(i) {
                same.push(format!("{} and {}", s.name, era.states[n].name));
            }
        }
    }
    format!(
        "{}: {} states\n  ruled: {}\n  same colour: {}",
        era.year,
        era.states.len(),
        ruled.join(", "),
        same.join(", ")
    )
}

/// Which of today's places have no state in the middle, though the list does not say so, or the reverse.
/// `middles` are the keys of the places and where their labels are.
fn unexplained(era: &Era, middles: &[(String, Pt)], list: &List) -> Vec<String> {
    let none = Vec::new();
    let gaps = list.gaps.get(&era.year.to_string()).unwrap_or(&none);
    let filled = |p: Pt| holder(era, p).is_some();
    let wrong = middles.iter().filter_map(|(key, at)| match (filled(*at), gaps.contains(key)) {
        (false, false) => Some(format!("{} {key} has no state", era.year)),
        (true, true) => Some(format!("{} {key} is no gap", era.year)),
        _ => None,
    });
    let unknown = gaps.iter().filter(|g| !middles.iter().any(|(key, _)| key == *g));
    wrong.chain(unknown.map(|g| format!("{} {g} is no place", era.year))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::descriptions::Text;
    use atlas_core::project::project;
    use serde_json::{Value, json};

    fn ring([x0, y0, x1, y1]: [f64; 4]) -> Vec<[f64; 2]> {
        vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]]
    }

    fn record(name: &str, years: [i32; 2], member_of: &str, area: [f64; 4]) -> Value {
        json!({"type": "Feature", "geometry": {"type": "Polygon", "coordinates": [ring(area)]},
            "properties": {"Name": name, "FromYear": years[0], "ToYear": years[1], "Type": "POLITY",
                "Wikipedia": format!("{name} (article)"), "Wikidata": "Q1", "MemberOf": member_of}})
    }

    fn area(corners: [f64; 4]) -> Areas {
        MultiPolygon(vec![crate::natural_earth::polygon(vec![ring(corners)])])
    }

    /// Two of today's places that make one continent.
    fn land() -> Vec<(String, Areas)> {
        vec![
            ("WWW".into(), area([0.0, 0.0, 5.0, 10.0])),
            ("EEE".into(), area([5.0, 0.0, 10.0, 10.0])),
        ]
    }

    fn try_build(records: &[Value], list: &str, land: &[(String, Areas)]) -> Result<Vec<Era>> {
        let source = json!({"type": "FeatureCollection", "features": records}).to_string();
        let named = records.iter().map(|r| r["properties"]["Wikipedia"].as_str().unwrap());
        let text = Text { text: "It was a state.".into(), revision: 1, edited: false };
        let texts = named.chain(["E", "East", "N"]).map(|a| (a.to_string(), text.clone()));
        eras(source.as_bytes(), &toml::from_str(list)?, land, &texts.collect())
    }

    #[test]
    fn a_state_without_a_text_is_an_error() {
        let source = json!({"features": [record("Westland", [1800, 1850], "", WEST)]}).to_string();
        let result = eras(source.as_bytes(), &List::default(), &land(), &Texts::new());
        assert!(result.unwrap_err().to_string().contains("Westland (article)"));
    }

    fn build(records: &[Value], list: &str, year: i32) -> Era {
        let eras = try_build(records, list, &land()).unwrap();
        assert_eq!(eras.iter().map(|e| e.year).collect::<Vec<_>>(), YEARS);
        eras.into_iter().find(|e| e.year == year).unwrap()
    }

    fn names(era: &Era) -> Vec<&str> {
        era.states.iter().map(|s| s.name.as_str()).collect()
    }

    /// The states that have a point.
    fn at(era: &Era, lon: f64, lat: f64) -> Vec<&str> {
        let p = project(lon, lat);
        let has = |s: &&State| s.shape.lods[2].iter().any(|polygon| polygon.contains(p));
        era.states.iter().filter(has).map(|s| s.name.as_str()).collect()
    }

    fn state<'a>(era: &'a Era, name: &str) -> &'a State {
        era.states.iter().find(|s| s.name == name).unwrap()
    }

    const WEST: [f64; 4] = [0.0, 0.0, 5.0, 10.0];
    const EAST: [f64; 4] = [5.0, 0.0, 10.0, 10.0];

    #[test]
    fn groups_and_relations_are_left_out() {
        let mut relation = record("Pact", [1800, 1850], "", WEST);
        relation["properties"]["Type"] = json!("RELATION");
        let records = [
            record("(Westland)", [1800, 1850], "", WEST),
            relation,
            record("Westland", [1815, 1815], "(Westland)", WEST),
            record("Later", [1816, 1900], "", EAST),
            record("Earlier", [1700, 1814], "", EAST),
        ];
        assert_eq!(names(&build(&records, "", 1815)), ["Westland"]);
        assert_eq!(names(&build(&records, "", 1492)), [] as [&str; 0]);
    }

    #[test]
    fn records_with_one_name_are_one_state() {
        let records = [
            record("Union", [1800, 1850], "", [1.0, 1.0, 3.0, 9.0]),
            record("Union", [1810, 1820], "", [6.0, 1.0, 9.0, 9.0]),
        ];
        let era = build(&records, "", 1815);
        assert_eq!(names(&era), ["Union"]);
        assert_eq!((at(&era, 2.0, 5.0), at(&era, 7.0, 5.0)), (vec!["Union"], vec!["Union"]));
    }

    #[test]
    fn dates_span_all_records() {
        let records = [
            record("Westland", [1700, 1750], "", WEST),
            record("Westland", [1800, 1850], "", WEST),
            record("Eastland", [1801, 1914], "", EAST),
            record("Eastland", [1920, 2024], "", EAST),
        ];
        let era = build(&records, "", 1815);
        let dates = |name| (state(&era, name).from, state(&era, name).to);
        assert_eq!(dates("Westland"), (1700, Some(1850)));
        assert_eq!(dates("Eastland"), (1801, None));
        assert_eq!(state(&era, "Westland").article, "Westland (article)");
    }

    #[test]
    fn a_changed_end_of_today_means_that_the_state_still_exists() {
        let records = [record("Westland", [1700, 1850], "", WEST)];
        let list = "[[change]]\nname = 'Westland'\nto = 2024";
        assert_eq!(state(&build(&records, list, 1815), "Westland").to, None);
    }

    const RULERS: &str = "[rulers]\n'(West)' = 'Westland'";

    #[test]
    fn members_of_a_ruling_group_have_a_ruler() {
        let records = [
            record("Colony", [1800, 1914], "(Other);(West)", EAST),
            record("Westland", [1800, 1850], "(West)", WEST),
        ];
        let era = build(&records, RULERS, 1815);
        assert_eq!(state(&era, "Colony").ruler, Some(PlaceId(1)));
        assert_eq!(state(&era, "Westland").ruler, None, "not its own");
        let era = build(&records, RULERS, 1914);
        assert_eq!(state(&era, "Colony").ruler, None, "the ruler is gone");
    }

    #[test]
    fn other_groups_do_not_rule() {
        let records = [
            record("Member", [1800, 1850], "(League)", EAST),
            record("Westland", [1800, 1850], "(West)", WEST),
        ];
        assert_eq!(state(&build(&records, RULERS, 1815), "Member").ruler, None);
    }

    #[test]
    fn corrections_apply() {
        let records = [
            record("Colony", [1800, 1914], "(West)", EAST),
            record("Westland", [1800, 1850], "(West)", WEST),
        ];
        let change = |text: &str| {
            let list = format!("{RULERS}\n[[change]]\nname = 'Colony'\nyears = [1815]\n{text}");
            build(&records, &list, 1815)
        };
        assert_eq!(state(&change("ruler = ''"), "Colony").ruler, None);
        assert_eq!(names(&change("drop = true")), ["Westland"]);
        let era = change("rename = 'East'\narticle = 'E'\nqid = 'Q2'\nfrom = -5\nto = 1900");
        let east = state(&era, "East");
        assert_eq!((east.article.as_str(), east.qid.as_str()), ("E", "Q2"));
        assert_eq!((east.from, east.to, east.ruler), (-5, Some(1900), Some(PlaceId(1))));
        let one = change("rename = 'Westland'");
        assert_eq!(names(&one), ["Westland"]);
        assert_eq!(at(&one, 7.0, 5.0), ["Westland"]);
    }

    #[test]
    fn a_state_can_be_given_places_of_today() {
        let records = [
            record("Westland", [1800, 1850], "", WEST),
            record("Little", [1800, 1850], "", [7.0, 4.0, 9.0, 6.0]),
            record("Other", [1800, 1850], "", [12.0, 0.0, 19.0, 6.0]),
        ];
        let list = "[[change]]\nname = 'Westland'\nplaces = ['EEE']\n\
                    [[change]]\nname = 'Little'\nrename = 'Other'";
        assert_eq!(at(&build(&records, list, 1815), 8.0, 5.0), ["Westland"]);
    }

    #[test]
    fn rings_may_run_either_way() {
        let mut land = land();
        let mut turned = ring([12.0, 0.0, 14.0, 2.0]);
        turned.reverse();
        let turned = MultiPolygon(vec![crate::natural_earth::polygon(vec![turned])]);
        land.push(("TTT".into(), turned));
        let records = [record("Westland", [1800, 1850], "", WEST)];
        let list = "[[change]]\nname = 'Westland'\nplaces = ['EEE', 'TTT']";
        let eras = try_build(&records, list, &land).unwrap();
        let era = eras.iter().find(|e| e.year == 1815).unwrap();
        assert_eq!(at(era, 8.0, 5.0), ["Westland"]);
        assert_eq!(at(era, 13.0, 1.0), ["Westland"]);
    }

    #[test]
    fn specks_go_to_the_state_around_them() {
        let mut spotted = record("Spotted", [1800, 1850], "", WEST);
        let part = |corners| json!([ring(corners)]);
        let parts = [WEST, [7.0, 5.0, 7.1, 5.1], [8.0, 1.0, 9.0, 2.0], [20.0, 5.0, 20.1, 5.1]];
        spotted["geometry"] =
            json!({"type": "MultiPolygon", "coordinates": parts.map(part).to_vec()});
        let mut east = record("Eastland", [1800, 1850], "", EAST);
        east["geometry"]["coordinates"] =
            json!([ring(EAST), ring([7.0, 5.0, 7.1, 5.1]), ring([8.0, 1.0, 9.0, 2.0])]);
        let list = "[[change]]\nname = 'Spotted'\nleast_km2 = 1000.0";
        let era = build(&[spotted, east], list, 1815);
        assert_eq!(at(&era, 7.05, 5.05), ["Eastland"]);
        assert_eq!(at(&era, 8.5, 1.5), ["Spotted"], "not that small");
        assert_eq!(at(&era, 20.05, 5.05), [] as [&str; 0], "nobody is near");
    }

    #[test]
    fn missing_states_can_be_added() {
        let records = [
            record("Westland", [1800, 1850], "", [0.0, 0.0, 6.0, 10.0]),
            record("Eastland", [1900, 1905], "", [7.0, 0.0, 10.0, 10.0]),
        ];
        let add = |shape: &str| {
            let list = format!(
                "[[add]]\nname = 'Eastland'\nyears = [1815]\narticle = 'East'\nqid = 'Q2'\n\
                 from = 1810\nruler = 'Westland'\n{shape}"
            );
            build(&records, &list, 1815)
        };
        let era = add("like = { name = 'Eastland', year = 1903 }");
        assert_eq!((at(&era, 8.0, 5.0), at(&era, 6.5, 5.0)), (vec!["Eastland"], vec![]));
        let new = state(&era, "Eastland");
        assert_eq!((new.from, new.to, new.ruler), (1810, None, Some(PlaceId(1))));
        let era = add("places = ['EEE']");
        assert_eq!(at(&era, 5.5, 5.0), ["Eastland"], "it takes its land from the others");
        assert_eq!(at(&era, 4.5, 5.0), ["Westland"]);
    }

    #[test]
    fn a_correction_must_match() {
        let records = [record("Westland", [1800, 1850], "(West)", WEST)];
        let new = "[[add]]\nname = 'N'\nyears = [1815]\narticle = 'N'\nqid = 'Q2'\nfrom = 1810";
        let wrong = [
            "[[change]]\nname = 'Nowhere'\ndrop = true".to_string(),
            "[[change]]\nname = 'Westland'\nyears = [1914]\ndrop = true".into(),
            "[[change]]\nname = 'Westland'\nyears = [1816]\ndrop = true".into(),
            "[[change]]\nname = 'Westland'\nruler = 'Nowhere'".into(),
            "[[change]]\nname = 'Westland'\nunknown = 1".into(),
            "[[change]]\nname = 'Westland'\nplaces = ['NNN']".into(),
            "[rulers]\n'(Nothing)' = 'Westland'".into(),
            "[rulers]\n'(West)' = 'Nowhere'".into(),
            new.into(),
            format!("{new}\nplaces = ['NNN']"),
            format!("{new}\nlike = {{ name = 'Westland', year = 1900 }}"),
            format!("{new}\nplaces = ['EEE']\nruler = 'Nowhere'"),
            format!("{}\nplaces = ['EEE']", new.replace("'N'", "'Westland'")),
        ];
        for list in wrong {
            assert!(try_build(&records, &list, &land()).is_err(), "{list}");
        }
        assert!(try_build(&records, &format!("{new}\nplaces = ['EEE']"), &land()).is_ok());
    }

    #[test]
    fn a_state_reaches_past_the_coast_but_not_inland() {
        let records = [record("Westland", [1800, 1850], "", [0.1, 1.0, 5.0, 9.0])];
        let era = build(&records, "", 1815);
        assert_eq!(at(&era, 0.05, 5.0), ["Westland"], "the strip on the coast");
        assert_eq!(at(&era, -0.1, 5.0), ["Westland"], "past the coast");
        assert_eq!(at(&era, -0.5, 5.0), [] as [&str; 0], "the open sea");
        assert_eq!(at(&era, 5.1, 5.0), [] as [&str; 0], "land without a state");
    }

    #[test]
    fn states_stay_on_the_map() {
        let edge = area([179.0, 80.0, 180.0, 90.0]);
        let records = [record("Edge", [1800, 1850], "", [179.0, 80.0, 180.0, 90.0])];
        let eras = try_build(&records, "", &[("EDG".into(), edge)]).unwrap();
        let [_, _, right, top] = eras.iter().find(|e| e.year == 1815).unwrap().states[0].shape.bbox;
        assert!(
            right <= project(180.0, 80.0 - REACH)[0] + 1e-5 && top <= project(0.0, 90.0)[1] + 1e-6
        );
    }

    #[test]
    fn states_do_not_overlap() {
        let records = [
            record("Big", [1800, 1850], "", [0.1, 0.1, 5.0, 9.0]),
            record("Near", [1800, 1850], "", [5.1, 0.1, 8.0, 9.0]),
            record("Inside", [1800, 1850], "", [1.0, 1.0, 2.0, 2.0]),
        ];
        let era = build(&records, "", 1815);
        for x in 0..100 {
            for y in 0..100 {
                let (lon, lat) = (f64::from(x) / 9.7 - 0.3, f64::from(y) / 9.7 - 0.3);
                assert!(at(&era, lon, lat).len() <= 1, "{lon} {lat}");
            }
        }
        assert_eq!(at(&era, 1.5, 1.5), ["Inside"], "the smaller one keeps its land");
        assert_eq!(state(&era, "Big").neighbours.len(), 2);
    }

    /// Two places whose border winds around the line between 5, 0 and 5, 10.
    fn winding_land() -> (Vec<(String, Areas)>, Vec<[f64; 2]>) {
        let wave = |i: i32| [5.0 + (f64::from(i) * 0.9).sin() * 0.06, f64::from(i) / 10.0];
        let border: Vec<[f64; 2]> = (0..=100).map(wave).collect();
        let side = |x: f64| {
            let mut ring = border.clone();
            ring.extend([[x, 10.0], [x, 0.0], border[0]]);
            MultiPolygon(vec![crate::natural_earth::polygon(vec![ring])])
        };
        (vec![("WWW".into(), side(0.0)), ("EEE".into(), side(10.0))], border)
    }

    fn built_on(land: &[(String, Areas)], records: &[Value]) -> Era {
        let eras = try_build(records, "", land).unwrap();
        eras.into_iter().find(|e| e.year == 1815).unwrap()
    }

    /// How many corners of the winding border a state has.
    fn corners_of(era: &Era, name: &str, border: &[[f64; 2]]) -> usize {
        let rings = state(era, name).shape.lods[2].iter().flat_map(|p| &p.rings);
        let has: Vec<Pt> = rings.flatten().copied().collect();
        let near = |a: Pt, b: Pt| (a[0] - b[0]).abs() < 1e-5 && (a[1] - b[1]).abs() < 1e-5;
        border.iter().filter(|c| has.iter().any(|p| near(*p, project(c[0], c[1])))).count()
    }

    #[test]
    fn a_border_that_is_still_there_is_as_exact_as_today() {
        let (land, border) = winding_land();
        // One overlaps the border and the other leaves a gap.
        let records = [
            record("Westland", [1800, 1850], "", [0.0, 0.0, 5.02, 10.0]),
            record("Eastland", [1800, 1850], "", [5.06, 0.0, 10.0, 10.0]),
        ];
        let era = built_on(&land, &records);
        for name in ["Westland", "Eastland"] {
            assert!(corners_of(&era, name, &border) > 90, "{name}");
        }
    }

    #[test]
    fn a_border_is_exact_where_only_a_part_of_it_is_still_there() {
        let (land, border) = winding_land();
        let records = [
            record("Westland", [1800, 1850], "", [0.0, 0.0, 5.0, 10.0]),
            record("North", [1800, 1850], "", [5.0, 5.0, 10.0, 10.0]),
            record("South", [1800, 1850], "", [5.0, 0.0, 10.0, 5.0]),
        ];
        let era = built_on(&land, &records);
        for name in ["North", "South"] {
            assert!(corners_of(&era, name, &border) > 45, "{name}");
        }
        assert_eq!((at(&era, 8.0, 5.05), at(&era, 8.0, 4.95)), (vec!["North"], vec!["South"]));
    }

    #[test]
    fn a_border_that_moved_stays_where_it_was() {
        let (land, border) = winding_land();
        let records = [
            record("Westland", [1800, 1850], "", [0.0, 0.0, 5.5, 10.0]),
            record("Eastland", [1800, 1850], "", [5.5, 0.0, 10.0, 10.0]),
        ];
        let era = built_on(&land, &records);
        assert_eq!((at(&era, 5.4, 5.0), at(&era, 5.6, 5.0)), (vec!["Westland"], vec!["Eastland"]));
        assert_eq!(corners_of(&era, "Westland", &border), 0);
    }

    #[test]
    fn a_small_exclave_is_no_inexact_border() {
        let (land, _) = winding_land();
        let mut west = record("Westland", [1800, 1850], "", WEST);
        // The smaller one keeps its land.
        let parts =
            [[1.0, 0.0, 5.0, 10.0], [8.0, 0.0, 8.1, 0.1]].map(|corners| json!([ring(corners)]));
        west["geometry"] = json!({"type": "MultiPolygon", "coordinates": parts.to_vec()});
        let city = record("City", [1800, 1850], "", [6.0, 5.0, 6.1, 5.1]);
        let era = built_on(&land, &[west, record("Eastland", [1800, 1850], "", EAST), city]);
        assert_eq!(at(&era, 8.05, 0.05), ["Westland"]);
        assert_eq!(at(&era, 6.05, 5.05), ["City"]);
    }

    #[test]
    fn cropping_changes_nothing_in_the_box() {
        let hole = ring([3.0, 3.0, 7.0, 7.0]);
        let land = vec![ring([0.0, 0.0, 10.0, 10.0]), hole];
        let land = MultiPolygon(vec![crate::natural_earth::polygon(land)]);
        for corners in [[2.0, 2.0, 4.0, 4.0], [-1.0, 4.0, 11.0, 5.0], [8.0, 8.0, 12.0, 12.0]] {
            let area = area(corners);
            let same = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{corners:?}: {a} {b}");
            let near = near(&land, &area);
            same(
                area.intersection(&near).unsigned_area(),
                area.intersection(&land).unsigned_area(),
            );
            same(area.difference(&near).unsigned_area(), area.difference(&land).unsigned_area());
        }
        assert!(near(&land, &area([20.0, 20.0, 21.0, 21.0])).0.is_empty());
    }

    #[test]
    fn states_across_a_strait_are_no_neighbours() {
        let (west, east) = ([0.0, 0.0, 4.8, 9.0], [5.2, 0.0, 10.0, 9.0]);
        let land = [("W".into(), area(west)), ("E".into(), area(east))];
        let records = [
            record("Westland", [1800, 1850], "", west),
            record("Eastland", [1800, 1850], "", east),
        ];
        let eras = try_build(&records, "", &land).unwrap();
        let era = eras.iter().find(|e| e.year == 1815).unwrap();
        assert!(era.states.iter().all(|s| s.neighbours.is_empty()));
        assert_ne!(era.states[0].color, era.states[1].color, "they look like neighbours");
    }

    #[test]
    fn only_modern_years_fill_islands() {
        let mut land = land();
        land.push(("ISL".into(), area([10.8, 5.0, 11.0, 5.2])));
        land.push(("BIG".into(), area([10.8, 1.0, 11.8, 2.0])));
        land.push(("FAR".into(), area([12.0, 8.0, 12.2, 8.2])));
        let records = [record("Eastland", [1800, 2000], "", EAST)];
        let eras = try_build(&records, "", &land).unwrap();
        let era = |year| eras.iter().find(|e| e.year == year).unwrap();
        for year in MODERN {
            assert_eq!(at(era(year), 10.98, 5.1), ["Eastland"]);
            assert_eq!(at(era(year), 11.3, 1.5), [] as [&str; 0], "not a small island");
            assert_eq!(at(era(year), 12.1, 8.1), [] as [&str; 0], "too far away");
        }
        assert_eq!(at(era(1815), 10.98, 5.1), [] as [&str; 0]);
    }

    #[test]
    fn families_share_a_colour_and_neighbours_do_not() {
        let records = [
            record("Colony", [1800, 1850], "(West)", [6.0, 0.0, 8.0, 10.0]),
            record("Outpost", [1800, 1850], "(West)", [9.0, 0.0, 10.0, 10.0]),
            record("Westland", [1800, 1850], "(West)", [0.0, 0.0, 4.0, 10.0]),
            record("Middle", [1800, 1850], "", [4.0, 0.0, 6.0, 10.0]),
            record("East", [1800, 1850], "", [8.0, 0.0, 9.0, 10.0]),
        ];
        let era = build(&records, RULERS, 1815);
        let color = |name| state(&era, name).color;
        assert_eq!((color("Colony"), color("Outpost")), (color("Westland"), color("Westland")));
        assert_ne!(color("Middle"), color("Westland"));
        assert_ne!(color("East"), color("Westland"));
    }

    /// Africa in the west and Asia in the east, which meet in the middle of the land.
    fn with_continents(records: &[Value], list: &str) -> Result<Vec<Era>> {
        let mut eras = try_build(records, list, &land())?;
        let half = |x0, x1| atlas_core::model::Polygon {
            rings: vec![ring([x0, 0.0, x1, 10.0]).iter().map(|p| project(p[0], p[1])).collect()],
        };
        let outlines =
            vec![(Continent::Africa, half(0.0, 5.0)), (Continent::Asia, half(5.0, 10.0))];
        let shapes = build_shapes(&land().into_iter().map(|(_, g)| g).collect::<Vec<_>>()).shapes;
        let places = ["WWW", "EEE"].into_iter().zip(&shapes);
        set_continents(&mut eras, &Locator::new(outlines, places))?;
        Ok(eras)
    }

    #[test]
    fn a_renamed_state_gets_its_places() {
        let records = [
            record("Westland", [1800, 1850], "", [0.0, 0.0, 1.0, 1.0]),
            record("Eastland", [1800, 1850], "", EAST),
        ];
        let list = "[[change]]\nname = 'Westland'\nplaces = ['WWW']\n\
            [[change]]\nname = 'Westland'\nrename = 'West'";
        assert_eq!(at(&build(&records, list, 1815), 3.0, 8.0), ["West"]);
    }

    #[test]
    fn states_are_where_enough_of_their_land_is() {
        let records = [
            record("Both", [1700, 2000], "", [2.0, 0.0, 8.0, 5.0]),
            record("Hardly", [1700, 2000], "", [0.0, 5.0, 5.1, 10.0]),
            record("Early", [100, 1300], "", WEST),
        ];
        let eras = with_continents(&records, "").unwrap();
        let of = |year, name| {
            let era = eras.iter().find(|e| e.year == year).unwrap();
            state(era, name).continents.clone()
        };
        for year in YEARS_WITH_CONTINENTS {
            assert_eq!(of(year, "Both"), [Continent::Africa, Continent::Asia]);
            assert_eq!(of(year, "Hardly"), [Continent::Africa]);
        }
        assert_eq!(of(1279, "Early"), [], "nobody asks");
    }

    #[test]
    fn the_sea_in_front_of_a_state_does_not_count() {
        // Most of what it reaches is beyond the eastern coast.
        let records = [record("Coast", [1800, 1850], "", [9.95, 4.0, 10.6, 5.0])];
        let eras = with_continents(&records, "").unwrap();
        let era = eras.iter().find(|e| e.year == 1815).unwrap();
        assert_eq!(state(era, "Coast").continents, [Continent::Asia]);
    }

    #[test]
    fn continents_can_be_corrected() {
        let records = [record("Westland", [1800, 1950], "", WEST)];
        let with = |more: &str| {
            let list = format!("[[change]]\nname = 'Westland'\nrename = 'West'\n{more}");
            with_continents(&records, &list)
        };
        let eras = with("years = [1914]\ncontinents = ['europe']").unwrap();
        let of = |year| {
            let era = eras.iter().find(|e| e.year == year).unwrap();
            era.states[0].continents.clone()
        };
        assert_eq!(of(1914), [Continent::Europe]);
        assert_eq!(of(1938), [Continent::Africa]);
        let wrong = |more: &str| with(more).unwrap_err().to_string();
        assert!(wrong("continents = ['atlantis']").contains("atlantis"));
        assert!(wrong("continents = []").contains("Westland"));
        let early = [record("Early", [100, 1300], "", WEST)];
        let list = "[[change]]\nname = 'Early'\ncontinents = ['asia']";
        let error = with_continents(&early, list).unwrap_err().to_string();
        assert!(error.contains("Early"), "no year where it matters: {error}");
    }

    #[test]
    #[ignore = "needs the downloaded files"]
    fn the_real_list_fits_the_real_file() {
        let (eras, _) = super::build().unwrap();
        assert_eq!(eras.iter().map(|e| e.year).collect::<Vec<_>>(), YEARS);
        for era in &eras {
            assert_eq!(era.validate(), Ok(()));
        }
        let at = |year, lon, lat| at(eras.iter().find(|e| e.year == year).unwrap(), lon, lat);
        assert_eq!(at(117, 12.5, 41.9), ["Roman Empire"]);
        assert_eq!(at(1914, 14.4, 50.1), ["Austria-Hungary"]);
        assert_eq!(at(1914, -99.1, 19.4), ["Mexico"]);
        assert_eq!(at(1938, 174.8, -41.3), ["Dominion of New Zealand"]);
        assert_eq!(at(1938, 7.42, 43.74), ["Principality of Monaco"]);
        assert_eq!(at(1914, -100.0, -80.0), [] as [&str; 0]);
        let constantinople = |year| at(year, 28.9, 41.1);
        let (delhi, beijing, mexico) = ([77.2, 28.6], [116.4, 39.9], [-99.1, 19.4]);
        assert_eq!(constantinople(565), ["Eastern Roman Empire"]);
        assert_eq!(at(565, 12.5, 41.9), ["Eastern Roman Empire"]);
        assert_eq!(at(565, 44.6, 33.1), ["Sasanian Empire"]);
        assert_eq!(at(565, 2.3, 48.9), ["Kingdom of the Franks"]);
        assert_eq!(at(565, -4.0, 39.9), ["Visigothic Kingdom"]);
        assert_eq!(at(565, 128.2, 35.4), ["Silla"]);
        assert_eq!(constantinople(1650), ["Ottoman Empire"]);
        assert_eq!(at(1650, delhi[0], delhi[1]), ["Mughal Empire"]);
        assert_eq!(at(1650, 51.7, 32.6), ["Safavid Dynasty"]);
        assert_eq!(at(1650, mexico[0], mexico[1]), ["Spanish Empire"]);
        assert_eq!(at(1650, beijing[0], beijing[1]), ["Qing Dynasty"]);
        assert_eq!(at(1650, -3.2, 55.9), ["Kingdom of Scotland"]);
        assert_eq!(at(1783, 21.0, 52.2), ["Polish-Lithuanian Commonwealth"]);
        assert_eq!(at(1783, -75.2, 40.0), ["United States of America"]);
        assert_eq!(at(1783, mexico[0], mexico[1]), ["Spanish Empire"]);
        assert_eq!(at(1783, beijing[0], beijing[1]), ["Qing Dynasty"]);
        assert_eq!(at(1783, 2.1, 48.8), ["Kingdom of France"]);
        assert_eq!(at(1880, 13.4, 52.5), ["German Empire"]);
        assert_eq!(at(1880, delhi[0], delhi[1]), ["British Raj"]);
        assert_eq!(at(1880, -43.3, -22.8), ["Empire of Brazil"]);
        assert_eq!(at(1880, 16.4, 48.2), ["Austria-Hungary"]);
        assert_eq!(at(1880, 8.5, 12.0), ["Sokoto Caliphate"]);
        assert_eq!(at(1880, 104.9, 11.6), ["French Protectorate of Cambodia"]);
        assert_eq!(at(1989, 13.6, 52.4), ["German Democratic Republic"]);
        assert_eq!(at(1989, 7.1, 50.7), ["Federal Republic of Germany"]);
        assert_eq!(at(1989, 30.5, 50.4), ["Union of Soviet Socialist Republics"]);
        assert_eq!(at(1989, 18.4, 43.8), ["Socialist Federal Republic of Yugoslavia"]);
        assert_eq!(at(1989, 14.4, 50.1), ["Czechoslovak Socialist Republic"]);
        assert_eq!(at(1989, 69.2, 34.5), ["Republic of Afghanistan"]);
        assert_eq!(at(1989, 17.1, -22.6), ["South West Africa"]);
    }

    #[test]
    fn todays_places_need_a_state_or_a_reason() {
        let records = [record("Westland", [1800, 1950], "", WEST)];
        let era = build(&records, "", 1914);
        let middles =
            [("WWW".to_string(), project(2.5, 5.0)), ("EEE".to_string(), project(7.5, 5.0))];
        let check = |gaps: &str| {
            let list = toml::from_str(&format!("[gaps]\n1914 = {gaps}")).unwrap();
            unexplained(&era, &middles, &list).len()
        };
        assert_eq!(check("[]"), 1);
        assert_eq!(check("['EEE']"), 0);
        assert_eq!(check("['EEE', 'WWW']"), 1, "it has a state");
        assert_eq!(check("['EEE', 'NNN']"), 1, "there is no such place");
    }
}
