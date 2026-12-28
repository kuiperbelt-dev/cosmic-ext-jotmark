//! What an edit in the formatted view leaves is read by other programs as it is seen here. Each edit is watched: what
//! others read in another way than before is written so that all read the same, with the smallest change that does it.
//! What they read in another way already stays as it is.

use std::ops::Range;

use crate::action::Edit;
use crate::by_hand::ByHand;
use crate::document::Document;
use crate::formatted::Sort;
use crate::history::{Places, Run, Swap};
use crate::inline::{BOLD, ITALIC, Kind, Letter, Letters, Looks, STRUCK};
use crate::lines::{Lines, Pos};
use crate::others::{Cure, Difference, Row, differences, goes_with_letter};
use crate::pieces::Piece;
use crate::read::{Facts, LineKind};
use crate::seen::Seen;

/// So many lines of a paragraph are looked at above and below the lines that an edit is for.
const FAR: usize = 40;

/// Signs that are looked at one by one before all of a line get a backslash.
const NEAR: usize = 6;

/// The lines around an edit as they were before it.
#[derive(Clone, Debug)]
pub(crate) struct Watch {
    revision: u64,
    /// The first line, and how many lines are behind the last one.
    lines: (usize, usize),
    /// How many places there were that others read in another way.
    places: usize,
    /// The lines that others took for a part of what is above them, and how many more of them a paste brings.
    unparted: Vec<u64>,
    pasted: usize,
    /// The caret is behind a sign at the start of its line that has a backslash only because it is alone there.
    lone: Option<Pos>,
    /// The lines there were.
    ids: Vec<u64>,
    /// The words of the numbered items there were. An item that only gets another number is not edited.
    numbered: Vec<String>,
    /// An empty line was made. No edit makes a second one.
    has_room: bool,
}

impl Watch {
    /// Whether a line and the one above it stood together before the edit.
    fn had_both(&self, above: u64, line: u64) -> bool {
        self.ids.windows(2).any(|w| w == [above, line])
    }
}

/// The words of an item with a number.
fn numbered_words<'a>(row: &Row<'a>) -> Option<&'a str> {
    let is_numbered = matches!(row.kind, LineKind::Item(i) if i.number.is_some());
    is_numbered.then(|| &row.text[row.prefix..])
}

/// Whether a line is only a line of `=` or `-`, which others take for marks of the text above it.
fn is_under(row: &Row) -> bool {
    let own = row.text[row.prefix..].trim();
    let is_mark = own.trim_matches('=').is_empty() || own.trim_matches('-').is_empty();
    matches!(row.kind, LineKind::Text | LineKind::Quote) && !own.is_empty() && is_mark
}

/// Whether others take the line of a place for a part of what is above it, which an empty line between them can end.
fn is_unparted(rows: &[Row], d: &Difference) -> bool {
    d.cure == Cure::Room || d.cure == Cure::Backslash && is_under(&rows[d.line])
}

/// Text with a format in the middle of a word must not begin or end with a sign there: others take its marks for
/// characters.
fn keep_signs_out(letters: &mut Letters) {
    let all = &mut letters.all;
    let letter = |c: Option<char>| {
        c.is_some_and(|c| !c.is_whitespace() && (c.is_alphanumeric() || goes_with_letter(c)))
    };
    let first = |t: &str| t.chars().next();
    let last = |t: &str| t.chars().next_back();
    // A tag, or a link as a whole, keeps its format, even where others do not see that.
    let sign = |l: &&mut Letter, link: Option<usize>, at_start: bool| {
        let c = if at_start {
            first(l.shown())
        } else {
            last(l.shown())
        };
        // At a space the format can end.
        let is_space = c.is_some_and(char::is_whitespace);
        l.kind != Kind::Whole && l.link == link && !letter(c) && !is_space
    };
    for look in [BOLD, STRUCK, ITALIC] {
        for i in 1..all.len() {
            if letter(last(all[i - 1].shown())) && all[i - 1].looks & look == 0 {
                let link = all[i - 1].link;
                let own = all[i..].iter_mut().take_while(|l| l.looks & look != 0);
                own.take_while(|l| sign(l, link, true))
                    .for_each(|l| l.looks &= !look);
            }
        }
        for i in (1..all.len()).rev() {
            let outside = all[i].link;
            if letter(first(all[i].shown())) && all[i].looks & look == 0 {
                let own = all[..i]
                    .iter_mut()
                    .rev()
                    .take_while(|l| l.looks & look != 0);
                own.take_while(|l| sign(l, outside, false))
                    .for_each(|l| l.looks &= !look);
            }
        }
    }
}

