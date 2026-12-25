//! Data model and geometry shared by the Ecumene app and its data builder.

#[cfg(any(test, feature = "fixtures"))]
pub mod fixtures;
pub mod format;
pub mod model;
pub mod project;
mod reproject;
pub mod search;
pub mod spatial;
