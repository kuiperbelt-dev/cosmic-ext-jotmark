//! What becomes of marks when text between them goes: a selection that begins in one and ends outside of it or in
//! another, and two lines that become one. The letters that stay keep their looks, and marks that meet become one.

use std::ops::Range;

use crate::action::Edit;
use crate::command::{is_plain, text_parts};
use crate::document::Document;
use crate::enter::{around, cut};
use crate::history::{Places, Run, Swap};
use crate::inline::{CODE, Escaping, Kind, LINK, Letter, Letters};
use crate::limit::Limit;
use crate::lines::Pos;
use crate::links::note_link;
use crate::pieces::{self, Piece, PieceKind, pieces};
use crate::read::Facts;

/// A line that Enter has parted, with what brings it back.
#[derive(Clone, Debug)]
pub(crate) struct PartedLine {
    pub revision: u64,
    pub line: usize,
    pub back: Vec<Swap>,
    pub before: Places,
}

/// What stays of a line at one side of what goes.
pub(crate) struct Side {
    pub letters: Letters,
    /// From here or up to here the line is written anew.
    edge: usize,
    /// The marks that the place is within.
    inside: Vec<PieceKind>,
}

/// Letters of two places that are to stand beside each other.
struct Joint {
    a: Pos,
    b: Pos,
    /// Where the text with looks begins in the first line and ends in the second.
    part: (usize, usize),
    /// What is written anew at the least, in the same way.
    edges: (usize, usize),
    left: Vec<Letter>,
    right: Vec<Letter>,
    links: Vec<String>,
    low: bool,
    /// What the first place is within.
    inside: Vec<PieceKind>,
    /// How far before the end of the last letter of the first line the caret goes, where that is a link to a note made
    /// of two.
    back: usize,
}

/// The words and the target of a link to a note, from all that is written for it.
fn note_parts(l: &Letter) -> Option<(&str, &str)> {
    let inner = l.text.strip_prefix("[[")?.strip_suffix("]]")?;
    let (target, words) = pieces::note_parts(inner);
    (l.kind == Kind::Whole).then_some((words, target))
}

fn is_mark(p: &Piece) -> bool {
    use PieceKind::{Bold, Code, Highlight, Italic, Struck};
    matches!(p.kind, Bold | Italic | Struck | Highlight | Code)
}

/// How many of the first letters are spaces.
fn spaces<'a>(all: impl Iterator<Item = &'a Letter>) -> usize {
    all.take_while(|l| l.is_space()).count()
}

impl Document {
    /// What stays of a line before a place, or behind it, with the pieces that are at `near`. `None` where the place is
    /// among the signs of a mark, or in a link that is open as text.
    pub(crate) fn side(
        &self,
        at: Pos,
        near: usize,
        within: &Range<usize>,
        behind: bool,
        apart: &dyn Fn(&Piece) -> bool,
    ) -> Option<Side> {
        let text = self.lines()[at.line].text();
        let found = pieces(text, within.clone(), self.syntax());
        let chain: Vec<&Piece> = around(&found, at.col)
            .into_iter()
            .filter(|p| apart(p))
            .collect();
        let in_sign = |r: &Range<usize>| r.start < at.col && at.col < r.end;
        let bad = |p: &&Piece| {
            in_sign(&p.open)
                || in_sign(&p.close)
                || p.kind == PieceKind::Escape
                || self.is_open_link(at.line, p)
        };
        if chain.iter().any(bad) {
            return None;
        }
        let mut letters = Letters::read(text, within.clone(), self.syntax());
        let mut all = Vec::with_capacity(letters.all.len());
        for l in std::mem::take(&mut letters.all) {
            let whole = if behind {
                at.col <= l.source.start
            } else {
                l.source.end <= at.col
            };
            if whole {
                all.push(l);
            } else if l.source.start < at.col && at.col < l.source.end {
                if l.kind != Kind::Whole {
                    return None;
                }
                let (first, second) = cut(&l, text, at.col, around(&found, at.col).last().copied());
                let half = if behind { second } else { first };
                // Half of a tag or an address is words, and a link to a note still leads there.
                match half {
                    Some(l) if note_parts(&l).is_none() => {
                        let start = l.source.start;
                        let letters = l.text.char_indices().map(|(i, c)| Letter {
                            source: start + i..start + i + c.len_utf8(),
                            ..Letter::new(c, l.looks, l.link)
                        });
                        all.extend(letters);
                    }
                    half => all.extend(half),
                }
            }
        }
        letters.all = all;
        let touched = found
            .iter()
            .filter(|p| p.all().start <= near && near <= p.all().end);
        let edge = if behind {
            touched.map(|p| p.all().end).fold(at.col, usize::max)
        } else {
            touched.map(|p| p.all().start).fold(at.col, usize::min)
        };
        Some(Side {
            letters,
            edge,
            // At the end of its text the place may as well be behind it.
            inside: chain
                .iter()
                .filter(|p| at.col < p.text.end)
                .map(|p| p.kind)
                .collect(),
        })
    }

