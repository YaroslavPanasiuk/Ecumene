//! Checks the bundled file with the states of earlier years.

use atlas_core::history::{YEARS, decode};

#[test]
fn the_file_is_complete() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/history.ecu");
    let bytes = std::fs::read(path).unwrap();
    assert!(bytes.len() < 5_000_000, "{} bytes", bytes.len());
    for year in YEARS {
        let era = decode(&bytes, year).unwrap();
        assert!(!era.states.is_empty(), "nothing in {year}");
        for s in &era.states {
            let texts = [&s.name, &s.article, &s.description];
            assert!(texts.iter().all(|t| !t.trim().is_empty()), "{} in {year}: {texts:?}", s.name);
            let then = s.from <= year && s.to.is_none_or(|to| year <= to);
            assert!(then, "{} in {year}: {} to {:?}", s.name, s.from, s.to);
        }
    }
}
