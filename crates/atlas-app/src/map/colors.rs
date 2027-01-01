//! The palette. Red only ever means conflict, and grey only ever means disputed. A game, which shows
//! neither, uses red for a mistake and grey for what is already found.
//! Everything else follows the desktop theme.

use adw::prelude::*;
use atlas_core::game::Mark;
use atlas_core::progress::{Level, Step};
use gtk::gdk::RGBA;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb(pub f32, pub f32, pub f32);

impl Rgb {
    pub fn alpha(self, a: f32) -> RGBA {
        RGBA::new(self.0, self.1, self.2, a)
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

/// The desktop theme's colours, which everything but the reds and the grey is made from.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub dark: bool,
    /// Outlines whatever is selected.
    pub accent: Rgb,
    pub ocean: Rgb,
    /// Also drawn behind text to keep it readable.
    pub border: Rgb,
    pub text: Rgb,
    /// Rivers and the names of waters.
    pub river: Rgb,
    pub fills: [Rgb; 6],
}

/// Degrees from the middle hue, and lightness (light style, dark style), of each palette slot.
const FILLS: [(f32, f32, f32); 6] = [
    (-45.0, 0.80, 0.34),
    (-27.0, 0.91, 0.45),
    (-9.0, 0.75, 0.39),
    (9.0, 0.87, 0.49),
    (27.0, 0.79, 0.36),
    (45.0, 0.90, 0.46),
];

/// Middle hues that keep the whole palette clear of red.
const MIDDLE: (f32, f32) = (115.0, 285.0);

impl Theme {
    pub fn of(widget: &impl IsA<gtk::Widget>) -> Self {
        let dark = adw::StyleManager::default().is_dark();
        let accent = adw::StyleManager::default().accent_color_rgba();
        // GTK has no other way to read a colour that a theme's style sheet sets.
        #[allow(deprecated)]
        let named = |name| widget.style_context().lookup_color(name);
        let grey = |v| RGBA::new(v, v, v, 1.0);
        let accent_bg = named("accent_bg_color").unwrap_or(accent);
        // libadwaita makes `accent_color` from the background with `oklab()`, which this lookup cannot
        // work out. It gives black then, which is no accent.
        let outline = named("accent_color")
            .filter(|c| [c.red(), c.green(), c.blue()] != [0.0; 3])
            .unwrap_or_else(|| adw::rgba_to_standalone(&accent_bg, dark));
        Self::new(
            accent_bg,
            outline,
            named("window_bg_color").unwrap_or(grey(if dark { 0.13 } else { 0.98 })),
            named("window_fg_color").unwrap_or(grey(if dark { 1.0 } else { 0.2 })),
        )
    }

    /// The colours of places. Without borders all land has the same one.
    pub fn land(&self, borders: bool) -> [Rgb; 6] {
        if borders { self.fills } else { [self.fills[2]; 6] }
    }

    /// Where land of a colour meets the sea. It has to show islands that are little more than their coast.
    pub fn coast(&self, land: Rgb) -> Rgb {
        let (_, chroma, hue) = to_oklch(land);
        oklch(if self.dark { 0.76 } else { 0.52 }, chroma * 1.2, hue)
    }

    /// The same for places that take no part in a game, which should not draw the eye.
    pub fn faint_coast(&self, land: Rgb) -> Rgb {
        mix(land, self.coast(land), 0.4)
    }

    /// The sea around a small country.
    pub fn band(&self, land: Rgb) -> Rgb {
        mix(self.ocean, self.coast(land), 0.4)
    }

    /// Land without a state on the map of an earlier year.
    pub fn empty_land(&self) -> Rgb {
        oklch(if self.dark { 0.32 } else { 0.85 }, 0.0, 0.0)
    }

    /// The colour of a lake in a game, where countries may be nearly as pale as the sea.
    pub fn game_lake(&self) -> Rgb {
        mix(self.ocean, self.river, 0.65)
    }

    /// The colour of something in a game, unless it keeps its own.
    pub fn mark(&self, mark: Mark) -> Option<Rgb> {
        match mark {
            Mark::Open | Mark::Answer => None,
            Mark::Found => Some(oklch(if self.dark { 0.6 } else { 0.62 }, 0.0, 0.0)),
            Mark::Outside => Some(mix(self.ocean, self.fills[0], 0.25)),
            Mark::Wrong => Some(conflict(0, false, self.dark)),
            Mark::Right => {
                // The accent may be as pale as the map, grey, or the red of a mistake.
                let (_, chroma, hue) = to_oklch(self.accent);
                let hue = if chroma < 0.02 { 255.0 } else { clear_of_red(hue) };
                Some(oklch(if self.dark { 0.75 } else { 0.55 }, 0.14, hue))
            }
        }
    }