impl Document {
    /// Makes an edit, and sees to it that others read what it leaves as it is seen here.
    pub(crate) fn agreeing(&mut self, edit: Option<&Edit>, change: impl FnOnce(&mut Self)) {
        if !self.is_formatted() {
            return change(self);
        }
        self.watch = Some(self.watch_for(edit));
        let revision = self.revision();
        change(self);
        self.agree();
        self.watch = None;
        // Such as a format that others do not read there and that is taken off again, or an empty line that is needed and
        // comes back.
        if self.batch.is_none() && self.revision() != revision {
            self.forget_empty_step();
        }
    }

    fn watch_for(&self, edit: Option<&Edit>) -> Watch {
        let c = self.caret;
        let (a, b) = self.selection().unwrap_or((c, c));
        let last = self.lines().len() - 1;
        let near = self.paragraphs(a.line.saturating_sub(2)..(b.line + 2).min(last) + 1);
        let rows = self.rows(near.clone());
        let found = differences(&rows, self.syntax());
        let id = |line: usize| self.lines()[near.start + line].id();
        let mut watch = Watch {
            revision: self.revision(),
            lines: (near.start, last + 1 - near.end),
            places: found.len(),
            unparted: found
                .iter()
                .filter(|d| is_unparted(&rows, d))
                .map(|d| id(d.line))
                .collect(),
            pasted: 0,
            lone: self.lone_sign(),
            ids: (0..rows.len()).map(id).collect(),
            numbered: rows
                .iter()
                .filter_map(numbered_words)
                .map(str::to_string)
                .collect(),
            has_room: false,
        };
        if let Some(Edit::Paste(text)) = edit {
            // Pasted Markdown is read by others as it was where it came from.
            let lines = Lines::new(text, self.syntax());
            let rows: Vec<Row> = lines.all().iter().map(Row::of).collect();
            let found = differences(&rows, self.syntax());
            watch.places += found.len();
            watch.pasted = found.iter().filter(|d| is_unparted(&rows, d)).count();
        }
        watch
    }

