//! Writing in a cell of a drawn table. In the formatted view the text of the cell that the caret is in is a small
//! document of one line, so that every key, look and link does there what it does in a line. What it changes goes into
//! the table as a step of the whole document, with `|` as `\|`.

use std::ops::Range;

use crate::action::{Action, Edit};
use crate::command::{Command, Formats};
use crate::document::Document;
use crate::history::{Places, Run, Swap};
use crate::lines::Pos;
use crate::read::{Align, LineKind, Syntax, alignments, between_bars, trimmed};
use crate::shape::Shape;
use crate::shown::{InTable, Reveal, Shown, show_cell};

/// What the line of the small document begins with. In a quote only marks within the text count: a `#` or `-` that the
/// cell begins with is a letter.
const START: &str = "> ";

/// The text of a cell as a document of its own.
#[derive(Clone, Debug)]
pub(crate) struct Cell {
    pub line: usize,
    pub column: usize,
    /// The bytes of the line that it was made from.
    text: Range<usize>,
    /// The revision of the whole document that it belongs to.
    revision: u64,
    pub inner: Document,
}

/// The bytes that text takes in a table.
fn width(text: &str) -> usize {
    text.len() + text.bytes().filter(|b| *b == b'|').count()
}

fn escaped(text: &str) -> String {
    text.replace('|', "\\|")
}

/// Text for a cell: one line, with a space for each line ending.
fn on_one_line(text: &str) -> String {
    if !text.contains(['\n', '\r']) {
        return text.to_string();
    }
    let lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    lines.collect::<Vec<_>>().join(" ")
}

impl Cell {
    /// The place in the line for one in the small document.
    fn out(&self, col: usize) -> usize {
        let text = self.inner.lines()[0].text();
        let col = text.floor_char_boundary(col.max(START.len()));
        self.text.start + width(&text[START.len()..col])
    }

    /// The place in the small document for one in the line.
    fn within(&self, col: usize) -> usize {
        let text = &self.inner.lines()[0].text()[START.len()..];
        let mut at = self.text.start;
        let mut chars = text.char_indices();
        let found = chars.find(|(_, c)| {
            at += c.len_utf8() + usize::from(*c == '|');
            at > col
        });
        START.len() + found.map_or(text.len(), |(i, _)| i)
    }

    fn pos_within(&self, p: Pos) -> Pos {
        Pos::new(0, self.within(p.col))
    }

    fn pos_out(&self, p: Pos) -> Pos {
        Pos::new(self.line, self.out(p.col))
    }

    fn ends(&self) -> (Pos, Pos) {
        let (first, last) = self.inner.ends_of(0).unwrap_or_default();
        (self.pos_out(first), self.pos_out(last))
    }

    /// Whether the caret and the selection are where those of the whole document are.
    fn fits(&self, d: &Document) -> bool {
        let anchor = self.inner.anchor.filter(|a| *a != self.inner.caret);
        self.revision == d.revision()
            && self.pos_out(self.inner.caret) == d.caret
            && anchor.map(|a| self.pos_out(a)) == d.anchor.filter(|a| *a != d.caret)
    }
}

impl Document {
    pub(crate) fn in_table(&self, line: usize) -> bool {
        let kind = self.lines()[line].kind();
        matches!(kind, LineKind::TableHead | LineKind::TableRow)
    }

    /// Whether a line is part of a table that is drawn.
    pub fn is_drawn_table(&self, line: usize) -> bool {
        self.is_formatted() && (self.in_table(line) || self.is_rule_of_table(line))
    }

    /// Whether a line is a row of cells now, and not the Markdown of one.
    pub fn draws_cells(&self, line: usize) -> bool {
        self.in_table(line) && self.reveal(line) == Reveal::Hidden
    }

    pub(crate) fn is_rule_of_table(&self, line: usize) -> bool {
        self.lines()[line].kind() == LineKind::TableRule
    }

    /// The cells of a line of a table that are drawn: those that the head has too. Each goes from bar to bar.
    pub(crate) fn drawn_cells(&self, line: usize) -> Vec<Range<usize>> {
        let mut all = between_bars(self.lines()[line].text());
        all.truncate(self.columns(line));
        all
    }

    /// How many columns the table has that a line is in.
    pub fn columns(&self, line: usize) -> usize {
        let head = self.lines()[line].block().start;
        between_bars(self.lines()[head].text()).len()
    }

