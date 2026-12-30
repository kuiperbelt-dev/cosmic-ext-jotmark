//! The rows and columns of a table: going from cell to cell, and adding and deleting them. Only what goes and comes is
//! written; no other cell changes a byte.

use std::ops::Range;

use crate::command::{Command, Formats, is_plain};
use crate::document::Document;
use crate::history::{Places, Run};
use crate::lines::Pos;
use crate::read::{LineKind, between_bars};

/// A row without text.
fn empty_row(columns: usize) -> String {
    format!("|{}", "  |".repeat(columns))
}

/// Where the bytes of a column begin and end, with one of the bars beside it, and what stays between those there were.
fn column_of(text: &str, column: usize) -> Option<(Range<usize>, &'static str)> {
    let all = between_bars(text);
    let c = all.get(column)?;
    let has = |at: usize| text[at..].starts_with('|');
    Some(
        match (c.start.checked_sub(1).filter(|b| has(*b)), has(c.end)) {
            (Some(before), true) => (before..c.end, ""),
            // A line without a bar at its start or end gets it, so that it stays one of a table.
            (Some(before), false) => (before..text.len(), "|"),
            (None, _) => (0..c.end, ""),
        },
    )
}

impl Document {
    /// Whether a line is a row of a table that can go.
    fn is_row(&self, line: usize) -> bool {
        self.lines()[line].kind() == LineKind::TableRow
    }

    /// The row next to one, without that of the dashes.
    fn row_beside(&self, line: usize, below: bool) -> Option<usize> {
        let block = self.lines()[line].block();
        let is_row = |l: &usize| self.in_table(*l);
        if below {
            (line + 1..block.end).find(is_row)
        } else {
            (block.start..line).rev().find(is_row)
        }
    }

    /// Selects the text of a cell, or only goes there.
    fn go_to_cell(&mut self, line: usize, column: usize, select: bool) {
        let all = self.drawn_cells(line);
        let Some(cell) = all.get(column).or(all.last()) else {
            return;
        };
        let (first, last) = self.ends_of_cell(Pos::new(line, cell.start));
        self.select(Some(first).filter(|f| select && *f != last), last);
    }

    /// Tab and Shift+Tab: the text of the next cell is selected. Behind the last one there is a new row.
    pub(crate) fn next_cell(&mut self, on: bool) {
        let Some((line, column)) = self.cell_of_selection() else {
            return;
        };
        if on && column + 1 < self.drawn_cells(line).len() {
            self.go_to_cell(line, column + 1, true);
        } else if !on && column > 0 {
            self.go_to_cell(line, column - 1, true);
        } else if let Some(next) = self.row_beside(line, on) {
            let last = self.drawn_cells(next).len().saturating_sub(1);
            self.go_to_cell(next, if on { 0 } else { last }, true);
        } else if on {
            self.add_row(line, 0);
        }
    }

    /// Enter in a cell: the one below, or the line below the table.
    pub(crate) fn enter_in_table(&mut self, line: usize, column: usize) {
        if let Some(next) = self.row_beside(line, true) {
            return self.go_to_cell(next, column, false);
        }
        let last = self.lines()[line].block().end - 1;
        if let Some(to) = self.beyond(last, true) {
            return self.move_to(to);
        }
        let end = self.offset(self.end());
        self.change(end..end, self.newline(), Run::Alone, None);
    }

    /// Which of the commands for tables can do something at the caret.
    pub(crate) fn formats_of_table(&self, found: Formats) -> Formats {
        let cell = self.cell_of_selection();
        let (a, b) = self.selection().unwrap_or((self.caret, self.caret));
        let kind = self.lines()[a.line].kind();
        let has_place = is_plain(kind) || matches!(kind, LineKind::Rule | LineKind::Embed { .. });
        found
            .and_can(Command::AddRow, cell.is_some())
            .and_can(Command::AddColumn, cell.is_some())
            .and_can(Command::DeleteRow, cell.is_some_and(|c| self.is_row(c.0)))
            .and_can(Command::DeleteColumn, cell.is_some())
            .and_can(Command::InsertTable, a.line == b.line && has_place)
    }

