//! Draws meshes with OpenGL. Shapes stay on the graphics card, so moving the map is nearly free.

use std::collections::HashMap;
use std::ops::Range;

use anyhow::{Result, anyhow, ensure};
use atlas_core::geography::{Feature, FeatureId, Form};
use atlas_core::model::{PlaceId, Polygon, Shape, World};
use atlas_core::project::Projection;
use atlas_core::spatial::Hit;
use atlas_core::subdivisions::Unit;
use glow::HasContext;
use gtk::gdk::RGBA;

use super::camera::Camera;
use super::dots::{Dots, Group, shown};
use super::mesh::{Item, Mesh, Vertex};
use super::shapes::globe;
use crate::hover::is_outdated;

const FILL_VERTEX: &str = "
layout(location = 0) in vec2 at;
layout(location = 1) in uint style;
uniform vec2 center;
uniform vec2 zoom;
flat out uint slot;
void main() {
    slot = style;
    gl_Position = vec4((at - center) * zoom, 0.0, 1.0);
}";

// `hatch` is the width of one stripe pair in pixels, or 0 for a solid fill.
const FILL_FRAGMENT: &str = "
flat in uint slot;
uniform vec4 palette[8];
uniform float hatch;
uniform float drift;
out vec4 color;
void main() {
    float cover = 1.0;
    if (hatch > 0.0) {
        float along = fract((gl_FragCoord.x + gl_FragCoord.y) / hatch - drift) * hatch;
        float edge = min(along, hatch - along);
        cover = clamp(edge - hatch * 0.29 + 0.5, 0.0, 1.0);
    }
    color = palette[slot] * cover;
}";

// Each segment is a four-cornered strip, widened in pixels.
const LINE_VERTEX: &str = "
layout(location = 0) in vec2 a;
layout(location = 1) in vec2 b;
uniform vec2 center;
uniform vec2 zoom;
uniform vec2 viewport;
uniform float width;
uniform float round_ends;
out float side;
// From the start of the line, in pixels, and how long it is.
out float along_line;
flat out float extent;
void main() {
    if (a.x > 1e8 || b.x > 1e8 || a == b) {
        gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
        side = 0.0;
        along_line = 0.0;
        extent = 0.0;
        return;
    }
    vec2 half_view = viewport * 0.5;
    vec2 pa = (a - center) * zoom * half_view;
    vec2 pb = (b - center) * zoom * half_view;
    vec2 along = normalize(pb - pa);
    vec2 across = vec2(-along.y, along.x);
    float reach = width * 0.5 + 1.0;
    side = (gl_VertexID & 1) == 0 ? -reach : reach;
    float more = mix(width * 0.3, reach, round_ends);
    extent = length(pb - pa);
    along_line = gl_VertexID < 2 ? -more : extent + more;
    vec2 p = pa + along * along_line;
    gl_Position = vec4((p + across * side) / half_view, 0.0, 1.0);
}";

const LINE_FRAGMENT: &str = "
in float side;
in float along_line;
flat in float extent;
uniform vec4 ink;
uniform float width;
uniform float round_ends;
out vec4 color;
void main() {
    float past = max(max(-along_line, along_line - extent), 0.0) * round_ends;
    color = ink * clamp(width * 0.5 + 0.5 - length(vec2(side, past)), 0.0, 1.0);
}";

const DOT_VERTEX: &str = "
layout(location = 0) in vec2 at;
layout(location = 1) in uint style;
uniform vec2 center;
uniform vec2 zoom;
uniform float width;
flat out uint slot;
void main() {
    slot = style;
    gl_Position = vec4((at - center) * zoom, 0.0, 1.0);
    gl_PointSize = width + 2.0;
}";

// A light rim keeps dots visible on their own colour. Contested towns are hollow.
const DOT_FRAGMENT: &str = "
flat in uint slot;
uniform vec4 palette[10];
uniform vec4 rim;
uniform float width;
out vec4 color;
void main() {
    float away = length(gl_PointCoord - 0.5) * (width + 2.0);
    float radius = width * 0.5;
    float inside = clamp(radius * 0.68 - away + 0.5, 0.0, 1.0);
    vec4 ink = palette[slot];
    vec4 dot = slot == 9u ? mix(ink, rim, inside) : mix(rim, ink, inside);
    color = dot * clamp(radius - away + 0.5, 0.0, 1.0);
}";

/// Everything drawn at one level of detail.
pub struct Level {
    places: Mesh,
    /// The countries of a world of units.
    countries: Mesh,
    /// Today's places under the states of an earlier year, or land that is in no place of today.
    land: Mesh,
    disputes: Mesh,
    control: Mesh,
    contested: Mesh,
    lakes: Mesh,
    rivers: Mesh,
    /// Of today's places, or the countries of units, and then of `land`. Empty for an earlier year.
    coasts: Mesh,
    borders: Mesh,
    islands: Mesh,
}

/// Lines of subdivisions at each level of detail.
pub struct UnitLines([Mesh; 3]);

impl UnitLines {
    /// The lines between the units of a country, without its coasts and its borders with others. Slow enough to
    /// belong on a worker thread.
    pub fn borders<'a>(shapes: impl Iterator<Item = &'a Shape> + Clone) -> Self {
        Self(std::array::from_fn(|lod| {
            let [_, borders, _] = Mesh::edges(shapes.clone(), lod);
            borders
        }))
    }

    /// Everything around one unit.
    pub fn around(unit: &Unit) -> Self {
        Self(std::array::from_fn(|lod| {
            let rings = unit.shape.lods[lod].iter().flat_map(|polygon| &polygon.rings);
            let closed = rings.map(|ring| ring.iter().chain(ring.first()).copied().collect());
            let rings: Vec<Vec<_>> = closed.collect();
            Mesh::lines(std::iter::once((&rings[..], unit.shape.bbox)))
        }))
    }
}

/// The features that `Level::lakes` has an item for, in order.
pub fn lakes(world: &World) -> impl Iterator<Item = (FeatureId, &Feature)> {
    features(world).filter(|(_, f)| matches!(f.form, Form::Area(_)))
}

/// The features that `Level::rivers` has an item for, in order.
pub fn rivers(world: &World) -> impl Iterator<Item = (FeatureId, &Feature)> {
    features(world).filter(|(_, f)| matches!(f.form, Form::Line(_)))
}

/// The features that `outlines` has an item for, in order: those that are only a name on the usual map.
pub fn outlined(world: &World) -> impl Iterator<Item = (FeatureId, &Feature)> {
    features(world).filter(|(_, f)| matches!(f.form, Form::Name) && !f.areas(0).is_empty())
}

