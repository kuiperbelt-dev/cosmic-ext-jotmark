//! What Enter does: a new line, with the next bullet in a list. Marks around the caret are closed at the end of the
//! first line and opened again on the second, because no mark goes on over the end of a line. And what becomes of marks
//! that are left without a text.

use std::ops::Range;

use crate::command::looks_at;
use crate::document::Document;
use crate::history::{Places, Run};
use crate::inline::{Escaping, Kind, LINK, Letter, Letters, Looks, look_of};
use crate::limit::Limit;
use crate::lines::Pos;
use crate::list::{Continue, continue_list};
use crate::notes::parted;
use crate::pieces::{Piece, PieceKind};
use crate::read::LineKind;

/// A piece in two halves, for two lines.
pub(crate) struct Halves {
    /// The bytes of the line that they take the place of.
    gone: Range<usize>,
    first: String,
    second: String,
}

/// The pieces around a byte, the outermost first.
pub(crate) fn around(all: &[Piece], col: usize) -> Vec<&Piece> {
    let mut out = Vec::new();
    let mut inside = all;
    while let Some(p) = inside
        .iter()
        .find(|p| p.all().start < col && col < p.all().end)
    {
        out.push(p);
        inside = &p.inside;
    }
    out
}

/// A letter in two, for a link to a note, a tag or an address with the caret in it.
pub(crate) fn cut(
    l: &Letter,
    line: &str,
    col: usize,
    piece: Option<&Piece>,
) -> (Option<Letter>, Option<Letter>) {
    let half = |source: Range<usize>| {
        Some(Letter {
            text: line[source.clone()].to_string(),
            source,
            ..l.clone()
        })
    };
    match piece {
        Some(p) if p.kind == PieceKind::Note => {
            let part = |text: String| (!text.is_empty()).then(|| Letter { text, ..l.clone() });
            let [first, second] = parted(line, p, col);
            (part(first), part(second))
        }
        _ => (half(l.source.start..col), half(col..l.source.end)),
    }
}

impl Document {
    pub(crate) fn enter(&mut self) {
        let asked = self.typing.map(|t| t & !LINK);
        let looks = self.new_line().or(asked);
        if let Some(looks) = looks {
            self.type_with(looks);
        }
    }

    /// The looks of what is typed next at the caret.
    pub(crate) fn looks_to_type(&self) -> Looks {
        let here = || {
            let found = self.part_at_caret();
            found.map_or(0, |(_, found)| looks_at(&found, self.caret.col))
        };
        self.typing.unwrap_or_else(here) & !LINK
    }

    /// Asks for looks that the text at the caret does not have.
    pub(crate) fn type_with(&mut self, looks: Looks) {
        self.typing = None;
        let can = self.part_at_caret().is_some();
        self.typing = (can && self.looks_to_type() != looks).then_some(looks);
    }

    /// The bytes that go when all goes between two places of a line: with them the marks that have nothing else around
    /// them, and the looks that those gave.
    pub(crate) fn emptied(&self, a: Pos, b: Pos) -> (Range<usize>, Looks) {
        let (mut gone, mut looks) = (a.col..b.col, 0);
        if self.as_text || a.line != b.line || gone.is_empty() {
            return (gone, looks);
        }
        let found = self.pieces(a.line);
        for p in around(&found, a.col).iter().rev() {
            let sign = p.kind == PieceKind::Escape;
            if p.text != gone || sign || self.is_open_link(a.line, p) {
                break;
            }
            looks |= look_of(p.kind) & !LINK;
            gone = p.all();
        }
        (gone, looks)
    }

    /// Whether a piece is a link that is on show as text.
    pub(crate) fn is_open_link(&self, line: usize, p: &Piece) -> bool {
        let drawn = || self.drawn_links(line);
        matches!(p.kind, PieceKind::Web | PieceKind::Note)
            && drawn().iter().all(|d| d.open.start != p.open.start)
    }

    /// The looks that go on from the first line to the second, where marks were closed and opened again.
    fn new_line(&mut self) -> Option<Looks> {
        let line = &self.lines()[self.caret.line];
        let in_text = self.selection().is_none()
            && self.caret.col >= line.prefix()
            && matches!(line.kind(), LineKind::Item(_));
        let start = match in_text.then(|| continue_list(line.text())).flatten() {
            Some(Continue::End) => {
                let from = Pos::new(self.caret.line, 0);
                let to = Pos::new(self.caret.line, line.text().len());
                self.change_between(from, to, "", Run::Alone);
                return None;
            }
            Some(Continue::With(start)) => start,
            None => String::new(),
        };
        self.step(|d| {
            if let Some((a, b)) = d.widened() {
                d.remove(a, b, Run::Alone);
            }
            let Some(halves) = d.halves() else {
                d.insert(&format!("\n{start}"));
                return None;
            };
            let looks = d.looks_to_type();
            d.put_halves(halves, &start);
            Some(looks)
        })
    }

