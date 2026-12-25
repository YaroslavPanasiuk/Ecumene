//! Draws meshes with OpenGL. Shapes stay on the graphics card, so moving the map is nearly free.

use std::ops::Range;

use anyhow::{Result, anyhow, ensure};
use atlas_core::model::World;
use atlas_core::spatial::Hit;
use glow::HasContext;
use gtk::gdk::RGBA;

use super::camera::Camera;
use super::mesh::{Item, Mesh, Vertex};
use super::shapes::globe;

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
out float side;
void main() {
    if (a.x > 1e8 || b.x > 1e8 || a == b) {
        gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
        side = 0.0;
        return;
    }
    vec2 half_view = viewport * 0.5;
    vec2 pa = (a - center) * zoom * half_view;
    vec2 pb = (b - center) * zoom * half_view;
    vec2 along = normalize(pb - pa);
    vec2 across = vec2(-along.y, along.x);
    float reach = width * 0.5 + 1.0;
    side = (gl_VertexID & 1) == 0 ? -reach : reach;
    vec2 p = gl_VertexID < 2 ? pa - along * width * 0.3 : pb + along * width * 0.3;
    gl_Position = vec4((p + across * side) / half_view, 0.0, 1.0);
}";

const LINE_FRAGMENT: &str = "
in float side;
uniform vec4 ink;
uniform float width;
out vec4 color;
void main() {
    color = ink * clamp(width * 0.5 + 0.5 - abs(side), 0.0, 1.0);
}";

/// Everything drawn at one level of detail.
pub struct Level {
    places: Mesh,
    disputes: Mesh,
    control: Mesh,
}

impl Level {
    /// Slow enough to belong on a worker thread.
    pub fn build(world: &World, lod: usize) -> Self {
        // Contested areas use palette slot 4 and outward, held ones their shade of red.
        let control = world.conflicts.iter().flat_map(|c| {
            c.areas.iter().filter_map(|a| {
                let shade = c.parties[a.party? as usize].red_shade;
                Some(a.bands.iter().map(move |band| (band, shade)))
            })
        });
        Self {
            places: Mesh::build(world.places.iter().map(|p| (&p.shape, p.color)), lod),
            disputes: Mesh::build(world.disputes.iter().map(|d| (&d.shape, 0)), lod),
            control: Mesh::build(control.flatten(), lod),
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
    disputes: GpuMesh,
    control: GpuMesh,
}

pub struct Renderer {
    gl: glow::Context,
    fill: glow::Program,
    line: glow::Program,
    globe: GpuMesh,
    levels: [Option<GpuLevel>; 3],
}

pub struct Frame<'a> {
    pub camera: Camera,
    /// In physical pixels.
    pub size: (f32, f32),
    pub pixel_ratio: f32,
    pub ocean: RGBA,
    pub border: RGBA,
    pub accent: RGBA,
    pub disputed: RGBA,
    pub fills: &'a [RGBA],
    pub reds: &'a [RGBA],
    pub selected: Option<Hit>,
    pub conflicts: bool,
}

fn bytes<T>(data: &[T]) -> &[u8] {
    // SAFETY: only called with `u32`, `[f32; 2]` and `Vertex`, which have no padding.
    unsafe { std::slice::from_raw_parts(data.as_ptr().cast(), std::mem::size_of_val(data)) }
}

// SAFETY, for every `unsafe` block below: the caller has made the renderer's context current, and
// all objects used were created in that context.
impl Renderer {
    /// The caller must have a current OpenGL context.
    pub fn new() -> Result<Self> {
        let gl = unsafe { glow::Context::from_loader_function(gl_function) };
        let header = if gl.version().is_embedded {
            "#version 300 es\nprecision highp float;\nprecision highp int;\n"
        } else {
            "#version 330 core\n"
        };
        let fill = program(&gl, header, FILL_VERTEX, FILL_FRAGMENT)?;
        let line = program(&gl, header, LINE_VERTEX, LINE_FRAGMENT)?;
        let globe = upload(&gl, Mesh::build(std::iter::once((&globe(), 0)), 0))?;
        Ok(Self { gl, fill, line, globe, levels: [None, None, None] })
    }