    /// The part of a line with text that a place is in. In front of the text of an item it is all from there on.
    fn part_of(&self, at: Pos) -> Option<Range<usize>> {
        let line = &self.lines()[at.line];
        if is_plain(line.kind()) && at.col < line.prefix() {
            return Some(at.col..line.text().len());
        }
        let holds = |r: &Range<usize>| (r.start..=r.end).contains(&at.col);
        text_parts(line).into_iter().find(holds)
    }

    /// Takes out what is between two places where that leaves half of a mark. False when it does not, or when it is for
    /// others to do.
    pub(crate) fn remove_across_marks(&mut self, a: Pos, b: Pos, run: Run) -> bool {
        if !self.parts_marks(a, b) && !self.brings_marks_together(a, b) {
            return false;
        }
        self.unite(a, b, false, run)
    }

    /// Whether a mark begins or ends between two places and does not do both. Signs that are selected without a letter
    /// go alone.
    pub(crate) fn parts_marks(&self, a: Pos, b: Pos) -> bool {
        if !self.has_half(a, b) {
            return false;
        }
        let text = self.lines()[a.line].text();
        let gone = |l: &Letter| a.col < l.source.end && l.source.start < b.col;
        let letters = |part| Letters::read(text, part, self.syntax()).all;
        a.line != b.line || self.part_of(a).is_some_and(|p| letters(p).iter().any(gone))
    }

    /// Whether a mark ends at one place and another begins at the other. Their signs would run into each other.
    fn brings_marks_together(&self, a: Pos, b: Pos) -> bool {
        let is_there = |at: Pos, end: bool| {
            let there = |p: &Piece| at.col == if end { p.all().end } else { p.all().start };
            let found = self.pieces(at.line);
            found.iter().any(|p| is_mark(p) && there(p))
        };
        !self.as_text && a != b && is_there(a, true) && is_there(b, false)
    }

    fn has_half(&self, a: Pos, b: Pos) -> bool {
        if self.as_text || a == b {
            return false;
        }
        let (Some(part_a), Some(part_b)) = (self.part_of(a), self.part_of(b)) else {
            return false;
        };
        let strictly = |p: &Piece, col: usize| p.all().start < col && col < p.all().end;
        let one_line = a.line == b.line;
        let ends_in_mark = |at: Pos, other: Pos, part: &Range<usize>| {
            let text = self.lines()[at.line].text();
            let found = pieces(text, part.clone(), self.syntax());
            let around = around(&found, at.col);
            around
                .iter()
                .any(|p| is_mark(p) && !(one_line && strictly(p, other.col)))
        };
        ends_in_mark(a, b, &part_a) || ends_in_mark(b, a, &part_b)
    }

    /// Makes an edit. After Enter it notes what brings the line back, and still does when Backspace took the new bullet.
    pub(crate) fn noting_enter(&mut self, edit: &Edit, change: impl FnOnce(&mut Self)) {
        let (revision, places, line) = (self.revision(), self.places(), self.caret.line);
        let so_far = self.swaps_so_far();
        // Backspace takes a bullet there, and a letter elsewhere.
        let at_start = self.caret.col <= self.lines()[line].prefix();
        let parted = self.parted_line.take();
        let parted = parted.filter(|p| p.revision == revision);
        let selected = self.selection().is_some();
        if *edit != Edit::Enter {
            self.parted_line.clone_from(&parted);
        }
        change(self);
        self.parted_line = None;
        if self.revision() == revision {
            self.parted_line = parted;
            return;
        }
        if selected || self.swaps_so_far() < so_far {
            return;
        }
        let back = || {
            let swaps = self.swaps_since(so_far);
            swaps.iter().rev().map(Swap::back).collect::<Vec<_>>()
        };
        let now = self.revision();
        self.parted_line = match (edit, parted) {
            (Edit::Enter, _) if self.caret.line == line + 1 => Some(PartedLine {
                revision: now,
                line,
                back: back(),
                before: places,
            }),
            (Edit::Backspace, Some(p))
                if at_start && self.caret.line == line && p.line + 1 == line =>
            {
                Some(PartedLine {
                    revision: now,
                    back: [back(), p.back].concat(),
                    ..p
                })
            }
            _ => None,
        };
    }

