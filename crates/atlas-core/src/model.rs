use serde::{Deserialize, Serialize};

use crate::continents::Continent;
use crate::geography::Feature;

/// A projected point: Earth radius = 1, y up.
pub type Pt = [f32; 2];

macro_rules! id {
    ($($name:ident),*) => {$(
        #[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(pub u16);
        impl $name {
            pub fn index(self) -> usize {
                self.0 as usize
            }
        }
    )*};
}
id!(PlaceId, DisputeId, ConflictId);

/// The first ring is the outline, the rest are holes. Rings are not closed.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Polygon {
    pub rings: Vec<Vec<Pt>>,
}

impl Polygon {
    /// `[min_x, min_y, max_x, max_y]` of the outline.
    pub fn bbox(&self) -> [f32; 4] {
        let start = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        self.rings
            .iter()
            .take(1)
            .flatten()
            .fold(start, |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])
    }

    pub fn contains(&self, p: Pt) -> bool {
        let mut inside = false;
        for ring in &self.rings {
            let mut a = match ring.last() {
                Some(last) => *last,
                None => continue,
            };
            for &b in ring {
                if (a[1] > p[1]) != (b[1] > p[1])
                    && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
                {
                    inside = !inside;
                }
                a = b;
            }
        }
        inside
    }
}

/// `lods[0]` is the coarsest. `bbox` is `[min_x, min_y, max_x, max_y]`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Shape {
    pub lods: [Vec<Polygon>; 3],
    pub bbox: [f32; 4],
    pub label_at: Pt,
    /// Set if other land has joined, which may be larger: the box of the main part before.
    #[serde(skip)]
    pub main: Option<[f32; 4]>,
}

impl Shape {
    /// The bounding box of the largest part. Differs from `bbox` for countries on both map edges.
    pub fn main_part(&self) -> [f32; 4] {
        if let Some(main) = self.main {
            return main;
        }
        let area = |b: &[f32; 4]| (b[2] - b[0]) * (b[3] - b[1]);
        self.lods[2]
            .iter()
            .map(Polygon::bbox)
            .max_by(|a, b| area(a).total_cmp(&area(b)))
            .unwrap_or(self.bbox)
    }

    /// Whether every ring encloses something and every number is one. Parts may be missing.
    pub fn is_sound(&self) -> bool {
        let ring = |r: &Vec<Pt>| r.len() >= 3 && r.iter().flatten().all(|x| x.is_finite());
        let polygon = |p: &Polygon| !p.rings.is_empty() && p.rings.iter().all(ring);
        let place = self.bbox.iter().chain(&self.label_at).all(|x| x.is_finite());
        place && self.lods.iter().flatten().all(polygon)
    }

    /// The side of a square as large as all parts together.
    pub fn land_size(&self) -> f32 {
        // Around the first corner, as tiny islands would be lost in the rounding otherwise.
        let area = |ring: &Vec<Pt>| {
            let Some(from) = ring.first() else { return 0.0 };
            let at = |p: &Pt| [p[0] - from[0], p[1] - from[1]];
            let cross = |w: &[Pt]| {
                let (a, b) = (at(&w[0]), at(&w[1]));
                a[0] * b[1] - a[1] * b[0]
            };
            ring.windows(2).map(cross).sum::<f32>().abs() / 2.0
        };
        let land = |polygon: &Polygon| {
            let mut rings = polygon.rings.iter().map(area);
            rings.next().unwrap_or(0.0) - rings.sum::<f32>()
        };
        self.lods[2].iter().map(land).sum::<f32>().max(0.0).sqrt()
    }

    /// The longer side of the largest part.
    pub fn main_part_size(&self) -> f32 {
        let b = self.main_part();
        (b[2] - b[0]).max(b[3] - b[1])
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    UnMember,
    UnObserver,
    PartlyRecognised,
    Unrecognised,
    Dependency,
    Special,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default, deny_unknown_fields)] // For hand-written corrections; the world file has every field.
