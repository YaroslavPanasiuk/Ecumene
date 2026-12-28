//! Checks the bundled world file.

use std::collections::HashSet;

use atlas_core::continents::Continent;
use atlas_core::format::decode;
use atlas_core::geography::{FAMOUS_RANK, Fact, Feature, Form, Group, Kind, Layer};
use atlas_core::lists::CountryList;
use atlas_core::model::*;
use atlas_core::project::{Projection, project};
use atlas_core::search::{Found, SearchIndex};
use atlas_core::spatial::{Areas, Hit, SpatialIndex};
use atlas_core::thing::Thing;

/// Without conflicts.
const BORDERS: Areas = Areas { conflicts: false, disputes: true };

fn world() -> World {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/world.ecu");
    decode(&std::fs::read(path).unwrap()).unwrap()
}

/// All 249 ISO 3166-1 codes, which include every UN member and observer, and the partly
/// recognised states.
#[test]
fn every_required_place_exists() {
    let w = world();
    let keys: HashSet<&str> = w.places.iter().map(|p| p.key.as_str()).collect();
    let missing: Vec<_> =
        include_str!("required.txt").split_whitespace().filter(|k| !keys.contains(k)).collect();
    assert!(missing.is_empty(), "missing {missing:?}");
    let count = |s: Status| w.places.iter().filter(|p| p.status == s).count();
    assert_eq!((count(Status::UnMember), count(Status::UnObserver)), (193, 2));
}

#[test]
fn everything_has_a_shape_at_every_level_and_can_be_clicked() {
    let w = world();
    let index = SpatialIndex::new(&w);
    for p in &w.places {
        assert!(p.shape.lods.iter().all(|l| !l.is_empty()), "{} has no shape", p.name);
        let id = Some(p.id);
        let ok = match index.hit(&w, p.shape.label_at, 0.0, Areas::ALL) {
            Some(Hit::Place(hit)) => hit == p.id,
            Some(Hit::Dispute { under, .. } | Hit::Control { under, .. }) => under == id,
            None => false,
        };
        assert!(ok, "{} is not found at its own label", p.name);
    }
    for d in &w.disputes {
        assert!(d.shape.lods.iter().all(|l| !l.is_empty()), "{} has no shape", d.name);
        let ok = match index.hit(&w, d.shape.label_at, 0.0, BORDERS) {
            Some(Hit::Dispute { id, .. }) => id == d.id,
            Some(Hit::Place(hit)) => d.covers == Some(hit),
            _ => false,
        };
        assert!(ok, "{} is not found at its own label", d.name);
    }
}

#[test]
fn contested_cities_are_where_the_design_says() {
    let w = world();
    let index = SpatialIndex::new(&w);
    let place_at = |lon, lat| {
        let under = match index.hit(&w, project(lon, lat), 0.0, BORDERS) {
            Some(Hit::Place(id)) => Some(id),
            Some(Hit::Dispute { under, .. }) => under,
            _ => None,
        };
        under.map(|id| w.places[id.index()].key.as_str())
    };
    for (city, lon, lat, key) in [
        ("Simferopol", 34.10, 44.95, "UKR"),
        ("Donetsk", 37.80, 48.00, "UKR"),
        ("Pristina", 21.16, 42.66, "KOS"),
        ("Hargeisa", 44.06, 9.56, "SOM"),
        ("Mogadishu", 45.34, 2.05, "SOM"),
        ("Sukhumi", 41.02, 43.01, "GEO"),
        ("Tskhinvali", 43.97, 42.23, "GEO"),
        ("Kyrenia", 33.32, 35.33, "CYP"),
        ("Tiraspol", 29.60, 46.84, "MDA"),
        ("Ramallah", 35.20, 31.90, "PSE"),
        ("Gaza", 34.45, 31.50, "PSE"),
        ("Laayoune", -13.20, 27.15, "ESH"),
        ("Taipei", 121.55, 25.04, "TWN"),
        ("Cayenne", -52.32, 4.92, "GUF"),
        ("Maseru", 27.50, -29.32, "LSO"),
    ] {
        assert_eq!(place_at(lon, lat), Some(key), "{city}");
    }
}

