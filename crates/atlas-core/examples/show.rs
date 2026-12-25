//! Prints the facts of the places whose keys are given.

fn main() {
    let bytes = std::fs::read("assets/world.ecu").expect("readable file");
    let world = atlas_core::format::decode(&bytes).expect("valid world file");
    if std::env::args().any(|a| a == "--review") {
        for p in &world.places {
            let f = &p.facts;
            let who =
                [&f.head_of_state, &f.head_of_government].map(|h| h.as_deref().unwrap_or("-"));
            println!("{}: {} / {} [{}]", p.key, who[0], who[1], f.languages.join(","));
        }
    }
    for key in std::env::args().skip(1) {
        for p in world.places.iter().filter(|p| p.key == key) {
            println!("{}: {:?}", p.name, p.facts);
        }
    }
}
