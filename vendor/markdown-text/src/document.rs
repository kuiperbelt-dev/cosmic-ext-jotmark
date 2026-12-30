//! The text with its caret, selection and undo. Every change goes through `change`.

use std::ops::Range;
use std::time::Instant;

use crate::action::{Action, Edit};
use crate::agree::Watch;
use crate::by_hand::ByHand;
use crate::cell::Cell;
use crate::difference::difference;
use crate::formatted::Sort;
use crate::history::{History, Places, Run, Step, Swap};
use crate::inline::Looks;
use crate::joined::PartedLine;
use crate::lines::{Ending, Line, Lines, Pos};
use crate::list::flip_check;
use crate::numbers::{Changed, WentIn, Written};
use crate::pieces::{Link, Piece, pieces};
use crate::read::{LineKind, Syntax};
use crate::shape::Shape;
use crate::shown::{Reveal, Shown, show};

/// Markdown text that is being edited.
#[derive(Clone, Debug)]
pub struct Document {
    pub(crate) lines: Lines,
    syntax: Syntax,
    pub(crate) caret: Pos,
    pub(crate) anchor: Option<Pos>,
    /// The caret is at the end of a wrapped row, not at the start of the next.
    pub(crate) before: bool,
    /// The place across the rows that Up and Down keep.
    pub(crate) goal: Option<f32>,
    /// The lines on show as Markdown and the caret's byte they opened for. Kept still while the pointer is down.
    pub(crate) open: Option<(Range<usize>, usize)>,
    pub(crate) pointer_down: bool,
    pub(crate) active: bool,
    pub(crate) as_text: bool,
    pub(crate) links_as_text: bool,
    /// The Markdown that the caret touches is on show. Without it the view is the formatted one.
    pub(crate) signs_at_caret: bool,
    /// Where the link begins that shows its marks until the caret leaves it.
    pub(crate) open_link: Option<Pos>,
    /// Where the link to a note begins that was just typed. Until the caret leaves it, its name is being written.
    pub(crate) written_link: Option<Pos>,
    /// The app has a list of names on show for the link at the caret.
    pub(crate) completing_note: bool,
    /// The looks that the next typed letter gets, where they are not those of the text at the caret.
    pub(crate) typing: Option<Looks>,
    /// How many bytes of spaces before the caret were typed with those looks. Marks cannot end at a space, so the text
    /// does not say it until a letter follows.
    pub(crate) spaces: usize,
    /// The cell of a drawn table that is written in.
    pub(crate) cell: Option<Box<Cell>>,
    /// What was typed by hand in the line of the caret since that came there.
    pub(crate) by_hand: Option<ByHand>,
    /// The line that the app has claimed while it was being typed. It stays text until the caret leaves it.
    pub(crate) claimed: Option<usize>,
    /// How the text around the caret was read by others before the edit that is being made.
    pub(crate) watch: Option<Watch>,
    /// The number that the last edit wrote in.
    pub(crate) writing: Option<Written>,
    /// What moved lines in, as long as nothing else was changed since, the last one last.
    pub(crate) went_in: Vec<WentIn>,
    /// The line that Enter has parted, as long as nothing else was changed since.
    pub(crate) parted_line: Option<PartedLine>,
    /// The caret moved and belongs in view.
    follow: bool,
    history: History,
    /// The edits of `step` so far.
    pub(crate) batch: Option<Step>,
    revision: u64,
    edits: u64,
}

impl Default for Document {
    fn default() -> Self {
        Document::new("")
    }
}

impl Document {
    pub fn new(text: &str) -> Self {
        Self::with_syntax(text, Syntax::default())
    }

    pub fn with_syntax(text: &str, syntax: Syntax) -> Self {
        let mut document = Document {
            lines: Lines::new(text, &syntax),
            syntax,
            caret: Pos::default(),
            anchor: None,
            before: false,
            goal: None,
            open: None,
            pointer_down: false,
            active: true,
            as_text: false,
            links_as_text: false,
            signs_at_caret: false,
            open_link: None,
            written_link: None,
            completing_note: false,
            typing: None,
            spaces: 0,
            cell: None,
            by_hand: None,
            claimed: None,
            watch: None,
            writing: None,
            went_in: Vec::new(),
            parted_line: None,
            follow: false,
            history: History::default(),
            batch: None,
            revision: 0,
            edits: 0,
        };
        document.reopen();
        // Until the first key or layout says in which view, the caret is before the first byte.
        document.caret = Pos::default();
        document
    }

