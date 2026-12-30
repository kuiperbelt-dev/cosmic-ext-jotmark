//! Where each line of the document is drawn: its shaped text, its height, and the scroll place. Only lines near the
//! visible part are shaped; the others have a guessed height until they come near.
//!
//! Heights are kept still when a line opens. The line of an embedded element opens within the element's own place; a
//! line that needs another row for its Markdown takes it from the next empty lines, so that only what stands before
//! those moves; and whatever does change moves the text on the other side of the caret's line, which keeps its place.

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use cosmic::iced::{Point, Rectangle, Size, Vector};
use markdown_text::{Document, Line, LineKind, Pos, Reveal, Shape, Shown, show};

use crate::look::{Look, ROW, size};
use crate::shaped::{Chunks, Shaped};

/// Room between the caret's row and the edge of the visible part.
const EDGE: f32 = 4.0;
/// Empty room below the text where the editor fills its place.
const TAIL: f32 = 2.0 * ROW;
/// An element at least this tall stays in view while its line is open, with the line drawn over its top.
const TALL: f32 = 3.0 * ROW;

/// A length in quarters of a pixel. Places are sums and differences of such lengths, which are exact: a row that is half a
/// pixel down is drawn on the same pixel whichever way the text was scrolled there.
pub(crate) fn quarter(length: f32) -> f32 {
    (length * 4.0).round() / 4.0
}

#[derive(Default)]
pub(crate) struct LineView {
    id: u64,
    shaped: Option<Rc<Shaped>>,
    /// How much of the Markdown is on show in `shaped`.
    reveal: Option<Reveal>,
    /// Height of the text as it is shown.
    text: f32,
    /// Height of the text with its Markdown hidden, for a line that shows some.
    closed: Option<f32>,
    /// Height of the element drawn for the line, once it is known.
    element: Option<f32>,
    /// The cells of a row of a drawn table, and whether the caret was in one of them.
    pub cells: Vec<Rc<Shaped>>,
    pub has_caret: bool,
}

/// How much room is between two lines.
pub type Gaps = fn(&Line, &Line) -> f32;

/// Something drawn as a widget within the text.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Part {
    pub line: usize,
    pub id: u64,
    pub x: f32,
    pub kind: PartKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PartKind {
    Check(bool),
    Embed,
}

#[derive(Default)]
pub(crate) struct View {
    pub(crate) lines: Vec<LineView>,
    /// Shaped lines asked for lately, so that a move and the layout after it shape a line once.
    recent: Vec<(u64, Rc<Shaped>)>,
    chunks: Chunks,
    revision: Option<u64>,
    edits: u64,
    look: Option<Look>,
    pub(crate) width: f32,
    /// Height of the visible part.
    pub height: f32,
    /// As tall as the text.
    grows: bool,
    /// In quarters of a pixel, as all heights.
    pub scroll: f32,
    /// What turns of the wheel have left over of a quarter.
    rest: f32,
    tops: Vec<f32>,
    /// The part of a line's height that is empty room below it.
    below: Vec<f32>,
    gaps: Option<Gaps>,
    /// Whether notes and tags are links in the shaped lines.
    links: (bool, bool),
    /// Whether a plain first line is drawn as a title, and the id of the line that is.
    titled: bool,
    title: Option<u64>,
    /// The line that keeps its place in view while heights change, and that place.
    hold: Option<(usize, f32)>,
    /// The caret is to be brought into view.
    follow: bool,
    /// The line that the next layout puts at a height of the visible part, whatever was in view before.
    go_to: Option<(usize, f32)>,
}

/// What `relayout` lays the text out in.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Room {
    pub size: Size,
    pub grows: bool,
    pub look: Look,
    pub gaps: Option<Gaps>,
    pub titled: bool,
}

impl View {
    pub(crate) fn look(&self) -> Look {
        self.look.unwrap_or_else(Look::now)
    }

