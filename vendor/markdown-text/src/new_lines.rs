//! Enter and pasting in the formatted view: a line in two, and lines of Markdown among those that are there.

use crate::document::Document;
use crate::formatted::Sort;
use crate::history::Run;
use crate::inline::{Letter, Letters};
use crate::lines::{Lines, Pos};
use crate::list::{Continue, continue_list};
use crate::read::{Facts, Fence, LineKind, alignments};
use crate::rewrite::{apart, append};
use crate::seen::Seen;

impl Document {
    /// The letters of a line before a place, or behind it.
    pub(crate) fn letters_beside(&self, at: Pos, behind: bool) -> Letters {
        let l = &self.lines()[at.line];
        let at = Pos::new(at.line, at.col.max(l.prefix()));
        let part = l.prefix()..l.text().len();
        let v = self.letters_of(at.line);
        let col = v.of(at.col);
        let (all, nothing) = if behind {
            (col == 0, col == v.text.len())
        } else {
            (col == v.text.len(), col == 0)
        };
        if nothing {
            return Letters {
                low: Letters::read(l.text(), part, self.syntax()).low,
                ..Letters::default()
            };
        }
        if all {
            return self.single_letters(at.line);
        }
        let side = self.side(at, at.col, &part, behind, &|_| true);
        let mut out = side.map_or_else(
            || {
                let r = if behind {
                    at.col..part.end
                } else {
                    part.start..at.col
                };
                Letters::read(l.text(), r, self.syntax())
            },
            |s| s.letters,
        );
        out.all = apart(std::mem::take(&mut out.all));
        out
    }

    pub(crate) fn enter_formatted(&mut self) {
        let c = self.caret;
        if self.sort(c.line) != Sort::Text {
            return self.enter_in_block();
        }
        if self.takes_block_from_hand() {
            return;
        }
        let looks = self.looks_to_type();
        let l = &self.lines()[c.line];
        let (text, prefix) = (l.text(), l.prefix());
        let v = self.letters_of(c.line);
        let at_start = v.of(c.col) == 0 && !v.text.is_empty();
        if at_start && matches!(l.kind(), LineKind::Heading(_) | LineKind::Quote) {
            let start = self.offset(Pos::new(c.line, 0));
            let (new, side) = (self.newline(), self.is_in_label());
            self.change(start..start, new, Run::Alone, None);
            return self.also(|d| d.put_at_letter(c.line + 1, 0, looks, side));
        }
        let start = match continue_list(text).filter(|_| matches!(l.kind(), LineKind::Item(_))) {
            Some(Continue::End) => return self.swap_part(c.line, 0..text.len(), "", Run::Alone),
            Some(Continue::With(start)) => start,
            None => String::new(),
        };
        let (left, right) = (self.letters_beside(c, false), self.letters_beside(c, true));
        let first = self.write_line(&text[..prefix], left, &text[prefix..c.col]);
        let second = self.write_line(&start, right, &text[c.col..]);
        self.swap_lines(c.line..c.line + 1, &[first, second], (c.line + 1, 0), looks);
    }

    /// Lines that end in a block of code that is still open get its end, so that what is below them stays out of it.
    fn with_ends(&self, text: String) -> String {
        let c = self.caret;
        if !text.contains('\n') && !self.lines()[c.line].text().is_empty() {
            // Within a line it is text.
            return text;
        }
        let lines = Lines::new(&text, self.syntax());
        let all = lines.all();
        let last = &all[all.len() - 1];
        let block = last.block();
        let is_open = match last.kind() {
            LineKind::Code => true,
            LineKind::Fence => block.len() == 1,
            _ => false,
        };
        let fence = Fence::of(all[block.start].text()).filter(|_| is_open);
        let Some(fence) = fence else {
            return text;
        };
        let end = if text.ends_with('\n') { "" } else { "\n" };
        let signs = char::from(fence.sign).to_string().repeat(fence.count);
        format!("{text}{end}{signs}")
    }