/// They belong to the country that most states recognise, and are marked as disputed or held by others.
#[test]
fn breakaway_regions_are_marked_parts_of_their_country() {
    let w = world();
    let index = SpatialIndex::new(&w);
    for (key, country) in [
        ("ABKHAZIA", "GEO"),
        ("SOUTH_OSSETIA", "GEO"),
        ("TRANSNISTRIA", "MDA"),
        ("NORTHERN_CYPRUS", "CYP"),
        ("SOMALILAND", "SOM"),
    ] {
        let d = w.disputes.iter().find(|d| d.key == key).expect(key);
        let owner = w.places.iter().find(|p| p.key == country).unwrap();
        assert_eq!((d.covers, &d.places[..]), (None, &[owner.id][..]), "{key}");
        let hit = index.hit(&w, d.shape.label_at, 0.0, BORDERS);
        let on_it = |id, under| id == d.id && under == Some(owner.id);
        assert!(matches!(hit, Some(Hit::Dispute { id, under }) if on_it(id, under)), "{key}");
        assert!(!w.places.iter().any(|p| p.name == d.name), "{key} is also a place");
    }
}

#[test]
fn every_un_member_has_the_essentials() {
    for p in world().places.iter().filter(|p| p.status == Status::UnMember) {
        let f = &p.facts;
        assert!(f.capital.is_some(), "{} has no capital", p.name);
        assert!(f.population.is_some_and(|n| n > 5_000), "{} has no population", p.name);
        assert!(f.area_km2.is_some_and(|a| a > 1.0), "{} has no area", p.name);
        assert!(p.flag_png.is_some(), "{} has no flag", p.name);
    }
}

#[test]
fn capitals_are_where_they_should_be() {
    let w = world();
    for p in w.places.iter().filter(|p| p.status == Status::UnMember) {
        assert!(p.capital_at.is_some(), "the capital of {} has no position", p.name);
    }
    for (key, lon, lat) in [
        ("UKR", 30.52, 50.45),
        ("ESP", -3.70, 40.42),
        ("AUS", 149.13, -35.29),
        ("BRA", -47.88, -15.79),
        ("USA", -77.04, 38.90),
        ("FJI", 178.44, -18.14),
    ] {
        let p = w.places.iter().find(|p| p.key == key).unwrap();
        let (at, want) = (p.capital_at.unwrap(), project(lon, lat));
        let off = (at[0] - want[0]).hypot(at[1] - want[1]);
        assert!(off < 0.005, "{:?} is {off} away", p.facts.capital); // About 30 km.
    }
}

#[test]
fn stays_small() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/world.ecu");
    assert!(std::fs::metadata(path).unwrap().len() < 15_000_000);
}

/// At its label, or a few pixels beside it, without zooming in all the way.
#[test]
fn small_disputes_can_be_clicked_from_afar() {
    let w = world();
    let index = SpatialIndex::new(&w);
    let found_at = |d: &Dispute, zoom: f32| {
        let pixel = 1.0 / (215.0 * zoom); // 215 fits the world into a window.
        let slop = 6.0 * pixel;
        let at = [d.shape.label_at[0] + 3.0 * pixel, d.shape.label_at[1]];
        let hit = |at| index.hit(&w, at, slop, Areas::ALL);
        let is_it = |hit| matches!(hit, Some(Hit::Dispute { id, .. }) if id == d.id);
        is_it(hit(d.shape.label_at)) && is_it(hit(at))
    };
    let small = |d: &&Dispute| index.is_dispute_dot(d, 6.0 / 215.0);
    for d in w.disputes.iter().filter(small) {
        // Neighbours such as the Golan Heights and its buffer zone share a dot when far away.
        assert!([1.0, 3.0, 9.0, 27.0].iter().any(|zoom| found_at(d, *zoom)), "{}", d.name);
    }
    for name in ["Dokdo / Takeshima", "Rockall"] {
        let d = w.disputes.iter().find(|d| d.name.starts_with(name)).expect(name);
        assert!(found_at(d, 1.0), "{name} on the whole map");
    }
}

