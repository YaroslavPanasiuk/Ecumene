//! Which part of the projected world is on screen.

use atlas_core::model::Pt;
use atlas_core::project::Projection;

pub const MAX_ZOOM: f32 = 400.0;
/// The whole globe is shown below this zoom.
const WHOLE: f32 = 1.01;

/// How many pixels of each edge are covered.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Covered {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

/// Where the map is shown. The world has to be reachable in the part that is free.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub size: (f32, f32),
    pub covered: Covered,
}

impl From<(f32, f32)> for Screen {
    fn from(size: (f32, f32)) -> Self {
        Self { size, covered: Covered::default() }
    }
}

impl Screen {
    pub fn free(&self) -> (f32, f32) {
        let Covered { top, right, bottom, left } = self.covered;
        ((self.size.0 - left - right).max(1.0), (self.size.1 - top - bottom).max(1.0))
    }

    /// The middle of the free part.
    pub fn middle(&self) -> (f32, f32) {
        let (dx, dy) = self.shift();
        (self.size.0 / 2.0 + dx, self.size.1 / 2.0 + dy)
    }

    /// How far that is from the middle of everything.
    fn shift(&self) -> (f32, f32) {
        let Covered { top, right, bottom, left } = self.covered;
        ((left - right) / 2.0, (top - bottom) / 2.0)
    }
}

/// The part of the world in the middle of the whole screen, whatever covers it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub center: Pt,
    /// Pixels per projected unit.
    pub scale: f32,
    pub projection: Projection,
}

impl Camera {
    /// Shows the whole globe.
    pub fn fit(screen: impl Into<Screen>, projection: Projection) -> Self {
        let screen = screen.into();
        let mut new =
            Self { center: [0.0, 0.0], scale: fit_scale(&screen, projection), projection };
        new.put([0.0, 0.0], &screen);
        new
    }

    /// Shows a box, with some room around it.
    pub fn framing(bbox: [f32; 4], projection: Projection, screen: Screen) -> Self {
        let mut new = Self::fit(screen, projection);
        new.frame(bbox, screen);
        new
    }

    /// The scale relative to that of the whole globe.
    pub fn zoom(&self, screen: impl Into<Screen>) -> f32 {
        self.scale / fit_scale(&screen.into(), self.projection)
    }

    /// Whether the map cannot be enlarged further.
    pub fn is_closest(&self, screen: impl Into<Screen>) -> bool {
        self.zoom(screen) > MAX_ZOOM * 0.999
    }

    /// The zoom that decides what is drawn, which does not depend on what covers the map.
    pub fn detail(&self, size: (f32, f32)) -> f32 {
        self.zoom(size).max(1.0)
    }

    /// What is in the middle of the free part.
    fn middle(&self, screen: &Screen) -> Pt {
        let (dx, dy) = screen.shift();
        [self.center[0] + dx / self.scale, self.center[1] - dy / self.scale]
    }

    /// Moves a point to the middle of the free part.
    fn put(&mut self, middle: Pt, screen: &Screen) {
        let (dx, dy) = screen.shift();
        self.center = [middle[0] - dx / self.scale, middle[1] + dy / self.scale];
    }

    /// Shows the same part of the world on another screen, and the whole globe if it was whole.
    pub fn settle(self, from: Screen, to: Screen) -> Self {
        if from == to {
            return self;
        }
        let whole = Self::fit(to, self.projection);
        if self.zoom(from) < WHOLE {
            return whole;
        }
        let mut new = self;
        new.scale = self.scale.clamp(whole.scale, whole.scale * MAX_ZOOM);
        new.put(self.middle(&from), &to);
        new.clamp(&to);
        new
    }

