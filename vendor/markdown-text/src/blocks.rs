//! The formatted view at the edges of lines and in what is no text with looks: blocks of code, rules, and elements of the
//! app. No fence is ever left alone, and none of these runs into the text beside it.

use std::ops::Range;

use crate::document::Document;
use crate::formatted::Sort;
use crate::history::{Places, Run};
use crate::inline::{Letter, Letters, Looks, as_text};
use crate::joined::meets;
use crate::lines::Pos;
use crate::read::{Fence, LineKind, alignments};
use crate::rewrite::append;
use crate::seen::Seen;

/// One end of what stays when something goes.
enum End {
    Nothing,
    /// Letters behind the start of a line.
    Letters(String, Letters, String),
    /// Lines as they are, and the place of the caret in them.
    Lines(Vec<String>),
}

impl Document {
    /// Makes an empty line beside a rule, an element or a block, and puts the caret there.
    pub(crate) fn make_room(&mut self) {
        let c = self.caret;
        let first = self.ends_of(c.line).map_or(c, |e| e.0);
        let len = self.lines()[c.line].text().len();
        let above = c.col == 0 && c == first && len > 0;
        let at = self.offset(Pos::new(c.line, if above { 0 } else { len }));
        self.change(at..at, self.newline(), Run::Alone, None);
        self.put_caret(Pos::new(c.line + usize::from(!above), 0));
    }

    // Code

    /// The fence that a block needs to have some lines in it, if the one that it has would end at one of them: of the
    /// other sign, or longer where the lines have both kinds.
    fn fence_for(&self, line: usize, code: &[&str]) -> Option<String> {
        let open = Fence::of(self.lines()[line].text())?;
        let ends = |f: &Fence| {
            code.iter()
                .any(|l| Fence::of(l).is_some_and(|l| f.ends_with(&l)))
        };
        if !ends(&open) {
            return None;
        }
        let info = self.lines()[line]
            .text()
            .trim_start_matches([' ', '\t', '`', '~']);
        let other = Fence {
            sign: if open.sign == b'`' { b'~' } else { b'`' },
            ..open
        };
        let fits = other.sign == b'~' || !info.contains('`');
        let new = if fits && !ends(&other) {
            other
        } else {
            let longest = code
                .iter()
                .filter_map(|l| Fence::of(l))
                .map(|f| f.count)
                .max();
            Fence {
                count: longest.unwrap_or(open.count) + 1,
                ..open
            }
        };
        Some(char::from(new.sign).to_string().repeat(new.count))
    }

    /// The swaps that give a block other fences.
    fn new_fences(&self, block: &Range<usize>, fence: &str) -> Vec<(Range<usize>, String)> {
        let mut lines = vec![block.start, block.end - 1];
        lines.dedup();
        lines.retain(|l| self.lines()[*l].kind() == LineKind::Fence);
        let swap = |l: usize| {
            let text = self.lines()[l].text();
            let start = text.len() - text.trim_start().len();
            let count = Fence::of(text).map_or(0, |f| f.count);
            let at = self.offset(Pos::new(l, start));
            (at..at + count, fence.to_string())
        };
        lines.into_iter().map(swap).collect()
    }

    /// Puts text in place of what is between two places of one block of code. A line that would end the block gives the
    /// block other fences.
    pub(crate) fn edit_code(&mut self, a: Pos, b: Pos, new: &str, run: Run) {
        let new = self.fitted(new);
        let block = self.lines()[a.line].block();
        let text = |l: usize| self.lines()[l].text();
        let after = format!("{}{new}{}", &text(a.line)[..a.col], &text(b.line)[b.col..]);
        let (from, to) = (self.offset(a), self.offset(b));
        let lines = (block.start + 1..a.line).chain(b.line + 1..block.end);
        let is_code = |l: &usize| self.lines()[*l].kind() == LineKind::Code;
        let code: Vec<&str> = after
            .lines()
            .chain(lines.filter(is_code).map(text))
            .collect();
        let Some(fence) = self.fence_for(block.start, &code) else {
            return self.change(from..to, &new, run, None);
        };
        let mut swaps = vec![(from..to, new.clone())];
        swaps.extend(self.new_fences(&block, &fence));
        swaps.sort_by_key(|(r, _)| r.start);
        let open = Fence::of(text(block.start)).map_or(0, |f| f.count);
        let caret = from + new.len() + fence.len() - open;
        self.change_all(swaps, run, |_| Places {
            caret,
            anchor: None,
        });
    }