#[test]
fn common_searches_find_the_right_place_first() {
    let w = world();
    let index = SearchIndex::new(&w);
    for (query, expected) in [
        ("uk", "United Kingdom"),
        ("us", "United States"),
        ("falklands", "Falkland Islands"),
        ("st lucia", "Saint Lucia"),
        ("st. vincent", "Saint Vincent and the Grenadines"),
        ("st kitts", "Saint Kitts and Nevis"),
        ("cote d ivoire", "Côte d'Ivoire"),
        ("cote divoire", "Côte d'Ivoire"),
        ("drc", "DR Congo"),
        ("moldavia", "Moldova"),
        ("liancourt", "Dokdo / Takeshima"),
        ("donbas", "Ukraine"),
        ("kiev", "Ukraine"),
        ("turkey", "Türkiye"),
        ("niger", "Niger"),
        ("everest", "Mount Everest"),
        ("dnipro", "Dnieper"),
        ("sahara", "Sahara"),
        ("danube", "Danube"),
        ("korea", "North Korea"),
        ("hong", "Hong Kong"),
        ("arabia", "Saudi Arabia"),
        ("congo", "DR Congo"),
    ] {
        let name = match index.find(query, 1).first() {
            Some(Found::Place(id)) => w.places[id.index()].name.as_str(),
            Some(Found::Dispute(id)) => w.disputes[id.index()].name.as_str(),
            Some(Found::Feature(id)) => w.features[id.index()].name.as_str(),
            None => "nothing",
        };
        assert_eq!(name.replace('’', "'"), expected, "{query}");
    }
}

#[test]
fn the_right_half_of_a_shared_island_is_clicked() {
    let w = world();
    let index = SpatialIndex::new(&w);
    let place = |key: &str| w.places.iter().find(|p| p.key == key).unwrap();
    for scale in [100.0, 1000.0, 10_000.0] {
        for p in ["MAF", "SXM"].map(place) {
            let click = index.click(&w, p.shape.label_at, scale, |_| true);
            assert_eq!(click.on, Some(Thing::Place(p.id)), "{} at {scale}", p.name);
        }
    }
    let (vatican, italy) = (place("VAT"), place("ITA"));
    // Just outside the Vatican, in Rome.
    let [x, y] = vatican.shape.label_at;
    let click = index.click(&w, [x + 0.005, y], 1000.0, |_| true);
    assert_eq!(click.on, Some(Thing::Place(vatican.id)));
    assert!([vatican, italy].iter().all(|p| click.reach.contains(&Thing::Place(p.id))));
}

fn feature<'a>(w: &'a World, kind: Kind, name: &str) -> &'a Feature {
    let found = w.features.iter().find(|f| f.kind == kind && f.name == name);
    found.unwrap_or_else(|| panic!("no {name}"))
}

#[test]
fn well_known_features_are_there() {
    let w = world();
    use Kind::*;
    for (kind, name) in [
        (Ocean, "North Pacific Ocean"),
        (Ocean, "South Atlantic Ocean"),
        (Ocean, "North Atlantic Ocean"),
        (Sea, "Black Sea"),
        (Lake, "Lake Victoria"),
        (Lake, "Lake Baikal"),
        (River, "Amazon"),
        (River, "Nile"),
        (River, "Danube"),
        (River, "Dnieper"),
        (Peak, "Mount Fuji"),
        (Range, "Alps"),
        (Desert, "Sahara"),
        (Canyon, "Grand Canyon"),
        (Waterfall, "Victoria Falls"),
    ] {
        assert!(feature(&w, kind, name).rank <= 2, "{name}");
    }
    assert_eq!(feature(&w, Peak, "Mount Everest").fact, Some(Fact::HeightM(8849)));
}

/// The source has them as lakes, but nobody would look for a lake.
const NEVER_ASKED: [&str; 3] = ["North Channel", "Saginaw Bay", "St. Marys River"];

#[test]
fn bays_and_rivers_among_the_lakes_are_not_asked() {
    let w = world();
    for name in NEVER_ASKED {
        assert_eq!(feature(&w, Kind::Lake, name).play.as_ref().unwrap().continents, [], "{name}");
    }
    let huron = feature(&w, Kind::Lake, "Lake Huron");
    for name in ["North Channel", "Saginaw Bay"] {
        let at = feature(&w, Kind::Lake, name).label_at;
        assert!(huron.areas(2).iter().any(|a| a.contains(at)), "{name} is still part of the lake");
    }
}

#[test]
fn every_stretch_of_the_nile_is_the_nile() {
    let w = world();
    let whole = |name: &str| {
        let id = feature(&w, Kind::River, name).play.as_ref().unwrap().part_of;
        id.map(|id| &*w.features[id.index()].name)
    };
    for name in ["White Nile", "Blue Nile"] {
        assert_eq!(whole(name), Some("Nile"), "{name}");
    }
    for name in ["Mountain Nile", "Albert Nile", "Victoria Nile"] {
        assert_eq!(whole(name), Some("White Nile"), "{name}");
    }
    assert_eq!(whole("Abay"), Some("Blue Nile"));
    assert_eq!(whole("Nile"), None);
}