    pub(crate) fn put_halves(&mut self, h: Halves, start: &str) {
        let line = self.caret.line;
        let from = self.offset(Pos::new(line, 0));
        let between = format!("{}{start}", self.newline());
        let new = format!("{}{between}{}", h.first, h.second);
        let caret = from + h.gone.start + h.first.len() + between.len();
        let after = Places {
            caret,
            anchor: None,
        };
        let gone = from + h.gone.start..from + h.gone.end;
        self.change(gone, &new, Run::Alone, Some(after));
        // Into the marks that begin there, but not into a link: what is typed before its first letter is no part of it.
        let mut col = self.caret.col;
        let found = self.pieces(self.caret.line);
        let mut inside = &found[..];
        while let Some(p) = inside.iter().find(|p| p.open.start == col) {
            let is_sign = p.kind == PieceKind::Escape || p.open.is_empty();
            if is_sign || p.link(self.lines()[line + 1].text()).is_some() {
                break;
            }
            (col, inside) = (p.text.start, &p.inside);
        }
        self.move_to(Pos::new(line + 1, col));
    }

    /// The marks around the caret as two of each. `None` where there are none, where the caret is among the characters
    /// of a mark, and where the text is on show as it is: there Enter is a new line and no more.
    pub(crate) fn halves(&self) -> Option<Halves> {
        if self.as_text {
            return None;
        }
        let at = self.caret;
        let line = &self.lines()[at.line];
        let found = self.pieces(at.line);
        let text = line.text();
        let chain = around(&found, at.col);
        let outer = chain.first()?;
        let in_mark = |p: &&Piece| at.col < p.open.end || p.close.start < at.col;
        let last = chain.last()?;
        if chain.iter().any(|p| self.is_open_link(at.line, p))
            || in_mark(last)
            || last.kind == PieceKind::Escape
        {
            return None;
        }
        let gone = outer.all();
        let letters = Letters::read(text, line.prefix()..text.len(), self.syntax());
        let split = letters.all.partition_point(|l| l.source.end <= at.col);
        let from = letters.all.partition_point(|l| l.source.start < gone.start);
        let to = letters.all.partition_point(|l| l.source.start < gone.end);
        let (mut first, mut second) = (letters.all[from..split].to_vec(), Vec::new());
        let mut rest = split;
        if let Some(l) = letters.all.get(split).filter(|l| l.source.start < at.col) {
            if l.kind != Kind::Whole {
                return None;
            }
            let (a, b) = cut(l, text, at.col, chain.last().copied());
            first.extend(a);
            second.extend(b);
            rest += 1;
        }
        second.extend_from_slice(&letters.all[rest.min(to)..to]);
        let write = |half: Vec<Letter>, before: &str, around: [&[Letter]; 2], after: &str| {
            let mut half = Letters {
                all: half,
                links: letters.links.clone(),
                low: letters.low,
            };
            let ways = [Escaping::Kept, Escaping::Needed, Escaping::All];
            half.write(&ways, false, self.syntax(), &Limit::none(), |new, half| {
                let mut want = Letters::default();
                want.all.extend_from_slice(around[0]);
                want.all.extend_from_slice(&half.all);
                want.all.extend_from_slice(around[1]);
                let all = format!("{before}{new}{after}");
                Letters::read(&all, 0..all.len(), self.syntax()).looks_like_joined(&want)
            })
        };
        // A half without a letter leaves the piece whole.
        let whole = text[gone.clone()].to_string();
        let (first, second) = if first.is_empty() {
            (String::new(), whole)
        } else if second.is_empty() {
            (whole, String::new())
        } else {
            let before = &text[line.prefix()..gone.start];
            let first = write(first, before, [&letters.all[..from], &[]], "")?;
            let second = write(second, "", [&[], &letters.all[to..]], &text[gone.end..])?;
            (first, second)
        };
        Some(Halves {
            gone,
            first,
            second,
        })
    }
}