    /// The lines of code in the block that a line is in.
    fn code_lines(&self, line: usize) -> Range<usize> {
        let block = self.lines()[line].block();
        let is_code = |l: &usize| self.lines()[*l].kind() == LineKind::Code;
        let end = block
            .clone()
            .rfind(is_code)
            .map_or(block.start + 1, |l| l + 1);
        (block.start + 1).min(end)..end
    }

    pub(crate) fn delete_in_code(&mut self, back: bool) {
        let c = self.caret;
        let code = self.code_lines(c.line);
        let len = self.lines()[c.line].text().len();
        if back && c == Pos::new(code.start, 0) {
            return self.take_block_apart(c.line);
        }
        if !back && c == Pos::new(code.end - 1, len) {
            return;
        }
        let other = self.next_stop(c, !back);
        let run = if other.line == c.line {
            Run::Deleting
        } else {
            Run::Alone
        };
        self.edit_code(c.min(other), c.max(other), "", run);
    }

    /// Makes plain lines of a block of code. All that is in it stays what it is.
    fn take_block_apart(&mut self, line: usize) {
        let block = self.lines()[line].block();
        let code = self.code_lines(line);
        let mut lines: Vec<String> = code
            .map(|l| {
                let text = self.lines()[l].text();
                let letters = text.chars().map(|c| Letter::new(c, 0, None)).collect();
                let letters = Letters {
                    all: letters,
                    ..Letters::default()
                };
                let line = self.write_line("", letters, text);
                // Two lines that are text alone can be a table together.
                if alignments(&line).is_some() {
                    as_text(&line, false, self.syntax())
                } else {
                    line
                }
            })
            .collect();
        if lines.is_empty() {
            lines.push(String::new());
        }
        self.swap_lines(block.clone(), &lines, (block.start, 0), 0);
    }

    pub(crate) fn enter_in_block(&mut self) {
        let c = self.caret;
        if self.sort(c.line) != Sort::Code {
            let above = c.col == 0;
            let is_thing = self.sort(c.line) == Sort::Thing;
            self.make_room();
            if above && is_thing {
                // The thing went down, and the caret with it.
                self.put_caret(Pos::new(c.line + 1, 0));
            }
            return;
        }
        if self.closes_block_by_hand() {
            return;
        }
        let code = self.code_lines(c.line);
        let blank = |l: usize| self.lines()[l].text().is_empty();
        let leaves = c.line + 1 == code.end && code.len() > 1 && blank(c.line) && blank(c.line - 1);
        if !leaves {
            return self.edit_code(c, c, "\n", Run::Alone);
        }
        let block = self.lines()[c.line].block();
        let text = |l: usize| self.lines()[l].text().to_string();
        let mut lines: Vec<String> = (block.start..c.line - 1).map(text).collect();
        if lines.len() == 1 {
            // Nothing was in it.
            lines.clear();
        } else if self.lines()[block.end - 1].kind() == LineKind::Fence {
            lines.push(text(block.end - 1));
        } else {
            let open = lines[0].trim_start().chars().take(3).collect();
            lines.push(open);
        }
        let below = self.lines().get(block.end).is_some_and(Self::is_blank);
        let at = block.start + lines.len();
        if below && !lines.is_empty() {
            self.swap_lines(block, &lines, (at, 0), 0);
        } else {
            lines.push(String::new());
            self.swap_lines(block, &lines, (at, 0), 0);
        }
    }

    // Edges

    /// Backspace before the first letter of a line of text, or Delete behind its last.
    pub(crate) fn delete_at_edge(&mut self, back: bool) {
        let c = self.caret;
        let looks = self.looks_to_type();
        let l = &self.lines()[c.line];
        if back {
            let parted = self.parted_line.as_ref();
            let parted =
                parted.is_some_and(|p| p.revision == self.revision() && p.line + 1 == c.line);
            let is_item = matches!(l.kind(), LineKind::Item(_));
            if l.prefix() > 0 && (is_item || !parted) {
                let letters = self.letters_beside(Pos::new(c.line, l.prefix()), true);
                let new = self.write_line("", letters, &l.text()[l.prefix()..]);
                let (len, link) = (l.text().len(), self.is_in_label());
                self.swap_part(c.line, 0..len, &new, Run::Alone);
                return self.also(|d| d.put_at_letter(c.line, 0, looks, link));
            }
            if let Some(p) = self.parted_line.take_if(|_| parted) {
                // The text is what it was before Enter, which is left as it is.
                self.watch = None;
                return self.swap_in_turn(p.back, Some(p.before));
            }
        }
        let other = if back {
            c.line.checked_sub(1)
        } else {
            Some(c.line + 1)
        };
        let Some(other) = other.filter(|o| *o < self.lines().len()) else {
            return;
        };
        if self.sort(other) != Sort::Text {
            return self.leave_blank_line(!back);
        }
        if self.is_needed(other) || self.is_needed(c.line) {
            if let Some(to) = self.beyond(if self.is_needed(other) { other } else { c.line }, !back)
            {
                self.put_caret(to);
            }
            return;
        }
        let (first, second) = if back {
            (other, c.line)
        } else {
            (c.line, other)
        };
        let (Some((_, a)), Some((b, _))) = (self.ends_of(first), self.ends_of(second)) else {
            return;
        };
        self.remove_between(a, b, true, looks);
    }

