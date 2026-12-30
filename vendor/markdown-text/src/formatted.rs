//! The formatted view: no Markdown sign is on show, and the caret stands only where a person would put it. Where hidden
//! signs lie between two letters it is on one side of them, and that says how the next letter looks.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use crate::command::looks_at;
use crate::document::Document;
use crate::drawn::Visible;
use crate::enter::around;
use crate::inline::{LINK, Looks};
use crate::lines::{Line, Pos};
use crate::pieces::{Piece, PieceKind, pieces};
use crate::read::LineKind;
use crate::shown::{Reveal, Shown};

/// How the caret goes through a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sort {
    /// By its letters.
    Text,
    /// By its letters, and none of them is a mark.
    Code,
    /// The first or last line of a block of code.
    Fence,
    /// A rule or an element of the app: before it and behind it.
    Thing,
    /// A table, whose cells have ways of their own, or a line that the app has just claimed, which is on show as it is.
    AsItIs,
}

impl Document {
    /// Whether the view is the formatted one.
    pub fn is_formatted(&self) -> bool {
        !self.as_text && !self.signs_at_caret
    }

    /// Shows the signs of the Markdown that the caret touches, and takes typed signs for Markdown at once. Off, which it
    /// is by itself, no sign is ever on show, and a typed one is a character.
    pub fn set_signs_at_caret(&mut self, on: bool) {
        if self.signs_at_caret != on {
            self.signs_at_caret = on;
            self.reopen();
        }
    }

    pub fn has_signs_at_caret(&self) -> bool {
        self.signs_at_caret
    }

    pub(crate) fn sort(&self, line: usize) -> Sort {
        match self.lines()[line].kind() {
            LineKind::Text | LineKind::Heading(_) | LineKind::Item(_) | LineKind::Quote => {
                Sort::Text
            }
            LineKind::Code => Sort::Code,
            LineKind::Fence => Sort::Fence,
            LineKind::Embed { .. } if self.claimed == Some(line) => Sort::AsItIs,
            LineKind::Rule | LineKind::Embed { .. } => Sort::Thing,
            LineKind::TableHead | LineKind::TableRule | LineKind::TableRow => Sort::AsItIs,
        }
    }

    /// Whether a line is one thing for the caret, which is before or behind it: a rule or an element of the app.
    pub fn is_thing(&self, line: usize) -> bool {
        self.is_formatted() && self.sort(line) == Sort::Thing
    }

    // What is open

    pub(crate) fn reveal_formatted(&self, line: usize) -> Reveal {
        match self.open_link {
            _ if self.is_drawn_table(line) => Reveal::Hidden,
            _ if self.sort(line) == Sort::AsItIs => Reveal::All,
            Some(p) if p.line == line => Reveal::Link(p.col),
            _ => Reveal::Hidden,
        }
    }

    pub(crate) fn reopen_formatted(&mut self) {
        self.claimed = self.claimed.filter(|l| *l == self.caret.line);
        if self.batch.is_none() {
            self.snap_caret();
        }
        self.settle_open_link();
        let line = self.caret.line;
        if self.by_hand.as_ref().is_some_and(|h| h.line != line) {
            self.by_hand = None;
        }
        let shows = self.active && self.reveal_formatted(line) != Reveal::Hidden;
        let block = self.lines()[line].block();
        self.open = shows.then_some((block, self.caret.col));
    }

    // Places

    /// The letters of a line and what is hidden between them. Its own start, such as a bullet, is hidden too.
    pub(crate) fn letters_of(&self, line: usize) -> Visible {
        let l = &self.lines()[line];
        if self.sort(line) != Sort::Text {
            return Visible::new(l.text(), Vec::new());
        }
        self.letters_among(line, l.prefix(), &self.pieces(line))
    }

    /// The same for a line that a table above it made a row of, as it would be without the table.
    pub(crate) fn letters_in_row(&self, line: usize) -> Visible {
        let l = &self.lines()[line];
        let (text, prefix) = (l.text(), l.facts.prefix);
        self.letters_among(
            line,
            prefix,
            &pieces(text, prefix..text.len(), self.syntax()),
        )
    }

    fn letters_among(&self, line: usize, prefix: usize, found: &[Piece]) -> Visible {
        fn gather(all: &[Piece], open: Option<usize>, out: &mut Vec<(Range<usize>, bool)>) {
            for p in all {
                let is_open = matches!(p.kind, PieceKind::Web | PieceKind::Note)
                    && Some(p.open.start) == open;
                if !p.open.is_empty() && !is_open {
                    out.push((p.open.clone(), p.kind == PieceKind::Escape));
                }
                gather(&p.inside, open, out);
                if !p.close.is_empty() && !is_open {
                    out.push((p.close.clone(), false));
                }
            }
        }
        let mut hidden = Vec::new();
        if prefix > 0 {
            hidden.push((0..prefix, false));
        }
        let open = self.open_link.filter(|p| p.line == line).map(|p| p.col);
        gather(found, open, &mut hidden);
        Visible::new(self.lines()[line].text(), hidden)
    }