    /// Makes a line of the one after it too. Marks and links that meet there become one.
    pub(crate) fn join_with_next(&mut self, line: usize) {
        if let Some(p) = self.parted_line.take()
            && p.revision == self.revision()
            && p.line == line
        {
            return self.swap_in_turn(p.back, Some(p.before));
        }
        let (first, second) = (&self.lines()[line], &self.lines()[line + 1]);
        let both = is_plain(first.kind()) && is_plain(second.kind()) && !first.text().is_empty();
        // The bullet, `#` or `>` goes, but not where nothing stands before it: there only an empty line does.
        let col = if both && !self.as_text {
            second.prefix()
        } else {
            0
        };
        let (a, b) = (Pos::new(line, first.text().len()), Pos::new(line + 1, col));
        if !both || self.as_text || !self.unite(a, b, true, Run::Alone) {
            self.remove(a, b, Run::Alone);
        }
    }

    /// Writes what is before one place and behind another as one. With `meet` the marks and links of both become one
    /// where they are the same, also over spaces. False when there is nothing to do but to take out what is between, or
    /// it cannot be written.
    fn unite(&mut self, a: Pos, b: Pos, meet: bool, run: Run) -> bool {
        let (Some(part_a), Some(part_b)) = (self.part_of(a), self.part_of(b)) else {
            return false;
        };
        let plain = |line: usize| is_plain(self.lines()[line].kind());
        let one_line = a.line == b.line;
        // In a table only within a cell.
        let fits = if one_line {
            plain(a.line) || part_a == part_b
        } else {
            plain(a.line) && plain(b.line)
        };
        if !fits {
            return false;
        }
        let mut near = (a.col, b.col);
        if meet {
            // Over the spaces to what may become one.
            let behind = &self.lines()[b.line].text()[b.col..];
            near.0 = self.lines()[a.line].text()[..a.col].trim_end().len();
            near.1 += behind.len() - behind.trim_start().len();
        }
        let strictly = |p: &Piece, col: usize| p.all().start < col && col < p.all().end;
        let apart_a = |p: &Piece| !(one_line && strictly(p, b.col));
        let apart_b = |p: &Piece| !(one_line && strictly(p, a.col));
        let Some(first) = self.side(a, near.0, &part_a, false, &apart_a) else {
            return false;
        };
        let Some(second) = self.side(b, near.1, &part_b, true, &apart_b) else {
            return false;
        };
        let low = first.letters.low || second.letters.low;
        let mut links = first.letters.links;
        let (mut left, mut right) = (first.letters.all, second.letters.all);
        if !one_line {
            let before = links.len();
            links.extend(second.letters.links);
            right
                .iter_mut()
                .for_each(|l| l.link = l.link.map(|k| k + before));
        }
        let prefix = self.lines()[a.line].prefix();
        if !meet && left.is_empty() && 0 < prefix && prefix <= a.col {
            // Spaces behind a bullet would be part of it.
            right.drain(..spaces(right.iter()));
        }
        let met = if meet {
            meets(&mut left, &mut right, &links)
        } else {
            None
        };
        // Signs that stand there as text may make a mark when they meet, as they do in any text.
        let sign = |l: Option<&Letter>| {
            l.is_some_and(|l| {
                l.kind == Kind::Letter && l.looks & CODE == 0 && "*_~=`\\[]".contains(&l.text)
            })
        };
        let signs = sign(left.last()) || sign(right.first());
        let joint = Joint {
            a,
            b,
            part: (part_a.start.min(a.col), part_b.end),
            edges: (first.edge, second.edge),
            left,
            right,
            links,
            low,
            inside: first.inside,
            back: met.unwrap_or(0),
        };
        if meet && met.is_none() && (signs || self.is_right_as_it_is(&joint, "")) {
            return false;
        }
        self.write_as_one(joint, run)
    }