    /// Shows the same part of the world in another projection, about as large as before.
    pub fn into_projection(self, to: Projection, screen: impl Into<Screen>) -> Self {
        let screen = screen.into();
        if to == self.projection {
            return self;
        }
        let whole = Self::fit(screen, to);
        if self.zoom(screen) < WHOLE {
            return whole;
        }
        let (lon, lat) = self.projection.nearest(self.middle(&screen));
        let larger = local_scale(self.projection, lon, lat) / local_scale(to, lon, lat);
        let scale = (self.scale * larger).clamp(whole.scale, whole.scale * MAX_ZOOM);
        let mut new = Self { center: [0.0, 0.0], scale, projection: to };
        new.put(to.project(lon, lat), &screen);
        new.clamp(&screen);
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
    pub fn zoom_at(&mut self, s: (f32, f32), factor: f32, screen: impl Into<Screen>) {
        let screen = screen.into();
        let fixed = self.to_world(s, screen.size);
        let fit = fit_scale(&screen, self.projection);
        self.scale = (self.scale * factor).clamp(fit, fit * MAX_ZOOM);
        let moved = self.to_world(s, screen.size);
        self.center = [self.center[0] + fixed[0] - moved[0], self.center[1] + fixed[1] - moved[1]];
        self.clamp(&screen);
    }

    /// Moves the map by a distance in pixels.
    pub fn pan(&mut self, dx: f32, dy: f32, screen: impl Into<Screen>) {
        self.center[0] -= dx / self.scale;
        self.center[1] += dy / self.scale;
        self.clamp(&screen.into());
    }

    /// Shows a box, with some room around it.
    pub fn frame(&mut self, bbox: [f32; 4], screen: impl Into<Screen>) {
        let screen = screen.into();
        let size = screen.free();
        const ROOM: f32 = 0.6;
        const MIN_EXTENT: f32 = 0.004; // About 25 km, so minute places keep some context.
        let (w, h) = ((bbox[2] - bbox[0]).max(MIN_EXTENT), (bbox[3] - bbox[1]).max(MIN_EXTENT));
        let fit = fit_scale(&screen, self.projection);
        self.scale = ((size.0 / w).min(size.1 / h) * ROOM).clamp(fit, fit * MAX_ZOOM);
        self.put([(bbox[0] + bbox[2]) / 2.0, (bbox[1] + bbox[3]) / 2.0], &screen);
        self.clamp(&screen);
    }

    /// Whether the middle of a box is on the screen and not covered.
    pub fn shows(&self, bbox: [f32; 4], screen: impl Into<Screen>) -> bool {
        let Screen { size, covered } = screen.into();
        let middle = [(bbox[0] + bbox[2]) / 2.0, (bbox[1] + bbox[3]) / 2.0];
        let (x, y) = self.to_screen(middle, size);
        (covered.left..=size.0 - covered.right).contains(&x)
            && (covered.top..=size.1 - covered.bottom).contains(&y)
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
    fn clamp(&mut self, screen: &Screen) {
        let [width, height] = self.projection.extent();
        let (size, mut middle) = (screen.free(), self.middle(screen));
        for (axis, max, px) in [(0, width, size.0), (1, height, size.1)] {
            let room = (max - px / 2.0 / self.scale).max(0.0);
            middle[axis] = middle[axis].clamp(-room, room);
        }
        self.put(middle, screen);
    }
}

fn fit_scale(screen: &Screen, projection: Projection) -> f32 {
    let size = screen.free();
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
    fn the_largest_zoom_is_known() {
        let mut c = Camera::fit(PART, EE);
        c.zoom_at((300.0, 200.0), MAX_ZOOM * 0.9, PART);
        assert!(!c.is_closest(PART));
        c.zoom_at((300.0, 200.0), 2.0, PART);
        assert!(c.is_closest(PART));
    }

    #[test]
    fn whole_globe_fits() {
        for projection in Projection::ALL {
            let [width, height] = projection.extent();
            let (x, y) = Camera::fit(SIZE, projection).to_screen([-width, height], SIZE);
            assert!(x >= 0.0 && y >= 0.0 && x.min(y) < 13.0, "{projection:?}: {x}, {y}");
        }
    }

    /// Large parts of three edges are covered.
    const PART: Screen = Screen {
        size: SIZE,
        covered: Covered { top: 58.0, right: 360.0, bottom: 110.0, left: 0.0 },
    };

    #[test]
    fn the_globe_fits_between_what_covers_it() {
        for projection in Projection::ALL {
            let c = Camera::fit(PART, projection);
            let [width, height] = projection.extent();
            let (left, top) = c.to_screen([-width, height], SIZE);
            let (right, bottom) = c.to_screen([width, -height], SIZE);
            assert!(left >= 0.0 && right <= 840.0, "{projection:?}: {left} to {right}");
            assert!(top >= 58.0 && bottom <= 590.0, "{projection:?}: {top} to {bottom}");
            assert_eq!(c.detail(SIZE), 1.0, "nothing is hidden for being too small");
        }
    }

    #[test]
    fn a_framed_box_is_in_the_middle_of_the_free_part() {
        for projection in Projection::ALL {
            let mut c = Camera::fit(PART, projection);
            c.frame([0.1, 0.1, 0.2, 0.2], PART);
            assert!(near(c.to_screen([0.15, 0.15], SIZE), (420.0, 324.0), 1.0), "{projection:?}");
        }
    }

    #[test]
    fn panning_reaches_every_edge() {
        for projection in Projection::ALL {
            let mut c = Camera::fit(PART, projection);
            c.zoom_at((420.0, 324.0), 5.0, PART);
            let [width, height] = projection.extent();
            c.pan(1e7, 1e7, PART);
            assert!(near(c.to_screen([-width, height], SIZE), (0.0, 58.0), 1.0), "{projection:?}");
            c.pan(-1e7, -1e7, PART);
            assert!(near(c.to_screen([width, -height], SIZE), (840.0, 590.0), 1.0));
        }
    }

    #[test]
    fn a_whole_globe_stays_whole() {
        let all = Screen::from(SIZE);
        for projection in Projection::ALL {
            let c = Camera::fit(all, projection).settle(all, PART);
            assert_eq!(c, Camera::fit(PART, projection));
            assert_eq!(c.settle(PART, all), Camera::fit(all, projection));
        }
    }

    #[test]
    fn a_part_of_the_globe_stays_in_view() {
        let all = Screen::from(SIZE);
        let mut c = Camera::fit(all, EE);
        c.zoom_at((600.0, 350.0), 5.0, all);
        let middle = c.to_world((600.0, 350.0), SIZE);
        let part = c.settle(all, PART);
        assert_eq!(part.scale, c.scale);
        assert!(near(part.to_screen(middle, SIZE), (420.0, 324.0), 0.5), "in the free part");
        assert!(near(part.settle(PART, all).to_screen(middle, SIZE), (600.0, 350.0), 0.5));
    }

    #[test]
    fn what_is_covered_is_not_in_view() {
        let c = Camera::fit(PART, EE);
        let at = |x, y| {
            let [x, y] = c.to_world((x, y), SIZE);
            [x, y, x, y]
        };
        assert!(c.shows(at(800.0, 300.0), PART));
        assert!(!c.shows(at(900.0, 300.0), PART) && !c.shows(at(400.0, 30.0), PART));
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
        let covered = Screen { size: (0.0, 0.0), ..PART };
        c = c.settle(Screen::from((0.0, 0.0)), covered);
        c.pan(5.0, 5.0, covered);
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
