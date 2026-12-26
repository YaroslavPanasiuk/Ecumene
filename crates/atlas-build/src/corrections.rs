//! Applies the hand-kept corrections to Natural Earth's areas.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, bail, ensure};
use atlas_core::model::{Facts, Pt, Status};
use geo::{Area, BooleanOps, Euclidean, Length, MultiPolygon};
use serde::Deserialize;

use crate::natural_earth::RawArea;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Corrections {
    members: Members,
    #[serde(default)]
    rekey: BTreeMap<String, String>,
    #[serde(default)]
    sovereigns: BTreeMap<String, String>,
    #[serde(default)]
    split: Vec<Split>,
    #[serde(default)]
    promote: Vec<Promote>,
    #[serde(default)]
    transfer: Vec<Transfer>,
    #[serde(default)]
    merge: Vec<Merge>,
    #[serde(default)]
    ignore: Vec<Ignore>,
    #[serde(default)]
    places: BTreeMap<String, Override>,
}

#[derive(Deserialize)]
struct Members {
    un: String,
    observers: String,
}

// `reason` is required in the file so that every border change is explained there.
macro_rules! operation {
    ($name:ident { $($field:ident: $kind:ty),* }) => {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct $name { $($field: $kind,)* #[allow(dead_code)] reason: String }
    };
}
operation!(Split { units: Vec<String>, from: String, key: String });
operation!(Promote { area: String, from: Option<String>, key: String });
operation!(Transfer { area: String, from: String, to: String });
operation!(Merge { key: String, into: String });
operation!(Ignore { area: String });

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Override {
    name: Option<String>,
    qid: Option<String>,
    status: Option<Status>,
    sovereign: Option<String>,
    recognition: Option<String>,
    #[serde(default)]
    aliases: Vec<String>,
    /// Replaces what Wikidata says, field by field.
    #[serde(default)]
    facts: Facts,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Disputes {
    #[serde(default)]
    pub dispute: Vec<DisputeEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DisputeEntry {
    areas: Vec<String>,
    key: String,
    name: String,
    claimants: Vec<String>,
    controller: String,
    summary: String,
    places: Vec<String>,
    covers: Option<String>,
}

pub struct Inputs {
    pub countries: Vec<RawArea>,
    pub units: Vec<RawArea>,
    pub disputed: Vec<RawArea>,
}

pub struct PlaceDraft {
    pub key: String,
    pub qid: String,
    pub name: String,
    pub aliases: Vec<String>,
    pub status: Status,
    pub sovereign: Option<String>,
    pub recognition: Option<String>,
    /// Used when Wikidata has no official name in English.
    pub formal: String,
    /// Corrections at first; the rest is filled in from Wikidata.
    pub facts: Facts,
    /// Where the capital is, in Equal Earth.
    pub capital_at: Option<Pt>,
    pub flag_png: Option<Vec<u8>>,
    pub geom: MultiPolygon<f64>,
}

pub struct DisputeDraft {
    pub key: String,
    pub name: String,
    pub claimants: Vec<String>,
    pub controller: String,
    pub summary: String,
    pub places: Vec<String>,
    pub covers: Option<String>,
    pub geom: MultiPolygon<f64>,
}

pub struct Assembled {
    pub places: Vec<PlaceDraft>,
    pub disputes: Vec<DisputeDraft>,
}

pub fn apply(input: Inputs, c: &Corrections, disputes: Vec<DisputeEntry>) -> Result<Assembled> {
    let un: BTreeSet<&str> = c.members.un.split_whitespace().collect();
    let observers: BTreeSet<&str> = c.members.observers.split_whitespace().collect();
    let area = |key: &str| {
        let found = input.disputed.iter().find(|a| a.key == key);
        found.with_context(|| format!("no disputed area {key}"))
    };

    let mut areas = input.countries;
    for (old, new) in &c.rekey {
        let i = index(&areas, old)?;
        areas[i].key = new.clone();
        for a in areas.iter_mut().filter(|a| a.sovereign_key == *old) {
            a.sovereign_key = new.clone();
        }
    }
    for a in &mut areas {
        if let Some(key) = c.sovereigns.get(&a.sovereign_key) {
            a.sovereign_key = key.clone();
        }
    }
    for s in &c.split {
        let mut unit: Option<RawArea> = None;
        for key in &s.units {
            let found = input.units.iter().find(|u| u.key == *key);
            let found = found.with_context(|| format!("no map unit {key}"))?;
            match &mut unit {
                Some(u) => u.geom.0.extend(found.geom.0.iter().cloned()),
                None => unit = Some(found.clone()),
            }
        }
        let mut unit = unit.with_context(|| format!("{} lists no units", s.key))?;
        let host = index(&areas, &s.from)?;
        areas[host].geom = subtract(&areas[host].geom, &unit.geom);
        unit.key = s.key.clone();
        unit.sovereign_key = areas[host].sovereign_key.clone();
        areas.push(unit);
    }
    for p in &c.promote {
        let mut place = area(&p.area)?.clone();
        if let Some(from) = &p.from {
            let host = index(&areas, from)?;
            areas[host].geom = subtract(&areas[host].geom, &place.geom);
        }
        place.key = p.key.clone();
        place.sovereign_key = p.key.clone();
        areas.push(place);
    }
    for t in &c.transfer {
        let (from, to) = (index(&areas, &t.from)?, index(&areas, &t.to)?);
        let land = &area(&t.area)?.geom;
        areas[from].geom = subtract(&areas[from].geom, land);
        areas[to].geom = areas[to].geom.union(land);
    }
    for m in &c.merge {
        let gone = areas.remove(index(&areas, &m.key)?);
        let into = index(&areas, &m.into)?;
        areas[into].geom = areas[into].geom.union(&gone.geom);
    }
    // A split may leave nothing of its host, such as the combined Indian Ocean Territories.
    areas.retain(|a| !a.geom.0.is_empty());

    for key in c.places.keys() {
        index(&areas, key)?;
    }
    let keys: BTreeSet<String> = areas.iter().map(|a| a.key.clone()).collect();
    ensure!(keys.len() == areas.len(), "two places share a key");
    let place = |a: RawArea| {
        let over = c.places.get(&a.key);
        let sovereign = over
            .and_then(|o| o.sovereign.clone())
            .or_else(|| (a.sovereign_key != a.key).then_some(a.sovereign_key))
            .filter(|_| !un.contains(a.key.as_str()) && !observers.contains(a.key.as_str()));
        if let Some(s) = &sovereign {
            ensure!(keys.contains(s), "{} has unknown sovereign {s}", a.key);
        }
        let status = match over.and_then(|o| o.status) {
            Some(status) => status,
            None if un.contains(a.key.as_str()) => Status::UnMember,
            None if observers.contains(a.key.as_str()) => Status::UnObserver,
            None if sovereign.is_some() => Status::Dependency,
            None => bail!("{} ({}) needs a status", a.key, a.name),
        };
        Ok(PlaceDraft {
            status,
            sovereign,
            name: over.and_then(|o| o.name.clone()).unwrap_or(a.name),
            qid: over.and_then(|o| o.qid.clone()).unwrap_or(a.qid),
            aliases: over.map(|o| o.aliases.clone()).unwrap_or_default(),
            recognition: over.and_then(|o| o.recognition.clone()),
            facts: over.map(|o| o.facts.clone()).unwrap_or_default(),
            capital_at: None,
            flag_png: None,
            formal: a.formal,
            key: a.key,
            geom: a.geom,
        })
    };
    let places = areas.into_iter().map(place).collect::<Result<Vec<_>>>()?;

    let mut handled: BTreeSet<&str> = BTreeSet::new();
    for i in &c.ignore {
        area(&i.area)?;
        handled.insert(&i.area);
    }
    let mut drafts = Vec::new();
    for d in &disputes {
        for key in d.places.iter().chain(&d.covers) {
            ensure!(keys.contains(key), "dispute {} names unknown place {key}", d.key);
        }
        let mut geom = MultiPolygon(vec![]);
        for key in &d.areas {
            ensure!(handled.insert(key), "disputed area {key} is used twice");
            geom = geom.union(&area(key)?.geom);
        }
        drafts.push(DisputeDraft {
            key: d.key.clone(),
            name: d.name.clone(),
            claimants: d.claimants.clone(),
            controller: d.controller.clone(),
            summary: d.summary.clone(),
            places: d.places.clone(),
            covers: d.covers.clone(),
            geom,
        });
    }
    if let Some(a) = input.disputed.iter().find(|a| !handled.contains(a.key.as_str())) {
        bail!("disputed area {} ({}) is neither listed nor ignored", a.key, a.name);
    }
    Ok(Assembled { places, disputes: drafts })
}

fn index(areas: &[RawArea], key: &str) -> Result<usize> {
    areas.iter().position(|a| a.key == key).with_context(|| format!("no place {key}"))
}

/// Cuts `b` out of `a`, dropping the hair-thin leftovers of borders that do not quite match.
fn subtract(a: &MultiPolygon<f64>, b: &MultiPolygon<f64>) -> MultiPolygon<f64> {
    const MIN_WIDTH: f64 = 5e-4; // degrees, about 50 m
    let mut rest = a.difference(b);
    rest.0.retain(|p| p.unsigned_area() > MIN_WIDTH * Euclidean.length(p.exterior()) / 2.0);
    rest
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::natural_earth::polygon;
    use geo::{Area, Contains, Point};

    fn sq(key: &str, x: f64, y: f64, size: f64) -> RawArea {
        let ring = vec![[x, y], [x + size, y], [x + size, y + size], [x, y + size], [x, y]];
        RawArea {
            key: key.into(),
            qid: format!("Q-{key}"),
            name: format!("Name of {key}"),
            formal: String::new(),
            sovereign_key: key.into(),
            geom: MultiPolygon(vec![polygon(vec![ring])]),
        }
    }

    fn inputs(disputed: Vec<RawArea>) -> Inputs {
        let mut dep = sq("DEP", 30.0, 0.0, 1.0);
        dep.sovereign_key = "AA1".into();
        Inputs {
            countries: vec![sq("AAA", 0.0, 0.0, 10.0), sq("BBB", 10.0, 0.0, 10.0), dep],
            units: vec![sq("UNI", 1.0, 1.0, 2.0)],
            disputed,
        }
    }

    fn run(toml: &str, disputes: &str, disputed: Vec<RawArea>) -> Result<Assembled> {
        let c: Corrections = toml::from_str(&format!(
            "members = {{ un = 'AAA BBB', observers = '' }}\nsovereigns = {{ AA1 = 'AAA' }}\n{toml}"
        ))?;
        let d: Disputes = toml::from_str(disputes)?;
        apply(inputs(disputed), &c, d.dispute)
    }

    fn at(a: &Assembled, x: f64, y: f64) -> Vec<&str> {
        let p = Point::new(x, y);
        a.places.iter().filter(|a| a.geom.contains(&p)).map(|a| a.key.as_str()).collect()
    }

    const DISPUTE: &str = "[[dispute]]\nareas = ['D1']\nkey = 'ZONE'\nname = 'Zone'\n\
        claimants = ['A', 'B']\ncontroller = 'A'\nsummary = 'S.'\nplaces = ['AAA']\n";

    #[test]
    fn statuses_and_sovereigns_are_derived() {
        let a = run("", "", vec![]).unwrap();
        let get = |k: &str| a.places.iter().find(|p| p.key == k).unwrap();
        assert_eq!((get("AAA").status, get("AAA").sovereign.clone()), (Status::UnMember, None));
        assert_eq!(get("DEP").status, Status::Dependency);
        assert_eq!(get("DEP").sovereign.as_deref(), Some("AAA"));
    }

    #[test]
    fn split_leaves_no_overlap() {
        let t = "[[split]]\nunits = ['UNI']\nfrom = 'AAA'\nkey = 'UNI'\nreason = 'r'\n";
        let a = run(t, "", vec![]).unwrap();
        assert_eq!(at(&a, 2.0, 2.0), ["UNI"]);
        assert_eq!(at(&a, 5.0, 5.0), ["AAA"]);
        let unit = a.places.iter().find(|p| p.key == "UNI").unwrap();
        assert_eq!((unit.status, unit.sovereign.as_deref()), (Status::Dependency, Some("AAA")));
        assert!((unit.geom.unsigned_area() - 4.0).abs() < 1e-9);
    }

    #[test]
    fn promote_makes_a_place_and_keeps_the_dispute() {
        let t = "[[promote]]\narea = 'D1'\nfrom = 'AAA'\nkey = 'NEW'\nreason = 'r'\n\
                 [places]\nNEW = { name = 'Newland', status = 'Unrecognised' }\n";
        let d = DISPUTE.replace("['AAA']", "['NEW']") + "covers = 'NEW'\n";
        let a = run(t, &d, vec![sq("D1", 6.0, 6.0, 2.0)]).unwrap();
        assert_eq!(at(&a, 7.0, 7.0), ["NEW"]);
        assert_eq!(a.places.last().unwrap().name, "Newland");
        assert_eq!(a.disputes[0].covers.as_deref(), Some("NEW"));
    }

    #[test]
    fn transfer_and_merge_move_land() {
        let t = "[[transfer]]\narea = 'D1'\nfrom = 'AAA'\nto = 'BBB'\nreason = 'r'\n\
                 [[merge]]\nkey = 'DEP'\ninto = 'BBB'\nreason = 'r'\n\
                 [[ignore]]\narea = 'D1'\nreason = 'settled'\n";
        let a = run(t, "", vec![sq("D1", 6.0, 6.0, 2.0)]).unwrap();
        assert_eq!((at(&a, 7.0, 7.0), at(&a, 30.5, 0.5)), (vec!["BBB"], vec!["BBB"]));
        assert_eq!(a.places.len(), 2);
    }

    #[test]
    fn rekey_and_overrides_apply() {
        let t = "rekey = { DEP = 'DPX' }\n[places]\nDPX = { name = 'Dep', status = 'Special', \
                 aliases = ['Old'], recognition = 'None' }\n";
        let a = run(t, "", vec![]).unwrap();
        let p = a.places.iter().find(|p| p.key == "DPX").unwrap();
        assert_eq!((p.name.as_str(), p.status, p.aliases.len()), ("Dep", Status::Special, 1));
    }

    #[test]
    fn rekeying_a_sovereign_keeps_its_dependencies() {
        let t = "rekey = { AAA = 'AXX' }\n[places]\nAXX = { status = 'Special' }\n";
        let err = |a: Result<Assembled>| a.err().map(|e| e.to_string());
        // The table maps AA1 to AAA after re-keying, so refer to the new key as the real file does.
        let c = format!("members = {{ un = 'BBB', observers = '' }}\n{t}");
        let c: Corrections = toml::from_str(&c).unwrap();
        let mut i = inputs(vec![]);
        i.countries[2].sovereign_key = "AAA".into();
        let a = apply(i, &c, vec![]);
        assert_eq!(
            err(apply(inputs(vec![]), &c, vec![])).as_deref(),
            Some("DEP has unknown sovereign AA1")
        );
        let dep = a.unwrap().places.into_iter().find(|p| p.key == "DEP").unwrap();
        assert_eq!(dep.sovereign.as_deref(), Some("AXX"));
    }

    #[test]
    fn mistakes_are_reported_by_name() {
        let err = |t: &str, d: &str, areas| run(t, d, areas).err().expect("fails").to_string();
        let zone = || vec![sq("D1", 6.0, 6.0, 2.0)];
        assert!(err("[places]\nXYZ = { name = 'x' }\n", "", vec![]).contains("XYZ"));
        assert!(err("[[merge]]\nkey='QQQ'\ninto='AAA'\nreason='r'\n", "", vec![]).contains("QQQ"));
        assert!(err("", "", zone()).contains("D1"), "area neither listed nor ignored");
        assert!(err("", DISPUTE, vec![]).contains("D1"), "listed area does not exist");
        assert!(err("", &DISPUTE.replace("AAA", "NOP"), zone()).contains("NOP"));
        assert!(run("[[merge]]\nkey = 'DEP'\ninto = 'AAA'\n", "", vec![]).is_err(), "no reason");
        assert!(run("[places]\nAAA = { nmae = 'x' }\n", "", vec![]).is_err(), "misspelt field");
    }
}
