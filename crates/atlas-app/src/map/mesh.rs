//! Turns shapes into triangles and outlines for the graphics card.

use std::collections::HashMap;
use std::ops::Range;

use atlas_core::model::{Polygon, Pt, Shape};

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub at: Pt,
    pub style: u32,
}

pub struct Item {
    pub bbox: [f32; 4],
    /// Into `Mesh::indices`.
    pub triangles: Range<u32>,
    /// Into `Mesh::outline`.
    pub outline: Range<u32>,
}

/// Marks the end of a ring in an outline.
pub const BREAK: f32 = 1e9;

#[derive(Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub outline: Vec<Pt>,
    pub items: Vec<Item>,
}

/// The largest `Shape::land_size` of a small country: about 30,000 square kilometres, such as the Solomon
/// Islands.
pub const SMALL: f32 = 0.027;

impl Mesh {
    /// One item per shape. `style` picks a palette entry when drawing.
    pub fn build<'a>(shapes: impl Iterator<Item = (&'a Shape, u8)>, lod: usize) -> Self {
        Self::areas(shapes.map(|(shape, style)| (&shape.lods[lod][..], shape.bbox, style)))
    }

    /// One item per set of lines, for drawing as an outline.
    pub fn lines<'a>(lines: impl Iterator<Item = (&'a [Vec<Pt>], [f32; 4])>) -> Self {
        let mut mesh = Self::default();
        for (lines, bbox) in lines {
            let first = mesh.outline.len() as u32;
            for line in lines {
                mesh.outline.extend(line);
                mesh.outline.push([BREAK, BREAK]);
            }
            mesh.items.push(Item {
                bbox,
                triangles: 0..0,
                outline: first..mesh.outline.len() as u32,
            });
        }
        mesh
    }

    /// The coasts of shapes, the borders between them, and islands that are in one small shape alone, each with one
    /// item per shape. Shapes that adjoin have the same points there. A border belongs to the first of the two.
    pub fn edges<'a>(shapes: impl Iterator<Item = &'a Shape> + Clone, lod: usize) -> [Self; 3] {
        let rings = |shape: &'a Shape| shape.lods[lod].iter().flat_map(|p| &p.rings);
        // How often each line is there, and whether it has been drawn.
        let mut lines: HashMap<[u32; 4], (u32, bool)> = HashMap::new();
        for (a, b) in shapes.clone().flat_map(rings).flat_map(|ring| segments(ring)) {
            lines.entry(either_way(a, b)).or_default().0 += 1;
        }
        let mut all: [Self; 3] = Default::default();
        for shape in shapes {
            let first = all.each_ref().map(|mesh| mesh.outline.len() as u32);
            let is_small = shape.land_size() <= SMALL;
            let islands = shape.lods[lod].iter().filter(|_| is_small);
            for ring in islands.filter_map(|p| p.rings.first()) {
                if segments(ring).all(|(a, b)| lines[&either_way(a, b)].0 == 1) {
                    all[2].outline.extend(ring);
                    all[2].outline.extend(ring.first());
                    all[2].outline.push([BREAK, BREAK]);
                }
            }
            for ring in rings(shape) {
                // Which of the two the last line went to.
                let mut last = None;
                for (a, b) in segments(ring) {
                    let (count, is_drawn) = lines.entry(either_way(a, b)).or_default();
                    let to =
                        (!std::mem::replace(is_drawn, true)).then_some(usize::from(*count > 1));
                    if to != last {
                        if let Some(last) = last {
                            all[last].outline.push([BREAK, BREAK]);
                        }
                        if let Some(to) = to {
                            all[to].outline.push(a);
                        }
                    }
                    if let Some(to) = to {
                        all[to].outline.push(b);
                    }
                    last = to;
                }
                if let Some(last) = last {
                    all[last].outline.push([BREAK, BREAK]);
                }
            }
            for (mesh, first) in all.iter_mut().zip(first) {
                let outline = first..mesh.outline.len() as u32;
                mesh.items.push(Item { bbox: shape.bbox, triangles: 0..0, outline });
            }
        }
        all
    }

    /// One item per set of polygons, with its box and style.
    pub fn areas<'a>(areas: impl Iterator<Item = (&'a [Polygon], [f32; 4], u8)>) -> Self {
        let mut mesh = Self::default();
        let mut earcut = earcut::Earcut::new();
        let (mut corners, mut triangles) = (Vec::new(), Vec::new());
        for (polygons, bbox, style) in areas {
            let first = (mesh.indices.len() as u32, mesh.outline.len() as u32);
            for polygon in polygons {
                corners.clear();
                let mut holes: Vec<u32> = Vec::new();
                for (i, ring) in polygon.rings.iter().enumerate() {
                    if i > 0 {
                        holes.push(corners.len() as u32);
                    }
                    corners.extend(ring.iter().map(|p| p.map(f64::from)));
                    mesh.outline.extend(ring);
                    mesh.outline.extend(ring.first());
                    mesh.outline.push([BREAK, BREAK]);
                }
                earcut.earcut_slice(&corners, &holes, &mut triangles);
                let base = mesh.vertices.len() as u32;
                mesh.vertices.extend(
                    polygon
                        .rings
                        .iter()
                        .flatten()
                        .map(|at| Vertex { at: *at, style: style.into() }),
                );
                mesh.indices.extend(triangles.iter().map(|i| base + i));
            }
            mesh.items.push(Item {
                bbox,
                triangles: first.0..mesh.indices.len() as u32,
                outline: first.1..mesh.outline.len() as u32,
            });
        }
        mesh
    }
}

