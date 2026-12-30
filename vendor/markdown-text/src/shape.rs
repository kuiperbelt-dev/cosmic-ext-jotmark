//! What moving up and down and pointing need to know of the drawn text. The widget answers from its shaped lines;
//! `Plain` answers for text without a screen.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use crate::action::Point;
use crate::document::Document;
use crate::lines::{Line, Pos};
use crate::shown::Shown;

pub trait Shape {
    /// The rows that a line wraps to when it is shown so: the shown bytes of each. At least one.
    fn rows(&mut self, line: &Line, shown: &Shown) -> Vec<Range<usize>>;

    /// How far from the left a shown byte is in its row.
    fn x(&mut self, line: &Line, shown: &Shown, row: usize, at: usize) -> f32;

    /// The shown byte nearest to `x` in a row, and whether it belongs to the end of what is before it.
    fn hit(&mut self, line: &Line, shown: &Shown, row: usize, x: f32) -> (usize, bool);

    /// The column of a table with so many that is under a place across.
    fn column(&mut self, _columns: usize, _x: f32) -> usize {
        0
    }

    /// Whether the text of the line runs from right to left.
    fn right_to_left(&mut self, _line: &Line, _shown: &Shown) -> bool {
        false
    }

    /// How far down from the start of the text a line begins, as drawn last.
    fn line_top(&self, line: usize) -> f32;

    /// The height of the visible part.
    fn page(&self) -> f32;

    fn row_height(&self) -> f32;

    /// The place in the text under a point, in the text as drawn last, and the same `bool` as in `hit`.
    fn at_point(&mut self, document: &Document, at: Point) -> (Pos, bool);
}

/// The row that holds a shown byte. `before` keeps a byte at the end of a wrapped row on that row. Spaces that a wrap
/// leaves out of both rows belong to the first.
pub fn row_of(rows: &[Range<usize>], at: usize, before: bool) -> usize {
    let mut next = rows.iter().skip(1);
    rows.iter()
        .position(|r| {
            let next = next.next().map_or(r.end, |n| n.start);
            at < next.max(r.end) || (at == r.end && before)
        })
        .unwrap_or(rows.len().saturating_sub(1))
}

/// Text in letters of one width: every visible character is one wide and every row one high.
#[derive(Clone, Copy, Debug)]
pub struct Plain {
    /// Lines wrap after this many characters.
    pub columns: usize,
    /// Rows in view.
    pub rows: usize,
}

impl Default for Plain {
    fn default() -> Self {
        Plain {
            columns: usize::MAX,
            rows: 20,
        }
    }
}

impl Shape for Plain {
    fn rows(&mut self, _: &Line, shown: &Shown) -> Vec<Range<usize>> {
        let mut out = Vec::new();
        let mut start = 0;
        for (n, (i, _)) in shown.text.grapheme_indices(true).enumerate() {
            if n > 0 && n % self.columns.max(1) == 0 {
                out.push(start..i);
                start = i;
            }
        }
        out.push(start..shown.text.len());
        out
    }

    fn x(&mut self, line: &Line, shown: &Shown, row: usize, at: usize) -> f32 {
        let start = self.rows(line, shown)[row].start;
        shown.text[start..at.max(start)].graphemes(true).count() as f32
    }

    fn hit(&mut self, line: &Line, shown: &Shown, row: usize, x: f32) -> (usize, bool) {
        let r = self.rows(line, shown)[row].clone();
        let n = x.round().max(0.0) as usize;
        let at = shown.text[r.clone()].grapheme_indices(true).nth(n);
        at.map_or((r.end, true), |(i, _)| (r.start + i, false))
    }

    fn line_top(&self, line: usize) -> f32 {
        line as f32
    }

    fn page(&self) -> f32 {
        self.rows as f32
    }

    fn row_height(&self) -> f32 {
        1.0
    }

    /// Counts wrapped rows from the start of the text; nothing is ever scrolled.
    fn at_point(&mut self, document: &Document, at: Point) -> (Pos, bool) {
        let mut row = at.y.max(0.0) as usize;
        for (i, line) in document.lines().iter().enumerate() {
            let shown = document.shown(i);
            let rows = self.rows(line, &shown).len();
            if row < rows {
                let (hit, before) = self.hit(line, &shown, row, at.x);
                let beyond = before && at.x > self.x(line, &shown, row, hit) + 0.5;
                let place = document.place_shown(i, &shown, (hit, before), beyond);
                return (place, before);
            }
            row -= rows;
        }
        (document.end(), false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_byte_has_a_row() {
        // The second wrap left out the spaces 10 and 11.
        let rows = [0..5, 5..10, 12..15];
        let of = |at, before| row_of(&rows, at, before);
        assert_eq!([of(0, false), of(4, false), of(5, true)], [0, 0, 0]);
        assert_eq!([of(5, false), of(9, false)], [1, 1]);
        assert_eq!([of(10, false), of(10, true), of(11, false)], [1, 1, 1]);
        assert_eq!([of(12, false), of(15, false), of(99, false)], [2, 2, 2]);
    }
}
