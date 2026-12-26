//! Chooses which labels to show.

pub struct LabelCand {
    /// Where it may go, the best first.
    pub places: Vec<Rect>,
    pub priority: u32,
}

impl LabelCand {
    pub fn new(place: Rect, priority: u32) -> Self {
        Self { places: vec![place], priority }
    }
}

/// Returns the labels to draw and where: the most important ones that fit without overlapping.
pub fn place_labels(cands: &[LabelCand], size: (f32, f32)) -> Vec<(usize, Rect)> {
    let mut order: Vec<usize> = (0..cands.len()).collect();
    order.sort_by_key(|i| std::cmp::Reverse(cands[*i].priority));
    let view = [0.0, 0.0, size.0, size.1];
    let mut kept: Vec<(usize, Rect)> = Vec::new();
    for i in order {
        let fits = |rect: &&Rect| {
            overlap(rect, &view) && kept.iter().all(|(_, other)| !overlap(rect, other))
        };
        if let Some(rect) = cands[i].places.iter().find(fits).copied() {
            kept.push((i, rect));
        }
    }
    kept
}

/// Left, top, right, bottom, in pixels.
pub type Rect = [f32; 4];

pub fn overlap(a: &Rect, b: &Rect) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// Moves a country's name up or down, whichever is nearer, so that it does not cover the star.
pub fn clear_of(name: Rect, star: Rect) -> Rect {
    if !overlap(&name, &star) {
        return name;
    }
    let (up, down) = (star[1] - name[3], star[3] - name[1]);
    let by = if -up < down { up } else { down };
    [name[0], name[1] + by, name[2], name[3] + by]
}

/// Finds room for a capital's name next to its star, away from the country's name.
pub fn beside(
    star: Rect,
    (w, h): (f32, f32),
    taken: Option<Rect>,
    size: (f32, f32),
) -> Option<Rect> {
    let (x, y) = ((star[0] + star[2]) / 2.0, (star[1] + star[3]) / 2.0);
    let corners = [
        (star[2], y - h / 2.0),
        (star[0] - w, y - h / 2.0),
        (x - w / 2.0, star[1] - h),
        (x - w / 2.0, star[3]),
    ];
    let rects = corners.map(|(left, top)| [left, top, left + w, top + h]);
    rects.into_iter().find(|r| {
        let inside = r[0] >= 0.0 && r[1] >= 0.0 && r[2] <= size.0 && r[3] <= size.1;
        inside && !taken.is_some_and(|t| overlap(r, &t))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (f32, f32) = (100.0, 100.0);

    #[test]
    fn more_important_label_wins_an_overlap() {
        let cands = [
            LabelCand::new([10.0, 10.0, 50.0, 20.0], 1),
            LabelCand::new([40.0, 15.0, 80.0, 25.0], 9),
            LabelCand::new([10.0, 60.0, 50.0, 70.0], 0),
        ];
        let mut kept: Vec<usize> = place_labels(&cands, SIZE).iter().map(|(i, _)| *i).collect();
        kept.sort_unstable();
        assert_eq!(kept, [1, 2]);
    }

    #[test]
    fn a_label_takes_its_second_place_if_the_first_is_taken() {
        let first = LabelCand::new([10.0, 10.0, 50.0, 20.0], 9);
        let places = [[40.0, 10.0, 80.0, 20.0], [40.0, 30.0, 80.0, 40.0]];
        let second = LabelCand { places: places.to_vec(), priority: 1 };
        let kept = place_labels(&[first, second], SIZE);
        assert_eq!(kept, [(0, [10.0, 10.0, 50.0, 20.0]), (1, places[1])]);
    }

    const STAR: Rect = [45.0, 45.0, 55.0, 55.0];

    #[test]
    fn a_name_moves_off_the_star_the_short_way() {
        assert_eq!(clear_of([20.0, 40.0, 80.0, 52.0], STAR), [20.0, 33.0, 80.0, 45.0]);
        assert_eq!(clear_of([20.0, 48.0, 80.0, 60.0], STAR), [20.0, 55.0, 80.0, 67.0]);
        let clear = [20.0, 60.0, 80.0, 72.0];
        assert_eq!(clear_of(clear, STAR), clear);
    }

    #[test]
    fn a_capital_is_named_where_there_is_room() {
        let at = |star, taken| beside(star, (30.0, 10.0), taken, SIZE);
        let right = [55.0, 45.0, 85.0, 55.0];
        let left = [15.0, 45.0, 45.0, 55.0];
        assert_eq!(at(STAR, None), Some(right));
        assert_eq!(at(STAR, Some([60.0, 40.0, 90.0, 50.0])), Some(left));
        let wide = |top, bottom| Some([0.0, top, 100.0, bottom]);
        assert_eq!(at(STAR, wide(46.0, 54.0)), Some([35.0, 35.0, 65.0, 45.0]));
        assert_eq!(at(STAR, wide(40.0, 54.0)), Some([35.0, 55.0, 65.0, 65.0]));
        assert_eq!(at(STAR, wide(0.0, 100.0)), None);
        // At the right edge of the window.
        assert_eq!(at([85.0, 45.0, 95.0, 55.0], None), Some([55.0, 45.0, 85.0, 55.0]));
        assert_eq!(at([145.0, 45.0, 155.0, 55.0], None), None, "out of view");
    }

    #[test]
    fn labels_outside_the_view_are_dropped() {
        assert!(place_labels(&[LabelCand::new([120.0, 0.0, 150.0, 9.0], 1)], SIZE).is_empty());
    }
}