/// Slow enough to belong on a worker thread.
pub fn outlines(world: &World, lod: usize) -> Mesh {
    Mesh::areas(outlined(world).map(|(_, f)| {
        let areas = f.areas(lod);
        // That of the feature may be only for its main part.
        let bbox = areas
            .iter()
            .map(Polygon::bbox)
            .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]);
        (areas, bbox.unwrap_or(f.bbox), 0)
    }))
}

/// A feature by its place in the mesh that has it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Lake(usize),
    River(usize),
    Outline(usize),
}

/// Where a feature is drawn from. Those with a marker are in no mesh.
pub fn find(world: &World, id: FeatureId) -> Option<Part> {
    let f = world.features.get(id.index())?;
    match f.form {
        Form::Area(_) => lakes(world).position(|(i, _)| i == id).map(Part::Lake),
        Form::Line(_) => rivers(world).position(|(i, _)| i == id).map(Part::River),
        Form::Name => outlined(world).position(|(i, _)| i == id).map(Part::Outline),
        Form::Point => None,
    }
}

/// How a game shows a sea, a range or the like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outline {
    /// Whether it lies below the land.
    pub is_water: bool,
    pub color: RGBA,
    /// Whether the colour says something, and so has to be seen well.
    pub is_marked: bool,
}

fn features(world: &World) -> impl Iterator<Item = (FeatureId, &Feature)> {
    world.features.iter().enumerate().map(|(i, f)| (FeatureId(i as u16), f))
}

impl Level {
    /// Slow enough to belong on a worker thread.
    pub fn build(world: &World, lod: usize, now: i64) -> Self {
        let bands = |contested: bool| {
            world.conflicts.iter().flat_map(move |c| {
                let old = u8::from(is_outdated(c, now)) * 4;
                let areas = c.areas.iter().filter(move |a| a.party.is_none() == contested);
                areas.flat_map(move |a| {
                    let shade = a.party.map_or(0, |p| c.parties[p as usize].red_shade);
                    a.bands.iter().map(move |band| (band, shade + old))
                })
            })
        };
        let land = world.old.iter().flat_map(|old| &old.land).chain(&world.plain);
        let countries = world.parts.as_ref().map(|parts| &parts.countries.places[..]);
        let today = countries.unwrap_or(&world.places);
        let shapes = today.iter().map(|p| &p.shape).chain(&world.plain);
        let shapes = shapes.filter(|_| world.old.is_none());
        let [coasts, mut borders, islands] = Mesh::edges(shapes, lod);
        if let Some(countries) = countries {
            borders.items.truncate(countries.len()); // Without those between plain land.
        }
        Self {
            coasts,
            borders,
            islands,
            places: Mesh::build(world.places.iter().map(|p| (&p.shape, p.color)), lod),
            countries: Mesh::build(
                countries.into_iter().flatten().map(|p| (&p.shape, p.color)),
                lod,
            ),
            land: Mesh::build(land.map(|s| (s, 0)), lod),
            disputes: Mesh::build(world.disputes.iter().map(|d| (&d.shape, 0)), lod),
            control: Mesh::build(bands(false), lod),
            contested: Mesh::build(bands(true), lod),
            lakes: Mesh::areas(world.features.iter().filter_map(|f| match &f.form {
                Form::Area(lods) => Some((&lods[lod][..], f.bbox, 0)),
                _ => None,
            })),
            rivers: Mesh::lines(world.features.iter().filter_map(|f| match &f.form {
                Form::Line(lods) => Some((&lods[lod][..], f.bbox)),
                _ => None,
            })),
        }
    }
}

struct GpuMesh {
    fill: glow::VertexArray,
    line: glow::VertexArray,
    buffers: [glow::Buffer; 3],
    items: Vec<Item>,
}

struct GpuLevel {
    places: GpuMesh,
    countries: GpuMesh,
    land: GpuMesh,
    disputes: GpuMesh,
    control: GpuMesh,
    contested: GpuMesh,
    lakes: GpuMesh,
    rivers: GpuMesh,
    coasts: GpuMesh,
    borders: GpuMesh,
    islands: GpuMesh,
}

struct GpuDots {
    array: glow::VertexArray,
    buffer: glow::Buffer,
    groups: Vec<Group>,
}

pub struct Renderer {
    gl: glow::Context,
    fill: glow::Program,
    line: glow::Program,
    dot: glow::Program,
    globe: GpuMesh,
    dots: Option<GpuDots>,
    levels: [Option<GpuLevel>; 3],
    /// Only while a game needs them.
    outlines: [Option<GpuMesh>; 3],
    /// The lines between the units of countries, at each level of detail.
    units: HashMap<PlaceId, [GpuMesh; 3]>,
    /// The same around the selected unit.
    chosen_unit: Option<[GpuMesh; 3]>,
}

pub struct Frame<'a> {
    pub camera: Camera,
    /// In physical pixels.
    pub size: (f32, f32),
    pub pixel_ratio: f32,
    pub ocean: RGBA,
    pub border: RGBA,
    /// How wide each coast is, and its colour: those of today's places or of `countries`, then of land in none of
    /// them.
    pub coasts: &'a [Option<Stroke>],
    /// The same for the bands in the sea around the islands of small countries, which hold them together.
    pub bands: &'a [Option<Stroke>],
    /// The coast of an earlier year.
    pub old_coast: RGBA,
    pub accent: RGBA,
    pub disputed: RGBA,
    /// Whether places have lines around them. If not, all `fills` are the same.
    pub borders: bool,
    /// Whether this is the map of an earlier year.
    pub old: bool,
    /// The colour of land without a state or place.
    pub land: RGBA,
    /// Set to show today's borders on such a map.
    pub todays_borders: Option<RGBA>,
    pub fills: &'a [RGBA],
    /// Four shades, then the same four for outdated conflicts.
    pub reds: &'a [RGBA],
    /// For towns: the reds again, then the government's and the contested colour.
    pub dots: &'a [RGBA],
    pub selected: Option<Hit>,
    /// Set for a world of units.
    pub countries: Option<Open<'a>>,
    /// The countries that have lines between their units.
    pub units: &'a [PlaceId],
    pub unit_border: RGBA,
    pub conflicts: bool,
    pub disputes: bool,
    /// By place number, the colours of places that do not have their usual one. Empty if all do.
    pub marks: &'a [Option<RGBA>],
    /// The colour of each lake that is shown, in the order of `lakes`.
    pub lakes: &'a [Option<RGBA>],
    /// How wide each river that is shown is, and its colour, in the order of `rivers`.
    pub rivers: &'a [Option<Stroke>],
    /// In the order of `outlined`. Empty outside of games.
    pub outlines: &'a [Option<Outline>],
    /// A feature to emphasize.
    pub bright: Option<Part>,
}