#[test]
fn games_know_every_named_feature() {
    use Group::*;
    let w = world();
    for (group, famous, all) in [
        (Seas, 50, 69),
        (Bays, 18, 90),
        (Straits, 6, 33),
        (Lakes, 82, 324),
        (Rivers, 77, 338),
        (Peaks, 50, 276),
        (Ranges, 75, 219),
        (Deserts, 17, 57),
        (FamousPlaces, 32, 51),
    ] {
        let named = w.features.iter().filter(|f| {
            !f.name.is_empty() && f.kind.group() == group && !NEVER_ASKED.contains(&&*f.name)
        });
        let named: Vec<&Feature> = named.collect();
        let count = named.iter().filter(|f| f.rank <= FAMOUS_RANK).count();
        assert_eq!((count, named.len()), (famous, all), "{group:?}");
        for f in named {
            let play = f.play.as_ref().unwrap_or_else(|| panic!("{} has no play", f.name));
            assert!(!play.continents.is_empty(), "{} is nowhere", f.name);
            let has_outline = !f.areas(2).is_empty();
            assert!(has_outline || !matches!(f.form, Form::Name), "{} has no outline", f.name);
        }
    }
}

#[test]
fn features_are_where_people_expect_them() {
    use Continent::*;
    use Kind::*;
    let w = world();
    let of = |kind, name| feature(&w, kind, name).play.as_ref().unwrap().continents.clone();
    assert_eq!(of(Lake, "Lake Baikal"), [Asia]);
    assert_eq!(of(River, "Danube"), [Europe]);
    assert_eq!(of(River, "Nile"), [Africa]);
    assert_eq!(of(River, "Amazon"), [SouthAmerica]);
    assert_eq!(of(Peak, "Mount Kilimanjaro"), [Africa]);
    assert!(of(Peak, "Mount Elbrus").contains(&Europe));
    assert_eq!(of(Sea, "Mediterranean Sea"), [Africa, Asia, Europe]);
}

#[test]
fn a_part_of_a_sea_leads_to_the_whole() {
    let w = world();
    let wholes = |name: &str| {
        let above = |f: &&Feature| f.play.as_ref()?.part_of.map(|id| &w.features[id.index()]);
        let start = w.features.iter().find(|f| f.name == name && f.kind.layer() == Layer::Seas);
        let start = start.unwrap_or_else(|| panic!("no {name}"));
        let chain = std::iter::successors(above(&start), above);
        chain.map(|f| f.name.as_str()).collect::<Vec<_>>()
    };
    assert_eq!(wholes("Adriatic Sea"), ["Mediterranean Sea", "North Atlantic Ocean"]);
    assert_eq!(wholes("Arabian Sea"), ["Indian Ocean"]);
}

#[test]
fn outlines_are_sound_in_every_projection() {
    for to in Projection::ALL {
        let w = world().into_projection(to);
        let areas = w.features.iter().flat_map(|f| (0..3).flat_map(|lod| f.areas(lod)));
        let mut points = areas.flat_map(|p| &p.rings).flatten().flatten();
        assert!(points.all(|x| x.is_finite()), "{to:?}");
    }
}

#[test]
fn what_the_whole_world_shows_is_large() {
    for f in world().features.iter().filter(|f| f.rank == 0) {
        let [left, bottom, right, top] = f.bbox;
        let point = matches!(f.form, Form::Point);
        assert!(point || (right - left).hypot(top - bottom) > 0.02, "{}", f.name);
        assert_ne!(f.name, "McLeod Bay", "a part of the Great Slave Lake");
    }
}

#[test]
fn every_layer_shows_something_of_the_whole_world() {
    let w = world();
    for layer in Layer::ALL {
        let first = w.features.iter().filter(|f| f.kind.layer() == layer && f.rank == 0);
        assert!(first.count() >= 5, "{layer:?}");
    }
}

