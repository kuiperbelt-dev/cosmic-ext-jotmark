//! Moving the caret.

use unicode_segmentation::UnicodeSegmentation;

use crate::action::Motion;
use crate::document::Document;
use crate::formatted::Sort;
use crate::lines::Pos;
use crate::shape::{Shape, row_of};

impl Document {
    /// One visible character on or back, across line endings.
    pub(crate) fn next_place(&self, p: Pos, on: bool) -> Pos {
        if self.is_formatted() {
            return self.next_stop(p, on);
        }
        if let Some(next) = self.next_drawn(p, on) {
            return next;
        }
        let text = self.lines()[p.line].text();
        if on {
            match text[p.col..].graphemes(true).next() {
                Some(g) => Pos::new(p.line, p.col + g.len()),
                None if p.line + 1 < self.lines().len() => Pos::new(p.line + 1, 0),
                None => p,
            }
        } else {
            match text[..p.col].graphemes(true).next_back() {
                Some(g) => Pos::new(p.line, p.col - g.len()),
                None if p.line > 0 => Pos::new(p.line - 1, self.lines()[p.line - 1].text().len()),
                None => p,
            }
        }
    }

    /// To the end of the next word or the start of the one before.
    fn next_word(&self, p: Pos, on: bool) -> Pos {
        if self.is_formatted() {
            return self.next_word_stop(p, on);
        }
        if let Some(next) = self.next_drawn_word(p, on) {
            return next;
        }
        let text = self.lines()[p.line].text();
        let mut words = text.unicode_word_indices();
        let found = if on {
            words
                .map(|(i, w)| i + w.len())
                .find(|e| *e > p.col)
                .or((p.col < text.len()).then_some(text.len()))
        } else {
            words
                .rfind(|(i, _)| *i < p.col)
                .map(|(i, _)| i)
                .or((p.col > 0).then_some(0))
        };
        found.map_or_else(|| self.next_place(p, on), |col| Pos::new(p.line, col))
    }

    /// Whether Left goes on in the text and not back, as it does where text runs from right to left.
    fn mirrored(&self, shape: &mut dyn Shape) -> bool {
        let c = self.caret;
        let line = &self.lines()[c.line];
        !line.text().is_ascii() && shape.right_to_left(line, &self.shown_with_caret(c.line, c.col))
    }

    /// Up or down one row, keeping the place across. The new place is looked for in the form that its line has once
    /// the caret is there, so the caret does not shift when the line opens.
    fn vertical(&mut self, down: bool, shape: &mut dyn Shape) {
        let c = self.caret;
        let line = &self.lines()[c.line];
        let shown = self.shown_with_caret(c.line, c.col);
        let rows = shape.rows(line, &shown);
        let at = shown.to_shown(c.col);
        let row = row_of(&rows, at, self.before);
        let x = self.goal.unwrap_or_else(|| shape.x(line, &shown, row, at));
        // `None` is the last row of the line.
        let (to, row) = match down {
            true if row + 1 < rows.len() => (c.line, Some(row + 1)),
            false if row > 0 => (c.line, Some(row - 1)),
            true if c.line + 1 < self.lines().len() => (c.line + 1, Some(0)),
            false if c.line > 0 => (c.line - 1, None),
            down => return self.put_caret(self.edge_of_text(down)),
        };
        let Some(to) = self.line_to_go_to(c.line, to) else {
            return self.put_caret(self.edge_of_text(down));
        };
        let line = &self.lines()[to];
        let mut col = if to == c.line { c.col } else { usize::MAX };
        if to != c.line && self.is_drawn_table(to) {
            // Within a table to the cell of the same column.
            let column = if line.block().contains(&c.line) {
                self.column_at(c)
            } else {
                shape.column(self.columns(to), x)
            };
            let cells = self.drawn_cells(to);
            col = cells.get(column).or(cells.last()).map_or(0, |c| c.start);
        }
        let mut hit = (0, false);
        // The place decides what is open and that decides the place; it settles at once or after one more look.
        for _ in 0..3 {
            let shown = self.shown_with_caret(to, col);
            let last = shape.rows(line, &shown).len() - 1;
            hit = shape.hit(line, &shown, row.unwrap_or(last).min(last), x);
            let found = shown.to_source(hit.0, hit.1);
            if std::mem::replace(&mut col, found) == found {
                break;
            }
        }
        let before = hit.1;
        let beyond = before && x > self.x_of(Pos::new(to, col), shape) + 0.5;
        let shown = self.shown_with_caret(to, col);
        self.put_caret(self.place_shown(to, &shown, hit, beyond));
        self.before = before;
        self.goal = Some(x);
    }

    /// The first or last place that Up and Down lead to.
    fn edge_of_text(&self, at_end: bool) -> Pos {
        let line = self.caret.line;
        if self.is_drawn_table(line) {
            let (first, last) = self.ends_of_cell(self.caret);
            return if at_end { last } else { first };
        }
        let ends = self.is_formatted().then(|| self.ends_of(line)).flatten();
        match (at_end, ends) {
            (true, Some((_, end))) => end,
            (false, Some((start, _))) => start,
            (true, None) => Pos::new(line, self.lines()[line].text().len()),
            (false, None) => Pos::new(line, 0),
        }
    }