/// Which countries of a world of units show them. The others have one colour.
#[derive(Clone, Copy)]
pub struct Open<'a> {
    /// The country of each unit.
    pub home: &'a [PlaceId],
    /// By country.
    pub is_open: &'a [bool],
}

impl Open<'_> {
    fn country(&self, i: usize) -> bool {
        self.is_open.get(i).copied().unwrap_or(false)
    }

    fn unit(&self, i: usize) -> bool {
        self.home.get(i).is_some_and(|home| self.country(home.index()))
    }
}

fn bytes<T>(data: &[T]) -> &[u8] {
    // SAFETY: only called with `u32`, `[f32; 2]` and `Vertex`, which have no padding.
    unsafe { std::slice::from_raw_parts(data.as_ptr().cast(), std::mem::size_of_val(data)) }
}

// SAFETY, for every `unsafe` block below: the caller has made the renderer's context current, and
// all objects used were created in that context.
impl Renderer {
    /// The caller must have a current OpenGL context.
    pub fn new(projection: Projection) -> Result<Self> {
        let gl = unsafe { glow::Context::from_loader_function(gl_function) };
        let header = if gl.version().is_embedded {
            "#version 300 es\nprecision highp float;\nprecision highp int;\n"
        } else {
            "#version 330 core\n"
        };
        let fill = program(&gl, header, FILL_VERTEX, FILL_FRAGMENT)?;
        let line = program(&gl, header, LINE_VERTEX, LINE_FRAGMENT)?;
        let globe = upload(&gl, Mesh::build(std::iter::once((&globe(projection), 0)), 0))?;
        let dot = program(&gl, header, DOT_VERTEX, DOT_FRAGMENT)?;
        if !gl.version().is_embedded {
            unsafe { gl.enable(glow::PROGRAM_POINT_SIZE) };
        }
        Ok(Self {
            gl,
            fill,
            line,
            dot,
            globe,
            dots: None,
            levels: [None, None, None],
            outlines: [None, None, None],
            units: HashMap::new(),
            chosen_unit: None,
        })
    }

    /// Forgets all shapes and draws an empty globe in another projection.
    pub fn restart(&mut self, projection: Projection) -> Result<()> {
        for lod in 0..self.levels.len() {
            self.clear_level(lod);
            self.clear_outlines(lod);
        }
        self.clear_dots();
        self.clear_all_units();
        let globe = Mesh::build(std::iter::once((&globe(projection), 0)), 0);
        let old = std::mem::replace(&mut self.globe, upload(&self.gl, globe)?);
        self.delete(old);
        Ok(())
    }

    pub fn set_level(&mut self, lod: usize, level: Level) -> Result<()> {
        self.clear_level(lod);
        self.levels[lod] = Some(GpuLevel {
            places: upload(&self.gl, level.places)?,
            countries: upload(&self.gl, level.countries)?,
            land: upload(&self.gl, level.land)?,
            disputes: upload(&self.gl, level.disputes)?,
            control: upload(&self.gl, level.control)?,
            contested: upload(&self.gl, level.contested)?,
            lakes: upload(&self.gl, level.lakes)?,
            rivers: upload(&self.gl, level.rivers)?,
            coasts: upload(&self.gl, level.coasts)?,
            borders: upload(&self.gl, level.borders)?,
            islands: upload(&self.gl, level.islands)?,
        });
        Ok(())
    }

    pub fn set_outlines(&mut self, lod: usize, mesh: Mesh) -> Result<()> {
        self.clear_outlines(lod);
        self.outlines[lod] = Some(upload(&self.gl, mesh)?);
        Ok(())
    }

    pub fn clear_outlines(&mut self, lod: usize) {
        if let Some(mesh) = self.outlines[lod].take() {
            self.delete(mesh);
        }
    }

    pub fn set_units(&mut self, id: PlaceId, lines: UnitLines) -> Result<()> {
        self.clear_units(id);
        let [a, b, c] = lines.0;
        let gl = &self.gl;
        self.units.insert(id, [upload(gl, a)?, upload(gl, b)?, upload(gl, c)?]);
        Ok(())
    }

    #[cfg(test)]
    pub fn has_units(&self, id: PlaceId) -> bool {
        self.units.contains_key(&id)
    }

    pub fn clear_units(&mut self, id: PlaceId) {
        for mesh in self.units.remove(&id).into_iter().flatten() {
            self.delete(mesh);
        }
    }

    /// Outlines a unit, or none any more.
    pub fn set_chosen_unit(&mut self, lines: Option<UnitLines>) -> Result<()> {
        for mesh in self.chosen_unit.take().into_iter().flatten() {
            self.delete(mesh);
        }
        if let Some(UnitLines([a, b, c])) = lines {
            let gl = &self.gl;
            self.chosen_unit = Some([upload(gl, a)?, upload(gl, b)?, upload(gl, c)?]);
        }
        Ok(())
    }

    /// Also the outline of the selected one.
    pub fn clear_all_units(&mut self) {
        for mesh in self.chosen_unit.take().into_iter().flatten() {
            self.delete(mesh);
        }
        for mesh in std::mem::take(&mut self.units).into_values().flatten() {
            self.delete(mesh);
        }
    }

