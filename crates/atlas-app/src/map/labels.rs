//! Chooses which labels to show.

pub struct LabelCand {
    /// Left, top, right, bottom, in pixels.
    pub rect: [f32; 4],
    pub priority: u32,
}

/// Returns the labels to draw: the most important ones that fit without overlapping.
pub fn place_labels(cands: &[LabelCand], size: (f32, f32)) -> Vec<usize> {
    let mut order: Vec<usize> = (0..cands.len()).collect();
    order.sort_by_key(|i| std::cmp::Reverse(cands[*i].priority));
    let overlap =
        |a: &[f32; 4], b: &[f32; 4]| a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3];
    let view = [0.0, 0.0, size.0, size.1];
    let mut kept: Vec<usize> = Vec::new();
    for i in order {
        let rect = &cands[i].rect;
        if overlap(rect, &view) && kept.iter().all(|k| !overlap(rect, &cands[*k].rect)) {
            kept.push(i);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (f32, f32) = (100.0, 100.0);

    #[test]
    fn more_important_label_wins_an_overlap() {
        let cands = [
            LabelCand { rect: [10.0, 10.0, 50.0, 20.0], priority: 1 },
            LabelCand { rect: [40.0, 15.0, 80.0, 25.0], priority: 9 },
            LabelCand { rect: [10.0, 60.0, 50.0, 70.0], priority: 0 },
        ];
        let mut kept = place_labels(&cands, SIZE);
        kept.sort_unstable();
        assert_eq!(kept, [1, 2]);
    }

    #[test]
    fn labels_outside_the_view_are_dropped() {
        assert!(
            place_labels(&[LabelCand { rect: [120.0, 0.0, 150.0, 9.0], priority: 1 }], SIZE)
                .is_empty()
        );
    }
}
