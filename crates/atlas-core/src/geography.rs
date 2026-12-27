//! Seas, lakes, rivers, mountains and famous natural places.

use serde::{Deserialize, Serialize};

use crate::continents::Continent;
use crate::model::{Polygon, Pt, World};
use crate::spatial::{distance, segment_distance};

/// Position in `World::features`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FeatureId(pub u16);

impl FeatureId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// What can be shown or hidden together.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Layer {
    Seas,
    Lakes,
    Rivers,
    Mountains,
    FamousPlaces,
}

impl Layer {
    pub const ALL: [Self; 5] =
        [Self::Seas, Self::Lakes, Self::Rivers, Self::Mountains, Self::FamousPlaces];
}

/// What games ask about together. Finer than the layers of the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Group {
    Seas,
    Bays,
    Straits,
    Lakes,
    Rivers,
    Peaks,
    Ranges,
    Deserts,
    FamousPlaces,
}

impl Group {
    pub const ALL: [Self; 9] = [
        Self::Seas,
        Self::Bays,
        Self::Straits,
        Self::Lakes,
        Self::Rivers,
        Self::Peaks,
        Self::Ranges,
        Self::Deserts,
        Self::FamousPlaces,
    ];

    /// The name used in settings and for scores.
    pub fn id(self) -> &'static str {
        match self {
            Self::Seas => "seas",
            Self::Bays => "bays",
            Self::Straits => "straits",
            Self::Lakes => "lakes",
            Self::Rivers => "rivers",
            Self::Peaks => "peaks",
            Self::Ranges => "ranges",
            Self::Deserts => "deserts",
            Self::FamousPlaces => "famous-places",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|group| group.id() == id)
    }
}

/// Stored by number, so new ones may only be added at the end.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Ocean,
    Sea,
    Gulf,
    Bay,
    Strait,
    Lake,
    Reservoir,
    River,
    Peak,
    Range,
    Desert,
    Canyon,
    Waterfall,
    Cape,
    Island,
    Sight,
}

impl Kind {
    pub fn layer(self) -> Layer {
        match self {
            Self::Ocean | Self::Sea | Self::Gulf | Self::Bay | Self::Strait => Layer::Seas,
            Self::Lake | Self::Reservoir => Layer::Lakes,
            Self::River => Layer::Rivers,
            Self::Peak | Self::Range => Layer::Mountains,
            Self::Desert
            | Self::Canyon
            | Self::Waterfall
            | Self::Cape
            | Self::Island
            | Self::Sight => Layer::FamousPlaces,
        }
    }