    pub(crate) fn change_table(&mut self, command: Command) {
        if !self.formats().can(command) {
            return;
        }
        if command == Command::InsertTable {
            return self.step(Self::insert_table);
        }
        let Some((line, column)) = self.cell_of_selection() else {
            return;
        };
        let rows = self.lines()[line].block().len() - 2;
        match command {
            Command::AddRow => self.add_row(line, column),
            Command::AddColumn => self.add_column(line, column),
            Command::DeleteRow if rows > 1 => self.delete_row(line, column),
            Command::DeleteColumn if self.columns(line) > 1 => self.delete_column(line, column),
            _ => self.delete_table(line),
        }
    }

    fn add_row(&mut self, line: usize, column: usize) {
        // Below the head there is the row of dashes first.
        let above = line.max(self.lines()[line].block().start + 1);
        let end = self.offset(Pos::new(above, usize::MAX));
        let new = format!("{}{}", self.newline(), empty_row(self.columns(line)));
        self.change(end..end, &new, Run::Alone, None);
        self.also(|d| d.go_to_cell(above + 1, column, true));
    }

    fn add_column(&mut self, line: usize, column: usize) {
        let mut swaps = Vec::new();
        for i in self.lines()[line].block() {
            let text = self.lines()[i].text();
            let Some(cell) = between_bars(text).get(column).cloned() else {
                continue;
            };
            let new = if self.is_rule_of_table(i) {
                " --- "
            } else {
                "  "
            };
            let end = if text[cell.end..].starts_with('|') {
                ""
            } else {
                "|"
            };
            swaps.push((i, cell.end..cell.end, format!("|{new}{end}")));
        }
        self.change_columns(swaps, line, column + 1);
    }

    fn delete_column(&mut self, line: usize, column: usize) {
        let block = self.lines()[line].block();
        let gone = block.filter_map(|i| {
            let (r, new) = column_of(self.lines()[i].text(), column)?;
            Some((i, r, new.to_string()))
        });
        let gone = gone.collect();
        self.change_columns(gone, line, column.min(self.columns(line) - 2));
    }

    fn change_columns(
        &mut self,
        swaps: Vec<(usize, Range<usize>, String)>,
        line: usize,
        column: usize,
    ) {
        self.step(|d| {
            d.swap_in_lines(swaps, |d| Places {
                caret: d.offset(Pos::new(line, 0)),
                anchor: None,
            });
            d.go_to_cell(line, column, true);
        });
    }

    fn delete_row(&mut self, line: usize, column: usize) {
        let is_last = line + 1 == self.lines()[line].block().end;
        // The ending above goes with the last line of the text, which has none.
        let r =
            self.offset(Pos::new(line - 1, usize::MAX))..self.offset(Pos::new(line, usize::MAX));
        self.change(r, "", Run::Alone, None);
        let to = if is_last { line - 1 } else { line };
        self.also(|d| d.go_to_cell(to, column, true));
    }

    fn delete_table(&mut self, line: usize) {
        let block = self.lines()[line].block();
        let (first, last) = (block.start, block.end - 1);
        let r = self.offset(Pos::new(first, 0))..self.offset(Pos::new(last, usize::MAX));
        self.change(r, "", Run::Alone, None);
    }

    /// Below the line of the caret, or in its place where that is empty.
    fn insert_table(&mut self) {
        let line = self.caret.line;
        self.move_to(Pos::new(line, usize::MAX));
        let row = empty_row(2);
        let text = format!("{row}\n| --- | --- |\n{row}\n{row}");
        self.paste_lines(&text);
        let caret = self.caret.line;
        if let Some(head) = (line..=caret).find(|l| self.lines()[*l].kind() == LineKind::TableHead)
        {
            self.go_to_cell(head, 0, false);
        }
    }
}