    // What there is

    /// The text, byte for byte, line endings included.
    pub fn text(&self) -> String {
        self.lines.text()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.end() == Pos::default()
    }

    /// Never empty: a text without a line ending is one line.
    pub fn lines(&self) -> &[Line] {
        self.lines.all()
    }

    pub fn line(&self, line: usize) -> Option<&Line> {
        self.lines().get(line)
    }

    /// The last place in the text.
    pub fn end(&self) -> Pos {
        self.lines.end()
    }

    /// The place of the line with this [`id`](Line::id), if it is still there as it was.
    pub fn line_with_id(&self, id: u64) -> Option<usize> {
        self.lines().iter().position(|l| l.id() == id)
    }

    /// Goes up with every change of the text, from here or from outside.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Goes up with every change made here, undo and redo included, and not with
    /// [`change_from_outside`](Self::change_from_outside). While it stands still there is nothing to write back.
    pub fn edits(&self) -> u64 {
        self.edits
    }

    pub fn caret(&self) -> Pos {
        self.caret
    }

    /// The caret is drawn at the end of the row before it, where a wrapped line has two places for it.
    pub fn caret_before(&self) -> bool {
        self.before
    }

    /// The selection from its start to its end, if anything is selected.
    pub fn selection(&self) -> Option<(Pos, Pos)> {
        let a = self.anchor.filter(|a| *a != self.caret)?;
        Some((a.min(self.caret), a.max(self.caret)))
    }

    /// The text between two places, or between those nearest to them that exist. Empty when `to` is before `from`.
    pub fn slice(&self, from: Pos, to: Pos) -> String {
        let from = self.offset(from);
        self.lines.slice(from..self.offset(to).max(from))
    }

    /// The selection as Markdown. Where it covers all that a piece shows, such as a bold word, the piece's hidden
    /// characters come along. `None` where nothing that is seen is selected.
    pub fn copy(&self) -> Option<String> {
        if let Some(cell) = self.open_cell() {
            return cell.inner.copy();
        }
        let (a, b) = self.widened().filter(|_| self.selection_is_seen())?;
        if let Some(closed) = self.copy_across_marks(a, b) {
            return Some(closed);
        }
        let all = self.without_marks(a, b).into_iter();
        Some(all.map(|r| self.lines.slice(r)).collect())
    }

    /// The byte of a place in the whole text.
    pub fn offset(&self, at: Pos) -> usize {
        self.lines.offset(self.lines.clamp(at))
    }

    /// The place of a byte of the whole text.
    pub fn pos(&self, offset: usize) -> Pos {
        self.lines.pos(offset)
    }

    pub fn syntax(&self) -> &Syntax {
        &self.syntax
    }

    pub fn set_syntax(&mut self, syntax: Syntax) {
        self.lines.reread(&syntax);
        self.syntax = syntax;
        self.reopen();
    }

    /// The pieces of a line, none in code and tables.
    pub fn pieces(&self, line: usize) -> Vec<Piece> {
        self.line(line).map_or_else(Vec::new, |l| match l.kind() {
            LineKind::Text | LineKind::Heading(_) | LineKind::Item(_) | LineKind::Quote => {
                pieces(l.text(), l.prefix()..l.text().len(), &self.syntax)
            }
            _ => Vec::new(),
        })
    }

    /// The link around a place.
    pub fn link_at(&self, at: Pos) -> Option<Link> {
        if self.line(at.line).is_some() && self.draws_cells(at.line) {
            return self.ask_cell(at, |d, at, _| d.link_at(at));
        }
        fn find(line: &str, all: &[Piece], col: usize) -> Option<Link> {
            let p = all.iter().find(|p| p.all().contains(&col))?;
            p.link(line).or_else(|| find(line, &p.inside, col))
        }
        find(self.line(at.line)?.text(), &self.pieces(at.line), at.col)
    }

