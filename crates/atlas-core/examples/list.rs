//! Prints a world file's contents for review.

use atlas_core::{format::decode, model::Status};

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| "assets/world.ecu".into());
    let w = decode(&std::fs::read(path).expect("readable file")).expect("valid world file");
    for p in &w.places {
        let sovereign = p.sovereign.map(|s| w.places[s.index()].name.as_str()).unwrap_or("-");
        if p.status != Status::UnMember {
            println!("{}\t{}\t{:?}\t{sovereign}", p.key, p.name, p.status);
        }
    }
    if std::env::args().any(|a| a == "--ids") {
        for p in &w.places {
            println!("id\t{}\t{}\t{}", p.key, p.qid, p.name);
        }
    }
    let missing = |name: &str, has: &dyn Fn(&atlas_core::model::Place) -> bool| {
        let (un, rest): (Vec<_>, Vec<_>) =
            w.places.iter().filter(|p| !has(p)).partition(|p| p.status == Status::UnMember);
        let names = |l: Vec<&atlas_core::model::Place>| {
            l.iter().map(|p| p.key.as_str()).collect::<Vec<_>>().join(" ")
        };
        println!("no {name}: UN members [{}], others [{}]", names(un), names(rest));
    };
    missing("official name", &|p| p.facts.official_name.is_some());
    missing("capital", &|p| p.facts.capital.is_some());
    missing("population", &|p| p.facts.population.is_some());
    missing("area", &|p| p.facts.area_km2.is_some());
    missing("government", &|p| p.facts.government.is_some());
    missing("head of state", &|p| p.facts.head_of_state.is_some());
    missing("head of government", &|p| p.facts.head_of_government.is_some());
    missing("languages", &|p| !p.facts.languages.is_empty());
    missing("currency", &|p| !p.facts.currencies.is_empty());
    missing("GDP", &|p| p.facts.gdp_usd.is_some());
    missing("calling code", &|p| p.facts.calling_code.is_some());
    missing("domain", &|p| p.facts.tld.is_some());
    missing("time zone", &|p| !p.facts.time_zones.is_empty());
    missing("flag", &|p| p.flag_png.is_some());
    for c in &w.conflicts {
        println!("conflict\t{}\t{} areas\t{} towns", c.name, c.areas.len(), c.towns.len());
    }
}