    /// The letters of a line that would be, or `None` if it were another kind of line.
    fn read_joined(&self, j: &Joint, line: &str) -> Option<Letters> {
        let prefix = self.lines()[j.a.line].prefix();
        let kept = j.a.col < prefix || Facts::of(line, self.syntax()).prefix == prefix;
        let behind = self.lines()[j.b.line].text().len() - j.part.1;
        kept.then(|| Letters::read(line, j.part.0..line.len() - behind, self.syntax()))
    }

    /// Whether a text between two places, as it is written, is read as the letters that are to be there. Also where it
    /// makes another kind of line, which is not for this.
    fn is_right_as_it_is(&self, j: &Joint, text: &str) -> bool {
        let (first, second) = (self.lines()[j.a.line].text(), self.lines()[j.b.line].text());
        let line = format!("{}{text}{}", &first[..j.a.col], &second[j.b.col..]);
        let mut want = Letters::default();
        want.all.extend_from_slice(&j.left);
        want.all.extend_from_slice(&j.right);
        self.read_joined(j, &line)
            .is_none_or(|got| got.looks_like_joined(&want))
    }

    /// Writes the letters of both sides as one. False when that cannot be.
    fn write_as_one(&mut self, j: Joint, run: Run) -> bool {
        let Joint {
            a, b, left, right, ..
        } = &j;
        let (text_a, text_b) = (self.lines()[a.line].text(), self.lines()[b.line].text());
        let read = |line: &str| self.read_joined(&j, line);
        let shown: usize = left.iter().map(|l| l.shown().len()).sum();
        // First only the pieces at both places are written anew, and if that cannot be, all of the text.
        let written = [j.edges, j.part].into_iter().find_map(|(from, to)| {
            let n = left.partition_point(|l| l.source.start < from);
            let m = right.partition_point(|l| l.source.start < to);
            let mut middle = Letters {
                all: [&left[n..], &right[..m]].concat(),
                links: j.links.clone(),
                low: j.low,
            };
            let (before, after) = (&text_a[..from], &text_b[to..]);
            let ways = [Escaping::Kept, Escaping::Needed, Escaping::All];
            let new = middle.write(
                &ways,
                false,
                self.syntax(),
                &Limit::none(),
                |new, middle| {
                    let line = format!("{before}{new}{after}");
                    let mut want = Letters::default();
                    want.all.extend_from_slice(&left[..n]);
                    want.all.extend_from_slice(&middle.all);
                    want.all.extend_from_slice(&right[m..]);
                    read(&line).is_some_and(|got| got.looks_like_joined(&want))
                },
            )?;
            let line = format!("{before}{new}{after}");
            let letters = read(&line)?;
            let last = shown.checked_sub(1).and_then(|n| letters.with_visible(n));
            let mut col = last.map_or(from, |l| l.source.end - j.back);
            // Not into marks that end there, if the place was behind them.
            let end = line.len() - (text_b.len() - j.part.1);
            let found = pieces(&line, j.part.0..end, self.syntax());
            while let Some(p) = piece_ending(&found, col).filter(|p| !j.inside.contains(&p.kind)) {
                col = p.close.end;
            }
            Some((from, to, new, col))
        });
        let Some((from, to, new, col)) = written else {
            return false;
        };
        let (start, b_line) = (self.offset(Pos::new(a.line, 0)), b.line);
        let r = start + from..self.offset(Pos::new(b_line, to));
        let after = Places {
            caret: start + col,
            anchor: None,
        };
        self.change(r, &new, run, Some(after));
        true
    }

    /// The Markdown of a selection that has half of a mark. The half is closed, so that it is a whole one elsewhere.
    pub(crate) fn copy_across_marks(&self, a: Pos, b: Pos) -> Option<String> {
        if !self.parts_marks(a, b) && !self.has_format_around(a, b) {
            return None;
        }
        if a.line == b.line {
            return Some(self.closed(a, b));
        }
        let end = Pos::new(a.line, self.lines()[a.line].text().len());
        let start = Pos::new(b.line, 0);
        Some(self.closed(a, end) + &self.slice(end, start) + &self.closed(start, b))
    }

    /// Whether two places are in the text of one mark, whose signs the formatted view does not show.
    fn has_format_around(&self, a: Pos, b: Pos) -> bool {
        let found = self.pieces(a.line);
        self.is_formatted()
            && a.line == b.line
            && around(&found, a.col)
                .iter()
                .any(|p| is_mark(p) && b.col < p.all().end)
    }

