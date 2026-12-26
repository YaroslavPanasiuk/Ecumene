//! What the map shows, as chosen in the "Advanced" window.

use atlas_core::geography::Layer;
use atlas_core::spatial::Areas;
use gtk::{gio, prelude::*};

pub const NAMES: &str = "show-country-names";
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
    pub names: bool,
    pub areas: Areas,
}

impl Default for Layers {
    fn default() -> Self {
        Self { names: true, areas: Areas::ALL }
    }
}

impl Layers {
    pub fn read(settings: &gio::Settings) -> Self {
        let areas =
            Areas { conflicts: settings.boolean(CONFLICTS), disputes: settings.boolean(DISPUTES) };
        Self { names: settings.boolean(NAMES), areas }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_switch_has_a_setting_and_geography_starts_off() {
        let schema = include_str!("../data/io.github.yaroslavpanasiuk.Ecumene.gschema.xml");
        let default = |key: &str| {
            let (_, rest) = schema.split_once(&format!("<key name=\"{key}\" type=\"b\">"))?;
            Some(rest.trim_start().starts_with("<default>true"))
        };
        for key in [NAMES, DISPUTES, CONFLICTS] {
            assert_eq!(default(key), Some(true), "{key}");
        }
        for layer in Layer::ALL {
            assert_eq!(default(key(layer)), Some(false), "{layer:?}");
        }
    }
}
