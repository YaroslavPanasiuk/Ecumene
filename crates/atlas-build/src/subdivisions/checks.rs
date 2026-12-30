//! Compares subdivisions with the list, Wikidata and other borders.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, ensure};
use geo::{
    BooleanOps, BoundingRect, Contains, Distance, Euclidean, Intersects, MultiPolygon, Point,
    Simplify, unary_union,
};
use serde::Deserialize;

use super::fit::{Fitted, size};
use super::osm::Unit;
use super::{Country, Second, SecondKind};
use crate::http;
use crate::natural_earth::Geometry;
use crate::wikidata::{Capital, Subdivision};

/// The most of a country that may be in no unit, before that is mended. Its frontier is simpler on the map.
const MOST_GAPS: f64 = 0.025;
/// The most that may be in several units.
const MOST_OVERLAPS: f64 = 0.005;
pub const MOST_AREA_CHANGE: f64 = 0.10;
pub const LEAST_SHARE: f64 = 0.80;
/// Other borders lose details smaller than this many degrees, about 50 m, as some files are huge.
const COMPARED: f64 = 0.0005;
/// Units that share this much of what they were before a split need no other explanation.
const EXPLAINED: f64 = 0.95;
/// How many percent worse than approved something may get, as sources change a little all the time.
const APPROVED_CHANGE: f64 = 2.0;
/// In degrees, as coasts are simpler here than they are.
const CAPITAL_REACH: f64 = 0.02;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    List,
    Date,
    Cover,
    Overlap,
    Area,
    Shape,
    Name,
    Capital,
}

impl Check {
    pub const ALL: [Self; 8] = [
        Self::List,
        Self::Date,
        Self::Cover,
        Self::Overlap,
        Self::Area,
        Self::Shape,
        Self::Name,
        Self::Capital,
    ];

