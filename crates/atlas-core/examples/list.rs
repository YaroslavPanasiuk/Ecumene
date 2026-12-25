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
    for c in &w.conflicts {
        println!("conflict\t{}\t{} areas\t{} towns", c.name, c.areas.len(), c.towns.len());
    }
}