/// The lines of a closed ring.
fn segments(ring: &[Pt]) -> impl Iterator<Item = (Pt, Pt)> {
    let next = ring.iter().cycle().skip(1);
    ring.iter().copied().zip(next.copied()).filter(|(a, b)| a != b)
}

/// The same for a line in both directions.
fn either_way(a: Pt, b: Pt) -> [u32; 4] {
    // Adding 0 makes one of the two zeros.
    let [a, b] = [a, b].map(|p| p.map(|x| (x + 0.0).to_bits()));
    let [[x, y], [z, w]] = if a <= b { [a, b] } else { [b, a] };
    [x, y, z, w]
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_core::fixtures::tiny_world;

    fn area(m: &Mesh, item: usize) -> f32 {
        let r = m.items[item].triangles.clone();
        m.indices[r.start as usize..r.end as usize]
            .chunks(3)
            .map(|t| {
                let [a, b, c] = [0, 1, 2].map(|i| m.vertices[t[i] as usize].at);
                ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0
            })
            .sum()
    }

    fn mesh() -> Mesh {
        let w = tiny_world();
        Mesh::build(w.places.iter().map(|p| (&p.shape, p.color)), 2)
    }

    #[test]
    fn triangles_cover_each_shape_but_not_its_holes() {
        let m = mesh();
        assert!((area(&m, 0) - 0.96).abs() < 1e-4, "a unit square with a hole");
        assert!((area(&m, 1) - 0.04).abs() < 1e-4);
        assert!((area(&m, 3) - 0.02).abs() < 1e-4, "both parts of a split country");
    }

    #[test]
    fn lines_are_open_and_separated() {
        let lines = [vec![[0.0, 0.0], [1.0, 0.0], [2.0, 1.0]], vec![[5.0, 5.0], [6.0, 5.0]]];
        let m = Mesh::lines([(&lines[..], [0.0, 0.0, 6.0, 5.0])].into_iter());
        assert_eq!(m.items[0].outline, 0..7);
        assert_eq!(m.outline[2..4], [[2.0, 1.0], [BREAK, BREAK]]);
        assert_eq!(m.outline[5..], [[6.0, 5.0], [BREAK, BREAK]]);
        assert!(m.items[0].triangles.is_empty());
    }

    #[test]
    fn a_line_between_two_countries_is_a_border_and_others_are_coasts() {
        let w = tiny_world();
        let square = |left: f32| {
            let mut shape = w.places[0].shape.clone();
            let (right, top) = (left + 0.02, 0.02);
            let ring = |r: Vec<Pt>| Polygon { rings: vec![r] };
            let ring = ring(vec![[left, 0.0], [right, 0.0], [right, top], [left, top]]);
            shape.lods = std::array::from_fn(|_| vec![ring.clone()]);
            shape
        };
        let shapes = [square(0.0), square(0.02), square(5.0)];
        let [coasts, borders, islands] = Mesh::edges(shapes.iter(), 0);
        let lines = |m: &Mesh| -> Vec<usize> {
            let of = |i: &Item| &m.outline[i.outline.start as usize..i.outline.end as usize];
            let is_line = |p: &&[Pt]| p[0][0] != BREAK && p[1][0] != BREAK;
            m.items.iter().map(|i| of(i).windows(2).filter(is_line).count()).collect()
        };
        assert_eq!(lines(&coasts), [3, 3, 4]);
        assert_eq!(lines(&borders), [1, 0, 0], "drawn once");
        assert_eq!(lines(&islands), [0, 0, 4]);
        let of_first = borders.items[0].outline.clone();
        assert_eq!(of_first, 0..3);
        assert_eq!(borders.outline[..2], [[0.02, 0.0], [0.02, 0.02]]);
    }

    #[test]
    fn vertices_carry_their_style() {
        let m = mesh();
        let first = m.indices[m.items[1].triangles.start as usize];
        assert_eq!(m.vertices[first as usize].style, 1);
    }

    #[test]
    fn outlines_are_closed_and_separated() {
        let m = mesh();
        let r = m.items[0].outline.clone();
        let line = &m.outline[r.start as usize..r.end as usize];
        // Two rings of four corners, each closed and followed by a break.
        assert_eq!(line.len(), 12);
        assert_eq!((line[0], line[5][0]), (line[4], BREAK));
        assert_eq!((line[6], line[11][0]), (line[10], BREAK));
    }
}
