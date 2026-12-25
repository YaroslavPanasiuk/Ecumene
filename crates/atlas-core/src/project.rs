//! Map projections on a unit sphere. World files use Equal Earth (Šavrič, Patterson and Jenny, 2018).

use std::f64::consts::{FRAC_1_SQRT_2, PI, SQRT_2};

use crate::model::Pt;

const A: [f64; 4] = [1.340264, -0.081106, 0.000893, 0.003796];
const M: f64 = 0.866_025_403_784_438_6; // sqrt(3) / 2

fn y_of(t: f64) -> f64 {
    let t2 = t * t;
    let t6 = t2 * t2 * t2;
    t * (A[0] + A[1] * t2 + t6 * (A[2] + A[3] * t2))
}

fn dy_of(t: f64) -> f64 {
    let t2 = t * t;
    let t6 = t2 * t2 * t2;
    A[0] + 3.0 * A[1] * t2 + t6 * (7.0 * A[2] + 9.0 * A[3] * t2)
}

pub fn project(lon_deg: f64, lat_deg: f64) -> Pt {
    let t = (M * lat_deg.to_radians().sin()).asin();
    let x = lon_deg.to_radians() * t.cos() / (M * dy_of(t));
    [x as f32, y_of(t) as f32]
}

/// `None` when the point lies outside the globe's outline.
pub fn unproject(p: Pt) -> Option<(f64, f64)> {
    let (x, y) = (p[0] as f64, p[1] as f64);
    let mut t = y;
    for _ in 0..12 {
        t -= (y_of(t) - y) / dy_of(t);
    }
    let sin_lat = t.sin() / M;
    let lat = sin_lat.asin().to_degrees();
    let lon = (M * x * dy_of(t) / t.cos()).to_degrees();
    ((y_of(t) - y).abs() < 1e-9 && lat.is_finite() && lon.abs() <= 180.0).then_some((lon, lat))
}

