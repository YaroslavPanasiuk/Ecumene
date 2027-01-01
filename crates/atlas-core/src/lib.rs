//! Data model and geometry shared by the Ecumene app and its data builder.

pub mod continents;
pub mod dissolve;
#[cfg(any(test, feature = "fixtures"))]
pub mod fixtures;
pub mod format;
pub mod game;
pub mod geography;
pub mod history;
pub mod lists;
pub mod model;
pub mod progress;
pub mod project;
pub mod ready;
mod reproject;
pub mod search;
pub mod setup;
pub mod spatial;
pub mod subdivisions;
pub mod thing;
pub mod timing;
pub mod unit_world;