    /// The line itself, or the next one that way which the caret can be in.
    fn line_to_go_to(&self, from: usize, to: usize) -> Option<usize> {
        if from == to || !self.is_formatted() {
            return Some(to);
        }
        let there = |l: &usize| self.ends_of(*l).is_some();
        if from < to {
            (to..self.lines().len()).find(there)
        } else {
            (0..=to).rev().find(there)
        }
    }

    /// How far from the left the end of a row is that ends at a place.
    fn x_of(&self, p: Pos, shape: &mut dyn Shape) -> f32 {
        let (line, shown) = (&self.lines()[p.line], self.shown_with_caret(p.line, p.col));
        let at = shown.to_shown(p.col);
        let row = row_of(&shape.rows(line, &shown), at, true);
        shape.x(line, &shown, row, at)
    }

    fn row_edge(&mut self, end: bool, shape: &mut dyn Shape) {
        let c = self.caret;
        if self.is_formatted() && matches!(self.sort(c.line), Sort::Thing | Sort::Fence) {
            return self.put_caret(self.edge_of_text(end));
        }
        let shown = self.shown_with_caret(c.line, c.col);
        let rows = shape.rows(&self.lines()[c.line], &shown);
        let row = &rows[row_of(&rows, shown.to_shown(c.col), self.before)];
        let to = shown.to_source(if end { row.end } else { row.start }, end);
        // A second Home goes in front of a hidden bullet or `#`.
        let to = if self.is_formatted() {
            // At the start of the first row before the first letter, and elsewhere behind the last one of the row.
            to
        } else if !end && to == c.col && row.start == 0 {
            0
        } else {
            to
        };
        let to = self.outside_link(Pos::new(c.line, to), end);
        self.put_caret(to);
        self.before = end;
    }

    pub(crate) fn motion(&mut self, m: Motion, select: bool, shape: &mut dyn Shape) {
        let old = self.caret;
        self.end_undo_run();
        let m = if self.mirrored(shape) {
            match m {
                Motion::Left => Motion::Right,
                Motion::Right => Motion::Left,
                Motion::WordLeft => Motion::WordRight,
                Motion::WordRight => Motion::WordLeft,
                m => m,
            }
        } else {
            m
        };
        if select {
            self.anchor = self.anchor.or(Some(old));
        } else if let Some((a, b)) = self.selection() {
            self.anchor = None;
            match m {
                Motion::Left | Motion::WordLeft => return self.put_caret(a),
                Motion::Right | Motion::WordRight => return self.put_caret(b),
                _ => {}
            }
        } else {
            self.anchor = None;
        }
        let was = self.selection();
        self.go(m, old, shape);
        if select && self.is_formatted() {
            let on = self.caret > old;
            self.take_whole_tables();
            if was.is_some() && self.selection() == was && self.is_drawn_table(old.line) {
                // All of a table is selected or none of it, so the next step is beyond it.
                let block = self.lines()[old.line].block();
                let edge = if on { block.end - 1 } else { block.start };
                if let Some(to) = self.beyond(edge, on) {
                    self.caret = to;
                    self.take_whole_tables();
                }
            }
        }
    }

    fn go(&mut self, m: Motion, old: Pos, shape: &mut dyn Shape) {
        match m {
            Motion::Left => self.put_caret(self.next_place(old, false)),
            Motion::Right => self.put_caret(self.next_place(old, true)),
            Motion::WordLeft => self.put_caret(self.next_word(old, false)),
            Motion::WordRight => self.put_caret(self.next_word(old, true)),
            Motion::Up => self.vertical(false, shape),
            Motion::Down => self.vertical(true, shape),
            Motion::PageUp | Motion::PageDown => {
                // By height, not by a count of rows: an element may fill most of the visible part.
                let row = shape.row_height();
                let from = shape.line_top(old.line);
                for _ in 0..(shape.page() / row) as usize {
                    let before = self.caret;
                    self.vertical(m == Motion::PageDown, shape);
                    let gone = (shape.line_top(self.caret.line) - from).abs();
                    if self.caret == before || gone > shape.page() - 3.0 * row {
                        break;
                    }
                }
            }
            Motion::Home => self.row_edge(false, shape),
            Motion::End => self.row_edge(true, shape),
            Motion::DocumentStart => self.put_caret(Pos::default()),
            Motion::DocumentEnd => self.put_caret(self.end()),
        }
    }

    pub(crate) fn select_word(&mut self) {
        let c = self.caret;
        if self.is_formatted() {
            if let Some(r) = self.word_at_stop(c) {
                self.select(Pos::new(c.line, r.start), Pos::new(c.line, r.end));
            }
            return;
        }
        if let Some(r) = self.drawn_word_at(c) {
            return self.select(Pos::new(c.line, r.start), Pos::new(c.line, r.end));
        }
        let text = self.lines()[c.line].text();
        let found = text
            .split_word_bound_indices()
            .find(|(i, w)| c.col < i + w.len())
            .map(|(i, w)| (i, i + w.len()));
        if let Some((from, to)) = found {
            self.select(Pos::new(c.line, from), Pos::new(c.line, to));
        }
    }

    pub(crate) fn select_line(&mut self) {
        let line = self.caret.line;
        if self.is_drawn_table(line) {
            let (first, last) = self.ends_of_cell(self.caret);
            return self.select(first, last);
        }
        let ends = self.is_formatted().then(|| self.ends_of(line)).flatten();
        if let Some((first, last)) = ends {
            return self.select(first, last);
        }
        let end = self.lines()[line].text().len();
        self.select(Pos::new(line, 0), Pos::new(line, end));
    }
}
