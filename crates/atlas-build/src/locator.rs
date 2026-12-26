//! Tells which continent something is in, also within countries that are in two.

use atlas_core::continents::Continent;
use atlas_core::model::{Polygon, Pt, Shape};
use rstar::{RTree, primitives::GeomWithData};

/// How close to a coast a sea touches it, in projected units. About 30 km.
const TOUCHING: f32 = 0.005;
/// The part of something that a continent must have to count.
const SHARE: usize = 20;

type Vertex = GeomWithData<Pt, Continent>;

pub struct Locator<'a> {
    /// Of the mainlands, each with its box.
    outlines: Vec<(Continent, [f32; 4], Polygon)>,
    vertices: RTree<Vertex>,
    places: Vec<(Vec<Continent>, &'a Shape)>,
    coasts: RTree<Vertex>,
}

fn squared(p: Pt) -> f32 {
    p[0] * p[0] + p[1] * p[1]
}

fn is_in(p: Pt, b: &[f32; 4]) -> bool {
    p[0] >= b[0] && p[0] <= b[2] && p[1] >= b[1] && p[1] <= b[3]
}

impl<'a> Locator<'a> {
    /// `outlines` divide the countries that are in two continents, but lack most islands.
    /// The places are today's, with their keys.
    pub fn new(
        outlines: Vec<(Continent, Polygon)>,
        places: impl IntoIterator<Item = (&'a str, &'a Shape)>,
    ) -> Self {
        let outlines: Vec<_> = outlines.into_iter().map(|(c, p)| (c, p.bbox(), p)).collect();
        let points = |c: Continent, p: &Polygon| {
            p.rings.iter().flatten().map(move |v| Vertex::new(*v, c)).collect::<Vec<_>>()
        };
        let vertices: Vec<Vertex> = outlines.iter().flat_map(|(c, _, p)| points(*c, p)).collect();
        let homes = |key: &str| Continent::ALL.into_iter().filter(|c| c.has(key)).collect();
        let mut locator = Self {
            outlines,
            vertices: RTree::bulk_load(vertices.clone()),
            places: places.into_iter().map(|(key, shape)| (homes(key), shape)).collect(),
            coasts: RTree::new(),
        };
        let mut coasts = vertices;
        for (homes, place) in &locator.places {
            let points = place.lods[2].iter().flat_map(|p| &p.rings).flatten();
            coasts.extend(points.filter_map(|p| {
                Some(Vertex::new(*p, locator.inside(*p).or(locator.nearest(*p, homes))?))
            }));
        }
        locator.coasts = RTree::bulk_load(coasts);
        locator
    }

    fn inside(&self, p: Pt) -> Option<Continent> {
        let around =
            |(_, b, polygon): &&(Continent, [f32; 4], Polygon)| is_in(p, b) && polygon.contains(p);
        self.outlines.iter().find(around).map(|(c, ..)| *c)
    }

    /// The nearest of some continents, or of all if there are none to choose from.
    fn nearest(&self, p: Pt, among: &[Continent]) -> Option<Continent> {
        if let [only] = among {
            return Some(*only);
        }
        let mut near = self.vertices.nearest_neighbor_iter(p).map(|v| v.data);
        near.find(|c| among.is_empty() || among.contains(c)).or(among.first().copied())
    }

    pub fn at(&self, p: Pt) -> Option<Continent> {
        self.inside(p).or_else(|| self.nearest(p, self.homes(p).unwrap_or(&[])))
    }

    /// The continents of the place of today at a point.
    fn homes(&self, p: Pt) -> Option<&[Continent]> {
        let holds = |place: &Shape| {
            is_in(p, &place.bbox) && place.lods[2].iter().any(|polygon| polygon.contains(p))
        };
        self.places.iter().find(|(_, place)| holds(place)).map(|(homes, _)| &homes[..])
    }

    pub fn is_land(&self, p: Pt) -> bool {
        self.homes(p).is_some()
    }

    /// The continents that something on land is in.
    pub fn of_land(&self, points: &[Pt]) -> Vec<Continent> {
        let homes: Vec<Continent> = points.iter().filter_map(|p| self.at(*p)).collect();
        let count = |c: &Continent| homes.iter().filter(|home| *home == c).count();
        let enough = |c: &Continent| count(c) > 0 && count(c) * SHARE >= homes.len();
        Continent::ALL.into_iter().filter(enough).collect()
    }

    /// The continents whose coasts a sea touches.
    pub fn of_sea(&self, points: &[Pt]) -> Vec<Continent> {
        let mut touched: Vec<Continent> = points
            .iter()
            .flat_map(|p| self.coasts.locate_within_distance(*p, squared([TOUCHING, 0.0])))
            .map(|v| v.data)
            .collect();
        touched.sort_unstable();
        touched.dedup();
        touched
    }
}