    /// The link that the caret is in when it is at a place, with its bytes in the line. An address or tag goes
    /// on where it ends, so its end is in it too.
    pub fn link_around(&self, at: Pos) -> Option<(Range<usize>, Link)> {
        if self.line(at.line).is_some() && self.draws_cells(at.line) {
            return self.ask_cell(at, |d, at, out| {
                let (r, link) = d.link_around(at)?;
                Some((out(r.start)..out(r.end), link))
            });
        }
        fn find(line: &str, all: &[Piece], col: usize) -> Option<(Range<usize>, Link)> {
            let within = |p: &&Piece| p.all().contains(&col) || p.text.end == col;
            all.iter().filter(within).find_map(|p| {
                let own = p.link(line).map(|l| (p.all(), l));
                own.or_else(|| find(line, &p.inside, col))
            })
        }
        find(self.line(at.line)?.text(), &self.pieces(at.line), at.col)
    }

    // What is on show

    /// Whether every Markdown character is on show.
    pub fn is_as_text(&self) -> bool {
        self.as_text
    }

    /// Shows all of the text with its Markdown characters, or hides them again.
    pub fn set_as_text(&mut self, on: bool) {
        self.as_text = on;
        self.reopen();
    }

    /// Whether the caret opens the Markdown it touches. The widget turns it off while it has no keyboard.
    pub fn set_active(&mut self, on: bool) {
        if self.active != on {
            self.active = on;
            if !(on && self.pointer_down) {
                self.reopen();
            }
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// The lines that show their Markdown because of the caret.
    pub fn open_lines(&self) -> Range<usize> {
        self.open.as_ref().map_or(0..0, |(r, _)| r.clone())
    }

    /// How much of a line's Markdown is on show now.
    pub fn reveal(&self, line: usize) -> Reveal {
        match &self.open {
            _ if self.as_text => Reveal::All,
            Some((lines, _)) if lines.contains(&line) && self.is_formatted() => {
                self.reveal_formatted(line)
            }
            Some((lines, col)) if lines.contains(&line) => {
                // The caret's byte says nothing about the other lines of its block, which open whole.
                if lines.len() == 1 {
                    self.reveal_at(line, *col)
                } else {
                    Reveal::All
                }
            }
            _ => Reveal::Hidden,
        }
    }

    /// The line as it is on show now. Empty for a line that is not there.
    pub fn shown(&self, line: usize) -> Shown {
        self.line(line)
            .map(|l| show(l, self.reveal(line), &self.syntax))
            .unwrap_or_default()
    }

    /// The line that a place is in as it is on show, or the cell of a drawn table.
    pub fn shown_at(&self, at: Pos) -> Shown {
        if self.draws_cells(at.line) {
            self.shown_cell(at.line, self.column_at(at))
        } else {
            self.shown(at.line)
        }
    }

    /// The line as it is on show with the caret at a byte of it.
    pub(crate) fn shown_with_caret(&self, line: usize, col: usize) -> Shown {
        if self.is_drawn_table(line) {
            let column = self.column_at(Pos::new(line, col));
            return self.shown_cell(line, column);
        }
        let reveal = match (self.as_text, self.active) {
            (true, _) => Reveal::All,
            (_, true) => self.reveal_at(line, col),
            _ => Reveal::Hidden,
        };
        show(&self.lines()[line], reveal, &self.syntax)
    }

    pub(crate) fn reopen(&mut self) {
        if self.is_formatted() {
            return self.reopen_formatted();
        }
        self.settle_open_link();
        let block = self.lines()[self.caret.line].block();
        self.open = self.active.then_some((block, self.caret.col));
    }

    /// Whether the caret has moved, since this was last asked, in a way that should bring it into view.
    pub fn take_follow(&mut self) -> bool {
        std::mem::take(&mut self.follow)
    }

    pub(crate) fn show_caret(&mut self) {
        self.follow = true;
    }

    /// Whether a press is held, during which no line opens or closes.
    pub fn pointer_is_down(&self) -> bool {
        self.pointer_down
    }

    // Caret and selection

    pub(crate) fn put_caret(&mut self, at: Pos) {
        self.caret = at;
        self.before = false;
        self.goal = None;
        self.typing = None;
        self.spaces = 0;
        self.follow = true;
    }

    /// Puts the caret somewhere and selects nothing.
    pub fn move_to(&mut self, at: Pos) {
        self.select(None, at);
    }

    /// Puts the caret at `caret` and the other end of the selection at `anchor`.
    pub fn select(&mut self, anchor: impl Into<Option<Pos>>, caret: Pos) {
        // What was typed in a cell so far, such as a space at its end, is no longer being typed.
        self.cell = None;
        self.anchor = anchor.into().map(|a| self.lines.clamp(a));
        self.put_caret(self.lines.clamp(caret));
        if let Some(a) = self.anchor
            && self.is_formatted()
            && !self.pointer_down
        {
            self.anchor = Some(self.out_of_marks(a, a < self.caret));
            self.caret = self.out_of_marks(self.caret, self.caret < a);
            self.take_whole_tables();
        }
        self.history.end_run();
        self.reopen();
    }

    pub(crate) fn places(&self) -> Places {
        Places {
            caret: self.lines.offset(self.caret),
            anchor: self.anchor.map(|a| self.lines.offset(a)),
        }
    }

    fn put_places(&mut self, p: Places) {
        self.put_caret(self.lines.pos(p.caret));
        self.anchor = p.anchor.map(|a| self.lines.pos(a));
    }

    /// The selection for an edit. One that begins at the end of a drawn link's words has nothing of the link, so it
    /// begins behind it.
    pub(crate) fn selection_apart(&self) -> Option<(Pos, Pos)> {
        let (mut a, b) = self.selection()?;
        let ends = |p: &Piece| {
            (p.text.end..p.close.end).contains(&a.col) && (a.line < b.line || p.close.end <= b.col)
        };
        if let Some(p) = self.drawn_links(a.line).iter().find(|p| ends(p)) {
            a.col = p.close.end;
        }
        Some((a, b))
    }

    /// Whether the selection holds anything that is on the screen, and not only the hidden start of a link.
    fn selection_is_seen(&self) -> bool {
        let Some((a, b)) = self.selection() else {
            return false;
        };
        let line = &self.lines()[a.line];
        let is_thing = self.is_formatted() && self.sort(a.line) == Sort::Thing;
        if a.line != b.line || self.as_text || line.block().len() > 1 || is_thing {
            return true;
        }
        let shown = show(line, self.reveal_at(a.line, self.caret.col), &self.syntax);
        shown.to_shown(a.col) < shown.to_shown(b.col)
    }

    /// The selection grown over the hidden characters of each piece whose visible text it covers, but not over an
    /// address that is on show: a link's text is selected there to write another one.
    ///
    /// From the first letter of a list item on into other lines the item is there as a whole, with its bullet. In the
    /// formatted view it is so for headings and quotes too.
    pub(crate) fn widened(&self) -> Option<(Pos, Pos)> {
        fn grow(all: &[Piece], r: &mut Range<usize>, stays: &dyn Fn(&Piece) -> bool) {
            for p in all {
                grow(&p.inside, r, stays);
                if stays(p) {
                    continue;
                }
                if r.start <= p.text.start && r.end >= p.text.end && !p.text.is_empty() {
                    r.start = r.start.min(p.open.start);
                    r.end = r.end.max(p.close.end);
                }
            }
        }
        let (mut a, mut b) = self.selection_apart()?;
        if self.as_text {
            return Some((a, b));
        }
        let first = &self.lines()[a.line];
        let has_start = match first.kind() {
            LineKind::Item(_) => true,
            LineKind::Heading(_) | LineKind::Quote => self.is_formatted(),
            _ => false,
        };
        if a.line < b.line && a.col == first.prefix() && has_start {
            a.col = 0;
        }
        let len = |l: usize| self.lines()[l].text().len();
        let grow = |line: usize, r: &mut Range<usize>| {
            let (text, reveal) = (self.lines()[line].text(), self.reveal(line));
            let stays = |p: &Piece| reveal.opens(p) && p.hides_address(text);
            grow(&self.pieces(line), r, &stays);
        };
        let mut first = a.col..if a.line == b.line { b.col } else { len(a.line) };
        grow(a.line, &mut first);
        a.col = first.start;
        if a.line == b.line {
            b.col = first.end;
        } else {
            let mut last = 0..b.col;
            grow(b.line, &mut last);
            b.col = last.end;
        }
        Some((a, self.before_escape(a, b)))
    }

    // Changes

    /// Puts `new` in place of a range of bytes. `after` is where the caret goes, or else behind the new text.
    pub(crate) fn change(&mut self, r: Range<usize>, new: &str, run: Run, after: Option<Places>) {
        let after = after.unwrap_or(Places {
            caret: r.start + new.len(),
            anchor: None,
        });
        self.change_all(vec![(r, new.to_string())], run, |_| after);
    }

    /// Does so for several ranges of the text as it is, in order. `after` is asked for caret and selection when the text
    /// is the new one.
    pub(crate) fn change_all(
        &mut self,
        swaps: Vec<(Range<usize>, String)>,
        run: Run,
        after: impl FnOnce(&Self) -> Places,
    ) {
        let before = self.places();
        let (mut added, mut gone) = (0, 0);
        let mut all = Vec::with_capacity(swaps.len());
        for (r, inserted) in swaps {
            let removed = self.lines.slice(r.clone());
            if removed == inserted {
                continue;
            }
            // Each swap is noted as it is after those before it.
            let at = r.start + added - gone;
            (added, gone) = (added + inserted.len(), gone + removed.len());
            all.push(Swap {
                at,
                removed,
                inserted,
            });
        }
        let swaps = all;
        if swaps.is_empty() {
            let after = after(self);
            return self.put_places(after);
        }
        self.swap(swaps, before, run, after);
    }

    /// Makes swaps that are each as they are after those before them, and notes them for undo.
    pub(crate) fn swap(
        &mut self,
        swaps: Vec<Swap>,
        before: Places,
        run: Run,
        after: impl FnOnce(&Self) -> Places,
    ) {
        let links = self.links_moved(&swaps);
        self.lines
            .splice_all(swaps.iter().map(Swap::to_do), &self.syntax);
        self.put_links(links);
        self.revision += 1;
        self.edits += 1;
        let after = after(self);
        self.put_places(after);
        match &mut self.batch {
            Some(step) => {
                step.swaps.extend(swaps);
                step.after = after;
            }
            None => {
                let step = Step {
                    swaps,
                    before,
                    after,
                };
                self.history.record(step, run, Instant::now());
            }
        }
        self.reopen();
    }

    /// Where the links that are open or being written begin after some swaps, as bytes of the text.
    fn links_moved(&self, swaps: &[Swap]) -> [Option<usize>; 2] {
        let moved = |p: Pos| {
            swaps.iter().fold(self.lines.offset(p), |at, s| {
                // What comes right before a link moves it.
                let before = s.removed.is_empty() && s.at == at;
                if before {
                    at + s.inserted.len()
                } else {
                    s.moved(at)
                }
            })
        };
        [self.open_link, self.written_link].map(|p| p.map(moved))
    }

    fn put_links(&mut self, links: [Option<usize>; 2]) {
        [self.open_link, self.written_link] = links.map(|at| at.map(|at| self.lines.pos(at)));
    }

    /// All that was done so far, with nothing left to undo.
    pub(crate) fn take_steps(&mut self) -> Vec<Step> {
        self.history.take_steps()
    }

    /// How many swaps the step that is being made has so far. 0 outside of one.
    pub(crate) fn swaps_so_far(&self) -> usize {
        self.batch.as_ref().map_or(0, |s| s.swaps.len())
    }

    /// The swaps that were made last, but for the first few of the step that is being made.
    pub(crate) fn swaps_since(&self, so_far: usize) -> Vec<Swap> {
        match &self.batch {
            Some(step) => step.swaps[so_far..].to_vec(),
            None => self.history.last_swaps().to_vec(),
        }
    }

    /// Makes swaps that are each as they are after those before them. Without `after` caret and selection stay with
    /// their text.
    pub(crate) fn swap_in_turn(&mut self, swaps: Vec<Swap>, after: Option<Places>) {
        let before = self.places();
        let after = after.unwrap_or_else(|| before.moved(&swaps));
        self.swap(swaps, before, Run::Alone, |_| after);
    }

    pub(crate) fn change_between(&mut self, a: Pos, b: Pos, new: &str, run: Run) {
        self.change(self.lines.offset(a)..self.lines.offset(b), new, run, None);
    }

    /// The line ending that a new line gets: the one that lines around the caret have.
    pub(crate) fn newline(&self) -> &'static str {
        let near = self.lines()[..=self.caret.line].iter().rev();
        near.map(Line::ending)
            .find(|e| *e != Ending::None)
            .unwrap_or(Ending::Lf)
            .as_str()
    }

    /// `text` with the line endings of the document.
    pub(crate) fn fitted(&self, text: &str) -> String {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        match self.newline() {
            "\n" => text,
            other => text.replace('\n', other),
        }
    }

    /// Puts text in place of the selection, or at the caret, and the caret behind it. Its line endings become those
    /// of the document. In a cell of a drawn table one line goes into the cell, and more of them below the table.
    pub fn insert(&mut self, text: &str) {
        if self.insert_in_table(text) {
            return;
        }
        self.insert_as(text, Run::Alone);
    }

    fn insert_as(&mut self, text: &str, run: Run) {
        let (a, b) = self.selection_apart().unwrap_or((self.caret, self.caret));
        let text = self.fitted(text);
        if run == Run::Typing {
            self.put_typed(a, b, &text);
        } else {
            self.put(a, b, &text, run);
        }
    }

    /// Puts text in place of what is between two places. The caret stays with the text it is in.
    pub fn replace(&mut self, from: Pos, to: Pos, text: &str) {
        let r = self.offset(from)..self.offset(to).max(self.offset(from));
        let text = self.fitted(text);
        let swap = Swap {
            at: r.start,
            removed: self.lines.slice(r.clone()),
            inserted: text.clone(),
        };
        let after = self.places().moved(&[swap]);
        self.change(r, &text, Run::Alone, Some(after));
    }

    /// Makes all changes in `f` one undo step. An undo, a redo or a change from outside in `f` ends the step and starts
    /// another one.
    pub fn step<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        if self.batch.is_some() {
            return f(self);
        }
        self.begin_step();
        let out = f(self);
        self.end_step();
        out
    }

