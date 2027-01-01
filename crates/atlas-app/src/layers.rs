//! What the map shows, as chosen in the popover on the map.

use atlas_core::geography::{Feature, Layer, min_zoom};
use atlas_core::spatial::Areas;
use gtk::{gio, prelude::*};

pub const BORDERS: &str = "show-borders";
pub const TODAYS_BORDERS: &str = "show-todays-borders";
pub const NAMES: &str = "show-country-names";
/// Of countries that are large enough on the screen.
pub const SUBDIVISIONS: &str = "show-subdivisions";
pub const DISPUTES: &str = "show-disputes";
pub const CONFLICTS: &str = "show-conflicts";

/// The setting for a layer.
pub fn key(layer: Layer) -> &'static str {
    match layer {
        Layer::Seas => "show-seas",
        Layer::Lakes => "show-lakes",
        Layer::Rivers => "show-rivers",
        Layer::Mountains => "show-mountains",
        Layer::FamousPlaces => "show-famous-places",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layers {
    /// Without them all land has one colour, and neither disputes nor conflicts are shown.
    pub borders: bool,
    pub names: bool,
    /// Only together with borders, and only on today's map.
    pub subdivisions: bool,
    /// Faintly, and only on maps of earlier years.
    pub todays_borders: bool,
    pub areas: Areas,
    /// In the order of `Layer::ALL`.
    pub geography: [bool; 5],
}

impl Default for Layers {
    fn default() -> Self {
        Self {
            borders: true,
            names: true,
            subdivisions: false,
            todays_borders: false,
            areas: Areas::ALL,
            geography: [false; 5],
        }
    }
}

impl Layers {
    pub fn read(settings: &gio::Settings) -> Self {
        let borders = settings.boolean(BORDERS);
        let areas = Areas {
            conflicts: borders && settings.boolean(CONFLICTS),
            disputes: borders && settings.boolean(DISPUTES),
        };
        let geography = Layer::ALL.map(|layer| settings.boolean(key(layer)));
        Self {
            borders,
            names: settings.boolean(NAMES),
            subdivisions: borders && settings.boolean(SUBDIVISIONS),
            todays_borders: settings.boolean(TODAYS_BORDERS),
            areas,
            geography,
        }
    }

    /// What Learn shows of it: only countries, as their colours tell what the player knows.
    pub fn learning(self) -> Self {
        Self {
            borders: true,
            names: self.names,
            subdivisions: false,
            todays_borders: false,
            areas: Areas { conflicts: false, disputes: false },
            geography: [false; 5],
        }
    }

    /// Whether a feature is on the map at a zoom relative to the whole world.
    pub fn shows(&self, feature: &Feature, zoom: f32) -> bool {
        // The little more makes up for rounding when the whole world is in view.
        self.geography[feature.kind.layer() as usize] && zoom * 1.001 >= min_zoom(feature.rank)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_core::fixtures::tiny_world;

    #[test]
    fn a_feature_needs_its_layer_and_enough_zoom() {
        let mut layers = Layers::default();
        let mut lake = tiny_world().features.remove(0);
        assert!(!layers.shows(&lake, 400.0), "off");
        layers.geography[Layer::Lakes as usize] = true;
        assert!(layers.shows(&lake, 0.9999), "the whole world, give or take rounding");
        lake.rank = 2;
        assert!(!layers.shows(&lake, 2.4) && layers.shows(&lake, 2.6));
        lake.kind = atlas_core::geography::Kind::River;
        assert!(!layers.shows(&lake, 400.0), "another layer");
    }

    #[test]
    fn every_switch_has_a_setting_and_geography_starts_off() {
        let schema = include_str!("../data/io.github.yaroslavpanasiuk.Ecumene.gschema.xml");
        let default = |key: &str| {
            let (_, rest) = schema.split_once(&format!("<key name=\"{key}\" type=\"b\">"))?;
            Some(rest.trim_start().starts_with("<default>true"))
        };
        for key in [BORDERS, NAMES, DISPUTES, CONFLICTS] {
            assert_eq!(default(key), Some(true), "{key}");
        }
        assert_eq!(default(TODAYS_BORDERS), Some(false));
        assert_eq!(default(SUBDIVISIONS), Some(false));
        for layer in Layer::ALL {
            assert_eq!(default(key(layer)), Some(false), "{layer:?}");
        }
    }

    #[test]
    fn learn_shows_only_countries() {
        let all = Layers {
            names: false,
            subdivisions: true,
            todays_borders: true,
            geography: [true; 5],
            ..Layers::default()
        };
        let areas = Areas { conflicts: false, disputes: false };
        let expected = Layers { names: false, areas, ..Layers::default() };
        assert_eq!(all.learning(), expected);
        let few = Layers { borders: false, names: true, ..all };
        assert_eq!(few.learning(), Layers { names: true, ..expected }, "borders are needed");
    }
}