    /// How the columns of the table are aligned that a line is in.
    pub fn aligns(&self, line: usize) -> Vec<Align> {
        let rule = self.lines()[line].block().start + 1;
        let found = self.lines().get(rule).and_then(|l| alignments(l.text()));
        found.unwrap_or_default()
    }

    /// The column of a table that a place is in.
    pub fn column_at(&self, p: Pos) -> usize {
        let all = self.drawn_cells(p.line);
        let last = all.len().saturating_sub(1);
        all.iter().position(|c| p.col <= c.end).unwrap_or(last)
    }

    /// The cell that holds all of the selection, or the caret: its line and column.
    pub(crate) fn cell_of_selection(&self) -> Option<(usize, usize)> {
        let (a, b) = self.selection().unwrap_or((self.caret, self.caret));
        let column = self.column_at(a);
        let holds = a.line == b.line && self.in_table(a.line) && column == self.column_at(b);
        let cell = self.drawn_cells(a.line).get(column)?.clone();
        (holds && cell.start <= a.col && b.col <= cell.end).then_some((a.line, column))
    }

    /// The text of a cell. With the caret in the room behind it, the spaces up to that are part of the text.
    fn read_cell(&self, line: usize, column: usize, caret: usize) -> Cell {
        let text = self.lines()[line].text();
        let all = self.drawn_cells(line);
        let cell = all.get(column).cloned().unwrap_or(text.len()..text.len());
        let mut r = trimmed(text, &cell);
        if r.is_empty() {
            // One space stays before what is written there.
            let at = cell.start + usize::from(!cell.is_empty());
            r = at..at;
        }
        if (r.end..cell.end).contains(&caret) {
            r.end = caret;
        }
        let own = format!("{START}{}", text[r.clone()].replace("\\|", "|"));
        let syntax = Syntax {
            embed: None,
            ..*self.syntax()
        };
        let mut inner = Document::with_syntax(&own, syntax);
        inner.active = self.active;
        inner.links_as_text = self.links_as_text;
        Cell {
            line,
            column,
            text: r,
            revision: self.revision(),
            inner,
        }
    }

    /// The cell at a place in a line of a table.
    fn cell_at(&self, p: Pos) -> Cell {
        self.read_cell(p.line, self.column_at(p), p.col)
    }

    /// The cell that is written in, with caret and selection. `None` where the caret is in no cell, or the table is on
    /// show as text.
    pub(crate) fn open_cell(&self) -> Option<Cell> {
        if !self.is_formatted() {
            return None;
        }
        let (line, column) = self.cell_of_selection()?;
        let known = self.cell.as_deref().filter(|c| c.fits(self));
        let mut cell = known.cloned().unwrap_or_else(|| {
            let last = self.selection().map_or(self.caret.col, |(_, b)| b.col);
            let mut cell = self.read_cell(line, column, last);
            let anchor = self.anchor.filter(|a| *a != self.caret);
            let anchor = anchor.map(|a| cell.pos_within(a));
            cell.inner.select(anchor, cell.pos_within(self.caret));
            cell
        });
        cell.inner.completing_note = self.completing_note;
        Some(cell)
    }

    /// What a cell of a drawn table shows. Its places are those of the line.
    pub fn shown_cell(&self, line: usize, column: usize) -> Shown {
        let open = self.cell.as_deref();
        let open = open.filter(|c| (c.line, c.column) == (line, column) && c.fits(self));
        let read;
        let (cell, reveal) = match open {
            Some(c) => (c, c.inner.reveal(0)),
            None => {
                read = self.read_cell(line, column, 0);
                (&read, Reveal::Hidden)
            }
        };
        let is_head = self.lines()[line].kind() == LineKind::TableHead;
        let own = &cell.inner.lines()[0];
        let place = |col| cell.out(col);
        let mut shown = show_cell(own, reveal, is_head, self.syntax(), &place);
        let aligns = self.aligns(line);
        shown.cell = Some(InTable {
            column,
            columns: aligns.len(),
            align: aligns.get(column).copied().unwrap_or(Align::Left),
        });
        shown
    }

    // Places

    /// The first place in the first cell of a line and the last in its last. `None` for the row of dashes.
    pub(crate) fn ends_of_row(&self, line: usize) -> Option<(Pos, Pos)> {
        let last = self.drawn_cells(line).len().checked_sub(1)?;
        let ends = |column| self.read_cell(line, column, 0).ends();
        self.in_table(line).then(|| (ends(0).0, ends(last).1))
    }