#[test]
fn rivers_are_whole_although_their_names_change() {
    let w = world();
    let yellow = feature(&w, Kind::River, "Yellow River");
    let sources = Projection::default().project(97.0, 35.0);
    assert!(yellow.bbox[0] < sources[0] + 0.02, "from the west of China");
    for part in ["Huang", "Dicle", "Dnepre"] {
        assert!(!w.features.iter().any(|f| f.name == part), "{part}");
    }
}

#[test]
fn arms_of_a_delta_come_after_their_river() {
    let w = world();
    for (river, arm) in [("Nile", "Rosetta Branch"), ("Danube", "Bratul Chillia")] {
        let rank = |name| feature(&w, Kind::River, name).rank;
        assert!(rank(river) + 2 < rank(arm), "{arm}");
    }
}

#[test]
fn features_are_in_the_right_country() {
    let w = world();
    let index = SpatialIndex::new(&w);
    let under = |at| match index.hit(&w, at, 0.0, BORDERS) {
        Some(Hit::Place(id)) => Some(id),
        Some(Hit::Dispute { under, .. }) => under,
        _ => None,
    };
    for (kind, name, keys) in [
        (Kind::Peak, "Mount Everest", ["NPL", "CHN"]),
        (Kind::Peak, "Hoverla", ["UKR", "UKR"]),
        (Kind::Peak, "Mount Fuji", ["JPN", "JPN"]),
        (Kind::Canyon, "Grand Canyon", ["USA", "USA"]),
        (Kind::Sight, "Uluru", ["AUS", "AUS"]),
        (Kind::Desert, "Gobi Desert", ["MNG", "CHN"]),
        (Kind::River, "Dnieper", ["UKR", "BLR"]),
    ] {
        let place = under(feature(&w, kind, name).label_at).expect(name);
        let key = w.places[place.index()].key.as_str();
        assert!(keys.contains(&key), "{name} is in {key}");
    }
    // A mistyped position would be out at sea.
    for f in w.features.iter().filter(|f| f.kind.layer() == Layer::FamousPlaces) {
        let [x, y] = f.label_at;
        let steps = || (-25..=25).map(|i| i as f32 * 0.002);
        let land = steps().any(|dx| steps().any(|dy| under([x + dx, y + dy]).is_some()));
        assert!(land, "{} is far from land", f.name);
    }
}

#[test]
fn features_fit_every_projection() {
    for projection in Projection::ALL {
        let w = world().into_projection(projection);
        assert!(!w.features.is_empty());
        assert_eq!(w.validate(), Ok(()), "{projection:?}");
    }
}

#[test]
fn lists_have_the_right_places() {
    let of = |list| world().showing(list);
    let iso: HashSet<&str> = include_str!("required.txt").split_whitespace().take(249).collect();
    let shown = of(CountryList::Iso);
    assert_eq!(shown.places.iter().map(|p| p.key.as_str()).collect::<HashSet<_>>(), iso);
    let count = |list| of(list).places.len();
    assert_eq!(count(CountryList::UnMembers), 193);
    assert_eq!(count(CountryList::UnStates), 195);
    assert_eq!(count(CountryList::States), 198);
    assert_eq!(count(CountryList::Everything), world().places.len());
}

#[test]
fn every_list_works_in_every_projection() {
    let area = |shapes: &[&Shape], lod: usize| -> f64 {
        let polygons = shapes.iter().flat_map(|s| &s.lods[lod]);
        let rings = polygons.flat_map(|p| p.rings.iter().enumerate());
        let ring = |r: &Vec<Pt>| {
            let o = r[0].map(f64::from);
            let at = |i: usize| {
                let p = r[i % r.len()].map(f64::from);
                [p[0] - o[0], p[1] - o[1]]
            };
            let sum: f64 =
                (0..r.len()).map(|i| at(i)[0] * at(i + 1)[1] - at(i)[1] * at(i + 1)[0]).sum();
            sum.abs() / 2.0
        };
        rings.map(|(i, r)| if i == 0 { ring(r) } else { -ring(r) }).sum()
    };
    for projection in Projection::ALL {
        let all = world().into_projection(projection);
        for list in CountryList::ALL {
            let w = all.clone().showing(list);
            assert_eq!(w.validate(), Ok(()), "{list:?}");
            for lod in 0..3 {
                let before = area(&all.places.iter().map(|p| &p.shape).collect::<Vec<_>>(), lod);
                let shapes = w.places.iter().map(|p| &p.shape).chain(&w.plain);
                let after = area(&shapes.collect::<Vec<_>>(), lod);
                let off = (after - before).abs() / before;
                assert!(off < 1e-5, "{projection:?} {list:?} {lod}: {before} became {after}");
            }
        }
    }
}

