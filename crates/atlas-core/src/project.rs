//! Equal Earth projection (Šavrič, Patterson and Jenny, 2018) on a unit sphere.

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

#[cfg(test)]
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
}