    pub fn group(self) -> Group {
        match self {
            Self::Ocean | Self::Sea => Group::Seas,
            Self::Gulf | Self::Bay => Group::Bays,
            Self::Strait => Group::Straits,
            Self::Lake | Self::Reservoir => Group::Lakes,
            Self::River => Group::Rivers,
            Self::Peak => Group::Peaks,
            Self::Range => Group::Ranges,
            Self::Desert => Group::Deserts,
            Self::Canyon | Self::Waterfall | Self::Cape | Self::Island | Self::Sight => {
                Group::FamousPlaces
            }
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fact {
    HeightM(i32),
    LengthKm(u32),
    AreaKm2(u32),
}

/// How a feature is drawn. Levels of detail start with the coarsest.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Form {
    /// Only its name.
    Name,
    /// A marker and its name.
    Point,
    /// Parts too small for a level are missing there.
    Area([Vec<Polygon>; 3]),
    /// Lines that are not closed.
    Line([Vec<Vec<Pt>>; 3]),
}

/// What only games need to know about a feature.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Play {
    /// Where it is, by level of detail, if its form is only a name.
    pub outline: [Vec<Polygon>; 3],
    /// Empty if games never ask about it.
    pub continents: Vec<Continent>,
    /// The smallest feature that it belongs to, as the Adriatic does to the Mediterranean.
    pub part_of: Option<FeatureId>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Feature {
    pub key: String,
    /// Empty for lakes whose name is not known.
    pub name: String,
    pub aliases: Vec<String>,
    pub kind: Kind,
    /// From 0, the most important, to `MAX_RANK`.
    pub rank: u8,
    pub label_at: Pt,
    /// `[min_x, min_y, max_x, max_y]`.
    pub bbox: [f32; 4],
    pub fact: Option<Fact>,
    pub form: Form,
    /// The world file keeps this in a section of its own.
    #[serde(skip)]
    pub play: Option<Play>,
}

pub const MAX_RANK: u8 = 6;
/// The last rank that counts as famous in games.
pub const FAMOUS_RANK: u8 = 3;

/// How far from its marker a point still reacts, in pixels.
const POINT_REACH: f32 = 9.0;
/// The same for a river and its line.
const RIVER_REACH: f32 = 5.0;

/// The named feature at a point: a marker or river near it, or else the lake that it is in.
/// `scale` is in pixels per unit of the map.
pub fn feature_at(
    w: &World,
    p: Pt,
    scale: f32,
    shown: impl Fn(&Feature) -> bool,
) -> Option<FeatureId> {
    let near = |b: &[f32; 4], reach: f32| {
        p[0] >= b[0] - reach && p[0] <= b[2] + reach && p[1] >= b[1] - reach && p[1] <= b[3] + reach
    };
    // What it is, before how far away it is.
    let place = |f: &Feature| -> Option<(u8, f32)> {
        let (order, reach, away) = match &f.form {
            Form::Name => return None,
            Form::Point => (0, POINT_REACH / scale, distance(p, f.label_at)),
            Form::Line(lods) => {
                let reach = RIVER_REACH / scale;
                if !near(&f.bbox, reach) {
                    return None;
                }
                let segments = lods[2].iter().flat_map(|line| line.windows(2));
                let away = segments.map(|s| segment_distance(p, s[0], s[1]));
                (1, reach, away.fold(f32::MAX, f32::min))
            }
            Form::Area(lods) => {
                let inside =
                    near(&f.bbox, 0.0) && lods[2].iter().any(|polygon| polygon.contains(p));
                (2, 0.0, if inside { 0.0 } else { f32::MAX })
            }
        };
        (away <= reach).then_some((order, away))
    };
    let named = w.features.iter().enumerate().filter(|(_, f)| !f.name.is_empty() && shown(f));
    named
        .filter_map(|(i, f)| Some((place(f)?, FeatureId(i as u16))))
        .min_by(|((a, near), _), ((b, far), _)| a.cmp(b).then(near.total_cmp(far)))
        .map(|(_, id)| id)
}

/// The zoom, relative to the whole world, from which features of a rank are shown.
pub fn min_zoom(rank: u8) -> f32 {
    const ZOOMS: [f32; MAX_RANK as usize + 1] = [1.0, 1.5, 2.5, 4.5, 8.0, 14.0, 24.0];
    ZOOMS[usize::from(rank.min(MAX_RANK))]
}

/// Whether everything that games need fits the features that it is about, in the same order.
pub(crate) fn are_sound(plays: &[Play], features: &[Feature]) -> bool {
    let ring = |r: &Vec<Pt>| r.len() >= 3 && r.iter().flatten().all(|x| x.is_finite());
    let polygon = |p: &Polygon| !p.rings.is_empty() && p.rings.iter().all(ring);
    let has_end = |play: &Play| {
        let mut whole = play.part_of;
        // Longer than this, it goes around in a circle.
        for _ in 0..plays.len() {
            let Some(id) = whole else { return true };
            let Some(next) = plays.get(id.index()) else { return false };
            whole = next.part_of;
        }
        whole.is_none()
    };
    plays.len() == features.len()
        && plays.iter().all(|p| has_end(p) && p.outline.iter().flatten().all(polygon))
}

impl Feature {
    /// The land or water that it covers at a level of detail. Empty for points and lines.
    pub fn areas(&self, lod: usize) -> &[Polygon] {
        match (&self.form, &self.play) {
            (Form::Area(lods), _) => &lods[lod],
            (Form::Name, Some(play)) => &play.outline[lod],
            _ => &[],
        }
    }

    /// Whether the rank exists, every number is one, and every line and ring has enough points.
    pub fn is_sound(&self) -> bool {
        let finite = |points: &[Pt]| points.iter().flatten().all(|x| x.is_finite());
        let form = match &self.form {
            Form::Name | Form::Point => true,
            Form::Area(lods) => lods
                .iter()
                .flatten()
                .all(|p| !p.rings.is_empty() && p.rings.iter().all(|r| r.len() >= 3 && finite(r))),
            Form::Line(lods) => lods.iter().flatten().all(|l| l.len() >= 2 && finite(l)),
        };
        let place = self.label_at.iter().chain(&self.bbox).all(|x| x.is_finite());
        form && place && self.rank <= MAX_RANK
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn features_are_found_near_the_pointer() {
        let w = crate::fixtures::tiny_world();
        let at = |p: Pt| {
            feature_at(&w, p, 1000.0, |_| true).map(|id| w.features[id.index()].name.as_str())
        };
        assert_eq!(at([0.908, 0.9]), Some("Mount High"));
        assert_eq!(at([0.910, 0.9]), None, "10 px from the peak");
        assert_eq!(at([0.45, 0.104]), Some("Long River"));
        assert_eq!(at([0.45, 0.106]), None, "6 px from the river");
        assert_eq!(at([0.35, 0.1]), None, "in the gap between its parts");
        assert_eq!(at([0.75, 0.75]), Some("Lake Blue"));
        assert_eq!(at([0.72, 0.22]), None, "a pond without a name");
        assert_eq!(feature_at(&w, [0.75, 0.75], 1000.0, |_| false), None);
    }

    #[test]
    fn a_peak_is_found_before_a_river_and_a_river_before_a_lake() {
        let mut w = crate::fixtures::tiny_world();
        let lake = w.features[0].clone();
        w.features[2].bbox = lake.bbox;
        let line = vec![vec![[0.7, 0.75], [0.8, 0.75]]];
        w.features[2].form = Form::Line([line.clone(), line.clone(), line]);
        let at = |w: &World, p| feature_at(w, p, 1000.0, |_| true).map(|id| id.0);
        assert_eq!(at(&w, [0.75, 0.752]), Some(2));
        w.features[3].label_at = [0.75, 0.756];
        assert_eq!(at(&w, [0.75, 0.752]), Some(3));
        assert_eq!(at(&w, [0.75, 0.78]), Some(0));
    }

    #[test]
    fn groups_are_known_by_their_ids_and_have_every_kind() {
        use Group::*;
        for group in Group::ALL {
            assert_eq!(Group::from_id(group.id()), Some(group));
        }
        assert_eq!(Group::from_id("volcanoes"), None);
        let of = |kinds: &[Kind]| kinds.iter().map(|k| k.group()).collect::<Vec<_>>();
        assert_eq!(of(&[Kind::Ocean, Kind::Sea, Kind::Gulf, Kind::Bay]), [Seas, Seas, Bays, Bays]);
        assert_eq!(of(&[Kind::Strait, Kind::Lake, Kind::Reservoir]), [Straits, Lakes, Lakes]);
        assert_eq!(of(&[Kind::River, Kind::Peak, Kind::Range]), [Rivers, Peaks, Ranges]);
        assert_eq!(
            of(&[Kind::Desert, Kind::Canyon, Kind::Waterfall]),
            [Deserts, FamousPlaces, FamousPlaces]
        );
        assert_eq!(of(&[Kind::Cape, Kind::Island, Kind::Sight]), [FamousPlaces; 3]);
    }

    #[test]
    fn a_lake_and_a_sea_have_areas_and_a_river_has_none() {
        let w = crate::fixtures::playable_world();
        let count = |i: usize| w.features[i].areas(2).len();
        assert_eq!([0, 2, 3, 4].map(count), [1, 0, 0, 1]);
    }

    #[test]
    fn important_features_appear_first() {
        let zooms = [0, 1, 2, 3, 4, 5, 6].map(min_zoom);
        assert_eq!(zooms, [1.0, 1.5, 2.5, 4.5, 8.0, 14.0, 24.0]);
    }
}