    pub fn set_dots(&mut self, dots: Dots) -> Result<()> {
        self.clear_dots();
        let gl = &self.gl;
        unsafe {
            let array = gl.create_vertex_array().map_err(|e| anyhow!(e))?;
            gl.bind_vertex_array(Some(array));
            let buffer = gl.create_buffer().map_err(|e| anyhow!(e))?;
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&dots.vertices), glow::STATIC_DRAW);
            vertex_layout(gl);
            gl.bind_vertex_array(None);
            self.dots = Some(GpuDots { array, buffer, groups: dots.groups });
        }
        Ok(())
    }

    fn clear_dots(&mut self) {
        if let Some(dots) = self.dots.take() {
            unsafe {
                self.gl.delete_vertex_array(dots.array);
                self.gl.delete_buffer(dots.buffer);
            }
        }
    }

    pub fn is_ready(&self) -> bool {
        self.levels.iter().any(Option::is_some)
    }

    pub fn clear_level(&mut self, lod: usize) {
        if let Some(level) = self.levels[lod].take() {
            for mesh in [
                level.places,
                level.countries,
                level.land,
                level.disputes,
                level.control,
                level.contested,
                level.lakes,
                level.rivers,
                level.coasts,
                level.borders,
                level.islands,
            ] {
                self.delete(mesh);
            }
        }
    }

    pub fn destroy(mut self) {
        for lod in 0..self.levels.len() {
            self.clear_level(lod);
            self.clear_outlines(lod);
        }
        self.clear_dots();
        self.clear_all_units();
        let globe = GpuMesh { items: vec![], ..self.globe };
        for buffer in globe.buffers {
            unsafe { self.gl.delete_buffer(buffer) };
        }
        unsafe {
            self.gl.delete_vertex_array(globe.fill);
            self.gl.delete_vertex_array(globe.line);
            self.gl.delete_program(self.fill);
            self.gl.delete_program(self.line);
            self.gl.delete_program(self.dot);
        }
    }

    fn delete(&self, mesh: GpuMesh) {
        unsafe {
            self.gl.delete_vertex_array(mesh.fill);
            self.gl.delete_vertex_array(mesh.line);
            for buffer in mesh.buffers {
                self.gl.delete_buffer(buffer);
            }
        }
    }

    pub fn draw(&self, f: &Frame) {
        let gl = &self.gl;
        unsafe {
            gl.viewport(0, 0, f.size.0 as i32, f.size.1 as i32);
            gl.clear_color(0.0, 0.0, 0.0, 0.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            gl.disable(glow::DEPTH_TEST);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
        }
        self.fill(&self.globe, f, &[f.ocean], 0.0);
        self.outline(&self.globe, f, f.ocean, 1.5, None);
        // Uses the best level that is ready while finer ones are still being prepared.
        let wanted = f.camera.lod();
        let mut best = (0..=wanted).rev().chain(wanted + 1..3);
        let outlines = best.clone().find_map(|l| self.outlines[l].as_ref());
        let ready = best.find_map(|l| self.levels[l].as_ref());
        if let Some(outlines) = outlines {
            self.areas(outlines, f, true);
        }
        if let Some(level) = ready.filter(|_| f.old) {
            self.old_map(level, f);
        } else if let Some(level) = ready {
            self.strokes(&level.islands, f, f.bands, true);
            self.fill(&level.land, f, &[f.land; 6], 0.0);
            if let Some(open) = f.countries {
                self.fill_some(&level.countries, f, &[], |i| !open.country(i));
                self.fill_some(&level.places, f, f.marks, |i| open.unit(i));
            } else {
                self.fill_places(&level.places, f);
            }
            if !f.borders {
                // Smooths the coasts and closes hairline gaps, below the lakes on a border.
                self.outline(&level.land, f, f.land, 1.1, None);
                self.outline(&level.places, f, f.fills[0], 1.1, None);
            }
            if let Some(outlines) = outlines {
                self.areas(outlines, f, false);
            }
            if let Some(Part::River(i)) = f.bright {
                // Around the river, whose own colour may say that it was right.
                self.outline(&level.rivers, f, f.accent, 5.0, Some(i));
            }
            self.waters(level, f);
            for lines in f.units.iter().filter_map(|id| self.units.get(id)) {
                self.outline(&lines[wanted], f, f.unit_border, 0.8, None);
            }
            if f.conflicts {
                if f.disputes {
                    self.disputes_beside_conflicts(level, f);
                }
                self.fill(&level.control, f, f.reds, 0.0);
                self.fill(&level.contested, f, f.reds, 9.0);
            } else if f.disputes {
                self.fill(&level.disputes, f, &[f.disputed], 7.0);
            }
            if f.borders {
                self.outline(&level.borders, f, f.border, 1.1, None);
            }
            self.strokes(&level.coasts, f, f.coasts, false);
            match f.selected {
                Some(Hit::Place(id)) => {
                    self.outline(&level.places, f, f.accent, 2.6, Some(id.index()));
                }
                Some(Hit::Dispute { id, .. }) => {
                    self.outline(&level.disputes, f, f.accent, 2.6, Some(id.index()));
                }
                // A crisp line would make an estimated area look surveyed.
                Some(Hit::Control { .. }) | None => {}
            }
            if let Some(lines) = &self.chosen_unit {
                self.outline(&lines[wanted], f, f.accent, 2.6, None);
            }
            match (f.bright, outlines) {
                (Some(Part::Lake(i)), _) => self.outline(&level.lakes, f, f.accent, 2.6, Some(i)),
                (Some(Part::Outline(i)), Some(outlines)) => {
                    self.outline(outlines, f, f.accent, 2.6, Some(i));
                }
                (Some(Part::River(_)), _) | (Some(Part::Outline(_)), None) | (None, _) => {}
            }
        }
        if f.conflicts {
            self.towns(f);
        }
        unsafe {
            gl.bind_vertex_array(None);
            gl.use_program(None);
        }
    }

    /// Draws states of an earlier year on today's land. They reach a little past the coast and are cut
    /// there with the stencil.
    fn old_map(&self, level: &GpuLevel, f: &Frame) {
        const LAND: u32 = 1;
        const SELECTED: u32 = 2;
        let gl = &self.gl;
        // What is drawn next also marks the pixels that it covers.
        let mark = |bit: u32| unsafe {
            gl.stencil_mask(bit);
            gl.stencil_func(glow::ALWAYS, bit as i32, 0xff);
            gl.stencil_op(glow::KEEP, glow::KEEP, glow::REPLACE);
        };
        // What is drawn next appears only on pixels with exactly these marks.
        let only = |bits: u32, among: u32| unsafe {
            gl.stencil_func(glow::EQUAL, bits as i32, among);
            gl.stencil_op(glow::KEEP, glow::KEEP, glow::KEEP);
        };
        unsafe {
            gl.stencil_mask(0xff);
            gl.clear_stencil(0);
            gl.clear(glow::STENCIL_BUFFER_BIT);
            gl.enable(glow::STENCIL_TEST);
        }
        mark(LAND);
        self.fill(&level.land, f, &[f.land; 6], 0.0);
        only(LAND, LAND);
        self.fill_places(&level.places, f);
        if f.borders {
            self.outline(&level.places, f, f.border, 1.1, None);
        }
        let selected = match f.selected {
            Some(Hit::Place(id)) => Some(id.index()),
            _ => None,
        };
        if selected.is_some() {
            self.outline(&level.places, f, f.accent, 2.6, selected);
        }
        unsafe { gl.disable(glow::STENCIL_TEST) };
        self.waters(level, f);
        unsafe { gl.enable(glow::STENCIL_TEST) };
        if let Some(ink) = f.todays_borders {
            only(LAND, LAND);
            self.outline(&level.land, f, ink, 0.8, None);
        }
        // Coasts are the outlines of land, without the borders inside it.
        only(0, LAND);
        // Only its outer half is seen.
        self.outline(&level.land, f, f.old_coast, 2.2, None);
        if let Some(item) = selected.and_then(|i| level.places.items.get(i)) {
            unsafe { gl.color_mask(false, false, false, false) };
            mark(SELECTED);
            self.triangles(&level.places, f, f.fills, 0.0, vec![item.triangles.clone()]);
            unsafe { gl.color_mask(true, true, true, true) };
            only(SELECTED, SELECTED | LAND);
            self.outline(&level.land, f, f.accent, 3.6, None);
        }
        unsafe {
            gl.stencil_mask(0xff);
            gl.disable(glow::STENCIL_TEST);
        }
    }

    /// Hatches disputed areas, except where an active conflict is drawn: red wins over grey.
    fn disputes_beside_conflicts(&self, level: &GpuLevel, f: &Frame) {
        let gl = &self.gl;
        unsafe {
            gl.clear_stencil(0);
            gl.stencil_mask(0xff);
            gl.clear(glow::STENCIL_BUFFER_BIT);
            gl.enable(glow::STENCIL_TEST);
            gl.stencil_func(glow::ALWAYS, 1, 0xff);
            gl.stencil_op(glow::KEEP, glow::KEEP, glow::REPLACE);
            gl.color_mask(false, false, false, false);
        }
        self.fill(&level.control, f, f.reds, 0.0);
        self.fill(&level.contested, f, f.reds, 0.0);
        unsafe {
            gl.color_mask(true, true, true, true);
            gl.stencil_func(glow::EQUAL, 0, 0xff);
            gl.stencil_op(glow::KEEP, glow::KEEP, glow::KEEP);
        }
        self.fill(&level.disputes, f, &[f.disputed], 7.0);
        unsafe { gl.disable(glow::STENCIL_TEST) };
    }

    /// Rivers, then the lakes that they run through.
    fn waters(&self, level: &GpuLevel, f: &Frame) {
        let shown = in_view(f);
        self.strokes(&level.rivers, f, f.rivers, false);
        let lakes = level.lakes.items.iter().zip(f.lakes);
        let lakes: Vec<_> = lakes.filter(|(item, _)| shown(item)).collect();
        let lakes = lakes.into_iter().filter_map(|(item, ink)| Some((item, (*ink)?)));
        for (ink, ranges) in by_size(lakes.collect()) {
            self.triangles(&level.lakes, f, &[ink], 0.0, ranges);
        }
    }

    /// Seas, or ranges and deserts: a faint fill, as they may cover each other, and a line around it.
    fn areas(&self, mesh: &GpuMesh, f: &Frame, water: bool) {
        let shown = in_view(f);
        let all = mesh.items.iter().zip(f.outlines);
        let all = all.filter(|(item, _)| shown(item));
        let all: Vec<(&Item, Outline)> = all
            .filter_map(|(item, o)| Some((item, (*o).filter(|o| o.is_water == water)?)))
            .collect();
        let faint = |c: RGBA, a: f32| RGBA::new(c.red(), c.green(), c.blue(), a);
        // Marked ones cover the others.
        for marked in [false, true] {
            let of = all.iter().filter(|(_, o)| o.is_marked == marked);
            for ink in distinct(of.clone().map(|(_, o)| o.color)) {
                let same = of.clone().filter(|(_, o)| o.color == ink);
                let fills = join(same.clone().map(|(item, _)| item.triangles.clone()));
                let lines = join(same.map(|(item, _)| item.outline.clone()));
                // Seas do not cover each other, and the coast already bounds them.
                let (fill, line) = match (marked, water) {
                    (true, _) => (0.65, 0.7),
                    (false, true) => (0.22, 0.4),
                    (false, false) => (0.13, 0.7),
                };
                self.triangles(mesh, f, &[faint(ink, fill)], 0.0, fills);
                self.lines(mesh, f, faint(ink, line), 1.1, lines);
            }
        }
    }

    fn towns(&self, f: &Frame) {
        let Some(dots) = &self.dots else { return };
        let size = (f.size.0 / f.pixel_ratio, f.size.1 / f.pixel_ratio);
        let ranges = shown(&dots.groups, &f.camera, size);
        if ranges.is_empty() {
            return;
        }
        let gl = &self.gl;
        let palette: Vec<f32> = f.dots.iter().flat_map(premultiplied).collect();
        // Grows from 5 to 9 pixels while zooming in.
        let zoom = f.camera.detail(size);
        let width = (5.0 + (zoom / 12.0).log2()).clamp(5.0, 9.0) * f.pixel_ratio;
        unsafe {
            gl.use_program(Some(self.dot));
            self.place_camera(self.dot, f);
            gl.uniform_4_f32_slice(self.uniform(self.dot, "palette").as_ref(), &palette);
            let rim = premultiplied(&f.border);
            gl.uniform_4_f32_slice(self.uniform(self.dot, "rim").as_ref(), &rim);
            gl.uniform_1_f32(self.uniform(self.dot, "width").as_ref(), width);
            gl.bind_vertex_array(Some(dots.array));
            for r in ranges {
                gl.draw_arrays(glow::POINTS, r.start as i32, (r.end - r.start) as i32);
            }
        }
    }

    fn fill(&self, mesh: &GpuMesh, f: &Frame, palette: &[RGBA], hatch: f32) {
        self.triangles(mesh, f, palette, hatch, visible(&mesh.items, f, |i| i.triangles.clone()));
    }

    fn triangles(
        &self,
        mesh: &GpuMesh,
        f: &Frame,
        palette: &[RGBA],
        hatch: f32,
        ranges: Vec<Range<u32>>,
    ) {
        let gl = &self.gl;
        let palette: Vec<f32> = palette.iter().flat_map(premultiplied).collect();
        let hatch = hatch * f.pixel_ratio;
        unsafe {
            gl.use_program(Some(self.fill));
            self.place_camera(self.fill, f);
            gl.uniform_4_f32_slice(self.uniform(self.fill, "palette").as_ref(), &palette);
            gl.uniform_1_f32(self.uniform(self.fill, "hatch").as_ref(), hatch);
            if hatch > 0.0 {
                // Ties the stripes to the ground, so they do not swim while the map moves.
                let px = f64::from(f.camera.scale * f.pixel_ratio);
                let [x, y] = f.camera.center.map(f64::from);
                let middle = f64::from(f.size.0 + f.size.1) / 2.0;
                let drift = ((middle - (x + y) * px) / f64::from(hatch)).rem_euclid(1.0);
                gl.uniform_1_f32(self.uniform(self.fill, "drift").as_ref(), drift as f32);
            }
            gl.bind_vertex_array(Some(mesh.fill));
            for r in ranges {
                let count = (r.end - r.start) as i32;
                gl.draw_elements(glow::TRIANGLES, count, glow::UNSIGNED_INT, r.start as i32 * 4);
            }
        }
    }

    /// In their own colours, or in those that a game gives them.
    fn fill_places(&self, places: &GpuMesh, f: &Frame) {
        if f.marks.is_empty() {
            self.fill(places, f, f.fills, 0.0);
        } else {
            self.fill_some(places, f, f.marks, |_| true);
        }
    }

    /// Fills places in their usual order, some of them in one colour of their own. `is_there` takes the number of
    /// a place.
    fn fill_some(
        &self,
        mesh: &GpuMesh,
        f: &Frame,
        marks: &[Option<RGBA>],
        is_there: impl Fn(usize) -> bool,
    ) {
        let in_view = in_view(f);
        let shown = |i: usize, item: &Item| is_there(i) && in_view(item);
        let gl = &self.gl;
        let own: Vec<f32> = f.fills.iter().flat_map(premultiplied).collect();
        unsafe {
            gl.use_program(Some(self.fill));
            self.place_camera(self.fill, f);
            gl.uniform_1_f32(self.uniform(self.fill, "hatch").as_ref(), 0.0);
            let palette = self.uniform(self.fill, "palette");
            gl.bind_vertex_array(Some(mesh.fill));
            for (color, r) in runs(&mesh.items, marks, shown) {
                match color {
                    Some(color) => {
                        let all = [premultiplied(&color); 8].concat();
                        gl.uniform_4_f32_slice(palette.as_ref(), &all);
                    }
                    None => gl.uniform_4_f32_slice(palette.as_ref(), &own),
                }
                let count = (r.end - r.start) as i32;
                gl.draw_elements(glow::TRIANGLES, count, glow::UNSIGNED_INT, r.start as i32 * 4);
            }
        }
    }

    /// Draws the lines of each visible item in a style of its own. `round` is for wide ones, whose corners
    /// would show.
    fn strokes(&self, mesh: &GpuMesh, f: &Frame, styles: &[Option<Stroke>], round: bool) {
        unsafe {
            self.gl.use_program(Some(self.line));
            let is_round = self.uniform(self.line, "round_ends");
            self.gl.uniform_1_f32(is_round.as_ref(), f32::from(u8::from(round)));
        }
        for ((width, ink), ranges) in strokes(&mesh.items, styles, in_view(f)) {
            self.lines(mesh, f, ink, width, ranges);
        }
        let is_round = unsafe { self.uniform(self.line, "round_ends") };
        unsafe { self.gl.uniform_1_f32(is_round.as_ref(), 0.0) };
    }

    /// Outlines every visible item, or just one.
    fn outline(&self, mesh: &GpuMesh, f: &Frame, ink: RGBA, width: f32, only: Option<usize>) {
        let ranges = match only {
            Some(i) => mesh.items.get(i).map(|i| i.outline.clone()).into_iter().collect(),
            None => visible(&mesh.items, f, |i| i.outline.clone()),
        };
        self.lines(mesh, f, ink, width, ranges);
    }

    fn lines(&self, mesh: &GpuMesh, f: &Frame, ink: RGBA, width: f32, ranges: Vec<Range<u32>>) {
        let gl = &self.gl;
        unsafe {
            gl.use_program(Some(self.line));
            self.place_camera(self.line, f);
            gl.uniform_2_f32(self.uniform(self.line, "viewport").as_ref(), f.size.0, f.size.1);
            gl.uniform_1_f32(self.uniform(self.line, "width").as_ref(), width * f.pixel_ratio);
            let ink = premultiplied(&ink);
            gl.uniform_4_f32_slice(self.uniform(self.line, "ink").as_ref(), &ink);
            gl.bind_vertex_array(Some(mesh.line));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(mesh.buffers[2]));
            for r in ranges.into_iter().filter(|r| r.end - r.start > 1) {
                // Segment i runs from point i to point i + 1 of the same buffer.
                let start = r.start as i32 * 8;
                gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 8, start);
                gl.vertex_attrib_pointer_f32(1, 2, glow::FLOAT, false, 8, start + 8);
                let segments = (r.end - r.start - 1) as i32;
                gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, segments);
            }
        }
    }

    unsafe fn place_camera(&self, program: glow::Program, f: &Frame) {
        let scale = f.camera.scale * f.pixel_ratio * 2.0;
        let [x, y] = f.camera.center;
        unsafe {
            self.gl.uniform_2_f32(self.uniform(program, "center").as_ref(), x, y);
            let zoom = self.uniform(program, "zoom");
            self.gl.uniform_2_f32(zoom.as_ref(), scale / f.size.0, scale / f.size.1);
        }
    }

    unsafe fn uniform(&self, program: glow::Program, name: &str) -> Option<glow::UniformLocation> {
        unsafe { self.gl.get_uniform_location(program, name) }
    }
}