    /// The place behind the letter before a visible byte, or before the first letter.
    fn behind(&self, line: usize, v: &Visible, at: usize) -> usize {
        let col = v.source(at, at > 0);
        col.max(self.lines()[line].prefix())
    }

    /// The place before the letter that has a visible byte.
    fn before(&self, line: usize, v: &Visible, at: usize) -> usize {
        v.source(at, false).max(self.lines()[line].prefix())
    }

    /// The first and the last place in a line. `None` for one that the caret does not go to.
    pub(crate) fn ends_of(&self, line: usize) -> Option<(Pos, Pos)> {
        let l = &self.lines()[line];
        let len = l.text().len();
        if self.is_drawn_table(line) {
            return self.ends_of_row(line);
        }
        let (first, last) = match self.sort(line) {
            Sort::Text => {
                let v = self.letters_of(line);
                let first = self.before(line, &v, 0);
                (first, self.behind(line, &v, v.text.len()).max(first))
            }
            Sort::Code | Sort::Thing | Sort::AsItIs => (0, len),
            Sort::Fence => {
                let block = l.block();
                let begins = line == block.start;
                let has_code = (block.start + 1..block.end)
                    .next()
                    .is_some_and(|i| self.lines()[i].kind() == LineKind::Code);
                // Above and below the block there may be no other place to go to.
                let before = begins && line == 0;
                let within = begins && !has_code;
                let behind = !begins && line + 1 == self.lines().len();
                match (before, within || behind) {
                    (true, true) => (0, len),
                    (true, false) => (0, 0),
                    (false, true) => (len, len),
                    (false, false) => return None,
                }
            }
        };
        Some((Pos::new(line, first), Pos::new(line, last)))
    }

    /// The place that is nearest in the lines behind or before one.
    pub(crate) fn beyond(&self, line: usize, on: bool) -> Option<Pos> {
        if on {
            (line + 1..self.lines().len()).find_map(|l| Some(self.ends_of(l)?.0))
        } else {
            (0..line).rev().find_map(|l| Some(self.ends_of(l)?.1))
        }
    }

    /// The end of a selection for a place that may be among the hidden signs of a line of text, or within a picture or
    /// fence, which a selection has all of. `begins`: it is the first one of the two ends.
    pub(crate) fn out_of_marks(&self, p: Pos, begins: bool) -> Pos {
        let len = self.lines()[p.line].text().len();
        match self.sort(p.line) {
            Sort::Thing | Sort::Fence if 0 < p.col && p.col < len => {
                Pos::new(p.line, if begins { 0 } else { len })
            }
            // A selection from the start of a line has its bullet or number too.
            Sort::Text if p.col > self.lines()[p.line].prefix() => self.snapped(p),
            _ => p,
        }
    }

    /// Where the caret stands for a place that may be among hidden signs.
    pub(crate) fn snapped(&self, p: Pos) -> Pos {
        let l = &self.lines()[p.line];
        match self.sort(p.line) {
            Sort::AsItIs if self.is_drawn_table(p.line) => self.snapped_in_table(p),
            Sort::Code | Sort::AsItIs => p,
            Sort::Thing if p.col == 0 => p,
            Sort::Thing => Pos::new(p.line, l.text().len()),
            Sort::Fence => match self.ends_of(p.line) {
                Some((first, last)) if p.col == 0 || first == last => first,
                Some((_, last)) => last,
                None => {
                    let begins = p.line == l.block().start;
                    let near = self.beyond(p.line, begins);
                    near.or_else(|| self.beyond(p.line, !begins)).unwrap_or(p)
                }
            },
            Sort::Text => {
                let v = self.letters_of(p.line);
                let within = |(h, backslash): &(Range<usize>, bool)| {
                    (h.start < p.col && p.col < h.end) || (*backslash && p.col == h.end)
                };
                if p.col >= l.prefix() && !v.hidden.iter().any(within) {
                    return p;
                }
                Pos::new(p.line, self.at_letter(p.line, &v, v.of(p.col)))
            }
        }
    }

    /// A place between a backslash and its sign is before both.
    pub(crate) fn before_backslash(&self, p: Pos) -> Pos {
        let hidden = self.letters_of(p.line).hidden;
        let found = hidden.iter().find(|(h, sign)| *sign && h.end == p.col);
        found.map_or(p, |(h, _)| Pos::new(p.line, h.start))
    }