    /// Makes changes a part of the step that was just made.
    pub(crate) fn also(&mut self, f: impl FnOnce(&mut Self)) {
        if self.batch.is_some() {
            return f(self);
        }
        let Some((step, last)) = self.history.take_last() else {
            return f(self);
        };
        self.batch = Some(step);
        f(self);
        if let Some(mut step) = self.batch.take() {
            self.snap_caret();
            step.after = self.places();
            self.history.put_back(step, last);
        }
    }

    /// For a step that has left the text as it was.
    pub(crate) fn forget_empty_step(&mut self) {
        let swaps = self.history.last_swaps();
        let count = |of: fn(&Swap) -> &str| swaps.iter().map(|s| of(s).len()).sum::<usize>();
        if swaps.is_empty() || count(|s| &s.removed) != count(|s| &s.inserted) {
            return;
        }
        let text = self.text();
        let mut was = text.clone();
        for s in swaps.iter().rev() {
            let (r, old) = s.to_undo();
            was.replace_range(r, old);
        }
        if was == text {
            self.history.drop_last();
        }
    }

    /// Lets typing that follows belong to the step that was just made.
    pub(crate) fn go_on_typing(&mut self) {
        self.history.go_on(Run::Typing, Instant::now());
    }

    fn begin_step(&mut self) {
        let here = self.places();
        self.batch = Some(Step {
            swaps: Vec::new(),
            before: here,
            after: here,
        });
    }