fn premultiplied(c: &RGBA) -> [f32; 4] {
    let a = c.alpha();
    [c.red() * a, c.green() * a, c.blue() * a, a]
}

/// Tells whether an item is on screen.
fn in_view(f: &Frame) -> impl Fn(&Item) -> bool {
    let (w, h) = (f.size.0 / f.pixel_ratio, f.size.1 / f.pixel_ratio);
    let [left, top] = f.camera.to_world((-4.0, -4.0), (w, h));
    let [right, bottom] = f.camera.to_world((w + 4.0, h + 4.0), (w, h));
    move |item| {
        let b = item.bbox;
        b[0] <= right && b[2] >= left && b[1] <= top && b[3] >= bottom
    }
}

/// Triangles of the shown items by colour, in order, with adjoining ones of one colour joined.
fn runs(
    items: &[Item],
    marks: &[Option<RGBA>],
    shown: impl Fn(usize, &Item) -> bool,
) -> Vec<(Option<RGBA>, Range<u32>)> {
    let mut out: Vec<(Option<RGBA>, Range<u32>)> = Vec::new();
    for (i, item) in items.iter().enumerate().filter(|(i, item)| shown(*i, item)) {
        let (color, r) = (marks.get(i).copied().flatten(), item.triangles.clone());
        match out.last_mut() {
            Some((last, range)) if *last == color && range.end == r.start => range.end = r.end,
            _ => out.push((color, r)),
        }
    }
    out
}