    /// Where the caret stands in a table for a place in it.
    pub(crate) fn snapped_in_table(&self, p: Pos) -> Pos {
        if !self.in_table(p.line) {
            let to = self.beyond(p.line, true);
            let below = to.filter(|to| to.line < self.lines()[p.line].block().end);
            return below.or_else(|| self.beyond(p.line, false)).unwrap_or(p);
        }
        let known = self.cell.as_deref();
        if known.is_some_and(|c| c.fits(self) && p == self.caret) {
            return p;
        }
        let cell = self.cell_at(p);
        cell.pos_out(cell.inner.snapped(cell.pos_within(p)))
    }

    /// One letter or word on or back, into the next cell at the ends of the text.
    pub(crate) fn next_in_table(&self, p: Pos, on: bool, word: bool) -> Pos {
        let beyond = || self.beyond(p.line, on).unwrap_or(p);
        if !self.in_table(p.line) {
            return beyond();
        }
        let cell = self.cell_at(p);
        let at = cell.pos_within(p);
        let to = if word {
            cell.inner.next_word_stop(at, on)
        } else {
            cell.inner.next_stop(at, on)
        };
        if to != at {
            return cell.pos_out(to);
        }
        let count = self.drawn_cells(p.line).len();
        let next = if on {
            Some(cell.column + 1).filter(|c| *c < count)
        } else {
            cell.column.checked_sub(1)
        };
        next.map_or_else(beyond, |column| {
            let (first, last) = self.read_cell(p.line, column, 0).ends();
            if on { first } else { last }
        })
    }

    pub(crate) fn word_in_table(&self, p: Pos) -> Option<Range<usize>> {
        let cell = self.in_table(p.line).then(|| self.cell_at(p))?;
        let word = cell.inner.word_at_stop(cell.pos_within(p))?;
        Some(cell.out(word.start)..cell.out(word.end))
    }

    /// The first and last place of the cell that is at a place.
    pub(crate) fn ends_of_cell(&self, p: Pos) -> (Pos, Pos) {
        self.cell_at(p).ends()
    }

    /// Something that a place in a cell is asked for, such as a link, with where the bytes of the cell are in the line.
    pub(crate) fn ask_cell<T>(
        &self,
        p: Pos,
        ask: impl FnOnce(&Document, Pos, &dyn Fn(usize) -> usize) -> Option<T>,
    ) -> Option<T> {
        let cell = self.cell_at(p);
        ask(&cell.inner, cell.pos_within(p), &|col| cell.out(col))
    }

    /// Grows a selection that is not all in one cell over the tables that it begins or ends in.
    pub(crate) fn take_whole_tables(&mut self) {
        let Some((a, b)) = self.selection().filter(|_| self.is_formatted()) else {
            return;
        };
        if self.pointer_down || self.cell_of_selection().is_some() {
            return;
        }
        let from = match self.is_drawn_table(a.line) {
            true => Pos::new(self.lines()[a.line].block().start, 0),
            false => a,
        };
        let to = match self.is_drawn_table(b.line) {
            true => {
                let last = self.lines()[b.line].block().end - 1;
                Pos::new(last, self.lines()[last].text().len())
            }
            false => b,
        };
        let (anchor, caret) = if self.caret == a {
            (to, from)
        } else {
            (from, to)
        };
        (self.anchor, self.caret) = (Some(anchor), caret);
    }

    // Changes

    /// Lets the small document of the cell at the caret do something, and does the same to the table.
    fn do_in_cell(&mut self, mut cell: Cell, run: Run, f: impl FnOnce(&mut Document)) {
        let mut text = cell.inner.text();
        f(&mut cell.inner);
        let steps = cell.inner.take_steps();
        let own = cell.inner.text();
        let swaps = || steps.iter().flat_map(|s| &s.swaps);
        if !own.starts_with(START) || own.contains('\n') || swaps().any(|s| s.at < START.len()) {
            return;
        }
        let start = self.offset(Pos::new(cell.line, 0)) + cell.text.start;
        let place = |text: &str, at: usize| {
            start + width(&text[START.len()..text.floor_char_boundary(at.max(START.len()))])
        };
        let places = |text: &str, p: Places| Places {
            caret: place(text, p.caret),
            anchor: p.anchor.filter(|a| *a != p.caret).map(|a| place(text, a)),
        };
        let count = steps.len();
        let has_room = self.lines()[cell.line].text()[cell.text.end..].starts_with(' ');
        for (i, step) in steps.into_iter().enumerate() {
            let before = match i {
                0 => self.places(),
                _ => places(&text, step.before),
            };
            let mut all = Vec::with_capacity(step.swaps.len() + 1);
            for s in step.swaps {
                all.push(Swap {
                    at: place(&text, s.at),
                    removed: escaped(&s.removed),
                    inserted: escaped(&s.inserted),
                });
                text.replace_range(s.at..s.at + s.removed.len(), &s.inserted);
            }
            let end = place(&text, text.len());
            if i + 1 == count && text.ends_with('\\') && !has_room {
                // Right before the bar it would take that into the cell.
                all.push(Swap {
                    at: end,
                    removed: String::new(),
                    inserted: " ".to_string(),
                });
            }
            let after = places(&text, step.after);
            let run = if i == 0 { run } else { Run::Alone };
            self.swap(all, before, run, |_| after);
        }
        self.keep_cell(cell);
    }