    /// Moves a caret among hidden signs out of them. While one step is made of several changes it may be anywhere, and
    /// a selection has the ends that it was given.
    pub(crate) fn snap_caret(&mut self) {
        let selects = self.anchor.is_some_and(|a| a != self.caret);
        if self.is_formatted() && !selects && !self.pointer_down {
            // Not `put_caret`: the caret has not moved for the person.
            self.caret = self.snapped(self.caret);
            self.anchor = None;
        }
    }

    /// The side that a click chooses: as the letter before the place, and behind a link that ends there.
    fn at_letter(&self, line: usize, v: &Visible, at: usize) -> usize {
        fn link_ending(all: &[Piece], col: usize) -> Option<usize> {
            let p = all
                .iter()
                .find(|p| p.all().start < col && col < p.all().end)?;
            let is_link = matches!(p.kind, PieceKind::Web | PieceKind::Note);
            // Marks may end with the link's words.
            let ends = |p: &Piece| p.text.end == col || ends_inside(&p.inside, col, p.text.end);
            if is_link && ends(p) {
                return Some(p.close.end);
            }
            link_ending(&p.inside, col)
        }
        fn ends_inside(all: &[Piece], col: usize, end: usize) -> bool {
            all.last().is_some_and(|p| {
                p.close.end == end && (p.text.end == col || ends_inside(&p.inside, col, p.text.end))
            })
        }
        let col = self.behind(line, v, at);
        if at == 0 {
            return self.before(line, v, 0);
        }
        let open = self.open_link.filter(|p| p.line == line).map(|p| p.col);
        let end = link_ending(&self.pieces(line), col);
        end.filter(|_| open.is_none()).unwrap_or(col)
    }

    /// The place in the text for one that was pointed at: a byte of the shown line, and whether it was reached from
    /// before. `beyond` is for a place beside the end of the line.
    pub fn place_shown(
        &self,
        line: usize,
        shown: &Shown,
        (at, before): (usize, bool),
        beyond: bool,
    ) -> Pos {
        let place = Pos::new(line, shown.to_source(at, before));
        if self.is_drawn_table(line) {
            return self.snapped_in_table(place);
        }
        let place = match self.sort(line) {
            Sort::Text if self.is_formatted() => {
                let v = self.letters_of(line);
                Pos::new(line, self.at_letter(line, &v, v.of(place.col)))
            }
            Sort::Thing | Sort::Fence if self.is_formatted() => self.snapped(place),
            _ => place,
        };
        if beyond {
            self.outside_link(place, true)
        } else {
            place
        }
    }

    /// The end or start of a line, moved out of the link or code that ends or begins the line there.
    pub(crate) fn outside_box(&self, p: Pos, end: bool) -> Pos {
        if self.sort(p.line) != Sort::Text {
            return p;
        }
        let v = self.letters_of(p.line);
        let edge = if end { v.text.len() } else { 0 };
        if v.of(p.col) != edge {
            return p;
        }
        let open = self.open_link.filter(|o| o.line == p.line).map(|o| o.col);
        let found = self.pieces(p.line);
        let (mut inside, mut col) = (&found[..], p.col);
        while let Some(piece) = inside.iter().find(|x| {
            let r = x.all();
            let within = if end {
                (r.start..r.end).contains(&p.col)
            } else {
                r.start < p.col && p.col <= r.end
            };
            within && v.of(if end { x.text.end } else { x.text.start }) == edge
        }) {
            let is_box = matches!(
                piece.kind,
                PieceKind::Web | PieceKind::Note | PieceKind::Code
            );
            if is_box && Some(piece.open.start) != open {
                col = if end {
                    piece.close.end
                } else {
                    piece.open.start
                };
                break;
            }
            inside = &piece.inside;
        }
        Pos::new(p.line, col)
    }

    // Moving

    /// One letter on or back. The caret is on the side of the letter that it came over.
    pub(crate) fn next_stop(&self, p: Pos, on: bool) -> Pos {
        if self.is_drawn_table(p.line) {
            return self.next_in_table(p, on, false);
        }
        let cross = || self.beyond(p.line, on).unwrap_or(p);
        if matches!(self.sort(p.line), Sort::Thing | Sort::Fence) {
            let ends = self.ends_of(p.line);
            let other = ends.map(|(first, last)| if on { last } else { first });
            return other.filter(|o| *o != p).unwrap_or_else(cross);
        }
        let v = self.letters_of(p.line);
        let at = v.of(p.col);
        let col = if on {
            let next = v.text[at..].graphemes(true).next();
            next.map(|g| self.behind(p.line, &v, at + g.len()))
        } else {
            let last = v.text[..at].graphemes(true).next_back();
            last.map(|g| self.before(p.line, &v, at - g.len()))
        };
        let Some(col) = col else {
            let out = self.outside_box(p, on);
            return if out == p { cross() } else { out };
        };
        Pos::new(p.line, col)
    }

