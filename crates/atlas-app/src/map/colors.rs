//! The palette. Red only ever means conflict, and grey only ever means disputed.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb(pub f32, pub f32, pub f32);

impl Rgb {
    pub fn alpha(self, a: f32) -> gtk::gdk::RGBA {
        gtk::gdk::RGBA::new(self.0, self.1, self.2, a)
    }
}

fn hsl(h: f32, s: f32, l: f32) -> Rgb {
    let a = s * l.min(1.0 - l);
    let f = |n: f32| {
        let k = (n + h / 30.0).rem_euclid(12.0);
        l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    };
    Rgb(f(0.0), f(8.0), f(4.0))
}

/// Hue, saturation and lightness (light style, dark style) of each palette slot.
const FILLS: [(f32, f32, f32, f32); 6] = [
    (44.0, 0.46, 0.79, 0.40),
    (88.0, 0.30, 0.76, 0.36),
    (140.0, 0.24, 0.74, 0.33),
    (174.0, 0.26, 0.73, 0.35),
    (260.0, 0.28, 0.81, 0.43),
    (32.0, 0.36, 0.70, 0.33),
];

pub fn fill(slot: u8, dark: bool) -> Rgb {
    let (h, s, light, dim) = FILLS[slot as usize % FILLS.len()];
    if dark { hsl(h, s * 0.75, dim) } else { hsl(h, s, light) }
}

pub fn conflict(shade: u8, outdated: bool, dark: bool) -> Rgb {
    let light = [0.42, 0.30, 0.55, 0.69];
    let dim = [0.50, 0.36, 0.63, 0.76];
    let l = if dark { dim } else { light }[shade as usize % 4];
    let hue = if shade.is_multiple_of(2) { 2.0 } else { 352.0 };
    if outdated { hsl(hue, 0.42, l + if dark { 0.0 } else { 0.16 }) } else { hsl(hue, 0.76, l) }
}

pub fn disputed(dark: bool) -> Rgb {
    if dark { hsl(0.0, 0.0, 0.68) } else { hsl(0.0, 0.0, 0.42) }
}

pub fn ocean(dark: bool) -> Rgb {
    if dark { hsl(212.0, 0.32, 0.22) } else { hsl(208.0, 0.50, 0.88) }
}

pub fn border(dark: bool) -> Rgb {
    if dark { hsl(212.0, 0.20, 0.13) } else { hsl(215.0, 0.10, 1.0) }
}

pub fn text(dark: bool) -> Rgb {
    if dark { hsl(210.0, 0.15, 0.95) } else { hsl(215.0, 0.20, 0.18) }
}

/// Drawn behind text to keep it readable.
pub fn halo(dark: bool) -> Rgb {
    if dark { hsl(212.0, 0.24, 0.10) } else { hsl(0.0, 0.0, 1.0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hue_sat(c: Rgb) -> (f32, f32) {
        let (max, min) = (c.0.max(c.1).max(c.2), c.0.min(c.1).min(c.2));
        let (d, l) = (max - min, (max + min) / 2.0);
        if d == 0.0 {
            return (0.0, 0.0);
        }
        let h = if max == c.0 {
            (c.1 - c.2) / d
        } else if max == c.1 {
            (c.2 - c.0) / d + 2.0
        } else {
            (c.0 - c.1) / d + 4.0
        };
        ((h * 60.0).rem_euclid(360.0), d / (1.0 - (2.0 * l - 1.0).abs()))
    }

    fn lightness(c: Rgb) -> f32 {
        let lin = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        let y = 0.2126 * lin(c.0) + 0.7152 * lin(c.1) + 0.0722 * lin(c.2);
        if y > 0.008856 { 116.0 * y.cbrt() - 16.0 } else { 903.3 * y }
    }

    #[test]
    fn ordinary_countries_are_never_red_or_grey() {
        for dark in [false, true] {
            for slot in 0..6 {
                let (h, s) = hue_sat(fill(slot, dark));
                assert!((20.0..330.0).contains(&h), "slot {slot} hue {h}");
                assert!(s >= 0.12, "slot {slot} saturation {s}");
            }
        }
    }

    #[test]
    fn conflict_is_red_and_dispute_is_grey() {
        for dark in [false, true] {
            assert!(hue_sat(disputed(dark)).1 < 0.05);
            for (shade, old) in (0..4).flat_map(|s| [(s, false), (s, true)]) {
                let (h, _) = hue_sat(conflict(shade, old, dark));
                assert!(!(15.0..345.0).contains(&h), "shade {shade} hue {h}");
            }
        }
    }

    #[test]
    fn reds_can_be_told_apart() {
        for dark in [false, true] {
            for (a, b) in [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)] {
                let l = |s| lightness(conflict(s, false, dark));
                assert!((l(a) - l(b)).abs() >= 8.0, "{a} and {b}, dark {dark}");
            }
        }
    }

    #[test]
    fn outdated_is_fainter() {
        let sat = |old| hue_sat(conflict(1, old, false)).1;
        assert!(sat(true) < sat(false) * 0.7);
        // Less saturated red at the same lightness would look brown on a light map.
        let light = |old| lightness(conflict(0, old, false));
        assert!(light(true) > light(false) + 12.0);
    }
}
