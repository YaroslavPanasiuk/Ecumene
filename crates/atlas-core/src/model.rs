use serde::{Deserialize, Serialize};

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
}

impl Shape {
    /// The bounding box of the largest part. Differs from `bbox` for countries on both map edges.
    pub fn main_part(&self) -> [f32; 4] {
        let area = |b: &[f32; 4]| (b[2] - b[0]) * (b[3] - b[1]);
        self.lods[2]
            .iter()
            .map(Polygon::bbox)
            .max_by(|a, b| area(a).total_cmp(&area(b)))
            .unwrap_or(self.bbox)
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
    /// Palette slot, 0..=5. Neighbours differ.
    pub color: u8,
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
}