    /// Hands what `step` has gathered to the history. True when a step was being made.
    fn end_step(&mut self) -> bool {
        let Some(mut step) = self.batch.take() else {
            return false;
        };
        self.snap_caret();
        if !step.swaps.is_empty() {
            step.after = self.places();
            self.history.record(step, Run::Alone, Instant::now());
        }
        true
    }

    /// For what needs the whole history: ends the step that is being made, if any, and goes on with a new one.
    fn between_steps<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let in_step = self.end_step();
        let out = f(self);
        if in_step {
            self.begin_step();
        }
        out
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo() || self.batch.as_ref().is_some_and(|s| !s.swaps.is_empty())
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    /// The next typed character starts an undo step of its own.
    pub fn end_undo_run(&mut self) {
        self.history.end_run();
    }

    pub fn undo(&mut self) {
        self.between_steps(Self::undo_step);
    }

    fn undo_step(&mut self) {
        let Some(step) = self.history.undo().cloned() else {
            return;
        };
        let back = step.swaps.iter().rev().map(Swap::to_undo);
        self.lines.splice_all(back, &self.syntax);
        self.edits += 1;
        self.jumped(step.before);
    }

    pub fn redo(&mut self) {
        self.between_steps(Self::redo_step);
    }

    fn redo_step(&mut self) {
        let Some(step) = self.history.redo().cloned() else {
            return;
        };
        self.lines
            .splice_all(step.swaps.iter().map(Swap::to_do), &self.syntax);
        self.edits += 1;
        self.jumped(step.after);
    }