    fn rows(&self, lines: Range<usize>) -> Vec<Row<'_>> {
        self.lines()[lines].iter().map(Row::of).collect()
    }

    /// Whether an empty line keeps others from reading the lines above and below it as one thing.
    pub(crate) fn is_needed(&self, line: usize) -> bool {
        if line == 0 || line + 1 >= self.lines().len() || !Self::is_blank(&self.lines()[line]) {
            return false;
        }
        let near = self.paragraphs(line - 1..line + 2);
        let mut rows = self.rows(near.clone());
        rows.truncate(line + 2 - near.start);
        let is_unparted = |rows: &[Row]| {
            let found = differences(rows, self.syntax());
            let mut found = found.iter().filter(|d| d.line + 1 == rows.len());
            found.any(|d| is_unparted(rows, d))
        };
        let was = is_unparted(&rows);
        rows.remove(line - near.start);
        !was && is_unparted(&rows)
    }

    /// The lines with those of the paragraphs that they begin and end in, and one more on each side.
    fn paragraphs(&self, r: Range<usize>) -> Range<usize> {
        let goes_on = |l: usize| {
            let l = &self.lines()[l];
            matches!(
                l.kind(),
                LineKind::Text | LineKind::Quote | LineKind::Embed { .. }
            ) && !l.text().trim().is_empty()
        };
        let (mut from, mut to) = (r.start, r.end);
        while from > 0 && r.start - from < FAR && goes_on(from) {
            from -= 1;
        }
        while to < self.lines().len() && to - r.end < FAR && goes_on(to) {
            to += 1;
        }
        // What is below may be a mark for the paragraph.
        from..(to + 1).min(self.lines().len())
    }

    /// The backslash at the start of the caret's line whose sign is all that stands there before the caret.
    fn lone_sign(&self) -> Option<Pos> {
        let c = self.caret;
        let l = &self.lines()[c.line];
        if self.sort(c.line) != Sort::Text {
            return None;
        }
        let own = l.text().get(l.prefix()..c.col)?;
        let digits = own
            .trim_start_matches(' ')
            .trim_start_matches(|c: char| c.is_ascii_digit());
        let is_number = !own.trim_start_matches(' ').starts_with('\\');
        let lone = if is_number {
            matches!(digits, "\\." | "\\)")
        } else {
            matches!(digits, "\\-" | "\\+" | "\\*" | "\\=")
        };
        lone.then(|| Pos::new(c.line, c.col - 2))
    }

    /// Looks at what the edit so far has left, and writes it in another way where that is needed.
    pub(crate) fn agree(&mut self) {
        let Some(watch) = self.watch.clone() else {
            return;
        };
        if self.revision() == watch.revision {
            return;
        }
        let near = |d: &Self| {
            let end = d.lines().len().saturating_sub(watch.lines.1);
            watch.lines.0.min(end)..end
        };
        self.free_lone_sign(&watch, near(self));
        for _ in 0..NEAR {
            let near = near(self);
            let rows = self.rows(near.clone());
            let found = differences(&rows, self.syntax());
            let line = self.line_to_part(&found, near.clone());
            if let Some(line) = line {
                self.make_room_above(line);
                if let Some(watch) = &mut self.watch {
                    watch.has_room = true;
                }
                continue;
            }
            if found.len() <= watch.places {
                return;
            }
            let caret = self.caret;
            let far = |d: &Difference| {
                let line = near.start + d.line;
                (line.abs_diff(caret.line), d.col.abs_diff(caret.col))
            };
            // Only a line that the edit has changed is written in another way.
            let has_changed = |d: &Difference| {
                let id = self.lines()[near.start + d.line].id();
                let words = numbered_words(&rows[d.line]);
                let has_words = words.is_some_and(|w| watch.numbered.iter().any(|n| n == w));
                !watch.ids.contains(&id) && !has_words
            };
            let mut found_near: Vec<_> = found.iter().copied().filter(has_changed).collect();
            found_near.sort_by_key(far);
            // Where nothing can be done on one line, it may be on another one.
            let mut is_cured = false;
            while let Some(line) = found_near.first().map(|d| d.line).filter(|_| !is_cured) {
                is_cured = self.cure(&found_near, found.len(), near.clone());
                found_near.retain(|d| d.line != line);
            }
            if !is_cured {
                return;
            }
        }
    }

    /// The line that an empty line has to go above, so that others do not take it for a part of what is above it now. Only
    /// where the edit was, once for an edit, and only if it makes the place read the same.
    fn line_to_part(&self, found: &[Difference], near: Range<usize>) -> Option<usize> {
        let watch = self.watch.as_ref().filter(|w| !w.has_room)?;
        let rows = self.rows(near.clone());
        let id = |line: usize| self.lines()[near.start + line].id();
        let all = found.iter().filter(|d| is_unparted(&rows, d));
        let mut new: Vec<&Difference> = all
            .filter(|d| !watch.unparted.contains(&id(d.line)))
            .collect();
        // Those of lines that were written anew are not new.
        let ids: Vec<u64> = (0..rows.len()).map(id).collect();
        let gone = watch.unparted.iter().filter(|i| !ids.contains(i)).count();
        if new.len() <= gone + watch.pasted {
            return None;
        }
        new.retain(|d| {
            let id = ids[d.line];
            // A sign in a line of the edit gets a backslash.
            let is_sign = d.cure == Cure::Backslash && !watch.ids.contains(&id);
            d.line > 0 && !is_sign && !watch.had_both(ids[d.line - 1], id)
        });
        new.sort_by_key(|d| (near.start + d.line).abs_diff(self.caret.line));
        new.first().map(|d| near.start + d.line)
    }

    /// Takes the backslash from a sign that began its line alone, now that more stands behind it.
    fn free_lone_sign(&mut self, watch: &Watch, near: Range<usize>) {
        let Some(at) = watch
            .lone
            .filter(|p| p.line == self.caret.line && self.caret.col > p.col + 2)
        else {
            return;
        };
        let text = self.lines()[at.line].text();
        if !text[at.col..].starts_with('\\') {
            return;
        }
        let new = format!("{}{}", &text[..at.col], &text[at.col + 1..]);
        let places = differences(&self.rows(near.clone()), self.syntax()).len();
        if self.is_same_here(at.line, &new) && self.places_with(at.line, &new, near) <= places {
            let start = self.offset(at);
            self.swap_unseen(start..start + 1, "");
        }
    }

    /// Whether a line would be the same here as another text.
    fn is_same_here(&self, line: usize, new: &str) -> bool {
        let l = &self.lines()[line];
        let facts = Facts::of(new, self.syntax());
        if facts.opens_code() || facts.prefix != l.facts.prefix || facts.kind != l.facts.kind {
            return false;
        }
        let r = l.prefix();
        let seen = |t: &str| Seen::of(t, r..t.len(), self.syntax());
        seen(l.text()).is_same(&seen(new))
    }

    /// How many places others would read in another way with another text of one line.
    fn places_with(&self, line: usize, new: &str, near: Range<usize>) -> usize {
        let mut rows = self.rows(near.clone());
        if let Some(row) = line.checked_sub(near.start).and_then(|i| rows.get_mut(i)) {
            row.text = new;
        }
        differences(&rows, self.syntax()).len()
    }

    /// Writes one line so that others read less of it in another way. False when that cannot be.
    fn cure(&mut self, found: &[Difference], places: usize, near: Range<usize>) -> bool {
        let Some(first) = found.first() else {
            return false;
        };
        let line = near.start + first.line;
        let text = self.lines()[line].text().to_string();
        let own = found.iter().filter(|d| d.line == first.line);
        let signs: Vec<usize> = own
            .clone()
            .filter(|d| d.cure == Cure::Backslash)
            .map(|d| d.col)
            .collect();
        let with = |signs: &[usize]| {
            let mut signs = signs.to_vec();
            signs.sort_unstable();
            let mut new = String::with_capacity(text.len() + signs.len());
            let mut at = 0;
            for s in signs {
                new.push_str(&text[at..s]);
                new.push('\\');
                at = s;
            }
            new + &text[at..]
        };
        let mut best: Option<(usize, Vec<usize>)> = None;
        let single = signs.iter().take(NEAR).map(|s| vec![*s]);
        for signs in single.chain((signs.len() > 1).then(|| signs.clone())) {
            let new = with(&signs);
            if !self.is_same_here(line, &new) {
                continue;
            }
            let left = self.places_with(line, &new, near.clone());
            if left < best.as_ref().map_or(places, |b| b.0) {
                best = Some((left, signs));
            }
        }
        if let Some((_, mut signs)) = best {
            let start = self.offset(Pos::new(line, 0));
            signs.sort_unstable();
            for s in signs.iter().rev() {
                self.swap_unseen(start + s..start + s, "\\");
            }
            return true;
        }
        let places_of: Vec<usize> = own.map(|d| d.col).collect();
        places_of
            .into_iter()
            .take(NEAR)
            .any(|col| self.write_marks_anew(line, col, places, near.clone()))
    }

    /// Writes the format at a byte of a line with other marks, and without those of its signs that cannot have it.
    fn write_marks_anew(
        &mut self,
        line: usize,
        col: usize,
        places: usize,
        near: Range<usize>,
    ) -> bool {
        let is_right = |new: &str| self.places_with(line, new, near.clone()) < places;
        let text = self.lines()[line].text();
        // With the letters beside the marks, which say whether a sign can be at their edge.
        let found = self.pieces(line);
        let own = found.iter().map(Piece::all).find(|r| r.contains(&col));
        let own = own.unwrap_or(col..text.ceil_char_boundary(col + 1));
        let before = text[..own.start].chars().next_back();
        let after = text[own.end..].chars().next();
        let r = own.start
            - before
                .filter(|_| own.start > self.lines()[line].prefix())
                .map_or(0, char::len_utf8)
            ..own.end + after.map_or(0, char::len_utf8);
        let new = self.rewrite_checked(line, &r, &keep_signs_out, &is_right);
        let Some(new) = new else {
            return false;
        };
        let start = self.offset(Pos::new(line, 0));
        let r = start + new.gone.start..start + new.gone.end;
        let looks = (self.sort(self.caret.line) == Sort::Text)
            .then(|| (self.looks_to_type(), self.is_in_label()));
        if let Some((a, b)) = self.selection() {
            let swap = Swap {
                at: r.start,
                removed: self.lines.slice(r.clone()),
                inserted: new.new.clone(),
            };
            let mut places = self.places().moved(&[swap]);
            let at_a = |c: usize| start + new.start(c);
            let at_b = |c: usize| start + new.end(c);
            let forward = self.caret == b;
            if a.line == line {
                let to = Some(at_a(a.col));
                if forward {
                    places.anchor = to;
                } else {
                    places.caret = at_a(a.col);
                }
            }
            if b.line == line {
                if forward {
                    places.caret = at_b(b.col);
                } else {
                    places.anchor = Some(at_b(b.col));
                }
            }
            self.also(|d| d.change(r, &new.new, Run::Alone, Some(places)));
            return true;
        }
        let kept = self.kept();
        let c = self.caret;
        if c.line != line {
            self.swap_unseen(r, &new.new);
            return true;
        }
        let at = self.letters_of(line).of(c.col);
        self.also(|d| {
            d.change(r, &new.new, Run::Alone, None);
            if let Some((looks, link)) = looks {
                d.put_at_letter(line, at, looks, link);
            }
        });
        let typing = self.typing;
        self.keep(kept, 0);
        self.typing = typing;
        true
    }

    /// Puts an empty line above another one.
    fn make_room_above(&mut self, line: usize) {
        let at = self.offset(Pos::new(line, 0));
        let new = self.newline();
        let down = usize::from(self.caret.line >= line);
        // The caret at the start of the line goes down with it.
        let moved = |p: usize| if p >= at { p + new.len() } else { p };
        let before = self.places();
        let after = Places {
            caret: moved(before.caret),
            anchor: before.anchor.map(moved),
        };
        self.swap_with(at..at, new, after, down);
    }

    /// Makes a change that nobody sees, as a part of the last step.
    fn swap_unseen(&mut self, r: Range<usize>, new: &str) {
        let swap = Swap {
            at: r.start,
            removed: self.lines.slice(r.clone()),
            inserted: new.to_string(),
        };
        let after = self.places().moved(&[swap]);
        self.swap_with(r, new, after, 0);
    }

    fn swap_with(&mut self, r: Range<usize>, new: &str, after: Places, down: usize) {
        let kept = self.kept();
        self.also(|d| d.change(r, new, Run::Alone, Some(after)));
        self.keep(kept, down);
    }

    /// What a change of the text ends, and one that nobody sees must not.
    fn kept(&mut self) -> Kept {
        Kept {
            typing: self.typing,
            spaces: self.spaces,
            by_hand: self.take_by_hand(),
            claimed: self.claimed,
        }
    }

    fn keep(&mut self, kept: Kept, down: usize) {
        self.typing = kept.typing;
        self.spaces = kept.spaces;
        self.claimed = kept.claimed.map(|l| l + down);
        self.go_on_by_hand(kept.by_hand, down);
    }
}

struct Kept {
    typing: Option<Looks>,
    spaces: usize,
    by_hand: Option<ByHand>,
    claimed: Option<usize>,
}