/// Each different colour, in the order in which it first comes.
fn distinct(colors: impl Iterator<Item = RGBA>) -> Vec<RGBA> {
    let mut out = Vec::new();
    for color in colors {
        if !out.contains(&color) {
            out.push(color);
        }
    }
    out
}

/// The width and colour of a line.
pub type Stroke = (f32, RGBA);

/// Lines of the shown items for each width and colour, the thinnest first.
fn strokes(
    items: &[Item],
    styles: &[Option<Stroke>],
    shown: impl Fn(&Item) -> bool,
) -> Vec<(Stroke, Vec<Range<u32>>)> {
    let on_screen: Vec<_> = items.iter().zip(styles).filter(|(item, _)| shown(item)).collect();
    let mut kinds: Vec<Stroke> = Vec::new();
    for style in on_screen.iter().filter_map(|(_, style)| **style) {
        if !kinds.contains(&style) {
            kinds.push(style);
        }
    }
    kinds.sort_by(|a, b| a.0.total_cmp(&b.0));
    let lines = |kind: Stroke| {
        let same = on_screen.iter().filter(|(_, style)| **style == Some(kind));
        join(same.map(|(item, _)| item.outline.clone()))
    };
    kinds.into_iter().map(|kind| (kind, lines(kind))).collect()
}