    fn jumped(&mut self, to: Places) {
        self.revision += 1;
        self.put_places(to);
        self.reopen();
    }

    /// Takes over a text that was changed elsewhere. Caret, selection and undo are kept and moved to fit; undo still
    /// takes back only what was done here. True when the text was another one.
    pub fn change_from_outside(&mut self, text: &str) -> bool {
        self.between_steps(|d| d.take_over(text))
    }

    fn take_over(&mut self, text: &str) -> bool {
        let swaps = difference(&self.text(), text);
        if swaps.is_empty() {
            return false;
        }
        let places = self.places().moved(&swaps);
        let links = self.links_moved(&swaps);
        self.history.fit(&swaps);
        self.lines
            .splice_all(swaps.iter().map(Swap::to_do), &self.syntax);
        if self.lines.text() != text {
            // The text that was given counts more than the steps of undo.
            self.lines = Lines::new(text, &self.syntax);
            self.history = History::default();
        }
        self.put_links(links);
        let (follow, before) = (self.follow, self.before);
        self.jumped(places);
        (self.follow, self.before) = (follow, before);
        true
    }

    /// Checks or unchecks the box of a line. Caret, selection and what is open stay.
    pub fn toggle_check(&mut self, line: usize) {
        let Some((at, new)) = self.line(line).and_then(|l| flip_check(l.text())) else {
            return;
        };
        if !matches!(self.lines()[line].kind(), LineKind::Item(_)) {
            return;
        }
        let (places, before, follow) = (self.places(), self.before, self.follow);
        let start = self.lines.offset(Pos::new(line, 0));
        self.change(
            start + at.start..start + at.end,
            new,
            Run::Alone,
            Some(places),
        );
        (self.before, self.follow) = (before, follow);
    }

