//! Which part of the projected world is on screen.

use atlas_core::model::Pt;
use atlas_core::project::Projection;

pub const MAX_ZOOM: f32 = 400.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub center: Pt,
    /// Pixels per projected unit.
    pub scale: f32,
    pub projection: Projection,
}

impl Camera {
    /// Shows the whole globe.
    pub fn fit(size: (f32, f32), projection: Projection) -> Self {
        Self { center: [0.0, 0.0], scale: fit_scale(size, projection), projection }
    }

    /// The scale relative to that of the whole globe.
    pub fn zoom(&self, size: (f32, f32)) -> f32 {
        self.scale / fit_scale(size, self.projection)
    }

    /// Shows the same part of the world in another projection, about as large as before.
    pub fn into_projection(self, to: Projection, size: (f32, f32)) -> Self {
        if to == self.projection {
            return self;
        }
        let whole = Self::fit(size, to);
        if self.zoom(size) < 1.01 {
            return whole;
        }
        let (lon, lat) = self.projection.nearest(self.center);
        let larger = local_scale(self.projection, lon, lat) / local_scale(to, lon, lat);
        let scale = (self.scale * larger).clamp(whole.scale, whole.scale * MAX_ZOOM);
        let mut new = Self { center: to.project(lon, lat), scale, projection: to };
        new.clamp(size);
        new
    }

    pub fn to_screen(self, p: Pt, size: (f32, f32)) -> (f32, f32) {
        (
            (p[0] - self.center[0]) * self.scale + size.0 / 2.0,
            (self.center[1] - p[1]) * self.scale + size.1 / 2.0,
        )
    }

    pub fn to_world(self, s: (f32, f32), size: (f32, f32)) -> Pt {
        [
            (s.0 - size.0 / 2.0) / self.scale + self.center[0],
            self.center[1] - (s.1 - size.1 / 2.0) / self.scale,
        ]
    }

    /// Zooms while keeping the point under `s` where it is.
    pub fn zoom_at(&mut self, s: (f32, f32), factor: f32, size: (f32, f32)) {
        let fixed = self.to_world(s, size);
        let fit = fit_scale(size, self.projection);
        self.scale = (self.scale * factor).clamp(fit, fit * MAX_ZOOM);
        let moved = self.to_world(s, size);
        self.center = [self.center[0] + fixed[0] - moved[0], self.center[1] + fixed[1] - moved[1]];
        self.clamp(size);
    }

    /// Moves the map by a distance in pixels.
    pub fn pan(&mut self, dx: f32, dy: f32, size: (f32, f32)) {
        self.center[0] -= dx / self.scale;
        self.center[1] += dy / self.scale;
        self.clamp(size);
    }

    /// Shows a box, with some room around it.
    pub fn frame(&mut self, bbox: [f32; 4], size: (f32, f32)) {
        const ROOM: f32 = 0.6;
        const MIN_EXTENT: f32 = 0.004; // About 25 km, so minute places keep some context.
        let (w, h) = ((bbox[2] - bbox[0]).max(MIN_EXTENT), (bbox[3] - bbox[1]).max(MIN_EXTENT));
        let fit = fit_scale(size, self.projection);
        self.scale = ((size.0 / w).min(size.1 / h) * ROOM).clamp(fit, fit * MAX_ZOOM);
        self.center = [(bbox[0] + bbox[2]) / 2.0, (bbox[1] + bbox[3]) / 2.0];
        self.clamp(size);
    }

    /// Whether the middle of a box is on the screen.
    pub fn shows(&self, bbox: [f32; 4], size: (f32, f32)) -> bool {
        let middle = [(bbox[0] + bbox[2]) / 2.0, (bbox[1] + bbox[3]) / 2.0];
        let (x, y) = self.to_screen(middle, size);
        (0.0..=size.0).contains(&x) && (0.0..=size.1).contains(&y)
    }

    /// A point on the way to another view.
    pub fn between(self, to: Self, t: f32) -> Self {
        if t <= 0.0 || self == to {
            return self;
        }
        if t >= 1.0 {
            return to;
        }
        let ratio = to.scale / self.scale;
        let scale = self.scale * ratio.powf(t);
        // Moves the centre in step with the zoom, so the target drifts smoothly across the screen.
        let part = if (ratio - 1.0).abs() < 1e-3 {
            t
        } else {
            (1.0 / self.scale - 1.0 / scale) / (1.0 / self.scale - 1.0 / to.scale)
        };
        let mix = |i: usize| self.center[i] + (to.center[i] - self.center[i]) * part;
        Self { center: [mix(0), mix(1)], scale, ..to }
    }