    /// Goes to what is beside a line that it does not become one with. An empty line goes then.
    fn leave_blank_line(&mut self, on: bool) {
        let line = self.caret.line;
        let to = self.beyond(line, on);
        if !Self::is_blank(&self.lines()[line]) || self.is_needed(line) {
            if let Some(to) = to {
                self.put_caret(to);
            }
            return;
        }
        let end = |l: usize| self.offset(Pos::new(l, self.lines()[l].text().len()));
        let r = if on {
            self.offset(Pos::new(line, 0))..self.offset(Pos::new(line + 1, 0))
        } else {
            end(line - 1)..end(line)
        };
        let to = to.map(|p| Pos::new(p.line - usize::from(on), p.col));
        let after = to.map(|p| {
            let at = if on {
                self.offset(Pos::new(p.line + 1, p.col)) - r.len()
            } else {
                self.offset(p)
            };
            Places {
                caret: at,
                anchor: None,
            }
        });
        self.change(r, "", Run::Alone, after);
    }

    /// Backspace and Delete beside a rule or an element, and in an empty block of code.
    pub(crate) fn delete_thing(&mut self, back: bool) {
        let c = self.caret;
        let block = self.lines()[c.line].block();
        if self.sort(c.line) == Sort::Fence {
            let within = c.line == block.start && c.col > 0;
            if within && back {
                return self.swap_lines(block.clone(), &[String::new()], (block.start, 0), 0);
            }
            if !within && back && c.col > 0 {
                let to = self.next_stop(c, false);
                self.put_caret(to);
            }
            return;
        }
        let len = self.lines()[c.line].text().len();
        if (back && c.col > 0) || (!back && c.col == 0) {
            return self.swap_part(c.line, 0..len, "", Run::Alone);
        }
        let near = if back {
            c.line.checked_sub(1)
        } else {
            Some(c.line + 1)
        };
        let Some(near) = near.filter(|l| *l < self.lines().len()) else {
            return;
        };
        if Self::is_blank(&self.lines()[near]) && !self.is_needed(near) {
            let r = if back {
                self.offset(Pos::new(near, 0))..self.offset(Pos::new(c.line, 0))
            } else {
                let end = self.lines()[near].text().len();
                self.offset(c)..self.offset(Pos::new(near, end))
            };
            let at = if back { r.start } else { self.offset(c) };
            let after = Places {
                caret: at,
                anchor: None,
            };
            self.change(r, "", Run::Alone, Some(after));
        } else if let Some(to) = self.beyond(near, !back).filter(|_| self.is_needed(near)) {
            self.put_caret(to);
        } else if back && let Some(to) = self.beyond(c.line, false) {
            self.put_caret(to);
        }
    }