    pub(crate) fn delete(&mut self, back: bool) {
        // Between the text of a link and what is behind it nothing is to be seen, so nothing is selected there.
        let shows = |(a, b): &(Pos, Pos)| self.without_marks(*a, *b).iter().any(|r| !r.is_empty());
        if let Some((a, b)) = self.widened().filter(shows) {
            return self.remove(a, b, Run::Alone);
        }
        let c = self.outside_link(self.caret, !back);
        let (line, prefix) = (c.line, self.lines()[c.line].prefix());
        if self.is_at_edge(c, !back) {
            if back && !self.as_text && prefix > 0 {
                // The bullet, box, `#` or `>` is hidden here and goes as one.
                let start = self.offset(Pos::new(line, 0));
                let after = Places {
                    caret: start + c.col - prefix,
                    anchor: None,
                };
                return self.change(start..start + prefix, "", Run::Alone, Some(after));
            }
            let first = if back {
                line.checked_sub(1)
            } else {
                Some(line)
            };
            if let Some(first) = first.filter(|f| f + 1 < self.lines().len()) {
                return self.join_with_next(first);
            }
            return self.put_caret(c);
        }
        let other = self.next_place(c, !back);
        let run = if other.line == c.line {
            Run::Deleting
        } else {
            Run::Alone
        };
        let (a, b) = (c.min(other), c.max(other));
        let (all, looks) = self.emptied(a, b);
        if all == (a.col..b.col) {
            return self.remove(a, b, run);
        }
        self.change_between(
            Pos::new(a.line, all.start),
            Pos::new(a.line, all.end),
            "",
            run,
        );
        self.type_with(looks);
    }