    /// Which level of detail suits the current zoom.
    pub fn lod(&self) -> usize {
        // Mercator enlarges the north so much that coarse outlines would show.
        let enlarged = if self.projection == Projection::Mercator { 2.5 } else { 1.0 };
        match self.scale * enlarged {
            s if s < 450.0 => 0,
            s if s < 3200.0 => 1,
            _ => 2,
        }
    }

    /// Keeps the view on the globe, and centred along any axis that fits entirely.
    fn clamp(&mut self, size: (f32, f32)) {
        let [width, height] = self.projection.extent();
        for (axis, max, px) in [(0, width, size.0), (1, height, size.1)] {
            let room = (max - px / 2.0 / self.scale).max(0.0);
            self.center[axis] = self.center[axis].clamp(-room, room);
        }
    }
}

fn fit_scale(size: (f32, f32), projection: Projection) -> f32 {
    let [width, height] = projection.extent();
    ((size.0 / (2.0 * width)).min(size.1 / (2.0 * height)) * 0.98).max(1.0)
}

/// How large a projection shows the land around a point: the square root of its area.
fn local_scale(projection: Projection, lon: f64, lat: f64) -> f32 {
    // Stays clear of the poles, where some projections have no sensible answer.
    let (lon, lat) = (lon.clamp(-179.0, 179.0), lat.clamp(-80.0, 80.0));
    let at = |dx: f64, dy: f64| projection.project(lon + dx, lat + dy);
    let across = |a: Pt, b: Pt| [b[0] - a[0], b[1] - a[1]];
    let east = across(at(-0.5, 0.0), at(0.5, 0.0));
    let north = across(at(0.0, -0.5), at(0.0, 0.5));
    // A degree of longitude shrinks towards the poles.
    let ground = 1f64.to_radians().powi(2) * lat.to_radians().cos();
    ((east[0] * north[1] - east[1] * north[0]).abs() / ground as f32).sqrt()
}