#[test]
fn territories_are_part_of_their_country() {
    let w = world().showing(CountryList::UnMembers);
    let index = SpatialIndex::new(&w);
    let hit = |lon, lat| match index.hit(&w, project(lon, lat), 1e-6, BORDERS)? {
        Hit::Place(id) => Some(w.places[id.index()].key.as_str()),
        Hit::Dispute { id, .. } => Some(w.disputes[id.index()].key.as_str()),
        Hit::Control { .. } => None,
    };
    assert_eq!(hit(-40.0, 72.0), Some("DNK"), "Greenland");
    assert_eq!(hit(-53.0, 4.0), Some("FRA"), "French Guiana");
    assert_eq!(hit(114.15, 22.4), Some("CHN"), "Hong Kong");
    assert_eq!(hit(0.0, -80.0), None, "Antarctica");
    // Disputes over a place that is not listed answer for themselves.
    let place = |key: &str| w.places.iter().find(|p| p.key == key).unwrap();
    for (lon, lat) in [(20.9, 42.6), (121.0, 23.8)] {
        assert!(hit(lon, lat).is_some_and(|key| w.disputes.iter().any(|d| d.key == key)));
    }
    let [left, .., top] = place("DNK").shape.main_part();
    assert!(left > project(0.0, 55.0)[0] && top < project(0.0, 60.0)[1], "Denmark is Jutland");
    // No border is left between China and Hong Kong at any level.
    for lod in &place("CHN").shape.lods {
        let all: Vec<Pt> = lod.iter().flat_map(|p| p.rings.iter().flatten()).copied().collect();
        let mut seen = HashSet::new();
        let twice = all.iter().filter(|p| !seen.insert(p.map(f32::to_bits))).count();
        assert!(twice <= 2, "{twice} points are there twice");
    }
}

#[test]
fn joined_land_has_another_colour_than_its_neighbours() {
    for list in CountryList::ALL {
        let w = world().showing(list);
        let pairs = w.places.iter().flat_map(|p| p.neighbours.iter().map(move |n| (p, n)));
        let alike: Vec<_> = pairs
            .map(|(p, n)| (p, &w.places[n.index()]))
            .filter(|(p, n)| p.color == n.color && p.key < n.key)
            .map(|(p, n)| (&p.key, &n.key))
            .collect();
        assert!(alike.is_empty(), "{list:?}: {alike:?}");
    }
}

#[test]
fn a_part_of_a_lake_or_range_leads_to_the_whole() {
    let w = world();
    let parts = [
        ("McLeod Bay", "Great Slave Lake"),
        ("Pensacola Mountains", "Transantarctic Mountains"),
        ("Queen Maud Mountains", "Transantarctic Mountains"),
        ("Southern Ghats", "Western Ghats"),
        ("M'Clure Strait", "Northwest Passage"),
    ];
    for (part, whole) in parts {
        let mut found = w.features.iter().filter(|f| f.name == part).peekable();
        assert!(found.peek().is_some(), "{part}");
        for f in found {
            let above = f.play.as_ref().unwrap().part_of.map(|id| &*w.features[id.index()].name);
            assert_eq!(above, Some(whole), "{part}");
        }
    }
}

#[test]
fn names_that_are_asked_are_whole_and_belong_to_one() {
    let w = world();
    let count = |name: &str| w.features.iter().filter(|f| f.name == name).count();
    for once in ["Salween", "Ottawa", "Lake Te Anau", "Western Ghats", "Glåma", "Göta älv"] {
        assert_eq!(count(once), 1, "{once}");
    }
    for broken in ["Nu", "R. des Outaouais", "Glma", "Gta lv", "Pnuco", "Inarijrvi"] {
        assert_eq!(count(broken), 0, "{broken}");
    }
    let spaced = w.features.iter().find(|f| f.name.contains("  ") || f.name.trim() != f.name);
    assert_eq!(spaced.map(|f| &f.name), None);
    for peak in ["Mauna Kea", "Haleakalā"] {
        let f = w.features.iter().find(|f| f.name == peak).unwrap();
        assert_eq!(f.play.as_ref().unwrap().continents, [Continent::Oceania], "{peak}");
    }
}
