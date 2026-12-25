//! Shapes that are not part of the world file.

use atlas_core::model::{Polygon, Pt, Shape};
use atlas_core::project::project;

use super::camera::{MAX_X, MAX_Y};

/// The outline of the whole projected Earth.
pub fn globe() -> Shape {
    let east = (-90..=90).map(|lat| project(180.0, f64::from(lat)));
    let west = (-90..=90).rev().map(|lat| project(-180.0, f64::from(lat)));
    let ring: Vec<Pt> = east.chain(west).collect();
    let polygon = vec![Polygon { rings: vec![ring] }];
    let lods = [polygon.clone(), polygon.clone(), polygon];
    Shape { lods, bbox: [-MAX_X, -MAX_Y, MAX_X, MAX_Y], label_at: [0.0, 0.0] }
}