    /// The colour of a country by how well the player knows it: from yellow to green, with a shade for every
    /// score. Red would mean a mistake or a conflict, and blue would look like water.
    pub fn level(&self, level: Level) -> Rgb {
        if level == Level::NotAsked {
            return self.empty_land();
        }
        // Lightness, strength and hue of the first and the last score of the step.
        let (first, last) = match (level.step(), self.dark) {
            (Step::NotAsked | Step::Practise, false) => ((0.90, 0.11, 100.0), (0.85, 0.14, 115.0)),
            (Step::NotAsked | Step::Practise, true) => ((0.38, 0.075, 98.0), (0.405, 0.08, 113.0)),
            (Step::Learning, false) => ((0.79, 0.12, 135.0), (0.69, 0.14, 147.0)),
            (Step::Learning, true) => ((0.45, 0.09, 137.0), (0.505, 0.105, 147.0)),
            (Step::Known, false) => return oklch(0.59, 0.15, 150.0),
            (Step::Known, true) => return oklch(0.575, 0.16, 150.0),
        };
        let scores = level.step().levels();
        let place = scores.iter().position(|l| *l == level).unwrap_or(0);
        let t = place as f32 / (scores.len() - 1) as f32;
        let between = |a: f32, b: f32| a + (b - a) * t;
        oklch(between(first.0, last.0), between(first.1, last.1), between(first.2, last.2))
    }

    /// The same for a place that may have no question. It looks as if it was never asked.
    pub fn progress(&self, level: Option<Level>) -> Rgb {
        self.level(level.unwrap_or(Level::NotAsked))
    }

    /// The same for a natural place, which may be blue.
    pub fn feature_mark(&self, mark: Mark) -> Option<Rgb> {
        match mark {
            Mark::Right => Some(oklch(if self.dark { 0.80 } else { 0.62 }, 0.17, 145.0)),
            _ => self.mark(mark),
        }
    }

