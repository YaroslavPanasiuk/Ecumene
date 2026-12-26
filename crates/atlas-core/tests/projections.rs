//! Checks the bundled world file in every projection.

use atlas_core::format::decode;
use atlas_core::model::*;
use atlas_core::project::Projection;
use atlas_core::spatial::{Areas, Hit, SpatialIndex};

fn check(to: Projection) {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/world.ecu");
    let w = decode(&std::fs::read(path).unwrap()).unwrap().into_projection(to);
    assert_eq!(w.validate(), Ok(()), "{to:?}");
    let [x, y] = to.extent().map(|e| e + 1e-5);
    for shape in w.places.iter().map(|p| &p.shape).chain(w.disputes.iter().map(|d| &d.shape)) {
        let [left, bottom, right, top] = shape.bbox;
        assert!(left >= -x && right <= x && bottom >= -y && top <= y, "{to:?}: off the globe");
    }
    let index = SpatialIndex::new(&w);
    let under = |at: Pt| match index.hit(&w, at, 0.0, Areas::ALL) {
        Some(Hit::Place(id)) => Some(id),
        Some(Hit::Dispute { under, .. } | Hit::Control { under, .. }) => under,
        None => None,
    };
    for p in &w.places {
        assert_eq!(under(p.shape.label_at), Some(p.id), "{to:?}: {} at its label", p.name);
    }
    for (city, lon, lat, key) in [
        ("Kyiv", 30.52, 50.45, "UKR"),
        ("Maseru", 27.6, -29.4, "LSO"),
        ("Inland Chukotka", 172.0, 66.5, "RUS"),
        ("Uelen side of the date line", -173.0, 66.5, "RUS"),
        ("Winnipeg", -97.14, 49.9, "CAN"),
        ("Just south of the 49th parallel", -105.0, 48.95, "USA"),
        ("Just north of it", -105.0, 49.05, "CAN"),
        ("South Pole side of Antarctica", 60.0, -80.0, "ATA"),
    ] {
        let found = under(to.project(lon, lat)).map(|id| w.places[id.index()].key.as_str());
        assert_eq!(found, Some(key), "{to:?}: {city}");
    }
    assert_eq!(under(to.project(-30.0, 30.0)), None, "{to:?}: the Atlantic");
}

macro_rules! check {
    ($($name:ident: $projection:ident),* $(,)?) => {$(
        #[test]
        fn $name() {
            check(Projection::$projection);
        }
    )*};
}
check! {
    equal_earth: EqualEarth,
    robinson: Robinson,
    winkel_tripel: WinkelTripel,
    natural_earth: NaturalEarth,
    mollweide: Mollweide,
    mercator: Mercator,
    gall_peters: GallPeters,
    equirectangular: Equirectangular,
}