    pub fn set_level(&mut self, lod: usize, level: Level) -> Result<()> {
        self.clear_level(lod);
        self.levels[lod] = Some(GpuLevel {
            places: upload(&self.gl, level.places)?,
            disputes: upload(&self.gl, level.disputes)?,
            control: upload(&self.gl, level.control)?,
        });
        Ok(())
    }

    pub fn is_ready(&self) -> bool {
        self.levels.iter().any(Option::is_some)
    }

    pub fn clear_level(&mut self, lod: usize) {
        if let Some(level) = self.levels[lod].take() {
            for mesh in [level.places, level.disputes, level.control] {
                self.delete(mesh);
            }
        }
    }

    pub fn destroy(mut self) {
        for lod in 0..self.levels.len() {
            self.clear_level(lod);
        }
        let globe = GpuMesh { items: vec![], ..self.globe };
        for buffer in globe.buffers {
            unsafe { self.gl.delete_buffer(buffer) };
        }
        unsafe {
            self.gl.delete_vertex_array(globe.fill);
            self.gl.delete_vertex_array(globe.line);
            self.gl.delete_program(self.fill);
            self.gl.delete_program(self.line);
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
        let ready = (0..=wanted).rev().chain(wanted + 1..3).find_map(|l| self.levels[l].as_ref());
        if let Some(level) = ready {
            self.fill(&level.places, f, f.fills, 0.0);
            self.fill(&level.disputes, f, &[f.disputed], 7.0);
            if f.conflicts {
                self.fill(&level.control, f, f.reds, 0.0);
            }
            self.outline(&level.places, f, f.border, 1.1, None);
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
        }
        unsafe {
            gl.bind_vertex_array(None);
            gl.use_program(None);
        }
    }

    fn fill(&self, mesh: &GpuMesh, f: &Frame, palette: &[RGBA], hatch: f32) {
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
            for r in visible(&mesh.items, f, |i| i.triangles.clone()) {
                let count = (r.end - r.start) as i32;
                gl.draw_elements(glow::TRIANGLES, count, glow::UNSIGNED_INT, r.start as i32 * 4);
            }
        }
    }

    /// Outlines every visible item, or just one.
    fn outline(&self, mesh: &GpuMesh, f: &Frame, ink: RGBA, width: f32, only: Option<usize>) {
        let gl = &self.gl;
        let ranges = match only {
            Some(i) => mesh.items.get(i).map(|i| i.outline.clone()).into_iter().collect(),
            None => visible(&mesh.items, f, |i| i.outline.clone()),
        };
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

/// Ranges of the items on screen, with adjoining ones joined to save draw calls.
fn visible(items: &[Item], f: &Frame, range: impl Fn(&Item) -> Range<u32>) -> Vec<Range<u32>> {
    let (w, h) = (f.size.0 / f.pixel_ratio, f.size.1 / f.pixel_ratio);
    let [left, top] = f.camera.to_world((-4.0, -4.0), (w, h));
    let [right, bottom] = f.camera.to_world((w + 4.0, h + 4.0), (w, h));
    let mut out: Vec<Range<u32>> = Vec::new();
    for item in items {
        let b = item.bbox;
        if b[0] > right || b[2] < left || b[1] > top || b[3] < bottom {
            continue;
        }
        let r = range(item);
        match out.last_mut() {
            Some(last) if last.end == r.start => last.end = r.end,
            _ => out.push(r),
        }
    }
    out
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
        let stride = size_of::<Vertex>() as i32;
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, stride, 0);
        gl.enable_vertex_attrib_array(1);
        gl.vertex_attrib_pointer_i32(1, 1, glow::UNSIGNED_INT, stride, 8);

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