    fn new(accent_bg: RGBA, accent: RGBA, background: RGBA, foreground: RGBA) -> Self {
        let back = Rgb(background.red(), background.green(), background.blue());
        // Adwaita's text is see-through.
        let over = |c: RGBA| {
            let mix = |top: f32, under: f32| under + (top - under) * c.alpha();
            Rgb(mix(c.red(), back.0), mix(c.green(), back.1), mix(c.blue(), back.2))
        };
        let (light, _, _) = to_oklch(back);
        let dark = light < 0.5;
        let (_, chroma, hue) = to_oklch(over(accent_bg));
        // A grey accent has no hue of its own.
        let hue = if chroma < 0.02 { 255.0 } else { hue };
        let middle = clear_of_red(hue);
        let strength = (chroma * 0.6).clamp(0.05, 0.085);
        let tint = |l| oklch(l, chroma.min(0.025), hue);
        Self {
            dark,
            accent: over(accent),
            ocean: tint(if dark { light.clamp(0.18, 0.27) } else { light.clamp(0.95, 0.97) }),
            border: if dark { tint((light - 0.09).clamp(0.10, 0.18)) } else { Rgb(1.0, 1.0, 1.0) },
            text: over(foreground),
            river: if dark { oklch(0.76, 0.10, 245.0) } else { oklch(0.50, 0.13, 255.0) },
            fills: FILLS.map(|(turn, day, night)| {
                oklch(if dark { night } else { day }, strength, middle + turn)
            }),
        }
    }
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    Rgb(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t)
}

/// The nearest middle hue, going around the circle.
fn clear_of_red(hue: f32) -> f32 {
    let (low, high) = MIDDLE;
    let away = |from: f32| {
        let d = (hue - from).rem_euclid(360.0);
        d.min(360.0 - d)
    };
    if (low..=high).contains(&hue) {
        hue
    } else if away(low) < away(high) {
        low
    } else {
        high
    }
}

/// Lightness, strength and hue as the eye sees them (Oklab, by Björn Ottosson).
fn to_oklch(c: Rgb) -> (f32, f32, f32) {
    let lin = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    let (r, g, b) = (lin(c.0), lin(c.1), lin(c.2));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    let a = 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s;
    let b = 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s;
    let light = 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s;
    (light, a.hypot(b), b.atan2(a).to_degrees().rem_euclid(360.0))
}

/// Weakens colours that a screen cannot show, which keeps their hue and lightness.
fn oklch(light: f32, chroma: f32, hue: f32) -> Rgb {
    let (sin, cos) = hue.to_radians().sin_cos();
    let at = |chroma: f32| {
        let (a, b) = (chroma * cos, chroma * sin);
        let l = (light + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
        let m = (light - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
        let s = (light - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
        [
            4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
            -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
            -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
        ]
    };
    let shown = (0..=20)
        .map(|step| at(chroma * (1.0 - step as f32 / 20.0)))
        .find(|c| c.iter().all(|v| (-0.001..=1.001).contains(v)))
        .unwrap_or([light.powi(3); 3]);
    let [r, g, b] = shown.map(|v| {
        let v = v.clamp(0.0, 1.0);
        if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
    });
    Rgb(r, g, b)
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

    /// Every hue as a strong, a pastel and a dull accent, then greys, on light and dark windows.
    fn themes() -> Vec<(String, Theme)> {
        let rgba = |c: Rgb| c.alpha(1.0);
        let mut accents: Vec<Rgb> = (0..72)
            .flat_map(|i| {
                [(0.8, 0.5), (1.0, 0.83), (0.3, 0.4)].map(|(s, l)| hsl(i as f32 * 5.0, s, l))
            })
            .collect();
        accents.extend([0.0, 0.5, 1.0].map(|v| Rgb(v, v, v)));
        let windows = [
            (Rgb(0.98, 0.98, 0.984), RGBA::new(0.0, 0.0, 0.024, 0.8)),
            (Rgb(0.133, 0.133, 0.149), RGBA::new(1.0, 1.0, 1.0, 1.0)),
            // Matugen's own surfaces.
            (Rgb(0.976, 0.976, 1.0), RGBA::new(0.09, 0.11, 0.145, 1.0)),
            (Rgb(0.059, 0.075, 0.11), RGBA::new(0.875, 0.886, 0.937, 1.0)),
        ];
        let themed = |a: &Rgb| {
            let a = *a;
            windows
                .map(|(b, f)| (format!("{a:?} on {b:?}"), Theme::new(rgba(a), rgba(a), rgba(b), f)))
        };
        accents.iter().flat_map(themed).collect()
    }

    fn distance(a: Rgb, b: Rgb) -> f32 {
        let lab = |c| {
            let (l, c, h) = to_oklch(c);
            (l, c * h.to_radians().cos(), c * h.to_radians().sin())
        };
        let (a, b) = (lab(a), lab(b));
        (a.0 - b.0).hypot(a.1 - b.1).hypot(a.2 - b.2)
    }

    fn close(a: Rgb, b: RGBA) -> bool {
        [a.0 - b.red(), a.1 - b.green(), a.2 - b.blue()].iter().all(|d| d.abs() < 0.002)
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn outlines_have_the_accent_colour() {
        adw::init().unwrap();
        let widget = gtk::Label::new(None);
        let style = adw::StyleManager::default();
        for (scheme, dark) in
            [(adw::ColorScheme::ForceLight, false), (adw::ColorScheme::ForceDark, true)]
        {
            style.set_color_scheme(scheme);
            let accent = Theme::of(&widget).accent;
            let wanted = adw::rgba_to_standalone(&style.accent_color_rgba(), dark);
            eprintln!("dark {dark}: outline {accent:?}, wanted {wanted}");
            assert_ne!(accent, Rgb(0.0, 0.0, 0.0), "dark {dark}");
            assert!(close(accent, wanted), "dark {dark}: {accent:?} is not {wanted}");
        }
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn outlines_follow_the_colours_of_a_theme() {
        adw::init().unwrap();
        let display = gtk::gdk::Display::default().unwrap();
        let (green, orange) = (RGBA::new(0.0, 0.6, 0.2, 1.0), RGBA::new(1.0, 0.4, 0.0, 1.0));
        for (style, wanted) in [
            (
                format!("@define-color accent_bg_color {green};"),
                adw::rgba_to_standalone(&green, adw::StyleManager::default().is_dark()),
            ),
            (format!("@define-color accent_color {orange};"), orange),
        ] {
            let css = gtk::CssProvider::new();
            css.load_from_string(&style);
            let priority = gtk::STYLE_PROVIDER_PRIORITY_USER;
            gtk::style_context_add_provider_for_display(&display, &css, priority);
            let accent = Theme::of(&gtk::Label::new(None)).accent;
            gtk::style_context_remove_provider_for_display(&display, &css);
            assert!(close(accent, wanted), "{style} gives {accent:?}, not {wanted}");
        }
    }

    #[test]
    fn colours_survive_conversion() {
        for c in [Rgb(0.2, 0.52, 0.89), Rgb(0.67, 0.78, 1.0), Rgb(0.5, 0.5, 0.5)] {
            let (l, s, h) = to_oklch(c);
            assert!(distance(oklch(l, s, h), c) < 0.002, "{c:?}");
        }
    }

    #[test]
    fn ordinary_countries_are_never_red_or_grey() {
        for (name, theme) in themes() {
            for fill in theme.fills {
                let (h, s) = hue_sat(fill);
                assert!((30.0..325.0).contains(&h), "{name}: hue {h}");
                assert!(s >= 0.12, "{name}: saturation {s}");
            }
        }
    }

    #[test]
    fn countries_and_sea_can_be_told_apart() {
        for (name, theme) in themes() {
            for (i, &a) in theme.fills.iter().enumerate() {
                for &b in theme.fills[i + 1..].iter().chain([&theme.ocean]) {
                    let d = distance(a, b);
                    assert!(d >= 0.04, "{name}: {a:?} and {b:?}, {d}");
                }
            }
        }
    }

    #[test]
    fn land_without_borders_has_one_colour() {
        for (name, theme) in themes() {
            assert_eq!(theme.land(true), theme.fills, "{name}");
            let land = theme.land(false);
            assert!(land.iter().all(|c| *c == land[0]), "{name}");
        }
    }

    #[test]
    fn empty_land_differs_from_sea_and_fills() {
        for (name, theme) in themes() {
            let empty = theme.empty_land();
            assert!(to_oklch(empty).1 < 0.02, "{name}: neutral");
            for other in theme.fills.iter().chain([&theme.ocean]) {
                let d = distance(empty, *other);
                assert!(d >= 0.04, "{name}: {d} from {other:?}");
            }
        }
    }

    #[test]
    fn small_islands_stand_out_from_the_sea() {
        let bright = |c| ((lightness(c) + 16.0) / 116.0).powi(3) + 0.05;
        let contrast = |a, b| {
            let (a, b): (f32, f32) = (bright(a), bright(b));
            a.max(b) / a.min(b)
        };
        for (name, theme) in themes() {
            for land in theme.fills.into_iter().chain([theme.empty_land()]) {
                let coast = contrast(theme.coast(land), theme.ocean);
                assert!(coast >= 3.0, "{name}: {coast} for the coast of {land:?}");
                let band = theme.band(land);
                for other in [theme.ocean, theme.coast(land)] {
                    let d = distance(band, other);
                    assert!(d >= 0.08, "{name}: {d} between a band and {other:?}");
                }
            }
        }
    }

    #[test]
    fn rivers_stand_out_from_every_country() {
        for (name, t) in themes() {
            for fill in t.fills.iter().chain([&t.ocean]) {
                assert!(distance(t.river, *fill) > 0.12, "{name}: {fill:?}");
            }
        }
    }

    #[test]
    fn labels_are_readable() {
        let bright = |c| ((lightness(c) + 16.0) / 116.0).powi(3) + 0.05;
        for (name, theme) in themes() {
            for ground in theme.fills.into_iter().chain([theme.ocean]) {
                let (a, b) = (bright(theme.text), bright(ground));
                let contrast = a.max(b) / a.min(b);
                assert!(contrast >= 4.5, "{name}: {contrast} on {ground:?}");
            }
        }
    }

    #[test]
    fn countries_follow_the_accent() {
        let (window, text) = (Rgb(0.13, 0.13, 0.15).alpha(1.0), Rgb(1.0, 1.0, 1.0).alpha(1.0));
        for hue in [130.0, 200.0, 260.0] {
            let accent = oklch(0.7, 0.1, hue).alpha(1.0);
            for fill in Theme::new(accent, accent, window, text).fills {
                let away = (to_oklch(fill).2 - hue).abs();
                assert!(away < 50.0, "accent {hue}, {away} away");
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

    #[test]
    fn found_places_are_grey_and_stand_out() {
        for (name, theme) in themes() {
            let [found, outside] = [Mark::Found, Mark::Outside].map(|m| theme.mark(m).unwrap());
            assert!(hue_sat(found).1 < 0.02, "{name}: {found:?}");
            let apart = (lightness(found) - lightness(outside)).abs();
            assert!(apart >= 15.0, "{name}: {apart} from places outside");
            let right = theme.mark(Mark::Right).unwrap();
            assert!(distance(right, found) >= 0.04, "{name}: {right:?} is grey");
            let wrong = theme.mark(Mark::Wrong).unwrap();
            assert!(distance(right, wrong) >= 0.1, "{name}: {right:?} is like a mistake");
            for fill in theme.fills {
                for mark in [found, right] {
                    let d = distance(mark, fill);
                    assert!(d >= 0.04, "{name}: {d} between {mark:?} and {fill:?}");
                }
            }
            assert_eq!([Mark::Open, Mark::Answer].map(|m| theme.mark(m)), [None, None]);
        }
    }

    #[test]
    fn waters_in_a_game_stand_out_and_change_when_found() {
        for (name, theme) in themes() {
            let marks = [Mark::Found, Mark::Right, Mark::Wrong];
            let marks = marks.map(|m| theme.feature_mark(m).unwrap());
            assert!(distance(marks[1], marks[2]) >= 0.1, "{name}: right is like a mistake");
            let outside = theme.mark(Mark::Outside).unwrap();
            let lake = theme.game_lake();
            for ground in theme.fills.into_iter().chain([outside, theme.ocean]) {
                let d = distance(lake, ground);
                assert!(d >= 0.06, "{name}: {d} between a lake and {ground:?}");
            }
            for water in [lake, theme.river, theme.ocean] {
                for mark in marks {
                    let d = distance(water, mark);
                    assert!(d >= 0.04, "{name}: {d} between {water:?} and {mark:?}");
                }
            }
        }
    }

    #[test]
    fn levels_can_be_told_apart() {
        let bright = |c| ((lightness(c) + 16.0) / 116.0).powi(3) + 0.05;
        let levels: Vec<Level> = Step::ALL.into_iter().flat_map(Step::levels).collect();
        for (name, theme) in themes() {
            let empty = theme.level(Level::NotAsked);
            let shades: Vec<(Level, Rgb)> =
                levels[1..].iter().map(|level| (*level, theme.level(*level))).collect();
            assert!(distance(empty, theme.ocean) >= 0.06, "{name}: like the sea");
            for (level, color) in &shades {
                for other in [empty, theme.ocean] {
                    let d = distance(*color, other);
                    assert!(d >= 0.06, "{name}: {d} between {level:?} and {other:?}");
                }
                for (shade, old) in (0..4).flat_map(|s| [(s, false), (s, true)]) {
                    let d = distance(*color, conflict(shade, old, theme.dark));
                    assert!(d >= 0.1, "{name}: {level:?} is like a conflict");
                }
                let hue = to_oklch(*color).2;
                assert!((90.0..170.0).contains(&hue), "{name}: hue {hue} of {level:?}");
            }
            for (level, color) in levels.iter().map(|level| (level, theme.level(*level))) {
                let (text, ground) = (bright(theme.text), bright(color));
                let contrast = text.max(ground) / text.min(ground);
                assert!(contrast >= 3.0, "{name}: {contrast} on {level:?}");
            }
            for pair in shades.windows(2) {
                let [(low, a), (high, b)] = [pair[0], pair[1]];
                let limit = match (low.step() == high.step(), high.step()) {
                    (true, _) => 0.01,
                    (false, Step::Known) => 0.08,
                    (false, _) => 0.045,
                };
                let d = distance(a, b);
                assert!(d >= limit, "{name}: {d} between {low:?} and {high:?}");
                let grows = to_oklch(b).0 - to_oklch(a).0;
                assert!((grows > 0.0) == theme.dark, "{name}: {grows} from {low:?} to {high:?}");
            }
            assert!(to_oklch(empty).1 < 0.02, "{name}: no hue");
        }
    }
}
