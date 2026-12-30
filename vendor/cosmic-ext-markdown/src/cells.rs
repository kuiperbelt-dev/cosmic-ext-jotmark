//! The cells of drawn tables: the shaped text of each, and where it is. A row of a table is a line with a height of its
//! own, so that only the rows near the visible part are shaped.

use std::rc::Rc;

use cosmic::iced::Vector;
use markdown_text::{Align, Document, InTable, LineKind};

use crate::look::{Look, ROW};
use crate::shaped::Shaped;
use crate::view::{View, quarter};

/// The line between two rows.
pub(crate) const DIVIDER: f32 = 1.0;

fn above(kind: LineKind) -> f32 {
    if kind == LineKind::TableRow {
        DIVIDER
    } else {
        0.0
    }
}

impl View {
    /// The room that the text of a cell has.
    pub(crate) fn cell_width(&self, cell: InTable, look: &Look) -> f32 {
        self.width / cell.columns.max(1) as f32 - 2.0 * look.cell.1
    }

    /// How far from the left the shaped text of a cell is. A line has none.
    pub(crate) fn left(&self, s: &Shaped) -> f32 {
        let Some(cell) = s.shown.cell else { return 0.0 };
        let look = self.look();
        let spare = (self.cell_width(cell, &look) - s.text_width()).max(0.0);
        let more = match cell.align {
            _ if s.right_to_left => 0.0,
            Align::Left => 0.0,
            Align::Center => spare / 2.0,
            Align::Right => spare,
        };
        let column = self.width / cell.columns.max(1) as f32;
        quarter(column * cell.column as f32 + look.cell.1 + more)
    }

    /// The shaped cells of a line of a drawn table, each with where its text is in the visible part.
    pub(crate) fn cells(
        &self,
        document: &Document,
        line: usize,
    ) -> impl Iterator<Item = (Vector, &Shaped)> {
        let top = self.top(line) + above(document.lines()[line].kind()) + self.look().cell.0;
        let all = document
            .draws_cells(line)
            .then(|| self.lines[line].cells.iter());
        all.into_iter()
            .flatten()
            .map(move |s| (Vector::new(self.left(s), top), &**s))
    }

    /// The cell that is nearest to a place across.
    pub(crate) fn cell_near(
        &self,
        document: &Document,
        line: usize,
        x: f32,
    ) -> Option<(Vector, &Shaped)> {
        let columns = document.columns(line);
        self.cells(document, line)
            .nth(self.column_under(columns, x))
    }

    pub(crate) fn column_under(&self, columns: usize, x: f32) -> usize {
        let column = (x / self.width.max(1.0) * columns as f32).max(0.0) as usize;
        column.min(columns.saturating_sub(1))
    }

    /// The height of a row with cells of so many rows of text.
    pub(crate) fn row_of_cells(&self, kind: LineKind, text: f32) -> f32 {
        quarter(above(kind) + 2.0 * self.look().cell.0 + text)
    }

    /// Shapes the cells of a row that are not what was shaped last, and gives the height of the row.
    pub(crate) fn shape_cells(&mut self, document: &Document, i: usize) -> f32 {
        let line = &document.lines()[i];
        let aligns = document.aligns(i);
        // Only the cell with the caret can look otherwise without a change of its line.
        let had_caret = std::mem::replace(&mut self.lines[i].has_caret, document.caret().line == i);
        let old = &self.lines[i].cells;
        let fits = |(s, align): (&Rc<Shaped>, &Align)| {
            let cell = s.shown.cell;
            cell.is_some_and(|c| c.align == *align && c.columns == aligns.len())
        };
        let same = old.len() == aligns.len() && old.iter().zip(&aligns).all(fits);
        if !same || had_caret || self.lines[i].has_caret {
            let cells = (0..aligns.len()).map(|column| {
                let shown = document.shown_cell(i, column);
                let known = self.lines[i].cells.get(column);
                match known.filter(|s| s.shown == shown) {
                    Some(s) => s.clone(),
                    None => self.shape(line, &shown),
                }
            });
            self.lines[i].cells = cells.collect();
        }
        let cells = self.lines[i].cells.iter();
        let text = cells.map(|s| s.height()).fold(ROW, f32::max);
        self.row_of_cells(line.kind(), text)
    }
}