/// Ranges of the items on screen, with adjoining ones joined to save draw calls.
fn visible(items: &[Item], f: &Frame, range: impl Fn(&Item) -> Range<u32>) -> Vec<Range<u32>> {
    let shown = in_view(f);
    join(items.iter().filter(|item| shown(item)).map(range))
}

/// What to fill in which colour, the largest first, as bays are lakes that lie on larger ones.
fn by_size(mut items: Vec<(&Item, RGBA)>) -> Vec<(RGBA, Vec<Range<u32>>)> {
    let first = items.first().map(|(_, ink)| *ink);
    if items.iter().any(|(_, ink)| Some(*ink) != first) {
        let size = |i: &Item| (i.bbox[2] - i.bbox[0]) * (i.bbox[3] - i.bbox[1]);
        items.sort_by(|a, b| size(b.0).total_cmp(&size(a.0)));
    }
    items
        .chunk_by(|a, b| a.1 == b.1)
        .map(|same| (same[0].1, join(same.iter().map(|(item, _)| item.triangles.clone()))))
        .collect()
}

/// Joins ranges that follow each other.
fn join(ranges: impl Iterator<Item = Range<u32>>) -> Vec<Range<u32>> {
    let mut out: Vec<Range<u32>> = Vec::new();
    for r in ranges {
        match out.last_mut() {
            Some(last) if last.end == r.start => last.end = r.end,
            _ => out.push(r),
        }
    }
    out
}

/// Describes `Vertex` for the buffer and array that are bound.
unsafe fn vertex_layout(gl: &glow::Context) {
    let stride = size_of::<Vertex>() as i32;
    unsafe {
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, stride, 0);
        gl.enable_vertex_attrib_array(1);
        gl.vertex_attrib_pointer_i32(1, 1, glow::UNSIGNED_INT, stride, 8);
    }
}

fn upload(gl: &glow::Context, mesh: Mesh) -> Result<GpuMesh> {
    let e = |e: String| anyhow!(e);
    unsafe {
        let buffer = |target, data: &[u8]| {
            let buffer = gl.create_buffer().map_err(e)?;
            gl.bind_buffer(target, Some(buffer));
            gl.buffer_data_u8_slice(target, data, glow::STATIC_DRAW);
            Ok::<_, anyhow::Error>(buffer)
        };
        let fill = gl.create_vertex_array().map_err(e)?;
        gl.bind_vertex_array(Some(fill));
        let vertices = buffer(glow::ARRAY_BUFFER, bytes(&mesh.vertices))?;
        let indices = buffer(glow::ELEMENT_ARRAY_BUFFER, bytes(&mesh.indices))?;
        vertex_layout(gl);

        let line = gl.create_vertex_array().map_err(e)?;
        gl.bind_vertex_array(Some(line));
        let outline = buffer(glow::ARRAY_BUFFER, bytes(&mesh.outline))?;
        for attribute in [0, 1] {
            gl.enable_vertex_attrib_array(attribute);
            gl.vertex_attrib_divisor(attribute, 1);
        }
        gl.bind_vertex_array(None);
        Ok(GpuMesh { fill, line, buffers: [vertices, indices, outline], items: mesh.items })
    }
}

fn program(
    gl: &glow::Context,
    header: &str,
    vertex: &str,
    fragment: &str,
) -> Result<glow::Program> {
    let e = |e: String| anyhow!(e);
    unsafe {
        let program = gl.create_program().map_err(e)?;
        for (kind, source) in [(glow::VERTEX_SHADER, vertex), (glow::FRAGMENT_SHADER, fragment)] {
            let shader = gl.create_shader(kind).map_err(e)?;
            gl.shader_source(shader, &format!("{header}{source}"));
            gl.compile_shader(shader);
            let log = gl.get_shader_info_log(shader);
            ensure!(gl.get_shader_compile_status(shader), "shader does not compile: {log}");
            gl.attach_shader(program, shader);
            gl.delete_shader(shader);
        }
        gl.link_program(program);
        let log = gl.get_program_info_log(program);
        ensure!(gl.get_program_link_status(program), "shaders do not link: {log}");
        Ok(program)
    }
}