pub struct Facts {
    pub official_name: Option<String>,
    pub capital: Option<String>,
    pub population: Option<u64>,
    pub area_km2: Option<f64>,
    pub government: Option<String>,
    pub head_of_state: Option<String>,
    pub head_of_government: Option<String>,
    pub languages: Vec<String>,
    pub currencies: Vec<String>,
    pub gdp_usd: Option<f64>,
    pub calling_code: Option<String>,
    pub tld: Option<String>,
    pub time_zones: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Place {
    pub id: PlaceId,
    pub key: String,
    pub qid: String,
    pub name: String,
    pub aliases: Vec<String>,
    pub status: Status,
    pub sovereign: Option<PlaceId>,
    pub recognition: Option<String>,
    pub facts: Facts,
    pub neighbours: Vec<PlaceId>,
    pub flag_png: Option<Vec<u8>>,
    pub shape: Shape,
    /// Where `facts.capital` is. The world file keeps these in a section of their own.
    #[serde(skip)]
    pub capital_at: Option<Pt>,
    /// Set for a state of an earlier year.
    #[serde(skip)]
    pub past: Option<Past>,
    /// Palette slot, 0..=5. Neighbours differ.
    pub color: u8,
}

/// What is known of a state of an earlier year. Years BC are negative.
#[derive(Clone, Debug, PartialEq)]
pub struct Past {
    pub from: i32,
    /// `None` if it still exists.
    pub to: Option<i32>,
    /// The title of its article in the English Wikipedia.
    pub article: String,
    pub description: String,
    /// Empty in years whose states are not sorted into continents.
    pub continents: Vec<Continent>,
    /// In the year of the map, as the flag. See `Place::capital`.
    pub capital: Option<String>,
    pub flag_png: Option<Vec<u8>>,
    /// No source says that the flag was in use in that year.
    pub flag_undated: bool,
}

impl Place {
    /// That of the year of the map. `facts.capital` stays empty on old maps.
    pub fn capital(&self) -> Option<&str> {
        self.past.as_ref().map_or(&self.facts.capital, |past| &past.capital).as_deref()
    }

    /// For games: that of the year of the map. `flag_png` stays empty on old maps.
    pub fn flag(&self) -> Option<&[u8]> {
        self.shown_flag().filter(|_| !self.has_undated_flag())
    }

    /// The same for Explore, which also shows one that is undated, and says so.
    pub fn shown_flag(&self) -> Option<&[u8]> {
        self.past.as_ref().map_or(&self.flag_png, |past| &past.flag_png).as_deref()
    }