/// Widens a box to about 1900 km, to tell where in the world a tiny place is.
pub fn with_surroundings(bbox: [f32; 4]) -> [f32; 4] {
    const REGION: f32 = 0.3;
    let widen = |low: f32, high: f32| {
        let extra = (REGION - (high - low)).max(0.0) / 2.0;
        (low - extra, high + extra)
    };
    let ((left, right), (bottom, top)) = (widen(bbox[0], bbox[2]), widen(bbox[1], bbox[3]));
    [left, bottom, right, top]
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (f32, f32) = (1200.0, 700.0);
    const EE: Projection = Projection::EqualEarth;

    fn near(a: (f32, f32), b: (f32, f32), by: f32) -> bool {
        (a.0 - b.0).abs() < by && (a.1 - b.1).abs() < by
    }

    #[test]
    fn a_tiny_place_is_shown_with_its_region() {
        let shown = with_surroundings([0.5, 0.2, 0.502, 0.201]);
        assert!(
            (shown[2] - shown[0] - 0.3).abs() < 1e-5 && (shown[3] - shown[1] - 0.3).abs() < 1e-5
        );
        assert!(((shown[0] + shown[2]) / 2.0 - 0.501).abs() < 1e-5, "in the middle");
        let large = [0.0, 0.0, 1.0, 0.5];
        assert_eq!(with_surroundings(large), large);
    }

    #[test]
    fn screen_and_world_are_inverse() {
        let mut c = Camera::fit(SIZE, EE);
        c.zoom_at((300.0, 200.0), 7.0, SIZE);
        let s = c.to_screen(c.to_world((123.0, 456.0), SIZE), SIZE);
        assert!(near(s, (123.0, 456.0), 0.1), "{s:?}");
    }

    #[test]
    fn north_is_up() {
        let c = Camera::fit(SIZE, EE);
        assert!(c.to_screen([0.0, 1.0], SIZE).1 < c.to_screen([0.0, 0.0], SIZE).1);
    }

    #[test]
    fn whole_globe_fits() {
        for projection in Projection::ALL {
            let [width, height] = projection.extent();
            let (x, y) = Camera::fit(SIZE, projection).to_screen([-width, height], SIZE);
            assert!(x >= 0.0 && y >= 0.0 && x.min(y) < 13.0, "{projection:?}: {x}, {y}");
        }
    }

    #[test]
    fn point_under_the_pointer_stays_put() {
        let mut c = Camera::fit(SIZE, EE);
        c.zoom_at((600.0, 350.0), 4.0, SIZE);
        let before = c.to_world((700.0, 300.0), SIZE);
        c.zoom_at((700.0, 300.0), 1.5, SIZE);
        assert!(near(c.to_screen(before, SIZE), (700.0, 300.0), 0.2));
    }

    #[test]
    fn zoom_is_limited_both_ways() {
        let fit = Camera::fit(SIZE, EE).scale;
        let mut c = Camera::fit(SIZE, EE);
        c.zoom_at((0.0, 0.0), 1e9, SIZE);
        assert!((c.scale / fit - MAX_ZOOM).abs() < 0.1);
        c.zoom_at((0.0, 0.0), 1e-9, SIZE);
        assert_eq!(c.scale, fit);
    }

    #[test]
    fn panning_cannot_lose_the_globe() {
        for projection in Projection::ALL {
            let mut c = Camera::fit(SIZE, projection);
            c.zoom_at((600.0, 350.0), 10.0, SIZE);
            c.pan(1e7, -1e7, SIZE);
            let [width, height] = projection.extent();
            assert!(c.center[0].abs() <= width && c.center[1].abs() <= height);
        }
    }

    #[test]
    fn detail_rises_with_zoom() {
        let mut c = Camera::fit(SIZE, EE);
        assert_eq!(c.lod(), 0);
        c.zoom_at((0.0, 0.0), 6.0, SIZE);
        assert_eq!(c.lod(), 1);
        c.zoom_at((0.0, 0.0), 30.0, SIZE);
        assert_eq!(c.lod(), 2);
    }

    #[test]
    fn framing_shows_the_whole_box() {
        let mut c = Camera::fit(SIZE, EE);
        let b = [0.1, 0.2, 0.3, 0.5];
        c.frame(b, SIZE);
        let (l, t) = c.to_screen([b[0], b[3]], SIZE);
        let (r, bottom) = c.to_screen([b[2], b[1]], SIZE);
        assert!(l > 0.0 && t > 0.0 && r < SIZE.0 && bottom < SIZE.1);
        assert!(bottom - t > SIZE.1 * 0.4, "and fills a good part of the view");
    }

    #[test]
    fn a_box_is_in_view_if_its_middle_is() {
        let mut c = Camera::fit(SIZE, EE);
        let bbox = [0.1, 0.2, 0.3, 0.5];
        c.frame(bbox, SIZE);
        assert!(c.shows(bbox, SIZE));
        c.pan(2.0 * SIZE.0, 0.0, SIZE);
        assert!(!c.shows(bbox, SIZE));
    }

    #[test]
    fn a_flight_starts_and_ends_exactly() {
        let a = Camera::fit(SIZE, EE);
        let mut b = a;
        b.frame([0.1, 0.2, 0.3, 0.5], SIZE);
        assert_eq!((a.between(b, 0.0), a.between(b, 1.0)), (a, b));
        let mid = a.between(b, 0.5);
        assert!((mid.scale - (a.scale * b.scale).sqrt()).abs() < 0.5, "zoom is even");
    }

    #[test]
    fn empty_window_is_harmless() {
        let mut c = Camera::fit((0.0, 0.0), EE);
        c.zoom_at((0.0, 0.0), 2.0, (0.0, 0.0));
        c.pan(5.0, 5.0, (0.0, 0.0));
        c.frame([0.0; 4], (0.0, 0.0));
        assert!(c.scale.is_finite() && c.scale > 0.0 && c.center.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn another_projection_shows_the_same_part_of_the_world() {
        let oslo = |c: Camera, lon| c.to_screen(c.projection.project(lon, 59.9), SIZE);
        let mut c = Camera::fit(SIZE, EE);
        c.zoom_at((0.0, 0.0), 30.0, SIZE);
        c.center = EE.project(10.7, 59.9);
        for to in Projection::ALL {
            let new = c.into_projection(to, SIZE);
            assert_eq!(new.projection, to);
            assert!(near(oslo(new, 10.7), (600.0, 350.0), 1.0), "{to:?}");
            // Equal Earth squeezes the north from north to south, so widths differ more than areas.
            let width = |c| oslo(c, 11.7).0 - oslo(c, 9.7).0;
            assert!((0.5..1.6).contains(&(width(new) / width(c))), "{to:?}");
            let back = new.into_projection(EE, SIZE);
            assert!((back.scale / c.scale - 1.0).abs() < 0.02, "{to:?}");
        }
    }

    #[test]
    fn the_whole_globe_stays_whole_in_another_projection() {
        for to in Projection::ALL {
            let c = Camera::fit(SIZE, EE).into_projection(to, SIZE);
            assert_eq!(c, Camera::fit(SIZE, to));
        }
    }

    #[test]
    fn a_view_of_the_corner_beside_the_globe_can_change_projection() {
        for (from, to) in Projection::ALL.into_iter().zip(Projection::ALL.into_iter().rev()) {
            let mut c = Camera::fit(SIZE, from);
            c.zoom_at((0.0, 0.0), 300.0, SIZE);
            c.pan(1e7, 1e7, SIZE);
            let new = c.into_projection(to, SIZE);
            assert!(new.scale.is_finite() && new.center.iter().all(|v| v.is_finite()));
            assert!((1.0..=MAX_ZOOM * 1.001).contains(&new.zoom(SIZE)), "{from:?} to {to:?}");
        }
    }
}