    /// The text between two places of a line with its marks closed.
    fn closed(&self, a: Pos, b: Pos) -> String {
        let as_it_is = || {
            let all = self.without_marks(a, b).into_iter();
            all.map(|r| self.slice(self.pos(r.start), self.pos(r.end)))
                .collect::<String>()
        };
        let line = &self.lines()[a.line];
        let from = a.col.max(line.prefix());
        let written = self.has_half(a, b) || self.has_format_around(a, b);
        if !written || b.col < from {
            return as_it_is();
        }
        let Some(part) = self.part_of(Pos::new(a.line, from)) else {
            return as_it_is();
        };
        let found = pieces(line.text(), part.clone(), self.syntax());
        let mut letters = Letters::read(line.text(), part, self.syntax());
        let all = std::mem::take(&mut letters.all);
        let holds = |l: &Letter| from <= l.source.start && l.source.end <= b.col;
        // A link that is there only in part is words.
        let parted: Vec<usize> = all
            .iter()
            .filter(|l| !holds(l))
            .filter_map(|l| l.link)
            .collect();
        for mut l in all {
            l.link = l.link.filter(|k| !parted.contains(k));
            if holds(&l) {
                letters.all.push(l);
                continue;
            }
            let (start, end) = (l.source.start.max(from), l.source.end.min(b.col));
            if start < end && l.kind == Kind::Whole {
                let chain = around(&found, start.max(l.source.start + 1));
                let words = chain.last().map_or(l.source.clone(), |p| p.text.clone());
                let (start, end) = (start.max(words.start), end.min(words.end));
                let words = line.text().get(start..end).unwrap_or("");
                let new = words.chars().map(|c| Letter::new(c, l.looks, None));
                letters.all.extend(new);
            }
        }
        let ways = [Escaping::Kept, Escaping::Needed, Escaping::All];
        let syntax = self.syntax();
        let new = letters.write(&ways, false, syntax, &Limit::none(), |new, all| {
            Letters::read(new, 0..new.len(), syntax).looks_like(all)
        });
        let start = &line.text()[a.col.min(from)..from];
        new.map_or_else(as_it_is, |new| format!("{start}{new}"))
    }

    /// Puts Markdown where its marks meet others, which become one with them if they are the same. False when there are
    /// none, or it is right as it is.
    pub(crate) fn paste_at_marks(&mut self, text: &str) -> bool {
        let (a, b) = self.selection().unwrap_or((self.caret, self.caret));
        let lines: Vec<&str> = text.split('\n').map(|l| l.trim_end_matches('\r')).collect();
        let (first, last) = (lines[0], lines[lines.len() - 1]);
        let marks = |line: &str, end: bool| {
            let facts = Facts::of(line, self.syntax());
            let found = pieces(line, 0..line.len(), self.syntax());
            let there = |p: &Piece| {
                if end {
                    p.all().end == line.len()
                } else {
                    p.all().start == 0
                }
            };
            is_plain(facts.kind) && found.iter().any(|p| is_mark(p) && there(p))
        };
        let plain = |at: Pos| is_plain(self.lines()[at.line].kind());
        let meets = (marks(first, false) && plain(a)) || (marks(last, true) && plain(b));
        // Around a block of code there are no letters with looks.
        let is_code = |l: &&str| Facts::of(l, self.syntax()).opens_code();
        if self.as_text
            || !meets
            || lines.iter().any(is_code)
            || (self.label_around(a).is_some() && self.has_link(text))
        {
            return false;
        }
        self.step(|d| {
            if a != b {
                d.remove(a, b, Run::Alone);
            }
            d.paste_part(first);
            let [_, middle @ .., last] = &lines[..] else {
                return;
            };
            match d.halves() {
                Some(halves) => {
                    d.put_halves(halves, "");
                    d.move_to(Pos::new(d.caret.line, 0));
                }
                None => d.insert("\n"),
            }
            for l in middle {
                d.insert(&format!("{l}\n"));
            }
            let prefix = Facts::of(last, d.syntax()).prefix;
            if prefix > 0 {
                d.insert(&last[..prefix]);
            }
            d.paste_part(&last[prefix..]);
        });
        true
    }