/// Looks functions up through libepoxy, which GTK has already loaded and initialised.
fn gl_function(name: &str) -> *const std::ffi::c_void {
    let library = libloading::os::unix::Library::this();
    let symbol = format!("epoxy_{name}\0");
    // SAFETY: epoxy exports each function as a pointer variable of this name.
    unsafe {
        library
            .get::<*const *const std::ffi::c_void>(symbol.as_bytes())
            .map_or(std::ptr::null(), |pointer| **pointer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::mesh::BREAK;
    use crate::map::units::fixtures::unit;
    use atlas_core::fixtures::{playable_world, tiny_era, tiny_world};
    use atlas_core::subdivisions::Units;
    use atlas_core::unit_world::unit_world;

    #[test]
    fn contested_land_and_old_sources_are_drawn_differently() {
        let mut w = tiny_world();
        w.conflicts[0].parties[1].red_shade = 2;
        let mut contested = w.conflicts[0].areas[0].clone();
        contested.party = None;
        w.conflicts[0].areas.push(contested);
        let edited = w.conflicts[0].source_edited;
        let slots = |now: i64| {
            let level = Level::build(&w, 0, now);
            (level.control.vertices[0].style, level.contested.vertices[0].style)
        };
        let level = Level::build(&w, 0, edited);
        assert_eq!((level.control.items.len(), level.contested.items.len()), (3, 3), "bands");
        assert_eq!(slots(edited), (2, 0));
        assert_eq!(slots(edited + 200 * 86_400), (6, 4));
    }

    #[test]
    fn an_old_world_has_land_and_todays_has_none() {
        let old = tiny_era().into_world(tiny_world());
        let level = Level::build(&old, 1, 0);
        assert_eq!((level.places.items.len(), level.land.items.len()), (2, 4));
        assert_eq!(Level::build(&tiny_world(), 1, 0).land.items.len(), 0);
    }

    #[test]
    fn a_world_of_units_has_the_coasts_and_borders_of_countries() {
        let today = tiny_world();
        let key = today.places[0].key.clone();
        let halves = Units { units: vec![unit("A", 0.0), unit("B", 1.0)], quiz: vec![] };
        let level = Level::build(&unit_world(today, vec![(key, halves)]), 1, 0);
        let counts = [&level.places, &level.countries, &level.land].map(|mesh| mesh.items.len());
        assert_eq!(counts, [2, 1, 3]);
        assert_eq!((level.coasts.items.len(), level.islands.items.len()), (4, 4));
        assert_eq!(level.borders.items.len(), 1, "none between plain land");
        assert!(Level::build(&tiny_world(), 1, 0).countries.items.is_empty());
    }

    #[test]
    fn a_country_shows_either_its_units_or_one_colour() {
        let home = [0, 0, 1].map(PlaceId);
        let open = Open { home: &home, is_open: &[false, true] };
        assert_eq!([0, 1, 2, 3].map(|i| open.unit(i)), [false, false, true, false]);
        assert_eq!([0, 1, 2].map(|i| open.country(i)), [false, true, false]);
    }

    #[test]
    fn features_that_are_only_a_name_have_an_outline_for_games() {
        let mut w = playable_world();
        let ids: Vec<u16> = outlined(&w).map(|(id, _)| id.0).collect();
        assert_eq!(ids, [4, 5, 6, 7, 8], "lakes, rivers and peaks have their own form");
        // The box of a feature may be only that of its main part.
        w.features[4].bbox = [0.0; 4];
        for lod in 0..3 {
            let mesh = outlines(&w, lod);
            assert_eq!(mesh.items.len(), 5);
            assert!(mesh.items.iter().all(|item| !item.triangles.is_empty()));
            let [left, bottom, right, top] = mesh.items[0].bbox;
            assert!(right > left && top > bottom, "it would never be on screen");
        }
        w.features[5].play = None;
        assert_eq!(outlines(&w, 0).items.len(), 4);
    }

    #[test]
    fn lines_are_drawn_together_by_width_and_colour() {
        let item = |i: u32| Item { bbox: [0.0; 4], triangles: 0..0, outline: i * 2..i * 2 + 2 };
        let items: Vec<Item> = (0..4).map(item).collect();
        let (blue, grey) = (RGBA::new(0.0, 0.0, 1.0, 1.0), RGBA::new(0.5, 0.5, 0.5, 1.0));
        let styles = [Some((1.0, blue)), Some((1.0, blue)), None, Some((0.5, grey))];
        let found = strokes(&items, &styles, |_| true);
        let kinds: Vec<Stroke> = found.iter().map(|(kind, _)| *kind).collect();
        assert_eq!(kinds, [(0.5, grey), (1.0, blue)]);
        let ranges: Vec<Range<u32>> = found.into_iter().flat_map(|(_, r)| r).collect();
        assert_eq!(ranges, [6..8, 0..4], "adjoining ones are joined");
        assert!(strokes(&items, &styles, |_| false).is_empty());
    }

    #[test]
    fn marked_places_are_drawn_in_order_and_joined_where_alike() {
        let items: Vec<Item> = (0..5)
            .map(|i| Item { bbox: [0.0; 4], triangles: i * 3..i * 3 + 3, outline: 0..0 })
            .collect();
        let grey = Some(RGBA::new(0.5, 0.5, 0.5, 1.0));
        let marks = [None, None, grey, grey, None];
        assert_eq!(
            runs(&items, &marks, |_, _| true),
            [(None, 0..6), (grey, 6..12), (None, 12..15)]
        );
        let without_one = |i: usize, _: &Item| i != 1;
        assert_eq!(
            runs(&items, &marks, without_one),
            [(None, 0..3), (grey, 6..12), (None, 12..15)]
        );
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)]
    fn a_lake_within_another_is_drawn_after_it() {
        let item =
            |size: f32, triangles| Item { bbox: [0.0, 0.0, size, size], triangles, outline: 0..0 };
        let (open, done) = (RGBA::BLUE, RGBA::RED);
        let items = [item(1.0, 0..3), item(5.0, 3..6), item(4.0, 6..9), item(2.0, 9..12)];
        let inks = [open, done, done, open];
        let runs = by_size(items.iter().zip(inks).collect());
        assert_eq!(runs, [(done, vec![3..9]), (open, vec![9..12, 0..3])]);
    }

    #[test]
    fn only_lines_between_units_are_drawn() {
        let units = [unit("A", 0.0), unit("B", 1.0)];
        let lines = UnitLines::borders(units.iter().map(|unit| &unit.shape));
        for mesh in &lines.0 {
            let mut points: Vec<_> = mesh.outline.iter().filter(|p| p[0] < BREAK).collect();
            points.sort_by(|a, b| a[1].total_cmp(&b[1]));
            assert_eq!(points, [&[1.0, 0.0], &[1.0, 1.0]], "the line between them, once");
            assert_eq!(mesh.items.len(), 2);
        }
    }

    #[test]
    fn an_outline_is_closed() {
        for mesh in &UnitLines::around(&unit("A", 0.0)).0 {
            let ends = mesh.outline.iter().position(|p| p[0] >= BREAK).unwrap();
            assert_eq!(ends, 5);
            assert_eq!(mesh.outline[0], mesh.outline[4]);
        }
    }
}
