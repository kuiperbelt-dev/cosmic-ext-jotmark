//! Compute the damage between frames.
use crate::core::{Point, Rectangle};

use std::cell::Cell;

thread_local! {
    /// The scale of the window that is being painted. [`group`] is called by the software renderer with the size of the
    /// window alone, which it asks its [`Viewport`](crate::Viewport) for right before.
    static SCALE: Cell<f32> = const { Cell::new(1.0) };
}

/// Regions are grouped for a window of this scale from now on, in this thread.
pub(crate) fn set_scale(scale: f64) {
    SCALE.set(scale as f32);
}

/// Diffs the damage regions given some previous and current primitives.
pub fn diff<T>(
    previous: &[T],
    current: &[T],
    bounds: impl Fn(&T) -> Vec<Rectangle>,
    diff: impl Fn(&T, &T) -> Vec<Rectangle>,
) -> Vec<Rectangle> {
    let damage = previous.iter().zip(current).flat_map(|(a, b)| diff(a, b));

    if previous.len() == current.len() {
        damage.collect()
    } else {
        let (smaller, bigger) = if previous.len() < current.len() {
            (previous, current)
        } else {
            (current, previous)
        };

        // Extend damage by the added/removed primitives
        damage
            .chain(bigger[smaller.len()..].iter().flat_map(bounds))
            .collect()
    }
}

/// Computes the damage regions given some previous and current primitives.
pub fn list<T>(
    previous: &[T],
    current: &[T],
    bounds: impl Fn(&T) -> Vec<Rectangle>,
    are_equal: impl Fn(&T, &T) -> bool,
) -> Vec<Rectangle> {
    diff(previous, current, &bounds, |a, b| {
        if are_equal(a, b) {
            vec![]
        } else {
            bounds(a).into_iter().chain(bounds(b)).collect()
        }
    })
}

/// Groups the given damage regions that are close together inside the given
/// bounds, for the scale of the [`Viewport`](crate::Viewport) whose logical size was asked for last.
pub fn group(damage: Vec<Rectangle>, bounds: Rectangle) -> Vec<Rectangle> {
    group_at(damage, bounds, SCALE.get())
}

fn group_at(
    mut damage: Vec<Rectangle>,
    bounds: Rectangle,
    scale: f32,
) -> Vec<Rectangle> {
    const AREA_THRESHOLD: f32 = 20_000.0;

    damage.sort_by(|a, b| {
        a.center()
            .distance_slow(Point::ORIGIN)
            .total_cmp(&b.center().distance_slow(Point::ORIGIN))
    });

    let mut output = Vec::new();
    let mut scaled = damage
        .into_iter()
        .filter_map(|region| region.intersection(&bounds))
        .filter(|region| region.width >= 1.0 && region.height >= 1.0)
        .filter_map(|region| on_whole_pixels(region, scale).intersection(&bounds));

    if let Some(mut current) = scaled.next() {
        for region in scaled {
            let union = current.union(&region);

            if union.area() - current.area() - region.area() <= AREA_THRESHOLD {
                current = union;
            } else {
                output.push(current);
                current = region;
            }
        }

        output.push(current);
    }

    merge_close(&mut output, AREA_THRESHOLD);

    output
}

/// A region that begins and ends between two pixels of the screen. The software renderer clears only pixels whose center
/// is in the region, and paints what lies within it without a clip: the soft edge of a shape there would come on top of
/// the one of the last frame. The room at the left is for ink that stands out in front of a row of text, also where only
/// the color behind the row has changed.
fn on_whole_pixels(region: Rectangle, scale: f32) -> Rectangle {
    // One pixel of it is in the region already.
    const LEFT: f32 = crate::text::INK - 1.0;
    let down = |v: f32| (v * scale).floor() / scale;
    let up = |v: f32| (v * scale).ceil() / scale;
    let (x, y) = (down(region.x - LEFT), down(region.y));
    Rectangle {
        x,
        y,
        width: up(region.x + region.width) - x,
        height: up(region.y + region.height) - y,
    }
}

