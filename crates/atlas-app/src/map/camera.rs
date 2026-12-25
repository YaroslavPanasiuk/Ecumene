//! Which part of the projected world is on screen.

use atlas_core::model::Pt;

/// Half the width and height of the projected globe.
pub const MAX_X: f32 = 2.7066;
pub const MAX_Y: f32 = 1.3173;
pub const MAX_ZOOM: f32 = 400.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub center: Pt,
    /// Pixels per projected unit.
    pub scale: f32,
}

impl Camera {
    /// Shows the whole globe.
    pub fn fit(size: (f32, f32)) -> Self {
        Self { center: [0.0, 0.0], scale: fit_scale(size) }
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
        let fit = fit_scale(size);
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
        let fit = fit_scale(size);
        self.scale = ((size.0 / w).min(size.1 / h) * ROOM).clamp(fit, fit * MAX_ZOOM);
        self.center = [(bbox[0] + bbox[2]) / 2.0, (bbox[1] + bbox[3]) / 2.0];
        self.clamp(size);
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
        Self { center: [mix(0), mix(1)], scale }
    }

    /// Which level of detail suits the current zoom.
    pub fn lod(&self) -> usize {
        match self.scale {
            s if s < 450.0 => 0,
            s if s < 3200.0 => 1,
            _ => 2,
        }
    }

    /// Keeps the view on the globe, and centred along any axis that fits entirely.
    fn clamp(&mut self, size: (f32, f32)) {
        for (axis, max, px) in [(0, MAX_X, size.0), (1, MAX_Y, size.1)] {
            let room = (max - px / 2.0 / self.scale).max(0.0);
            self.center[axis] = self.center[axis].clamp(-room, room);
        }
    }
}

fn fit_scale(size: (f32, f32)) -> f32 {
    ((size.0 / (2.0 * MAX_X)).min(size.1 / (2.0 * MAX_Y)) * 0.98).max(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (f32, f32) = (1200.0, 700.0);

    fn near(a: (f32, f32), b: (f32, f32), by: f32) -> bool {
        (a.0 - b.0).abs() < by && (a.1 - b.1).abs() < by
    }

    #[test]
    fn screen_and_world_are_inverse() {
        let mut c = Camera::fit(SIZE);
        c.zoom_at((300.0, 200.0), 7.0, SIZE);
        let s = c.to_screen(c.to_world((123.0, 456.0), SIZE), SIZE);
        assert!(near(s, (123.0, 456.0), 0.1), "{s:?}");
    }

    #[test]
    fn north_is_up() {
        let c = Camera::fit(SIZE);
        assert!(c.to_screen([0.0, 1.0], SIZE).1 < c.to_screen([0.0, 0.0], SIZE).1);
    }

    #[test]
    fn whole_globe_fits() {
        let c = Camera::fit(SIZE);
        let (x, y) = c.to_screen([-MAX_X, MAX_Y], SIZE);
        assert!(x >= 0.0 && y >= 0.0);
    }

    #[test]
    fn point_under_the_pointer_stays_put() {
        let mut c = Camera::fit(SIZE);
        c.zoom_at((600.0, 350.0), 4.0, SIZE);
        let before = c.to_world((700.0, 300.0), SIZE);
        c.zoom_at((700.0, 300.0), 1.5, SIZE);
        assert!(near(c.to_screen(before, SIZE), (700.0, 300.0), 0.2));
    }

    #[test]
    fn zoom_is_limited_both_ways() {
        let fit = Camera::fit(SIZE).scale;
        let mut c = Camera::fit(SIZE);
        c.zoom_at((0.0, 0.0), 1e9, SIZE);
        assert!((c.scale / fit - MAX_ZOOM).abs() < 0.1);
        c.zoom_at((0.0, 0.0), 1e-9, SIZE);
        assert_eq!(c.scale, fit);
    }

    #[test]
    fn panning_cannot_lose_the_globe() {
        let mut c = Camera::fit(SIZE);
        c.zoom_at((600.0, 350.0), 10.0, SIZE);
        c.pan(1e7, -1e7, SIZE);
        assert!(c.center[0].abs() <= MAX_X && c.center[1].abs() <= MAX_Y);
    }

    #[test]
    fn detail_rises_with_zoom() {
        let mut c = Camera::fit(SIZE);
        assert_eq!(c.lod(), 0);
        c.zoom_at((0.0, 0.0), 6.0, SIZE);
        assert_eq!(c.lod(), 1);
        c.zoom_at((0.0, 0.0), 30.0, SIZE);
        assert_eq!(c.lod(), 2);
    }

    #[test]
    fn framing_shows_the_whole_box() {
        let mut c = Camera::fit(SIZE);
        let b = [0.1, 0.2, 0.3, 0.5];
        c.frame(b, SIZE);
        let (l, t) = c.to_screen([b[0], b[3]], SIZE);
        let (r, bottom) = c.to_screen([b[2], b[1]], SIZE);
        assert!(l > 0.0 && t > 0.0 && r < SIZE.0 && bottom < SIZE.1);
        assert!(bottom - t > SIZE.1 * 0.4, "and fills a good part of the view");
    }

    #[test]
    fn a_flight_starts_and_ends_exactly() {
        let a = Camera::fit(SIZE);
        let mut b = a;
        b.frame([0.1, 0.2, 0.3, 0.5], SIZE);
        assert_eq!((a.between(b, 0.0), a.between(b, 1.0)), (a, b));
        let mid = a.between(b, 0.5);
        assert!((mid.scale - (a.scale * b.scale).sqrt()).abs() < 0.5, "zoom is even");
    }

    #[test]
    fn empty_window_is_harmless() {
        let mut c = Camera::fit((0.0, 0.0));
        c.zoom_at((0.0, 0.0), 2.0, (0.0, 0.0));
        c.pan(5.0, 5.0, (0.0, 0.0));
        c.frame([0.0; 4], (0.0, 0.0));
        assert!(c.scale.is_finite() && c.scale > 0.0 && c.center.iter().all(|v| v.is_finite()));
    }
}