/// As `unproject`, but takes points that rounding has put just off the globe to be on its edge.
pub(crate) fn locate(p: Pt) -> (f64, f64) {
    let (x, y) = (f64::from(p[0]), f64::from(p[1]));
    let pole = y_of(M.asin());
    let y = y.clamp(-pole, pole);
    let mut t = y;
    for _ in 0..6 {
        t -= (y_of(t) - y) / dy_of(t);
    }
    let lat = (t.sin() / M).clamp(-1.0, 1.0).asin().to_degrees();
    let lon = (M * x * dy_of(t) / t.cos()).to_degrees();
    // Stored numbers are good to about 1e-5 degrees, so anything this close belongs on the edge.
    let lon = if lon.abs() > 180.0 - 3e-5 { 180f64.copysign(lon) } else { lon };
    (lon, lat)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Projection {
    #[default]
    EqualEarth,
    Robinson,
    WinkelTripel,
    NaturalEarth,
    Mollweide,
    Mercator,
    GallPeters,
    Equirectangular,
}

/// Where Mercator ends, which makes it a square.
const MERCATOR_END: f64 = 85.051_128_779_806_6;

/// Robinson's table: length and height of the parallels, every 5 degrees from the equator.
const ROBINSON: [(f64, f64); 19] = [
    (1.0, 0.0),
    (0.9986, 0.0620),
    (0.9954, 0.1240),
    (0.9900, 0.1860),
    (0.9822, 0.2480),
    (0.9730, 0.3100),
    (0.9600, 0.3720),
    (0.9427, 0.4340),
    (0.9216, 0.4958),
    (0.8962, 0.5571),
    (0.8679, 0.6176),
    (0.8350, 0.6769),
    (0.7986, 0.7346),
    (0.7597, 0.7903),
    (0.7186, 0.8435),
    (0.6732, 0.8936),
    (0.6213, 0.9394),
    (0.5722, 0.9761),
    (0.5322, 1.0),
];

impl Projection {
    pub const ALL: [Self; 8] = [
        Self::EqualEarth,
        Self::Robinson,
        Self::WinkelTripel,
        Self::NaturalEarth,
        Self::Mollweide,
        Self::Mercator,
        Self::GallPeters,
        Self::Equirectangular,
    ];

    /// The name used in settings.
    pub fn id(self) -> &'static str {
        match self {
            Self::EqualEarth => "equal-earth",
            Self::Robinson => "robinson",
            Self::WinkelTripel => "winkel-tripel",
            Self::NaturalEarth => "natural-earth",
            Self::Mollweide => "mollweide",
            Self::Mercator => "mercator",
            Self::GallPeters => "gall-peters",
            Self::Equirectangular => "equirectangular",
        }
    }

    /// Unknown names give the default.
    pub fn from_id(id: &str) -> Self {
        Self::ALL.into_iter().find(|p| p.id() == id).unwrap_or_default()
    }

    pub fn project(self, lon_deg: f64, lat_deg: f64) -> Pt {
        if self == Self::EqualEarth {
            return project(lon_deg, lat_deg);
        }
        let (x, y) = self.plane(lon_deg, lat_deg);
        [x as f32, y as f32]
    }

    fn plane(self, lon_deg: f64, lat_deg: f64) -> (f64, f64) {
        let (lon, lat) = (lon_deg.to_radians(), lat_deg.to_radians());
        match self {
            Self::EqualEarth => {
                let [x, y] = project(lon_deg, lat_deg);
                (x.into(), y.into())
            }
            Self::Robinson => {
                let (length, height) = robinson(lat_deg.abs());
                (0.8487 * length * lon, 1.3523 * height * lat.signum())
            }
            Self::WinkelTripel => {
                let a = (lat.cos() * (lon / 2.0).cos()).acos();
                let stretch = if a.abs() < 1e-9 { 1.0 } else { a / a.sin() };
                let x = 2.0 * lat.cos() * (lon / 2.0).sin() * stretch;
                ((lon * 2.0 / PI + x) / 2.0, (lat + lat.sin() * stretch) / 2.0)
            }
            Self::NaturalEarth => {
                let p2 = lat * lat;
                let p4 = p2 * p2;
                let p8 = p4 * p4;
                let length =
                    0.8707 - 0.131979 * p2 - 0.013791 * p4 + p8 * p2 * (0.003971 - 0.001529 * p2);
                let height = 1.007226
                    + 0.015085 * p2
                    + p4 * p2 * (-0.044475 + 0.028874 * p2 - 0.005916 * p4);
                (lon * length, lat * height)
            }
            Self::Mollweide => {
                let t = mollweide_angle(lat);
                (2.0 * SQRT_2 / PI * lon * t.cos(), SQRT_2 * t.sin())
            }
            Self::Mercator => {
                let lat = lat_deg.clamp(-MERCATOR_END, MERCATOR_END).to_radians();
                (lon, lat.tan().asinh())
            }
            Self::GallPeters => (lon * FRAC_1_SQRT_2, SQRT_2 * lat.sin()),
            Self::Equirectangular => (lon, lat),
        }
    }

    /// Half the width and height of the projected globe.
    pub fn extent(self) -> Pt {
        [self.project(180.0, 0.0)[0], self.project(0.0, 90.0)[1]]
    }

    /// Longitude and latitude of a point, or of one near it when it lies off the globe. Not fast.
    pub fn nearest(self, p: Pt) -> (f64, f64) {
        let (x, y) = (f64::from(p[0]), f64::from(p[1]));
        let last = if self == Self::Mercator { MERCATOR_END } else { 90.0 };
        // One round is exact where parallels are straight. The others are for Winkel Tripel.
        let (mut lon, mut lat) = (0.0, 0.0);
        for _ in 0..40 {
            lat = bisect(last, y, |lat| self.plane(lon, lat).1);
            lon = bisect(180.0, x, |lon| self.plane(lon, lat).0);
        }
        (lon, lat)
    }
}

/// Where a rising function reaches `goal`, between `-end` and `end`.
fn bisect(end: f64, goal: f64, f: impl Fn(f64) -> f64) -> f64 {
    let (mut low, mut high) = (-end, end);
    for _ in 0..45 {
        let middle = (low + high) / 2.0;
        if f(middle) < goal { low = middle } else { high = middle }
    }
    (low + high) / 2.0
}

/// Reads between the lines of the table with a smooth curve.
fn robinson(lat_deg: f64) -> (f64, f64) {
    let row = |i: isize| {
        // Mirrored at the equator and continued straight beyond the pole.
        match i {
            ..0 => {
                let (length, height) = ROBINSON[i.unsigned_abs()];
                (length, -height)
            }
            0..=18 => ROBINSON[i as usize],
            _ => {
                let (a, b) = (ROBINSON[17], ROBINSON[18]);
                (2.0 * b.0 - a.0, 2.0 * b.1 - a.1)
            }
        }
    };
    let at = lat_deg / 5.0;
    let i = at.floor().min(17.0);
    let t = at - i;
    let [a, b, c, d] = [-1, 0, 1, 2].map(|k| row(i as isize + k));
    let curve = |a: f64, b: f64, c: f64, d: f64| {
        b + t / 2.0 * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
    };
    (curve(a.0, b.0, c.0, d.0), curve(a.1, b.1, c.1, d.1))
}