    pub fn has_undated_flag(&self) -> bool {
        self.past.as_ref().is_some_and(|past| past.flag_undated)
    }
}

/// What a world of an earlier year has besides its states.
#[derive(Clone, Debug, PartialEq)]
pub struct Old {
    pub year: i32,
    /// The shapes of today's places. States reach a little past the coast and count only on this land.
    pub land: Vec<Shape>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Dispute {
    pub id: DisputeId,
    pub key: String,
    pub name: String,
    pub claimants: Vec<String>,
    pub controller: String,
    pub summary: String,
    pub places: Vec<PlaceId>,
    /// Set when the dispute is about a whole place, which then answers for it when clicked.
    pub covers: Option<PlaceId>,
    pub shape: Shape,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Party {
    pub name: String,
    pub government: bool,
    /// Which red to use, 0..=3.
    pub red_shade: u8,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ControlArea {
    /// Index into the conflict's parties; `None` means contested.
    pub party: Option<u8>,
    /// Nested outlines for a soft edge, outermost first.
    pub bands: [Shape; 3],
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Town {
    pub name: String,
    pub at: Pt,
    pub party: Option<u8>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Conflict {
    pub id: ConflictId,
    pub key: String,
    pub name: String,
    pub places: Vec<PlaceId>,
    pub parties: Vec<Party>,
    pub areas: Vec<ControlArea>,
    pub towns: Vec<Town>,
    pub source_url: String,
    /// When the source was last edited, in Unix seconds.
    pub source_edited: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct World {
    /// `YYYY-MM-DD`, so versions compare as text.
    pub data_version: String,
    pub built: i64,
    /// Attribution that the sources ask for.
    pub credits: Vec<String>,
    pub places: Vec<Place>,
    pub disputes: Vec<Dispute>,
    pub conflicts: Vec<Conflict>,
    /// The world file keeps these in a section of their own.
    #[serde(skip)]
    pub features: Vec<Feature>,
    /// Set for the world of an earlier year, whose places are the states of then.
    #[serde(skip)]
    pub old: Option<Old>,
    /// Today's land that is in no place, because the chosen list of countries does not have it.
    #[serde(skip)]
    pub plain: Vec<Shape>,
    /// Set for a world whose places are units.
    #[serde(skip)]
    pub parts: Option<Parts>,
}

/// What a world of units has besides them.
#[derive(Clone, Debug, PartialEq)]
pub struct Parts {
    /// The chosen countries as places. All other land is in `plain` of the world of units.
    pub countries: Box<World>,
    /// The country of each unit, by its number there.
    pub home: Vec<PlaceId>,
    /// By unit: whether it is left out when its country is brought into view.
    pub far: Vec<bool>,
}

/// Number of colours for ordinary countries, and of reds for conflicts.
pub const FILL_COLORS: u8 = 6;
pub const RED_SHADES: u8 = 4;

impl World {
    /// Checks that everything one part says about another holds, so that lookups cannot fail later.
    pub fn validate(&self) -> Result<(), String> {
        let ensure = |ok: bool, what: &str, key: &str| {
            if ok { Ok(()) } else { Err(format!("{what} of {key} is wrong")) }
        };
        let is_place = |id: &PlaceId| id.index() < self.places.len();
        for (i, p) in self.places.iter().enumerate() {
            ensure(p.id.index() == i, "the number", &p.key)?;
            ensure(p.sovereign.iter().all(is_place), "the sovereign", &p.key)?;
            ensure(p.neighbours.iter().all(is_place), "a neighbour", &p.key)?;
            ensure(p.color < FILL_COLORS, "the colour", &p.key)?;
            ensure(p.shape.is_sound(), "the outline", &p.key)?;
            let sound = p.capital_at.iter().flatten().all(|x| x.is_finite());
            ensure(sound, "the capital", &p.key)?;
        }
        for (i, d) in self.disputes.iter().enumerate() {
            ensure(d.id.index() == i, "the number", &d.key)?;
            ensure(d.places.iter().chain(&d.covers).all(is_place), "a place", &d.key)?;
            ensure(d.shape.is_sound(), "the outline", &d.key)?;
        }
        for (i, c) in self.conflicts.iter().enumerate() {
            let is_party = |party: Option<u8>| party.is_none_or(|p| (p as usize) < c.parties.len());
            ensure(c.id.index() == i, "the number", &c.key)?;
            ensure(c.places.iter().all(is_place), "a place", &c.key)?;
            ensure(c.parties.iter().all(|p| p.red_shade < RED_SHADES), "a shade", &c.key)?;
            ensure(c.areas.iter().all(|a| is_party(a.party)), "a holder", &c.key)?;
            ensure(c.areas.iter().all(|a| a.bands.iter().all(Shape::is_sound)), "an area", &c.key)?;
            let town = |t: &Town| is_party(t.party) && t.at.iter().all(|x| x.is_finite());
            ensure(c.towns.iter().all(town), "a town", &c.key)?;
        }
        let land = self.old.iter().flat_map(|old| &old.land);
        for shape in land {
            ensure(shape.is_sound(), "the land", "an earlier year")?;
        }
        for shape in &self.plain {
            ensure(shape.is_sound(), "the outline", "plain land")?;
        }
        for f in &self.features {
            ensure(f.is_sound(), "the form", &f.key)?;
        }
        Ok(())
    }
}