    /// The name used in the list.
    pub fn id(self) -> &'static str {
        match self {
            Self::List => "list",
            Self::Date => "date",
            Self::Cover => "cover",
            Self::Overlap => "overlap",
            Self::Area => "area",
            Self::Shape => "shape",
            Self::Name => "name",
            Self::Capital => "capital",
        }
    }

    /// Whether an approval still counts. Of shapes, less is worse, and of all else, more.
    fn is_covered(self, amount: Option<f64>, approved: Option<f64>) -> bool {
        match (amount, approved) {
            (None, None) => true,
            (Some(is), Some(was)) if self == Self::Shape => is >= was - APPROVED_CHANGE,
            // Far beyond a hundred percent, two points would be nothing.
            (Some(is), Some(was)) => is <= was + APPROVED_CHANGE.max(was * APPROVED_CHANGE / 100.0),
            _ => false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Finding {
    pub check: Check,
    /// The code of a unit, or empty for the whole country.
    pub unit: String,
    pub message: String,
    /// How bad it is, in percent: what is shared, in no unit or in several, or how far an area is off.
    pub amount: Option<f64>,
    pub approved: bool,
    /// The reason and source of its approval.
    pub why: Option<(String, String)>,
}

pub struct Input<'a> {
    pub country: &'a Country,
    pub units: &'a [Unit],
    pub fitted: &'a Fitted,
    /// By Wikidata id.
    pub facts: &'a HashMap<String, Subdivision>,
    /// Of each unit with other borders, from `best_shares`.
    pub shares: &'a [f64],
    /// Of each unit that fits badly, from `together`.
    pub together: &'a [Option<(Vec<usize>, f64)>],
}

pub fn check(input: &Input) -> Result<Vec<Finding>> {
    let mut found: Vec<Finding> = Vec::new();
    let mut add = |check: Check, unit: &str, amount: Option<f64>, message: String| {
        let unit = unit.into();
        found.push(Finding { check, unit, message, amount, approved: false, why: None });
    };
    let (is, expected) = (input.units.len(), input.country.count);
    if is != expected {
        add(Check::List, "", None, format!("There are {is} units instead of {expected}"));
    }
    let covers = [
        (Check::Cover, input.fitted.gaps, MOST_GAPS, "no unit"),
        (Check::Overlap, input.fitted.overlaps, MOST_OVERLAPS, "several units"),
    ];
    for (check, share, most, what) in covers {
        if share > most {
            let percent = share * 100.0;
            add(check, "", Some(percent), format!("{percent:.2}% of the country was in {what}"));
        }
    }
    let names: Vec<String> = input.units.iter().map(|unit| name(unit, input)).collect();
    for (i, unit) in input.units.iter().enumerate() {
        let facts = input.facts.get(&unit.qid);
        if facts.is_some_and(|f| f.ended) {
            add(Check::Date, &unit.code, None, "It no longer exists, says Wikidata".into());
        }
        let (is, before) = (size(&input.fitted.geoms[i]), size(&unit.geom));
        // Small units may be distorted by the cut, so what they were before it counts too.
        let off = |area: f64| {
            let known = facts.and_then(|f| nearest_area(f, area))?;
            Some(((area - known).abs() / known, known))
        };
        match [is, before].into_iter().filter_map(off).min_by(|a, b| a.0.total_cmp(&b.0)) {
            Some((off, _)) if off <= MOST_AREA_CHANGE => {}
            Some((off, known)) => {
                let message = format!(
                    "It has {is:.0} km² here, {before:.0} km² before it was cut and {known:.0} km² in \
                     Wikidata"
                );
                add(Check::Area, &unit.code, Some(off * 100.0), message);
            }
            None => {
                let message = format!(
                    "It has {is:.0} km² here, {before:.0} km² before it was cut, and Wikidata's is unknown"
                );
                add(Check::Area, &unit.code, None, message);
            }
        }
        if input.shares[i] < LEAST_SHARE {
            let share = input.shares[i] * 100.0;
            let mut message = format!("Only {share:.1}% is shared with other borders");
            if let Some((with, share)) = &input.together[i] {
                let others = with.iter().filter(|other| **other != i);
                let others: Vec<&str> = others.map(|o| input.units[*o].code.as_str()).collect();
                message +=
                    &format!(", but {:.1}% together with {}", share * 100.0, others.join(" "));
            }
            add(Check::Shape, &unit.code, Some(share), message);
        }
        if names[i].is_empty() {
            add(Check::Name, &unit.code, None, "It has no name".into());
        } else if names.iter().filter(|name| **name == names[i]).count() > 1 {
            let message = format!("Another unit is called {} too", names[i]);
            add(Check::Name, &unit.code, None, message);
        }
        let several = facts.map(|f| &f.capitals).filter(|all| all.len() > 1);
        let several = several.filter(|_| !input.country.capitals.contains_key(&unit.code));
        if let Some(all) = several {
            let all: Vec<&str> = all.iter().map(|(name, _)| name.as_str()).collect();
            let message = format!("Wikidata has several capitals: {}", all.join(", "));
            add(Check::Capital, &unit.code, None, message);
        }
        if let Some((capital, Some(at))) = capital(unit, input.country, facts) {
            let away = Euclidean.distance(&Point::from(at), &input.fitted.geoms[i]);
            if away > CAPITAL_REACH {
                let at = Point::from(at);
                let holder = input.fitted.geoms.iter().position(|g| g.contains(&at));
                let holder = holder.map_or(String::new(), |h| {
                    format!(", in {} {}", input.units[h].code, names[h])
                });
                let message = format!("Its capital {capital} is {away:.2}° outside{holder}");
                add(Check::Capital, &unit.code, None, message);
            }
        }
    }
    for approved in &input.country.approve {
        let (id, unit) = (&approved.check, &approved.unit);
        let check = Check::ALL.into_iter().find(|check| check.id() == id);
        let check =
            check.with_context(|| format!("there is no check {id} to approve for {unit}"))?;
        let is_there = unit.is_empty() || input.units.iter().any(|u| u.code == *unit);
        ensure!(is_there, "there is no unit {unit} to approve {id} for");
        let mut is_needed = false;
        for finding in found.iter_mut().filter(|f| f.check == check && f.unit == *unit) {
            is_needed = true;
            if check.is_covered(finding.amount, approved.amount) {
                finding.approved = true;
                finding.why = Some((approved.reason.clone(), approved.source.clone()));
            } else {
                let was = approved.amount.map_or("no amount".into(), |a| format!("{a}"));
                finding.message += &format!(". It was approved for {was}");
            }
        }
        if !is_needed {
            // Sources get better, which must not stop the build.
            let message = "It passes now, so its approval can go".into();
            let unit = unit.clone();
            found.push(Finding { check, unit, message, amount: None, approved: false, why: None });
        }
    }
    Ok(found)
}

/// Its name and position. That of the list wins, and otherwise the first of Wikidata counts.
pub fn capital(unit: &Unit, country: &Country, facts: Option<&Subdivision>) -> Option<Capital> {
    let known = facts.map(|f| f.capitals.as_slice()).unwrap_or_default();
    match country.capitals.get(&unit.code) {
        Some(named) => {
            let at = known.iter().find(|(name, _)| name == named).and_then(|(_, at)| *at);
            Some((named.clone(), at))
        }
        None => known.first().cloned(),
    }
}

/// Of the areas that Wikidata states, the one nearest to another. The preferred one often has the sea.
pub fn nearest_area(facts: &Subdivision, to: f64) -> Option<f64> {
    facts.areas.iter().copied().min_by(|a, b| (a - to).abs().total_cmp(&(b - to).abs()))
}

/// The name to show: from the list, Wikidata or OpenStreetMap. It loses the word for its type if it then still
/// differs from the others.
pub fn name(unit: &Unit, input: &Input) -> String {
    let full = |unit: &Unit| {
        let known = input.facts.get(&unit.qid).map(|f| f.name.clone());
        known.filter(|name| !name.is_empty()).unwrap_or_else(|| unit.name.clone())
    };
    let listed = |unit: &Unit| input.country.names.get(&unit.code).cloned();
    let short = |unit: &Unit| {
        listed(unit).unwrap_or_else(|| {
            let full = full(unit);
            // A word that ends in a space comes first.
            let without = |word: &String| {
                let is_first = word.ends_with(' ');
                if is_first { full.strip_prefix(&**word) } else { full.strip_suffix(&**word) }
            };
            input.country.strip.iter().find_map(without).unwrap_or(&full).to_string()
        })
    };
    let name = short(unit);
    let is_taken = input.units.iter().any(|u| u.code != unit.code && short(u) == name);
    if is_taken { listed(unit).unwrap_or_else(|| full(unit)) } else { name }
}

/// How much of each shape is shared with the one that fits best: what both have, by what either has. All that are
/// mostly inside a shape also count as one, as older borders are from before reforms that merged units.
pub fn shares(geoms: &[MultiPolygon<f64>], second: &[MultiPolygon<f64>]) -> Vec<f64> {
    let others: Vec<_> = second.iter().map(|b| (b, b.bounding_rect(), size(b))).collect();
    let share = |a: &MultiPolygon<f64>| {
        let (bounds, own) = (a.bounding_rect(), size(a));
        let mut best = 0.0f64;
        let (mut inside, mut inside_both) = (0.0, 0.0);
        for (b, other_bounds, other) in &others {
            if !bounds.zip(*other_bounds).is_some_and(|(a, b)| a.intersects(&b)) {
                continue;
            }
            let both = size(&a.intersection(*b));
            best = best.max(both / (own + other - both));
            if both > other / 2.0 {
                inside += other;
                inside_both += both;
            }
        }
        best.max(inside_both / (own + inside - inside_both))
    };
    geoms.iter().map(share).collect()
}

/// The shares with whichever source fits each shape best.
pub fn best_shares(geoms: &[MultiPolygon<f64>], sources: &[Vec<MultiPolygon<f64>>]) -> Vec<f64> {
    let mut best = vec![0.0; geoms.len()];
    for source in sources {
        for (best, share) in best.iter_mut().zip(shares(geoms, source)) {
            *best = share.max(*best);
        }
    }
    best
}

/// The units together with which one fits best, itself among them, and how well: those that others have as one, or
/// one beside it, if only the border between them differs.
pub fn together(
    unit: usize,
    geoms: &[MultiPolygon<f64>],
    sources: &[Vec<MultiPolygon<f64>>],
) -> Option<(Vec<usize>, f64)> {
    let boxes: Vec<_> = geoms.iter().map(|g| g.bounding_rect()).collect();
    let is_near = |i: &usize, other: &MultiPolygon<f64>| {
        boxes[*i].zip(other.bounding_rect()).is_some_and(|(a, b)| a.intersects(&b))
    };
    let own = &geoms[unit];
    let fits = |set: Vec<usize>| {
        let joined = unary_union(set.iter().map(|i| &geoms[*i]));
        let share = best_shares(&[joined], sources)[0];
        (set, share)
    };
    let better = |a: &(Vec<usize>, f64), b: &(Vec<usize>, f64)| a.1.total_cmp(&b.1);
    let mut split: Vec<Vec<usize>> = Vec::new();
    for source in sources {
        let both = |b: &&MultiPolygon<f64>| size(&own.intersection(*b));
        let near = source.iter().filter(|b| is_near(&unit, b));
        let Some(whole) = near.max_by(|a, b| both(a).total_cmp(&both(b))) else { continue };
        let is_inside = |i: &usize| {
            is_near(i, whole) && size(&geoms[*i].intersection(whole)) > size(&geoms[*i]) / 2.0
        };
        let set: Vec<usize> = (0..geoms.len()).filter(|i| *i == unit || is_inside(i)).collect();
        if set.len() > 1 && !split.contains(&set) {
            split.push(set);
        }
    }
    let best = split.into_iter().map(fits).max_by(better);
    if best.as_ref().is_some_and(|(_, share)| *share > EXPLAINED) {
        return best;
    }
    let beside = (0..geoms.len()).filter(|i| *i != unit && is_near(i, own));
    let pairs = beside.filter(|i| geoms[*i].intersects(own));
    let pairs = pairs.map(|i| fits(vec![unit.min(i), unit.max(i)]));
    pairs.chain(best).max_by(better).filter(|(_, share)| *share > 0.0)
}

#[derive(Deserialize)]
struct Collection {
    features: Vec<Feature>,
}

#[derive(Deserialize)]
struct Feature {
    properties: serde_json::Map<String, serde_json::Value>,
    geometry: Geometry,
}

/// Borders with the letters of their country, which are empty where a file has one country.
type Borders = Vec<(String, MultiPolygon<f64>)>;

fn read_second(json: &[u8], kind: SecondKind) -> Result<Borders> {
    let all: Collection = serde_json::from_slice(json).context("reading GeoJSON")?;
    let text = |f: &Feature, key: &str| {
        f.properties.get(key).and_then(|v| v.as_str()).unwrap_or_default().to_string()
    };
    let iso = |f: &Feature| match kind {
        SecondKind::GeoBoundaries => String::new(),
        SecondKind::NaturalEarth => {
            text(f, "iso_3166_2").split('-').next().unwrap_or_default().to_string()
        }
        SecondKind::Eurostat => text(f, "CNTR_CODE"),
    };
    let shape = |f: Feature| MultiPolygon::from(f.geometry).simplify(COMPARED);
    Ok(all.features.into_iter().map(|f| (iso(&f), shape(f))).collect())
}

fn cut(all: &Borders, iso: &str, shape: &MultiPolygon<f64>) -> Vec<MultiPolygon<f64>> {
    let here = all.iter().filter(|(country, _)| country.is_empty() || country == iso);
    here.map(|(_, geom)| geom.intersection(shape)).collect()
}

/// The borders to compare with, cut to the shape of the country, as their coasts differ.
pub fn second(
    second: &Second,
    iso: &str,
    shape: &MultiPolygon<f64>,
    cache: &Path,
) -> Result<Vec<MultiPolygon<f64>>> {
    /// Files with all countries, which are large and read only once.
    static SHARED: Mutex<BTreeMap<String, Arc<Borders>>> = Mutex::new(BTreeMap::new());
    let read = || {
        let json = http::cached_get(&second.url, Some(&second.sha256), cache)?;
        read_second(&json, second.kind)
    };
    if second.kind == SecondKind::GeoBoundaries {
        return Ok(cut(&read()?, iso, shape));
    }
    let mut shared = SHARED.lock().map_err(|_| anyhow::anyhow!("another country failed"))?;
    let known = shared.get(&second.url).cloned();
    let all = known.map_or_else(|| read().map(Arc::new), Ok)?;
    shared.insert(second.url.clone(), all.clone());
    drop(shared);
    Ok(cut(&all, iso, shape))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subdivisions::{fit::size, read_list};
    use geo::Rect;

    fn area([x0, y0, x1, y1]: [f64; 4]) -> MultiPolygon<f64> {
        MultiPolygon(vec![Rect::new((x0, y0), (x1, y1)).to_polygon()])
    }

    /// A country of two squares, about which everything is right.
    struct Case {
        country: Country,
        units: Vec<Unit>,
        fitted: Fitted,
        facts: HashMap<String, Subdivision>,
        shares: Vec<f64>,
        together: Vec<Option<(Vec<usize>, f64)>>,
    }

    fn good() -> Case {
        let text = r#"
            snapshot = "x"
            [country.AAA]
            iso = "AA"
            level = "4"
            kind = "province"
            count = 2
            strip = [" Province"]
            reason = "r"
            source = "s"
            second = [{ kind = "natural-earth", url = "u", sha256 = "0" }]"#;
        let country = read_list(text).unwrap().country.remove("AAA").unwrap();
        let geoms = vec![area([0.0, 0.0, 1.0, 1.0]), area([1.0, 0.0, 2.0, 1.0])];
        let unit = |i: usize, name: &str| Unit {
            code: format!("AA-{i}"),
            name: name.into(),
            local: String::new(),
            qid: format!("Q{i}"),
            geom: geoms[i - 1].clone(),
        };
        let units = vec![unit(1, "West"), unit(2, "East")];
        let fact = |i: usize, name: &str| {
            let facts = Subdivision {
                name: name.into(),
                areas: vec![size(&geoms[i - 1])],
                capitals: vec![("City".into(), Some((i as f64 - 0.5, 0.5)))],
                ..Subdivision::default()
            };
            (format!("Q{i}"), facts)
        };
        let facts = [fact(1, "West Province"), fact(2, "East Province")].into();
        let fitted = Fitted { geoms, gaps: 0.0, overlaps: 0.0 };
        Case { country, units, fitted, facts, shares: vec![1.0, 0.95], together: vec![None, None] }
    }

    impl Case {
        fn input(&self) -> Input<'_> {
            Input {
                country: &self.country,
                units: &self.units,
                fitted: &self.fitted,
                facts: &self.facts,
                shares: &self.shares,
                together: &self.together,
            }
        }

        fn findings(&self) -> Vec<Finding> {
            check(&self.input()).unwrap()
        }

        /// Check and unit of each.
        fn found(&self) -> Vec<(&'static str, String)> {
            self.findings().into_iter().map(|f| (f.check.id(), f.unit)).collect()
        }

        fn names(&self) -> Vec<String> {
            self.units.iter().map(|u| name(u, &self.input())).collect()
        }
    }

    fn change(change: impl FnOnce(&mut Case)) -> Vec<(&'static str, String)> {
        let mut case = good();
        change(&mut case);
        case.found()
    }

    #[test]
    fn a_good_country_has_no_findings() {
        assert_eq!(good().found(), []);
    }

    #[test]
    fn the_number_of_units_must_fit() {
        assert_eq!(change(|c| c.country.count = 3), [("list", String::new())]);
    }

    #[test]
    fn units_that_ended_are_found() {
        let ended = change(|c| c.facts.get_mut("Q2").unwrap().ended = true);
        assert_eq!(ended, [("date", "AA-2".into())]);
    }

    #[test]
    fn gaps_may_be_larger_than_overlaps() {
        assert_eq!(change(|c| c.fitted.gaps = 0.026), [("cover", String::new())]);
        assert_eq!(change(|c| c.fitted.overlaps = 0.006), [("overlap", String::new())]);
        assert_eq!(change(|c| (c.fitted.gaps, c.fitted.overlaps) = (0.024, 0.004)), []);
    }

    #[test]
    fn the_area_may_differ_by_a_tenth() {
        let says = |factor: f64| {
            change(|c| {
                c.facts.get_mut("Q1").unwrap().areas[0] *= factor;
            })
        };
        assert_eq!(says(1.12), [("area", "AA-1".into())]);
        assert_eq!(says(0.88), [("area", "AA-1".into())]);
        assert_eq!(says(1.09), []);
    }

    #[test]
    fn any_area_that_wikidata_states_may_fit() {
        let mut areas = good().facts["Q1"].areas.clone();
        areas.insert(0, areas[0] * 1.6);
        assert_eq!(
            change(|c| c.facts.get_mut("Q1").unwrap().areas = areas.clone()),
            [],
            "with the sea"
        );
    }

    #[test]
    fn an_area_says_what_it_was_before_the_cut() {
        let mut case = good();
        case.units[0].geom = area([-1.0, 0.0, 1.0, 1.0]);
        case.facts.get_mut("Q1").unwrap().areas[0] *= 3.0;
        let whole = format!("{:.0} km² before", size(&case.units[0].geom));
        let message = &case.findings()[0].message;
        assert!(message.contains(&whole), "{message}");
    }

    #[test]
    fn four_fifths_of_the_shape_must_be_shared() {
        assert_eq!(change(|c| c.shares[1] = 0.79), [("shape", "AA-2".into())]);
        assert_eq!(change(|c| c.shares[1] = 0.81), []);
    }

    #[test]
    fn names_must_be_there_and_differ() {
        let same = change(|c| c.facts.get_mut("Q1").unwrap().name = "East Province".into());
        assert_eq!(same, [("name", "AA-1".into()), ("name", "AA-2".into())]);
        let none = change(|c| {
            c.facts.get_mut("Q1").unwrap().name.clear();
            c.units[0].name.clear();
        });
        assert_eq!(none, [("name", "AA-1".into())]);
    }

    #[test]
    fn the_capital_must_be_inside() {
        let at = |x: f64| change(|c| c.facts.get_mut("Q1").unwrap().capitals[0].1 = Some((x, 0.5)));
        assert_eq!(at(1.5), [("capital", "AA-1".into())]);
        assert_eq!(at(-0.01), [], "a harbour");
        let mut case = good();
        case.facts.get_mut("Q1").unwrap().capitals[0].1 = Some((1.5, 0.5));
        let message = &case.findings()[0].message;
        assert!(message.ends_with("outside, in AA-2 East"), "{message}");
    }

    #[test]
    fn what_is_not_known_is_a_finding() {
        for forget in [(|c: &mut Case| c.units[0].qid.clear()) as fn(&mut Case), |c| {
            c.facts.get_mut("Q1").unwrap().areas.clear()
        }] {
            let mut case = good();
            forget(&mut case);
            let findings = case.findings();
            assert_eq!(findings.len(), 1);
            assert_eq!((findings[0].check, findings[0].unit.as_str()), (Check::Area, "AA-1"));
            assert!(findings[0].message.contains("unknown"));
        }
    }

    fn approve(check: &str, unit: &str, amount: Option<f64>) -> crate::subdivisions::Approved {
        let [check, unit, reason, source] = [check, unit, "r", "s"].map(String::from);
        crate::subdivisions::Approved { check, unit, amount, reason, source }
    }

    #[test]
    fn an_area_that_fits_before_the_cut_is_fine() {
        // Squares with the given sizes in km².
        let of = |km2: f64| {
            let side = (km2 / size(&area([0.0, 0.0, 0.1, 0.1]))).sqrt() * 0.1;
            area([0.0, 0.0, side, side])
        };
        let found = |before: f64| {
            change(|c| {
                c.units[0].geom = of(before);
                c.fitted.geoms[0] = of(56.0);
                let facts = c.facts.get_mut("Q1").unwrap();
                facts.areas = vec![36.0];
                facts.capitals.clear();
            })
        };
        assert_eq!(found(36.0), []);
        assert_eq!(found(50.0), [("area", "AA-1".into())]);
    }

    #[test]
    fn an_approval_does_not_cover_what_got_worse() {
        let covers = |share: f64, amount: Option<f64>| {
            let mut case = good();
            case.shares[0] = share;
            case.country.approve = vec![approve("shape", "AA-1", amount)];
            let findings = case.findings();
            assert_eq!(findings.len(), 1);
            findings[0].approved
        };
        assert!(covers(0.37, Some(37.0)) && covers(0.36, Some(37.0)) && covers(0.5, Some(37.0)));
        assert!(!covers(0.20, Some(37.0)));
        assert!(!covers(0.37, None), "it has to say how much");
        let mut case = good();
        case.facts.get_mut("Q1").unwrap().areas.clear();
        case.country.approve = vec![approve("area", "AA-1", Some(12.0))];
        assert!(!case.findings()[0].approved, "what is unknown has no amount");
        case.country.approve = vec![approve("area", "AA-1", None)];
        assert!(case.findings()[0].approved);
    }

    #[test]
    fn an_approved_gap_does_not_cover_overlaps() {
        let mut case = good();
        (case.fitted.gaps, case.fitted.overlaps) = (0.05, 0.03);
        case.country.approve = vec![approve("cover", "", Some(5.0))];
        let approved: Vec<bool> = case.findings().iter().map(|f| f.approved).collect();
        assert_eq!(approved, [true, false]);
    }

    #[test]
    fn several_capitals_are_a_finding() {
        let mut case = good();
        let capitals = &mut case.facts.get_mut("Q1").unwrap().capitals;
        capitals.push(("Town".into(), Some((0.2, 0.5))));
        let findings = case.findings();
        assert_eq!(case.found(), [("capital", "AA-1".into())]);
        let message = &findings[0].message;
        assert!(message.contains("City") && message.contains("Town"), "{message}");
        case.country.capitals.insert("AA-1".into(), "Town".into());
        assert_eq!(case.found(), []);
    }

    #[test]
    fn several_capitals_still_checks_where_the_first_is() {
        let mut case = good();
        let capitals = &mut case.facts.get_mut("Q1").unwrap().capitals;
        capitals[0].1 = Some((1.5, 0.5));
        capitals.push(("Town".into(), Some((0.2, 0.5))));
        let findings = case.findings();
        assert_eq!(case.found(), [("capital", "AA-1".into()), ("capital", "AA-1".into())]);
        assert!(findings[0].message.contains("several capitals"));
        assert!(findings[1].message.contains("outside"));
    }

    #[test]
    fn shares_have_a_decimal() {
        let mut case = good();
        case.shares[0] = 0.798;
        let message = &case.findings()[0].message;
        assert!(message.contains("79.8%"), "{message}");
    }

    #[test]
    fn an_approved_finding_stays_visible() {
        let mut case = good();
        case.shares = vec![0.5, 0.5];
        case.country.approve = vec![approve("shape", "AA-1", Some(50.0))];
        let approved: Vec<bool> = case.findings().iter().map(|f| f.approved).collect();
        assert_eq!(approved, [true, false]);
    }

    #[test]
    fn an_approval_that_is_not_needed_any_more_is_a_finding() {
        let mut case = good();
        case.country.approve = vec![approve("shape", "AA-1", Some(50.0))];
        let findings = case.findings();
        assert_eq!(case.found(), [("shape", "AA-1".into())]);
        assert!(!findings[0].approved && findings[0].message.contains("approval"));
    }

    #[test]
    fn an_approval_of_what_does_not_exist_is_an_error() {
        for (id, unit) in [("shpae", "AA-1"), ("shape", "AA-9")] {
            let mut case = good();
            case.country.approve = vec![approve(id, unit, None)];
            let error = check(&case.input()).unwrap_err().to_string();
            assert!(error.contains(id) && error.contains(unit), "{error}");
        }
    }

    #[test]
    fn names_lose_the_word_for_their_type() {
        assert_eq!(good().names(), ["West", "East"]);
        let mut same = good();
        same.facts.get_mut("Q1").unwrap().name = "East".into();
        assert_eq!(same.names(), ["East", "East Province"], "they would share a name");
        same.country.names.insert("AA-1".into(), "Far West".into());
        assert_eq!(same.names(), ["Far West", "East"], "the list wins");
        let mut unknown = good();
        unknown.facts.clear();
        assert_eq!(unknown.names(), ["West", "East"], "those of OpenStreetMap");
    }

    #[test]
    fn the_word_for_the_type_may_come_first() {
        let mut case = good();
        case.country.strip =
            ["City Province of ", "Province of ", " Province"].map(String::from).into();
        case.facts.get_mut("Q1").unwrap().name = "City Province of West".into();
        case.facts.get_mut("Q2").unwrap().name = "Province of East".into();
        assert_eq!(case.names(), ["West", "East"]);
    }

    #[test]
    fn a_share_is_that_of_the_best_partner() {
        let second = [area([0.0, 0.0, 0.8, 1.0]), area([0.8, 0.0, 2.0, 1.0])];
        let shares = shares(&good().fitted.geoms, &second);
        assert!((shares[0] - 0.8).abs() < 1e-6, "{shares:?}");
        assert!((shares[1] - 1.0 / 1.2).abs() < 1e-3, "{shares:?}");
        assert_eq!(super::shares(&good().fitted.geoms, &[]), [0.0, 0.0]);
    }

    #[test]
    fn the_source_that_fits_best_counts() {
        let geoms = good().fitted.geoms;
        let first = vec![geoms[0].clone(), area([1.5, 0.0, 2.0, 1.0])];
        let second = vec![area([0.5, 0.0, 1.0, 1.0]), geoms[1].clone()];
        let shares = best_shares(&geoms, &[first, second]);
        assert!(shares.iter().all(|s| (s - 1.0).abs() < 1e-6), "{shares:?}");
        assert_eq!(best_shares(&geoms, &[]), [0.0, 0.0]);
    }

    #[test]
    fn units_that_were_merged_are_compared_with_their_parts() {
        let geoms = [area([0.0, 0.0, 2.0, 1.0]), area([2.0, 0.0, 3.0, 1.0])];
        let old =
            [area([0.0, 0.0, 0.9, 1.0]), area([0.9, 0.0, 2.1, 1.0]), area([2.1, 0.0, 3.0, 1.0])];
        let shares = shares(&geoms, &old);
        assert!((shares[0] - 2.0 / 2.1).abs() < 1e-3, "{shares:?}");
        assert!((shares[1] - 0.9).abs() < 1e-3, "{shares:?}");
    }

    #[test]
    fn units_that_were_split_fit_together() {
        // The first two were one, and the third is as it was.
        let geoms =
            [[0.0, 0.0, 1.0, 1.0], [1.0, 0.0, 3.0, 1.0], [3.0, 0.0, 4.0, 1.0]].map(area).to_vec();
        let old = vec![vec![area([0.0, 0.0, 3.0, 1.0]), area([3.0, 0.0, 4.0, 1.0])]];
        let (with, share) = together(0, &geoms, &old).unwrap();
        assert_eq!(with, [0, 1]);
        assert!((share - 1.0).abs() < 1e-6);
        // The border between the first two has moved.
        let moved = [[0.0, 0.0, 2.0, 1.0], [2.0, 0.0, 3.0, 1.0], [3.0, 0.0, 4.0, 1.0]];
        let (with, share) = together(0, &geoms, &[moved.map(area).to_vec()]).unwrap();
        assert_eq!((with, (share - 1.0).abs() < 1e-6), (vec![0, 1], true));
        assert!(together(0, &geoms[..1], &[]).is_none());
    }

    #[test]
    fn a_shape_says_with_whom_it_would_fit() {
        let mut case = good();
        case.shares[0] = 0.4;
        case.together[0] = Some((vec![0, 1], 0.97));
        let message = &case.findings()[0].message;
        assert!(message.contains("with AA-2") && message.contains("97.0%"), "{message}");
    }

    #[test]
    fn other_borders_are_read_and_cut() {
        let feature = |properties: serde_json::Value, x: f64| {
            serde_json::json!({"type": "Feature", "properties": properties, "geometry":
                {"type": "Polygon", "coordinates": [[[x, 0], [x + 1.0, 0], [x + 1.0, 1], [x, 1], [x, 0]]]}})
        };
        // Natural Earth has Crimea in Russia, but with Ukraine's code.
        let here = serde_json::json!({"adm0_a3": "BBB", "iso_3166_2": "AA-1", "CNTR_CODE": "AA"});
        let there = serde_json::json!({"adm0_a3": "BBB", "iso_3166_2": "BB-1", "CNTR_CODE": "BB"});
        let file = serde_json::json!({"features": [feature(here, 0.0), feature(there, 1.0)]});
        let shape = area([0.5, 0.0, 2.0, 1.0]);
        let read =
            |kind| cut(&read_second(file.to_string().as_bytes(), kind).unwrap(), "AA", &shape);
        assert_eq!(read(SecondKind::NaturalEarth).len(), 1, "only this country");
        assert_eq!(read(SecondKind::Eurostat).len(), 1, "only this country");
        assert_eq!(read(SecondKind::GeoBoundaries).len(), 2, "its files have one country");
        let half = size(&area([0.5, 0.0, 1.0, 1.0]));
        assert!((size(&read(SecondKind::NaturalEarth)[0]) / half - 1.0).abs() < 1e-6);
    }
}