/// Solves 2t + sin 2t = pi sin(lat).
fn mollweide_angle(lat: f64) -> f64 {
    let goal = PI * lat.sin();
    if goal.abs() > PI - 1e-12 {
        return lat;
    }
    let mut t = lat;
    for _ in 0..40 {
        let step = (2.0 * t + (2.0 * t).sin() - goal) / (2.0 + 2.0 * (2.0 * t).cos());
        t -= step;
        if step.abs() < 1e-10 {
            break;
        }
    }
    t
}

#[cfg(test)]
#[allow(clippy::approx_constant)] // Published values are clearer as numbers.
mod tests {
    use super::*;

    #[test]
    fn equal_earth_known_values() {
        assert_eq!(project(0.0, 0.0), [0.0, 0.0]);
        assert!((project(180.0, 0.0)[0] - 2.7066).abs() < 1e-3);
        assert!((project(0.0, 90.0)[1] - 1.3173).abs() < 1e-3);
    }

    #[test]
    fn unproject_inverts() {
        for lat in (-75..=75).step_by(15) {
            for lon in (-180..=180).step_by(15) {
                let (lon, lat) = (lon as f64 * 0.9999, lat as f64);
                let (x, y) = unproject(project(lon, lat)).expect("on the globe");
                assert!((x - lon).abs() < 1e-3 && (y - lat).abs() < 1e-3, "{lon},{lat} -> {x},{y}");
            }
        }
    }

    #[test]
    fn outside_globe_is_none() {
        assert!(unproject([2.7, 1.3]).is_none());
        assert!(unproject([0.0, 1.4]).is_none());
        assert!(unproject([f32::NAN, 0.0]).is_none());
    }

    #[test]
    fn known_values() {
        use Projection::*;
        let near = |p: Projection, lon, lat, want: Pt| {
            let got = p.project(lon, lat);
            let off = (got[0] - want[0]).abs().max((got[1] - want[1]).abs());
            assert!(off < 1e-3, "{p:?} {lon},{lat}: {got:?} and not {want:?}");
        };
        for p in Projection::ALL {
            near(p, 0.0, 0.0, [0.0, 0.0]);
        }
        near(Robinson, 180.0, 0.0, [2.6663, 0.0]);
        near(Robinson, 90.0, -45.0, [0.8487 * 0.8962 * 1.5708, -1.3523 * 0.5571]);
        near(Robinson, 0.0, 90.0, [0.0, 1.3523]);
        near(WinkelTripel, 180.0, 0.0, [2.5708, 0.0]);
        near(WinkelTripel, 0.0, 90.0, [0.0, 1.5708]);
        near(NaturalEarth, 180.0, 0.0, [2.7354, 0.0]);
        near(NaturalEarth, 0.0, 90.0, [0.0, 1.4224]);
        near(Mollweide, 180.0, 0.0, [2.8284, 0.0]);
        near(Mollweide, 180.0, 90.0, [0.0, 1.4142]);
        near(Mercator, 90.0, 60.0, [1.5708, 1.3170]);
        near(Mercator, 180.0, -90.0, [3.1416, -3.1416]);
        near(GallPeters, 180.0, 30.0, [2.2214, 0.7071]);
        near(Equirectangular, -90.0, 45.0, [-1.5708, 0.7854]);
    }

    #[test]
    fn nearest_inverts_every_projection() {
        for p in Projection::ALL {
            let [width, height] = p.extent();
            for lat in (-75..=75).step_by(15) {
                for lon in (-180..=180).step_by(15) {
                    let (lon, lat) = (f64::from(lon), f64::from(lat));
                    let at = p.project(lon, lat);
                    assert!(at[0].abs() <= width + 1e-6 && at[1].abs() <= height + 1e-6);
                    let (x, y) = p.nearest(at);
                    let off = (x - lon).abs().max((y - lat).abs());
                    assert!(off < 1e-2, "{p:?} {lon},{lat} -> {x},{y}");
                }
            }
        }
    }

    #[test]
    fn points_off_the_globe_have_a_nearest_one() {
        for p in Projection::ALL {
            let [x, y] = p.extent();
            let (lon, lat) = p.nearest([x * 1.1, -y * 1.1]);
            assert!(lon.abs() <= 180.0 && (-90.0..-80.0).contains(&lat), "{p:?} {lon},{lat}");
        }
    }

    #[test]
    fn names_are_read_back() {
        for p in Projection::ALL {
            assert_eq!(Projection::from_id(p.id()), p);
        }
        assert_eq!(Projection::from_id("flat"), Projection::EqualEarth);
    }
}