    /// What a line looks like. Its kind stays what it is.
    fn look_of(&self, line: &Line) -> LineKind {
        if self.title == Some(line.id()) {
            LineKind::Heading(1)
        } else {
            line.kind()
        }
    }

    /// Finds the line that is drawn as the title: the first, if it is plain text.
    fn find_title(&mut self, document: &Document) {
        let first = document.lines().first();
        let plain = |l: &&Line| l.kind() == LineKind::Text && !l.text().trim().is_empty();
        let on = self.titled && !document.is_as_text();
        let title = first.filter(|_| on).filter(plain).map(Line::id);
        let was = std::mem::replace(&mut self.title, title);
        if was != title {
            // Those that stay have another height now, also where they are out of view.
            let changed = |l: &&mut LineView| was == Some(l.id) || title == Some(l.id);
            for l in self.lines.iter_mut().filter(changed) {
                l.shaped = None;
                l.text = 0.0;
            }
        }
    }

    /// Follows the lines of the document after a change.
    pub fn sync(&mut self, document: &Document) {
        self.find_title(document);
        // No line of another document has the id of one here.
        let first = self.lines.first().map(|l| l.id);
        if self.revision == Some(document.revision())
            && self.lines.len() == document.lines().len()
            && first == document.lines().first().map(Line::id)
        {
            return;
        }
        // Whether all that changed since was done here, and nothing outside. Another document may count from less.
        let since = document.revision().checked_sub(self.revision.unwrap_or(0));
        let here = since.is_some() && document.edits().checked_sub(self.edits) == since;
        self.revision = Some(document.revision());
        self.edits = document.edits();
        let new = document.lines();
        let old = std::mem::take(&mut self.lines);
        let front = old
            .iter()
            .zip(new)
            .take_while(|(a, b)| a.id == b.id())
            .count();
        let most = old.len().min(new.len()) - front;
        let back = old
            .iter()
            .rev()
            .zip(new.iter().rev())
            .take(most)
            .take_while(|(a, b)| a.id == b.id())
            .count();
        let moved: HashMap<u64, usize> = old[front..old.len() - back]
            .iter()
            .enumerate()
            .map(|(i, l)| (l.id, front + i))
            .collect();
        let (count, changed) = (old.len(), front..old.len() - back);
        let was = move |i: usize| {
            if i < front {
                Some(i)
            } else if i >= new.len() - back {
                Some(i + count - new.len())
            } else {
                // The first changed line stands for the one that was there.
                let same = moved.get(&new[i].id()).copied();
                same.or((i == front && !changed.is_empty()).then_some(front))
            }
        };
        self.hold = if here {
            // What stands above an edit stays where it is, also when the caret's line moves on.
            let still = |i: usize| if i == front { Some(i) } else { was(i) };
            self.keep(document.caret().line.min(front), new.len(), &still)
        } else {
            self.keep(document.caret().line, new.len(), &was)
        };
        let mut old: Vec<Option<LineView>> = old.into_iter().map(Some).collect();
        let front_line = |i| i == front;
        self.lines = new
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let before = was(i).and_then(|j| old[j].take());
                match before {
                    Some(v) if v.id == l.id() => v,
                    // A guess for the height of a line that was changed is what it was.
                    Some(v) if front_line(i) => LineView {
                        id: l.id(),
                        text: v.text,
                        element: v.element,
                        ..LineView::default()
                    },
                    _ => LineView {
                        id: l.id(),
                        ..LineView::default()
                    },
                }
            })
            .collect();
        self.sum(document);
        self.settle_scroll();
    }

    /// The line to hold still: the caret's, or the nearest one above it that was there before, or the first in view.
    /// `was` gives the place that a line had when `tops` was made.
    fn keep(
        &self,
        caret: usize,
        count: usize,
        was: &dyn Fn(usize) -> Option<usize>,
    ) -> Option<(usize, f32)> {
        if self.tops.len() < 2 {
            return None;
        }
        let place = |i: usize| {
            let y = self.tops[was(i)?] - self.scroll;
            (y > -ROW && y < self.height).then_some((i, y))
        };
        let above = (0..=caret.min(count - 1)).rev().take(64);
        above.into_iter().find_map(place).or_else(|| {
            let first = self.between(0.0, self.height).start;
            (first.saturating_sub(64)..count).take(256).find_map(place)
        })
    }

    fn settle_scroll(&mut self) {
        if let Some((line, y)) = self.hold {
            self.scroll = self.tops[line] - y;
        }
        self.scroll = self.scroll.clamp(0.0, self.most_scroll());
    }

    pub fn scroll_by(&mut self, pixels: f32) {
        let by = quarter(pixels + self.rest);
        self.rest = if by.is_finite() {
            self.rest + pixels - by
        } else {
            0.0
        };
        self.scroll = (self.scroll + by).clamp(0.0, self.most_scroll());
    }

    pub fn most_scroll(&self) -> f32 {
        let tail = if self.grows { 0.0 } else { TAIL };
        quarter(self.total() + tail - self.height).max(0.0)
    }

    /// Height of all of the text.
    pub fn total(&self) -> f32 {
        self.tops.last().copied().unwrap_or(0.0)
    }

    pub fn follow(&mut self) {
        self.go_to = None;
        self.follow = true;
    }

    /// The first line in view and how much of it is above the edge.
    pub fn first_in_view(&self) -> (usize, f32) {
        if let Some((line, y)) = self.go_to {
            return (line, -y);
        }
        if self.tops.len() < 2 {
            return (0, 0.0);
        }
        let line = self.between(0.0, self.height).start;
        (line, self.scroll - self.tops[line])
    }

    /// Puts a line first in view at the next layout.
    pub fn go_to(&mut self, line: usize, above: f32) {
        self.follow = false;
        self.go_to = Some((line, quarter(-above)));
    }

    // Heights

    fn guess(&self, line: &Line) -> f32 {
        let (text, row) = size(self.look_of(line));
        // Letters are about half as wide as they are tall.
        let rows = line.text().len() as f32 * text * 0.485 / self.width.max(40.0);
        rows.ceil().max(1.0) * row
    }

    fn is_open(&self, document: &Document, line: usize) -> bool {
        document.reveal(line) != Reveal::Hidden
    }

    /// Height of the text of a line and of the element below it, or behind it when `over` says so.
    fn heights(&self, document: &Document, i: usize) -> (f32, f32) {
        let (line, v) = (&document.lines()[i], &self.lines[i]);
        let open = self.is_open(document, i);
        let text = || {
            if v.shaped.is_some() || v.text > 0.0 {
                v.text
            } else if document.draws_cells(i) {
                self.row_of_cells(line.kind(), ROW)
            } else {
                self.guess(line)
            }
        };
        match line.kind() {
            _ if document.is_as_text() => (text(), 0.0),
            LineKind::Embed { height } => {
                let element = v.element.unwrap_or(quarter(height));
                (0.0, if open { element.max(text()) } else { element })
            }
            LineKind::TableRule if !open => (0.0, 0.0),
            _ => (text(), 0.0),
        }
    }

    /// How much taller the open lines are than they were closed.
    fn growth(&self, document: &Document) -> f32 {
        let open = document.open_lines();
        if document.is_as_text() || open.is_empty() {
            return 0.0;
        }
        let height = |i| self.heights(document, i).0;
        match document.lines()[open.start].kind() {
            LineKind::Embed { .. } => 0.0,
            _ => open
                .map(|i| self.lines[i].closed.map_or(0.0, |c| height(i) - c))
                .sum(),
        }
    }

    fn sum(&mut self, document: &Document) {
        let mut tops = std::mem::take(&mut self.tops);
        let mut below = std::mem::take(&mut self.below);
        tops.clear();
        below.clear();
        let mut next = document.lines().iter().skip(1);
        let open = document.open_lines();
        let mut growth = self.growth(document);
        let mut y = 0.0;
        for (i, line) in document.lines().iter().enumerate() {
            tops.push(y);
            let (text, element) = self.heights(document, i);
            let mut height = text + element;
            if growth < 0.0 && i + 1 == open.end {
                height -= growth;
                growth = 0.0;
            } else if growth > 0.0
                && i >= open.end
                && line.kind() == LineKind::Text
                && line.text().trim().is_empty()
            {
                let less = growth.min(height);
                height -= less;
                growth -= less;
            }
            let gap = match (self.gaps, next.next()) {
                (Some(gaps), Some(next)) if i + 1 == line.block().end => gaps(line, next),
                _ => 0.0,
            };
            let gap = if gap.is_finite() {
                quarter(gap.max(0.0))
            } else {
                0.0
            };
            below.push(gap);
            y += height + gap;
        }
        tops.push(y);
        self.tops = tops;
        self.below = below;
    }

    /// Lines with any part between two heights of the visible part.
    pub fn between(&self, from: f32, to: f32) -> Range<usize> {
        let a = self
            .tops
            .partition_point(|t| *t <= from + self.scroll)
            .max(1)
            - 1;
        let b = self.tops.partition_point(|t| *t < to + self.scroll);
        a..b.clamp(a, self.tops.len().saturating_sub(1).max(a))
    }

    fn near(&self) -> Range<usize> {
        self.between(-self.height / 2.0, self.height * 1.5)
    }

    /// The top of a line in the visible part.
    pub fn top(&self, line: usize) -> f32 {
        self.tops[line] - self.scroll
    }

    /// The bottom of a line in the visible part, without the room below it.
    pub fn bottom(&self, line: usize) -> f32 {
        self.top(line + 1) - self.below[line]
    }

    /// Top and bottom of a line in the visible part.
    pub fn place(&self, line: usize) -> Option<(f32, f32)> {
        (line < self.below.len()).then(|| (self.top(line), self.bottom(line)))
    }

    /// Whether the open line of an element is drawn over it, and not in its place.
    pub fn over(&self, line: usize) -> bool {
        self.lines[line].element.is_none_or(|h| h >= TALL)
    }

    /// The top of a line's text in the visible part.
    pub fn text_top(&self, document: &Document, line: usize) -> f32 {
        let top = self.top(line);
        if matches!(document.lines()[line].kind(), LineKind::Embed { .. })
            && !document.is_as_text()
            && !self.over(line)
        {
            let room = self.bottom(line) - top;
            return top + ((room - self.lines[line].text) / 2.0).max(0.0).floor();
        }
        top
    }

    pub fn shaped(&self, line: usize) -> Option<&Shaped> {
        self.lines[line].shaped.as_deref()
    }

    // Shaping

    pub(crate) fn shape(&mut self, line: &Line, shown: &Shown) -> Rc<Shaped> {
        let kind = self.look_of(line);
        let look = self.look();
        let width = match shown.cell {
            Some(cell) => self.cell_width(cell, &look),
            None => self.width,
        };
        let same = |s: &Shaped| s.shown == *shown && s.kind == kind;
        let known = self
            .recent
            .iter()
            .find(|(id, s)| *id == line.id() && same(s));
        if let Some((_, s)) = known {
            return s.clone();
        }
        let s = Rc::new(Shaped::new(
            line,
            kind,
            shown.clone(),
            width,
            &look,
            &mut self.chunks,
        ));
        if self.recent.len() >= 8 {
            self.recent.remove(0);
        }
        self.recent.push((line.id(), s.clone()));
        s
    }

    /// Brings a line's shaped text up to date. True when a height changed.
    fn update_line(&mut self, document: &Document, i: usize) -> bool {
        let line = &document.lines()[i];
        let reveal = document.reveal(i);
        if document.draws_cells(i) {
            let height = self.shape_cells(document, i);
            let v = &mut self.lines[i];
            (v.shaped, v.closed) = (None, None);
            return std::mem::replace(&mut v.text, height) != height;
        }
        let drawn = matches!(line.kind(), LineKind::Embed { .. } | LineKind::TableRule);
        if drawn && reveal == Reveal::Hidden {
            let v = &mut self.lines[i];
            (v.text, v.closed) = (0.0, None);
            return v.shaped.take().is_some();
        }
        let v = &self.lines[i];
        let kind = self.look_of(line);
        let same = |s: &Shaped| s.kind == kind;
        if v.reveal == Some(reveal) && v.shaped.as_deref().is_some_and(same) {
            return false;
        }
        let shown = document.shown(i);
        let same = |s: &Shaped| s.shown == shown && s.kind == kind;
        if v.shaped.as_deref().is_some_and(same) {
            self.lines[i].reveal = Some(reveal);
            return false;
        }
        let shaped = self.shape(line, &shown);
        let closed = match reveal {
            Reveal::At(..) | Reveal::Link(_) if !drawn => {
                let shut = show(line, Reveal::Hidden, document.syntax());
                (shut != shown).then(|| self.shape(line, &shut).height())
            }
            Reveal::All if !document.is_as_text() => match line.kind() {
                LineKind::TableRule => Some(0.0),
                LineKind::TableHead | LineKind::TableRow => Some(self.shape_cells(document, i)),
                _ => None,
            },
            _ => None,
        };
        let v = &mut self.lines[i];
        let height = shaped.height();
        let changed = v.shaped.is_none() || v.text != height || v.closed != closed;
        v.text = height;
        v.closed = closed;
        v.shaped = Some(shaped);
        v.reveal = Some(reveal);
        changed
    }

    /// Brings the lines near the visible part up to date and picks the scroll place.
    pub fn relayout(&mut self, document: &mut Document, room: Room) {
        self.titled = room.titled;
        self.sync(document);
        if self.hold.is_none() {
            self.hold = self.keep(document.caret().line, self.lines.len(), &Some);
        }
        if self.width != room.size.width || self.look != Some(room.look) {
            self.width = room.size.width;
            self.look = Some(room.look);
            self.recent.clear();
            self.chunks.clear();
            for l in &mut self.lines {
                l.shaped = None;
                l.text = 0.0;
                l.element = None;
                l.cells.clear();
            }
        }
        let links = (document.syntax().note_links, document.syntax().tags);
        if self.links != links {
            self.links = links;
            for l in &mut self.lines {
                l.reveal = None;
                l.cells.clear();
            }
        }
        self.gaps = room.gaps;
        self.grows = room.grows;
        // A press must not move the text under the pointer.
        if document.take_follow() && !document.pointer_is_down() {
            self.follow = true;
        }
        if let Some((line, y)) = self.go_to.take() {
            self.hold = Some((line.min(self.lines.len() - 1), y));
        }
        for _ in 0..8 {
            self.sum(document);
            self.height = if room.grows {
                self.total().min(room.size.height)
            } else {
                room.size.height
            };
            self.settle_scroll();
            let mut changed = false;
            if self.follow {
                changed |= self.update_line(document, document.caret().line);
                let c = self.caret(document);
                if c.y < EDGE {
                    self.scroll += c.y - EDGE;
                } else if c.y + c.height > self.height - EDGE {
                    self.scroll += quarter(c.y + c.height - self.height + EDGE);
                }
                self.scroll = self.scroll.clamp(0.0, self.most_scroll());
            }
            let near = if self.height.is_finite() {
                self.near()
            } else {
                0..self.lines.len()
            };
            for i in near {
                changed |= self.update_line(document, i);
            }
            if !changed {
                break;
            }
        }
    }

    /// Ends a layout: what is in view now is what the next one keeps.
    pub fn settle(&mut self) {
        self.follow = false;
        self.hold = None;
    }

    /// The caret in the visible part.
    pub fn caret(&self, document: &Document) -> Rectangle {
        let at = document.caret();
        let y = self.text_top(document, at.line);
        if document.is_thing(at.line) {
            // Beside a rule or an element it is as tall as that, like beside a letter.
            let (top, bottom) = (self.top(at.line), self.bottom(at.line));
            let x = if at.col == 0 { 0.0 } else { self.width - 1.0 };
            let size = Size::new(1.0, (bottom - top).max(1.0));
            return Rectangle::new(Point::new(x, top), size);
        }
        if document.draws_cells(at.line)
            && let Some((place, s)) = self.cells(document, at.line).nth(document.column_at(at))
        {
            return s.caret(s.shown.to_shown(at.col), document.caret_before()) + place;
        }
        match self.shaped(at.line) {
            Some(s) => {
                let r = s.caret(s.shown.to_shown(at.col), document.caret_before());
                Rectangle { y: r.y + y, ..r }
            }
            None => Rectangle::new(Point::new(0.0, y), Size::new(1.0, ROW)),
        }
    }

    /// What is behind the text between two places, in the visible part.
    pub fn behind(&self, document: &Document, from: Pos, to: Pos) -> Vec<Rectangle> {
        let mut out = Vec::new();
        let seen = self.between(0.0, self.height);
        for i in seen.start.max(from.line)..seen.end.min(to.line + 1) {
            let len = document.lines()[i].text().len();
            let is_part = (i == from.line && from.col > 0) || (i == to.line && to.col < len);
            if document.draws_cells(i) && is_part {
                for (place, s) in self.cells(document, i) {
                    let a = if i == from.line { from.col } else { 0 };
                    let b = if i == to.line { to.col } else { len };
                    let bytes = s.shown.to_shown(a)..s.shown.to_shown(b);
                    out.extend(s.behind(bytes).into_iter().map(|r| r + place));
                }
                continue;
            }
            let Some(s) = self.shaped(i) else {
                // A row of a drawn table and an element are covered as a whole.
                let (a, b) = (self.top(i), self.bottom(i));
                if b > a && (i > from.line || from.col == 0) {
                    out.push(Rectangle::new(
                        Point::new(0.0, a),
                        Size::new(self.width, b - a),
                    ));
                }
                continue;
            };
            let a = if i == from.line {
                s.shown.to_shown(from.col)
            } else {
                0
            };
            let b = if i == to.line {
                s.shown.to_shown(to.col)
            } else {
                s.shown.text.len()
            };
            let top = self.text_top(document, i);
            out.extend(
                s.behind(a..b)
                    .into_iter()
                    .map(|r| Rectangle { y: r.y + top, ..r }),
            );
        }
        out
    }

    // Widgets in the text

    pub fn parts(&self, document: &Document) -> Vec<Part> {
        if document.is_as_text() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for i in self.near() {
            let line = &document.lines()[i];
            let open = self.is_open(document, i);
            let (x, kind) = match line.kind() {
                LineKind::Item(item) => match (item.check, self.shaped(i)) {
                    (Some(done), Some(s)) if s.shown.lead => (s.lead, PartKind::Check(done)),
                    _ => continue,
                },
                LineKind::Embed { .. } if !open || self.over(i) => (0.0, PartKind::Embed),
                _ => continue,
            };
            out.push(Part {
                line: i,
                id: line.id(),
                x,
                kind,
            });
        }
        out
    }

    /// Notes the real height of an element. True when the layout used another one.
    pub fn measured(&mut self, part: &Part, height: f32) -> bool {
        if matches!(part.kind, PartKind::Check(_)) {
            return false;
        }
        let height = if height.is_finite() {
            quarter(height)
        } else {
            0.0
        };
        let v = &mut self.lines[part.line];
        v.element.replace(height) != Some(height)
    }

    // Pointing

    /// The line at a height of the visible part.
    fn line_at(&self, y: f32) -> usize {
        let y = y + self.scroll;
        let count = self.lines.len();
        let mut i = self.tops.partition_point(|t| *t <= y).clamp(1, count) - 1;
        // Lines without a height of their own belong to the one before them.
        while i > 0 && self.tops[i] + self.below[i] == self.tops[i + 1] {
            i -= 1;
        }
        i
    }

    /// The place in the text exactly under a point: `None` beside the text and on an element.
    pub fn text_under(&self, document: &Document, at: Point) -> Option<Pos> {
        let i = self.line_at(at.y);
        let (place, s) = match self.cell_near(document, i, at.x) {
            Some(cell) => cell,
            None => {
                let top = Vector::new(0.0, self.text_top(document, i));
                (top, self.shaped(i)?)
            }
        };
        let bottom = self.bottom(i);
        let (is_below, at) = (at.y >= bottom, at - place);
        let y = at.y;
        if y < 0.0 || is_below || !s.covers(at.x, y) {
            return None;
        }
        let (hit, before) = s.hit(s.row_at(y), at.x);
        Some(Pos::new(i, s.shown.to_source(hit, before)))
    }
}