    /// The lines that an edit at the caret or of the selection changes.
    fn lines_to_change(&self, edit: &Edit) -> Changed {
        let c = self.caret;
        let (mut first, mut last) = self
            .selection()
            .map_or((c.line, c.line), |(a, b)| (a.line, b.line));
        if self.selection().is_none() {
            let has_mark = self.lines()[c.line].prefix() > 0;
            match edit {
                Edit::Backspace if c.col == 0 || (!has_mark && self.is_at_edge(c, false)) => {
                    first = first.saturating_sub(1);
                }
                Edit::Delete if self.is_at_edge(c, true) => {
                    last = (last + 1).min(self.lines().len() - 1);
                }
                _ => {}
            }
        }
        let start = self.selection().map_or(c, |(a, _)| a);
        let one_line = match edit {
            Edit::Enter | Edit::PasteFormatted(_) => false,
            Edit::Paste(text) => !text.contains(['\n', '\r']),
            _ => true,
        };
        Changed {
            in_front: start.line == first && start.col < self.lines()[first].prefix(),
            first,
            last,
            counted: *edit == Edit::Enter,
            written: one_line && first == last,
            moves: false,
        }
    }

    pub(crate) fn edit(&mut self, edit: Edit) {
        if self.is_formatted() && self.edit_formatted(&edit) {
            return;
        }
        match edit {
            Edit::Insert(c) => {
                let text = &c.to_string();
                if !self.insert_with_looks(text) {
                    self.insert_as(text, Run::Typing);
                }
            }
            // Nothing to paste, or nothing composed, is no reason to delete the selection.
            Edit::Paste(text) if text.is_empty() => {}
            // A word from an input method comes this way too.
            Edit::Paste(text) if self.insert_with_looks(&text) => {}
            Edit::Paste(text) if self.fill_item(&text) || self.paste_at_marks(&text) => {}
            Edit::Paste(text) => self.insert(&text),
            Edit::PasteFormatted(from) => self.paste(&from),
            Edit::Enter => self.enter(),
            Edit::Backspace => self.delete(true),
            Edit::Delete => self.delete(false),
            Edit::ToggleCheck { .. } => {}
        }
    }

    /// Carries out an action. `shape` answers for the drawn text.
    pub fn perform(&mut self, action: Action, shape: &mut dyn Shape) {
        // Any key ends the wait for the pointer to come up.
        let pointing = matches!(
            action,
            Action::Click { .. } | Action::Drag(_) | Action::Release | Action::Scroll(_)
        );
        if !pointing {
            self.pointer_down = false;
        }
        self.snap_caret();
        match action {
            Action::Scroll(_) => return,
            Action::Edit(Edit::ToggleCheck { id }) => {
                if let Some(line) = self.line_with_id(id) {
                    self.toggle_check(line);
                }
            }
            // Text that is on show as it is gets no other changes than those that are made.
            Action::Edit(edit) if self.as_text && edit != Edit::Enter => self.edit(edit),
            Action::Edit(edit) if self.edit_cell(&edit) => {}
            Action::Edit(edit) => {
                let changed = self.lines_to_change(&edit);
                self.noting_enter(&edit, |d| {
                    d.agreeing(Some(&edit), |d| {
                        d.with_numbers(changed, |d| d.edit(edit.clone()));
                    });
                });
            }
            Action::Format(command) => self.agreeing(None, |d| d.format(command)),
            Action::ShowAddress if self.show_address_in_cell(shape) => {}
            Action::ShowAddress => self.show_address(),
            Action::Undo => self.undo(),
            Action::Redo => self.redo(),
            Action::Move(m) => self.motion(m, false, shape),
            Action::Select(m) => self.motion(m, true, shape),
            Action::SelectWord => self.select_word(),
            Action::SelectLine => self.select_line(),
            Action::SelectAll => {
                self.select(Pos::default(), self.end());
                self.follow = false;
            }
            Action::ClearSelection => self.anchor = None,
            Action::Click { at, select } => {
                let (at, before) = shape.at_point(self, at);
                self.anchor = select.then(|| self.anchor.unwrap_or(self.caret));
                self.put_caret(at);
                self.before = before;
                self.pointer_down = true;
                self.history.end_run();
            }
            Action::Drag(at) => {
                if self.pointer_down {
                    let (at, before) = shape.at_point(self, at);
                    self.anchor = self.anchor.or(Some(self.caret));
                    self.put_caret(at);
                    self.before = before;
                }
            }
            Action::Release => {
                self.pointer_down = false;
                if self.anchor == Some(self.caret) {
                    self.anchor = None;
                }
                self.take_whole_tables();
            }
        }
        if !self.pointer_down {
            self.reopen();
        }
    }
}