    /// To the end of the next word or the start of the one before.
    pub(crate) fn next_word_stop(&self, p: Pos, on: bool) -> Pos {
        if self.is_drawn_table(p.line) {
            return self.next_in_table(p, on, true);
        }
        if matches!(self.sort(p.line), Sort::Thing | Sort::Fence) {
            return self.next_stop(p, on);
        }
        let v = self.letters_of(p.line);
        let at = v.of(p.col);
        let mut words = v.text.unicode_word_indices();
        let to = if on {
            let end = words.map(|(i, w)| i + w.len()).find(|e| *e > at);
            end.or((at < v.text.len()).then_some(v.text.len()))
        } else {
            let start = words.rfind(|(i, _)| *i < at).map(|(i, _)| i);
            start.or((at > 0).then_some(0))
        };
        let Some(to) = to else {
            return self.next_stop(p, on);
        };
        let col = if on {
            self.behind(p.line, &v, to)
        } else {
            self.before(p.line, &v, to)
        };
        Pos::new(p.line, col)
    }

    /// The word or sign at a place.
    pub(crate) fn word_at_stop(&self, p: Pos) -> Option<Range<usize>> {
        let len = self.lines()[p.line].text().len();
        if self.is_drawn_table(p.line) {
            return self.word_in_table(p);
        }
        if matches!(self.sort(p.line), Sort::Thing | Sort::Fence) {
            return (self.sort(p.line) == Sort::Thing).then_some(0..len);
        }
        let v = self.letters_of(p.line);
        let at = v.of(p.col);
        let mut words = v.text.split_word_bound_indices();
        let (i, w) = words.find(|(i, w)| at < i + w.len())?;
        Some(self.before(p.line, &v, i)..self.behind(p.line, &v, i + w.len()))
    }

    // Looks

    /// The places between two letters, from the one behind the first to the one before the second.
    pub(crate) fn sides(&self, line: usize, v: &Visible, at: usize) -> Vec<usize> {
        let prefix = self.lines()[line].prefix();
        let mut col = v.source(at, true);
        let mut out = vec![col];
        for (h, backslash) in &v.hidden {
            if h.start == col && !backslash {
                col = h.end;
                out.push(col);
            }
        }
        out.retain(|c| *c >= prefix);
        if out.is_empty() {
            out.push(prefix);
        }
        out
    }

    /// Puts the caret between two letters where the next one has some looks, or asks for them where no side has. `link`
    /// is for a place in the words of a web link.
    pub(crate) fn put_at_letter(&mut self, line: usize, at: usize, looks: Looks, link: bool) {
        let v = self.letters_of(line);
        let at = v.text.floor_char_boundary(at);
        let found = self.pieces(line);
        let sides = self.sides(line, &v, at);
        let link = if link { LINK } else { 0 };
        let of = |c: &usize| looks_at(&found, *c);
        let in_note = |c: &usize| {
            let chain = around(&found, *c);
            chain.iter().any(|p| p.kind == PieceKind::Note)
        };
        let has = |want: Looks| sides.iter().find(|c| of(c) == want && !in_note(c));
        let same_link = sides.iter().find(|c| of(c) & LINK == link && !in_note(c));
        let col = has(looks | link).or(same_link).copied();
        let col = col.unwrap_or(sides[0]);
        self.put_caret(Pos::new(line, col));
        self.ask_for(looks);
    }

    /// Notes the looks of the next letter, if they are not those of the caret's side.
    pub(crate) fn ask_for(&mut self, looks: Looks) {
        self.typing = None;
        self.typing = (self.looks_to_type() != looks).then_some(looks);
    }

    /// Whether the caret is in the words of a web link, where the next letter goes into them.
    pub(crate) fn is_in_label(&self) -> bool {
        looks_at(&self.pieces(self.caret.line), self.caret.col) & LINK != 0
    }

    /// Turns a look on or off for the next letter.
    pub(crate) fn turn(&mut self, look: Looks) {
        let (c, looks, link) = (self.caret, self.looks_to_type() ^ look, self.is_in_label());
        if self.sort(c.line) != Sort::Text {
            return self.ask_for(looks);
        }
        let at = self.letters_of(c.line).of(c.col);
        let (spaces, by_hand, follow) = (self.spaces, self.by_hand.take(), self.take_follow());
        self.put_at_letter(c.line, at, looks, link);
        self.by_hand = by_hand;
        self.spaces = if self.typing.is_some() { spaces } else { 0 };
        if follow {
            self.show_caret();
        }
    }

    /// Whether the line has no letters.
    pub(crate) fn is_blank(l: &Line) -> bool {
        l.kind() == LineKind::Text && l.text().trim().is_empty()
    }
}