impl Shape for View {
    fn rows(&mut self, line: &Line, shown: &Shown) -> Vec<Range<usize>> {
        self.shape(line, shown).row_bytes()
    }

    fn x(&mut self, line: &Line, shown: &Shown, row: usize, at: usize) -> f32 {
        let s = self.shape(line, shown);
        self.left(&s) + s.x(row, at)
    }

    fn hit(&mut self, line: &Line, shown: &Shown, row: usize, x: f32) -> (usize, bool) {
        let s = self.shape(line, shown);
        s.hit(row, x - self.left(&s))
    }

    fn column(&mut self, columns: usize, x: f32) -> usize {
        self.column_under(columns, x)
    }

    fn right_to_left(&mut self, line: &Line, shown: &Shown) -> bool {
        self.shape(line, shown).right_to_left
    }

    fn line_top(&self, line: usize) -> f32 {
        self.tops.get(line).copied().unwrap_or(0.0)
    }

    fn page(&self) -> f32 {
        self.height
    }

    fn row_height(&self) -> f32 {
        ROW
    }

    fn at_point(&mut self, document: &Document, at: markdown_text::Point) -> (Pos, bool) {
        let at = Point::new(at.x, at.y);
        if !self.grows && at.y + self.scroll >= self.total() {
            return (document.end(), false);
        }
        let i = self.line_at(at.y);
        let line = &document.lines()[i];
        let open = self.is_open(document, i);
        if document.is_thing(i) {
            let behind = at.x > self.width / 2.0;
            let col = if behind { line.text().len() } else { 0 };
            return (Pos::new(i, col), false);
        }
        if matches!(line.kind(), LineKind::Embed { .. }) && !open {
            return (Pos::new(i, 0), false);
        }
        let (shaped, corner) = if document.draws_cells(i) {
            // The rows of cells may not have been shaped since the last change.
            self.shape_cells(document, i);
            let Some((corner, _)) = self.cell_near(document, i, at.x) else {
                return (Pos::new(i, 0), false);
            };
            let column = self.column_under(document.columns(i), at.x);
            (self.lines[i].cells[column].clone(), corner)
        } else {
            let corner = Vector::new(0.0, self.text_top(document, i));
            (self.shape(line, &document.shown(i)), corner)
        };
        let at = at - corner;
        let row = shaped.row_at(at.y);
        let (hit, before) = shaped.hit(row, at.x);
        // Beside the text a click means the end of the line and not that of a link there.
        let beyond = hit == shaped.shown.text.len() && at.x > shaped.x(row, hit) + 1.0;
        let place = document.place_shown(i, &shaped.shown, (hit, before), beyond);
        (place, before)
    }
}