    /// Takes caret and selection from the cell, which is written in from now on.
    fn keep_cell(&mut self, mut cell: Cell) {
        self.put_caret(cell.pos_out(cell.inner.caret));
        self.anchor = cell.inner.anchor.map(|a| cell.pos_out(a));
        self.before = cell.inner.before;
        cell.revision = self.revision();
        cell.text.end = cell.out(cell.inner.lines()[0].text().len());
        self.cell = Some(Box::new(cell));
    }

    /// Does an edit in the cell that the caret is in. False when it is in none.
    pub(crate) fn edit_cell(&mut self, edit: &Edit) -> bool {
        let Some(cell) = self.open_cell() else {
            return false;
        };
        let inner = &cell.inner;
        let none_selected = inner.selection().is_none();
        let at_end = |on: bool| {
            let v = inner.letters_of(0);
            v.of(inner.caret.col) == if on { v.text.len() } else { 0 }
        };
        let (edit, run) = match edit {
            Edit::Enter => {
                self.enter_in_table(cell.line, cell.column);
                return true;
            }
            Edit::Backspace if none_selected && at_end(false) => return true,
            Edit::Delete if none_selected && at_end(true) => return true,
            Edit::Backspace | Edit::Delete if none_selected => (edit.clone(), Run::Deleting),
            Edit::Insert(_) => (edit.clone(), Run::Typing),
            Edit::Paste(text) => {
                let text = on_one_line(text);
                let one = text.chars().nth(1).is_none();
                let run = if one { Run::Typing } else { Run::Alone };
                (Edit::Paste(text.into()), run)
            }
            Edit::PasteFormatted(from) => {
                let text = on_one_line(&self.words_of(from));
                (Edit::Paste(text.into()), Run::Alone)
            }
            _ => (edit.clone(), Run::Alone),
        };
        self.do_in_cell(cell, run, |d| d.edit(edit));
        true
    }

    /// Puts text in the cell that the caret is in, or below its table when it has lines. False when it is in none.
    pub(crate) fn insert_in_table(&mut self, text: &str) -> bool {
        let Some(cell) = self.open_cell() else {
            return false;
        };
        if !text.contains('\n') {
            self.do_in_cell(cell, Run::Alone, |d| d.insert(text));
            return true;
        }
        let last = self.lines()[cell.line].block().end - 1;
        let end = self.offset(Pos::new(last, self.lines()[last].text().len()));
        let text = format!("\n\n{}", text.trim_start_matches('\n'));
        self.change(end..end, &self.fitted(&text), Run::Alone, None);
        true
    }

    /// Does a command in the cell that the caret is in. False when it is in none, or the command is for the table.
    pub(crate) fn format_cell(&mut self, command: Command) -> bool {
        let Some(cell) = self.open_cell().filter(|_| !command.is_for_table()) else {
            return false;
        };
        match command {
            Command::Indent => self.next_cell(true),
            Command::Outdent => self.next_cell(false),
            c if c.is_look() => {
                self.do_in_cell(cell, Run::Alone, |d| d.format(c));
                self.end_undo_run();
            }
            _ => {}
        }
        true
    }

    /// Shows the address of the link at the caret, in a cell too.
    pub(crate) fn show_address_in_cell(&mut self, shape: &mut dyn Shape) -> bool {
        let Some(cell) = self.open_cell() else {
            return false;
        };
        self.do_in_cell(cell, Run::Alone, |d| d.perform(Action::ShowAddress, shape));
        true
    }

    /// The looks that commands can put on the text of a cell.
    pub(crate) fn formats_in_cell(&self) -> Option<Formats> {
        let cell = self.open_cell()?;
        Some(cell.inner.formats().only_looks())
    }
}