    /// Takes out what is between two places of different lines, or of one that is no text. With `join` it is only the end
    /// of a line, and then an empty item stays one.
    pub(crate) fn remove_between(&mut self, a: Pos, b: Pos, join: bool, looks: Looks) {
        // Of a selection that begins or ends in a fence, the code that it reaches goes, or all of the block.
        let is_fence = |p: Pos| self.sort(p.line) == Sort::Fence;
        let a = if is_fence(a) { self.snapped(a) } else { a };
        let ends_block = b.line + 1 == self.lines()[b.line].block().end && b.col > 0;
        let b = if is_fence(b) && !ends_block {
            self.snapped(b)
        } else {
            b
        };
        let [a, b] = [a, b].map(|p| self.before_backslash(p));
        if b <= a {
            return self.move_to(a);
        }
        let (sort_a, sort_b) = (self.sort(a.line), self.sort(b.line));
        let is_line = |s: Sort| matches!(s, Sort::Text | Sort::AsItIs);
        // Nothing of a line as it is stays, and the text behind it must not become the start of a block.
        let is_all = sort_a == Sort::AsItIs
            && sort_b == Sort::Text
            && self.lines()[a.line].text()[..a.col].trim().is_empty();
        let is_raw = sort_a == Sort::AsItIs || sort_b == Sort::AsItIs;
        if is_raw && !is_all && is_line(sort_a) && is_line(sort_b) {
            let (a, b) = self.widened().unwrap_or((a, b));
            return self.remove(a, b, Run::Alone);
        }
        let block = |p: Pos| self.lines()[p.line].block();
        if sort_a == Sort::Code && sort_b == Sort::Code && block(a) == block(b) {
            return self.edit_code(a, b, "", Run::Alone);
        }
        let text = |l: usize| self.lines()[l].text().to_string();
        let last = |p: Pos| p.col >= self.ends_of(p.line).map_or(0, |e| e.1.col);
        let shown = |p: Pos| self.letters_of(p.line).of(p.col);
        let tail_is_empty = match sort_b {
            Sort::Text => !join && shown(b) == self.letters_of(b.line).text.len(),
            Sort::Thing | Sort::Fence => {
                b.col > 0 && last(b) && !(sort_b == Sort::Fence && b.line == block(b).start)
            }
            _ => false,
        };
        let head = match sort_a {
            Sort::Text => {
                let l = &self.lines()[a.line];
                let from = l.prefix();
                let nothing = if join {
                    Self::is_blank(l)
                } else {
                    shown(a) == 0
                };
                if nothing {
                    End::Nothing
                } else {
                    let raw = l.text()[from..a.col.max(from)].to_string();
                    let start = l.text()[..from].to_string();
                    End::Letters(start, self.letters_beside(a, false), raw)
                }
            }
            Sort::Code => {
                let end = block(a).end - 1;
                let mut lines = vec![self.lines()[a.line].text()[..a.col].to_string()];
                lines.push(text(end));
                End::Lines(lines)
            }
            Sort::AsItIs if !is_all => End::Lines(vec![text(a.line)[..a.col].to_string()]),
            Sort::Fence if a.col > 0 => End::Lines(block(a).map(text).collect()),
            Sort::Thing if a.col > 0 => End::Lines(vec![text(a.line)]),
            _ => End::Nothing,
        };
        let tail = match sort_b {
            _ if tail_is_empty => End::Nothing,
            Sort::Text => {
                let l = &self.lines()[b.line];
                let from = l.prefix();
                let raw = l.text()[b.col.max(from)..].to_string();
                let start = l.text()[..from].to_string();
                End::Letters(start, self.letters_beside(b, true), raw)
            }
            Sort::AsItIs => End::Lines(vec![text(b.line)[b.col..].to_string()]),
            Sort::Code => {
                let rest = self.lines()[b.line].text()[b.col..].to_string();
                End::Lines(vec![text(block(b).start), rest])
            }
            _ => End::Lines(vec![text(b.line)]),
        };
        let len = |l: &Letters| Seen::of_letters(l.all.iter()).text.len();
        let written = |e: End| match e {
            End::Nothing => Vec::new(),
            End::Letters(start, letters, raw) => vec![self.write_line(&start, letters, &raw)],
            End::Lines(lines) => lines,
        };
        let (mut lines, caret) = match (head, tail) {
            (End::Letters(start, mut left, mut raw), End::Letters(_, right, more)) => {
                let at = len(&left);
                let middle = left.all.len();
                append(&mut left, right);
                if join {
                    let mut second = left.all.split_off(middle);
                    meets(&mut left.all, &mut second, &left.links);
                    left.all.append(&mut second);
                }
                raw.push_str(&more);
                (vec![self.write_line(&start, left, &raw)], (0, at))
            }
            (End::Nothing, tail) => {
                let at = usize::from(sort_b == Sort::Code);
                (written(tail), (at, 0))
            }
            (head, tail) => {
                let at = match &head {
                    End::Letters(_, letters, _) => len(letters),
                    _ => a.col,
                };
                let mut lines = written(head);
                lines.extend(written(tail));
                (lines, (0, at))
            }
        };
        if lines.is_empty() {
            lines.push(String::new());
        }
        let caret = (a.line + caret.0, caret.1);
        self.swap_lines(a.line..b.line + 1, &lines, caret, looks);
        if sort_a == Sort::AsItIs && !is_all {
            // It has its place by the byte.
            self.also(|d| d.put_caret(a));
        }
    }
}
