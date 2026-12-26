//! Seas, lakes, rivers, mountains and famous natural places.

use serde::{Deserialize, Serialize};

use crate::model::{Polygon, Pt};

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
}

pub const MAX_RANK: u8 = 6;

/// The zoom, relative to the whole world, from which features of a rank are shown.
pub fn min_zoom(rank: u8) -> f32 {
    const ZOOMS: [f32; MAX_RANK as usize + 1] = [1.0, 1.5, 2.5, 4.5, 8.0, 14.0, 24.0];
    ZOOMS[usize::from(rank.min(MAX_RANK))]
}

impl Feature {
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
    fn important_features_appear_first() {
        let zooms = [0, 1, 2, 3, 4, 5, 6].map(min_zoom);
        assert_eq!(zooms, [1.0, 1.5, 2.5, 4.5, 8.0, 14.0, 24.0]);
    }
}