/// Merges any two regions whose union adds no more than `threshold` of uncovered area, until no such pair is left.
/// The pass above only looks at neighbors in distance order, so rows of a long list stay separate regions.
fn merge_close(regions: &mut Vec<Rectangle>, threshold: f32) {
    'again: loop {
        for i in 0..regions.len() {
            for j in i + 1..regions.len() {
                let union = regions[i].union(&regions[j]);

                if union.area() - regions[i].area() - regions[j].area() <= threshold {
                    regions[i] = union;
                    let _ = regions.swap_remove(j);
                    continue 'again;
                }
            }
        }

        break;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
        Rectangle {
            x,
            y,
            width,
            height,
        }
    }

    const SCREEN: Rectangle = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 4000.0,
        height: 4000.0,
    };

    /// The distance-order pass sees these as P, Q, R and leaves them apart, though P and R nearly touch.
    #[test]
    fn regions_that_nearly_touch_are_merged_even_when_another_sits_between_them_in_distance_order() {
        let p = rect(0.0, 0.0, 400.0, 50.0);
        let q = rect(0.0, 205.0, 10.0, 10.0);
        let r = rect(0.0, 60.0, 400.0, 50.0);
        let mut got = group(vec![p, q, r], SCREEN);
        got.sort_by(|a, b| a.y.total_cmp(&b.y));
        let whole = vec![
            rect(0.0, 0.0, 400.0, 110.0),
            rect(0.0, 205.0, 10.0, 10.0),
        ];
        assert_eq!(got, whole);
    }

    #[test]
    fn far_apart_regions_stay_separate() {
        let a = rect(0.0, 0.0, 100.0, 100.0);
        let b = rect(3000.0, 3000.0, 100.0, 100.0);
        assert_eq!(group(vec![a, b], SCREEN).len(), 2);
    }

    #[test]
    fn regions_outside_the_bounds_or_empty_are_dropped() {
        let inside = rect(10.0, 10.0, 20.0, 20.0);
        let out = rect(5000.0, 5000.0, 20.0, 20.0);
        let empty = rect(50.0, 50.0, 0.5, 30.0);
        let got = group(vec![inside, out, empty], SCREEN);
        assert_eq!(got, vec![rect(5.0, 10.0, 25.0, 20.0)]);
    }

    #[test]
    fn regions_end_on_whole_pixels_and_within_the_bounds() {
        let part = rect(8.5, 40.2, 101.8, 21.0);
        assert_eq!(group(vec![part], SCREEN), vec![rect(3.0, 40.0, 108.0, 22.0)]);
        let bounds = rect(0.0, 0.0, 110.0, 61.0);
        assert_eq!(group(vec![part], bounds), vec![rect(3.0, 40.0, 107.0, 21.0)]);
    }

    #[test]
    fn regions_end_on_the_pixels_of_a_screen_with_a_scale() {
        // In pixels: from 10 to 130 with 6.25 for ink before it, and from 50.25 to 76.5.
        let part = rect(8.0, 40.2, 96.0, 21.0);
        let got = group_at(vec![part], SCREEN, 1.25)[0] * 1.25;
        let ends = [got.x, got.x + got.width, got.y, got.y + got.height];
        for (end, whole) in ends.iter().zip([3.0, 130.0, 50.0, 77.0]) {
            assert!((end - whole).abs() < 0.001, "{ends:?}");
        }
    }

    /// The software renderer gives only the size of the window.
    #[test]
    fn the_scale_is_that_of_the_window_whose_size_was_asked_for() {
        use crate::{Viewport, core::Size};
        let part = rect(8.0, 40.2, 96.0, 21.0);
        for (scale, height) in [(1.25, 21.6), (1.0, 22.0), (2.0, 21.5)] {
            let window = Viewport::with_physical_size(Size::new(1000, 1000), scale);
            let bounds = Rectangle::with_size(window.logical_size());
            let got = group(vec![part], bounds);
            assert!((got[0].height - height).abs() < 0.001, "{scale}: {got:?}");
        }
    }

    /// Whatever the merging does, no damaged point may be left uncovered.
    #[test]
    fn every_damaged_point_stays_covered() {
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move |n: u32| {
            seed ^= seed >> 12;
            seed ^= seed << 25;
            seed ^= seed >> 27;
            (seed.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as u32 % n
        };
        for _ in 0..2000 {
            let input: Vec<Rectangle> = (0..1 + next(12))
                .map(|_| {
                    rect(
                        next(1000) as f32,
                        next(1000) as f32,
                        1.0 + next(300) as f32,
                        1.0 + next(120) as f32,
                    )
                })
                .collect();
            let out = group(input.clone(), SCREEN);
            for r in &input {
                for (x, y) in [(r.x, r.y), (r.x + r.width - 0.5, r.y + r.height - 0.5)] {
                    assert!(
                        out.iter().any(|o| o.contains(Point::new(x, y))),
                        "{input:?} -> {out:?}"
                    );
                }
            }
        }
    }
}