    /// Puts a part of a line at the caret.
    fn paste_part(&mut self, text: &str) {
        let at = self.caret;
        let joint = self.part_of(at).and_then(|part| {
            let before = self.side(at, at.col, &part, false, &|_| true)?;
            let behind = self.side(at, at.col, &part, true, &|_| true)?;
            let mut new = Letters::read(text, 0..text.len(), self.syntax());
            let mut links = before.letters.links;
            let count = links.len();
            links.append(&mut new.links);
            let link = |l: Option<&Letter>| l.and_then(|l| l.link);
            let around = link(before.letters.all.last());
            let around = around.filter(|k| link(behind.letters.all.first()) == Some(*k));
            for l in &mut new.all {
                l.link = around.or(l.link.map(|k| k + count));
                l.source = at.col..at.col;
            }
            let (mut left, right) = (before.letters.all, behind.letters.all);
            left.append(&mut new.all);
            Some(Joint {
                a: at,
                b: at,
                part: (part.start.min(at.col), part.end),
                edges: (before.edge, behind.edge),
                left,
                right,
                links,
                low: before.letters.low || new.low,
                inside: Vec::new(),
                back: 0,
            })
        });
        let joint = joint.filter(|j| !self.is_right_as_it_is(j, text));
        if !joint.is_some_and(|j| self.write_as_one(j, Run::Alone)) {
            self.insert(text);
        }
    }

    /// Whether nothing is to be seen between a place and the start of its line's text, or the end of the line.
    pub(crate) fn is_at_edge(&self, at: Pos, end: bool) -> bool {
        let line = &self.lines()[at.line];
        let edge = match end {
            true => line.text().len(),
            false if self.as_text => 0,
            false => line.prefix(),
        };
        let at = self.outside_link(at, end);
        if at.col == edge {
            return true;
        }
        if self.as_text || at.col < line.prefix() {
            return false;
        }
        let found = self.pieces(at.line);
        let (mut inside, mut from) = (&found[..], edge);
        // Into the marks that begin or end there, one after the other.
        while let Some(p) = inside.iter().find(|p| {
            let there = if end { p.close.end } else { p.open.start };
            // Whether a link is open takes all of the line to find out, so that comes last.
            let fits = there == from && !p.open.is_empty() && p.kind != PieceKind::Escape;
            fits && !self.is_open_link(at.line, p)
        }) {
            from = if end { p.text.end } else { p.text.start };
            if from == at.col {
                return true;
            }
            inside = &p.inside;
        }
        false
    }
}

/// The innermost piece whose text ends at a byte and has signs behind it.
fn piece_ending(all: &[Piece], col: usize) -> Option<&Piece> {
    all.iter().find_map(|p| {
        let ends = p.text.end == col && !p.close.is_empty();
        piece_ending(&p.inside, col).or(ends.then_some(p))
    })
}

/// Makes one of the marks and links at the end of a line and the start of the next where they are the same, also with
/// spaces between marks. `None` if there was nothing to do, or else how much of the last letter at the left is from the
/// right.
pub(crate) fn meets(
    left: &mut [Letter],
    right: &mut Vec<Letter>,
    links: &[String],
) -> Option<usize> {
    let (l, r) = (left.last()?, right.first()?);
    if let (Some(x), Some(y)) = (l.link, r.link)
        && links[x] == links[y]
    {
        let of_link = right.iter_mut().take_while(|l| l.link == Some(y));
        of_link.for_each(|l| l.link = Some(x));
        return Some(0);
    }
    if let (Some((words, target)), Some((more, other))) = (note_parts(l), note_parts(r))
        && target == other
        // Two whole names are two links.
        && (words != target || more != other)
    {
        let text = note_link(&format!("{words}{more}"), target);
        let back = if text.contains('|') || text.len() == target.len() + 4 {
            more.len() + 2
        } else {
            0
        };
        let source = l.source.clone();
        let looks = l.looks & r.looks;
        right.remove(0);
        if let Some(l) = left.last_mut() {
            (l.text, l.source, l.looks) = (text, source, looks);
        }
        return Some(back);
    }
    let before = spaces(left.iter().rev());
    let behind = spaces(right.iter());
    let at = left.len() - before;
    let (Some(l), Some(r)) = (at.checked_sub(1).map(|i| &left[i]), right.get(behind)) else {
        return None;
    };
    let both = l.looks & r.looks & !LINK;
    let between = left[at..].iter_mut().chain(&mut right[..behind]);
    between.for_each(|l| l.looks |= both);
    (both != 0).then_some(0)
}
