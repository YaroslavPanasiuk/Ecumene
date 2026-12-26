//! Tells clicks from drags.

/// The pointer or a finger, from press to release. Offsets are from where it began.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Press {
    done: (f64, f64),
    moved: bool,
}

impl Press {
    /// `fresh` is false when a gesture goes on after another one, as when one finger of two is lifted.
    pub fn begin(fresh: bool) -> Self {
        Self { moved: !fresh, ..Self::default() }
    }

    /// How far to move the map, once the pointer has clearly moved.
    pub fn move_to(&mut self, to: (f64, f64)) -> Option<(f64, f64)> {
        if !self.moved && is_near(to) {
            return None;
        }
        self.moved = true;
        let from = std::mem::replace(&mut self.done, to);
        Some((to.0 - from.0, to.1 - from.1))
    }

    /// `released` is false when the gesture ended for another reason, such as a second finger.
    pub fn is_click(&self, end: (f64, f64), released: bool) -> bool {
        released && !self.moved && is_near(end)
    }
}

/// Tells the later clicks of a double-click, which must not count as guesses in a game. This goes by the
/// window, as the map may move under a pointer that stays still.
#[derive(Clone, Copy, Debug, Default)]
pub struct Clicks {
    last: Option<((f32, f32), i64)>,
}

impl Clicks {
    /// Whether a click belongs to the one before. Times are in milliseconds.
    pub fn is_repeat(&mut self, at: (f32, f32), now: i64, within: i64) -> bool {
        /// Fingers are less exact than mice.
        const SPREAD: f32 = 16.0;
        self.last.replace((at, now)).is_some_and(|(before, then)| {
            now - then <= within && (at.0 - before.0).hypot(at.1 - before.1) <= SPREAD
        })
    }
}

fn is_near(offset: (f64, f64)) -> bool {
    offset.0.hypot(offset.1) < 6.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_still_press_is_a_click() {
        let mut p = Press::begin(true);
        assert_eq!(p.move_to((3.0, -4.0)), None);
        assert!(p.is_click((3.0, -4.0), true));
        assert!(!p.is_click((9.0, 0.0), true));
    }

    #[test]
    fn a_drag_is_never_a_click_even_back_at_its_start() {
        let mut p = Press::begin(true);
        assert_eq!(p.move_to((30.0, 0.0)), Some((30.0, 0.0)));
        assert_eq!(p.move_to((32.0, 1.0)), Some((2.0, 1.0)));
        assert_eq!(p.move_to((0.0, 0.0)), Some((-32.0, -1.0)));
        assert!(!p.is_click((0.0, 0.0), true));
        assert_eq!(p.move_to((1.0, 0.0)), Some((1.0, 0.0)), "still dragging");
    }

    #[test]
    fn a_pinch_is_not_a_click() {
        assert!(!Press::begin(true).is_click((0.0, 0.0), false), "a second finger lands");
        assert!(!Press::begin(false).is_click((0.0, 0.0), true), "one of two fingers is lifted");
    }

    #[test]
    fn the_rest_of_a_double_click_is_a_repeat() {
        let mut c = Clicks::default();
        assert!(!c.is_repeat((655.0, 541.0), 1000, 400));
        assert!(c.is_repeat((657.0, 540.0), 1120, 400));
        assert!(c.is_repeat((655.0, 541.0), 1500, 400), "a third click soon after the second");
        assert!(!c.is_repeat((655.0, 541.0), 1901, 400), "too late");
        assert!(!c.is_repeat((700.0, 541.0), 1950, 400), "elsewhere");
    }
}