    /// Puts Markdown in place of the selection. What is there keeps its looks, and what comes gets those at the caret on
    /// top of its own.
    pub(crate) fn paste_markdown(&mut self, text: &str) {
        self.remove_selection();
        self.snap_caret();
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let c = self.caret;
        match self.sort(c.line) {
            Sort::Code => return self.edit_code(c, c, &text, Run::Alone),
            Sort::Thing | Sort::Fence => {
                self.make_room();
                return self.paste_markdown(&text);
            }
            Sort::AsItIs => return self.insert(&text),
            Sort::Text => {}
        }
        if self.is_in_note() && !text.contains('\n') {
            if self.open_link.is_none() {
                // A name has no formats, so only the words come into it.
                let words = Letters::read(&text, 0..text.len(), self.syntax());
                let words = Seen::of_letters(words.all.iter()).text;
                if !self.fit_into_name(&words) {
                    self.put(c, c, &words, Run::Alone);
                }
                return;
            }
            return self.put(c, c, &text, Run::Alone);
        }
        if self.fill_item(&text) {
            return;
        }
        let text = self.with_ends(text);
        let lines: Vec<&str> = text.split('\n').collect();
        let is_block = |l: &&str| {
            Facts::of(l, self.syntax()).opens_code() || (l.contains('|') && alignments(l).is_some())
        };
        let l = &self.lines()[c.line];
        let empty = Self::is_blank(l) && l.text().is_empty();
        if lines.len() > 1 && !empty && lines.iter().any(is_block) {
            self.part_at_marks();
            return self.paste_lines(text.trim_matches('\n'));
        }
        let looks = self.looks_to_type();
        let (own, prefix) = (l.text(), l.prefix());
        let own_link = self.label_number();
        // At the start of a line of text, what comes brings its own start. Whole lines before an item are items before it.
        let at_start = self.letters_of(c.line).of(c.col) == 0;
        let facts = Facts::of(lines[0], self.syntax());
        let has_start = matches!(
            facts.kind,
            LineKind::Heading(_) | LineKind::Item(_) | LineKind::Quote
        );
        let mut first_start = &own[..prefix];
        let mut skipped = 0;
        if has_start && (at_start || lines.len() > 1) && !empty {
            skipped = facts.prefix;
            if at_start && (prefix == 0 || lines.len() > 1) {
                first_start = &lines[0][..skipped];
            }
        }
        let with_looks = |line: &str| {
            let mut new = Letters::read(line, 0..line.len(), self.syntax());
            new.all = apart(std::mem::take(&mut new.all));
            new.all.iter_mut().for_each(|l| l.looks |= looks);
            new
        };
        let (first, last) = (&lines[0][skipped..], lines[lines.len() - 1]);
        let mut left = self.letters_beside(c, false);
        let right = self.letters_beside(c, true);
        let shown = |l: &Letters| Seen::of_letters(l.all.iter()).text.len();
        let mut new = Vec::with_capacity(lines.len());
        let caret;
        // The bytes of the line at both sides of the caret, for a line that needs nothing written anew.
        let (before, behind) = (&own[prefix.min(c.col)..c.col], &own[c.col.max(prefix)..]);
        if lines.len() == 1 && empty {
            new.push(first.to_string());
            caret = (c.line, usize::MAX);
        } else if lines.len() == 1 {
            let mut more = with_looks(first);
            if own_link.is_some() {
                // In the words of a link all belongs to that.
                more.all.iter_mut().for_each(|l| l.link = None);
            }
            append(&mut left, more);
            let at = shown(&left);
            append_same(&mut left, right, own_link);
            new.push(self.write_line(first_start, left, &format!("{before}{first}{behind}")));
            caret = (c.line, at);
        } else {
            if empty {
                new.push(lines[0].to_string());
            } else {
                append(&mut left, with_looks(first));
                new.push(self.write_line(first_start, left, &format!("{before}{first}")));
            }
            new.extend(lines[1..lines.len() - 1].iter().map(|l| l.to_string()));
            let line = c.line + lines.len() - 1;
            if right.all.is_empty() {
                new.push(last.to_string());
                caret = (line, usize::MAX);
            } else {
                let start = Facts::of(last, self.syntax()).prefix;
                let mut letters = with_looks(&last[start..]);
                caret = (line, shown(&letters));
                append(&mut letters, right);
                let keeps = at_start && start == 0 && has_start;
                let start_of = if keeps {
                    &own[..prefix]
                } else {
                    &last[..start]
                };
                let raw = format!("{}{behind}", &last[start..]);
                new.push(self.write_line(start_of, letters, &raw));
            }
        }
        let caret_line = caret.0;
        self.swap_lines(c.line..c.line + 1, &new, (c.line, 0), looks);
        self.also(|d| {
            let at = match d.sort(caret_line) {
                Sort::Text => caret.1.min(d.letters_of(caret_line).text.len()),
                _ => usize::MAX,
            };
            if at == usize::MAX {
                let len = d.lines()[caret_line].text().len();
                d.put_caret(Pos::new(caret_line, len));
            } else {
                d.put_at_letter(caret_line, at, looks, own_link.is_some());
            }
        });
    }

    /// Makes two lines of one where the caret is among marks, so that blocks can go between them.
    pub(crate) fn part_at_marks(&mut self) {
        let c = self.caret;
        if self.sort(c.line) != Sort::Text {
            return;
        }
        let v = self.letters_of(c.line);
        let at = v.of(c.col);
        if at == 0 || at == v.text.len() {
            let text = self.lines()[c.line].text();
            let col = if at == 0 && !v.text.is_empty() {
                0
            } else {
                text.len()
            };
            return self.put_caret(Pos::new(c.line, col));
        }
        let l = &self.lines()[c.line];
        let (text, prefix) = (l.text(), l.prefix());
        let (left, right) = (self.letters_beside(c, false), self.letters_beside(c, true));
        let first = self.write_line(&text[..prefix], left, &text[prefix..c.col]);
        let second = self.write_line("", right, &text[c.col..]);
        self.swap_lines(
            c.line..c.line + 1,
            &[first, second],
            (c.line, usize::MAX),
            0,
        );
        let end = self.lines()[c.line].text().len();
        self.put_caret(Pos::new(c.line, end));
        // The empty line is for what comes.
        self.change(
            self.offset(self.caret)..self.offset(self.caret),
            self.newline(),
            Run::Alone,
            None,
        );
    }
}

/// The same for the two sides of one place, where the link around it is one again with what came between.
fn append_same(to: &mut Letters, more: Letters, link: Option<usize>) {
    let count = to.links.len();
    append(to, more);
    let Some(k) = link else { return };
    let own = |l: &Letter| l.link == Some(k) || l.link == Some(k + count);
    let from = to.all.iter().position(own);
    let end = to.all.iter().rposition(own);
    if let (Some(from), Some(end)) = (from, end) {
        to.all[from..=end].iter_mut().for_each(|l| l.link = Some(k));
    }
}
