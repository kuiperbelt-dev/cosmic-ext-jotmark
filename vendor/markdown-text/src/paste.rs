//! Formatted text from the clipboard going into a document.

use std::ops::Range;
use std::time::Instant;

use crate::document::Document;
use crate::history::{Places, Run};
use crate::inline::{LINK, Letter, Letters, as_text};
use crate::limit::{Clock, Limit};
use crate::lines::Pos;
use crate::list::{Continue, continue_list};
use crate::pieces::Piece;
use crate::read::{Facts, LineKind, alignments};

/// Text that another program copied, as it offers it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Formatted {
    pub html: Vec<u8>,
    /// The same without formatting. It is taken where the HTML has none, cannot be read, or cannot stand.
    pub plain: String,
}

impl Document {
    /// Puts formatted text in place of the selection, one step of undo.
    pub fn paste(&mut self, from: &Formatted) {
        self.paste_by(from, Instant::now);
    }

    fn paste_by(&mut self, from: &Formatted, clock: Clock) {
        let (a, b) = self.selection().unwrap_or((self.caret(), self.caret()));
        let formats = [a, b].iter().all(|p| {
            let kind = self.lines()[p.line].kind();
            !matches!(
                kind,
                LineKind::Fence
                    | LineKind::Code
                    | LineKind::TableHead
                    | LineKind::TableRule
                    | LineKind::TableRow
            )
        });
        let limit = Limit::of_paste(clock);
        let read = formats.then(|| self.read_html(&from.html, &limit));
        let read = read.flatten();
        match read {
            Some((new, true)) => self.step(|d| d.paste_lines(&new)),
            Some((new, false)) => self.step(|d| {
                if !d.paste_words(&new, &limit) {
                    d.insert(&from.plain);
                }
            }),
            None if from.plain.is_empty() => {}
            None if self.fill_item(&from.plain) => {}
            None => self.insert(&from.plain),
        }
    }

    /// Markdown of formatted text for one line, or its plain text where that has blocks.
    pub(crate) fn words_of(&self, from: &Formatted) -> String {
        match self.read_html(&from.html, &Limit::of_paste(Instant::now)) {
            Some((words, false)) => words,
            _ => from.plain.clone(),
        }
    }

    /// The Markdown, and whether it is for lines of its own.
    #[cfg(feature = "html")]
    fn read_html(&self, html: &[u8], limit: &Limit) -> Option<(String, bool)> {
        crate::html::read(html, self.syntax(), limit).map(|f| (f.markdown, f.lines))
    }

    #[cfg(not(feature = "html"))]
    fn read_html(&self, _: &[u8], _: &Limit) -> Option<(String, bool)> {
        None
    }

    /// Puts words with their looks and links into the line at the caret. False when they cannot stand there.
    fn paste_words(&mut self, markdown: &str, limit: &Limit) -> bool {
        self.clear_selection();
        let Some((part, _)) = self.part_at_caret() else {
            return false;
        };
        let at = self.caret();
        let new = Letters::read(markdown, 0..markdown.len(), self.syntax());
        if self.is_in_whole() {
            let words: String = new.all.iter().map(Letter::shown).collect();
            self.put(at, at, &words, Run::Alone);
            return true;
        }
        let shown: usize = new.all.iter().map(|l| l.shown().len()).sum();
        let written = self.rewrite_within(at.line, &part, &(at.col..at.col), limit, |letters| {
            let n = letters.all.partition_point(|l| l.source.start < at.col);
            // Within a link's words all belongs to that link.
            let link = |l: Option<&Letter>| l.and_then(|l| l.link);
            let around = link(n.checked_sub(1).map(|i| &letters.all[i]));
            let around = around.filter(|a| link(letters.all.get(n)) == Some(*a));
            let before = letters.links.len();
            letters.links.extend(new.links.iter().cloned());
            let all = new.all.iter().cloned().map(|mut l| {
                l.link = around.or(l.link.map(|k| k + before));
                l.looks &= !LINK;
                l.source = at.col..at.col;
                l
            });
            letters.all.splice(n..n, all);
        });
        let Some(written) = written else {
            return false;
        };
        let start = self.offset(Pos::new(at.line, 0));
        let end = start + written.end_of(shown, at.col);
        let r = start + written.gone.start..start + written.gone.end;
        let after = Places {
            caret: end,
            anchor: None,
        };
        self.change(r, &written.new, Run::Alone, Some(after));
        // What is typed next is not bold because the last pasted word is.
        while let Some(end) = end_behind(&self.pieces(at.line), at.col, self.caret().col) {
            self.move_to(Pos::new(at.line, end));
        }
        true
    }

    /// Puts blocks on lines of their own.
    pub(crate) fn paste_lines(&mut self, markdown: &str) {
        self.clear_selection();
        if self.fill_item(markdown) {
            return;
        }
        let at = self.outside_link(self.caret(), true);
        let line = &self.lines()[at.line];
        let text = line.text();
        let item = |l: &str| matches!(Facts::of(l, self.syntax()).kind, LineKind::Item(_));
        let (first, last) = (markdown.lines().next(), markdown.lines().last());
        let list = (first.is_some_and(item), last.is_some_and(item));
        // A line without words, such as an empty item, gives its place to what is new.
        let empty = text[line.prefix()..].trim().is_empty();
        let col = if at.col <= line.prefix() { 0 } else { at.col };
        let (before, after) = (&text[..col], &text[col..]);
        let near = |r: Range<usize>| {
            self.lines()
                .get(r)
                .is_some_and(|l| l.iter().any(|l| !l.text().trim().is_empty()))
        };
        let is_item = |i: usize| self.line(i).is_some_and(|l| item(l.text()));
        // The lines above and below, for the room between them and the new ones.
        let above = if empty || before.is_empty() {
            let (there, list_there) = match at.line.checked_sub(1) {
                Some(i) => (near(i..i + 1), is_item(i)),
                None => (false, false),
            };
            if there && !(list.0 && list_there) {
                "\n"
            } else {
                ""
            }
        } else if list.0 && item(text) {
            "\n"
        } else {
            "\n\n"
        };
        let below = if empty || after.is_empty() {
            let i = at.line + 1;
            if near(i..i + 1) && !(list.1 && is_item(i)) {
                "\n"
            } else {
                ""
            }
        } else if list.1 && item(after) {
            "\n"
        } else {
            "\n\n"
        };
        let (from, to) = if empty { (0, text.len()) } else { (col, col) };
        let new = format!("{above}{markdown}{below}");
        let (from, to) = (Pos::new(at.line, from), Pos::new(at.line, to));
        let start = self.offset(from);
        self.change_between(from, to, "", Run::Alone);
        self.move_to(self.pos(start));
        self.insert(&new);
        // The caret goes behind the last new line, not behind the room below it.
        let line = self.caret().line - below.len();
        let len = self.lines()[line].text().len();
        self.move_to(self.outside_link(Pos::new(line, len), true));
        // In a table or a block of code it would open that as text, so there it goes to the empty line below.
        if matches!(
            self.lines()[line].kind(),
            LineKind::Fence | LineKind::Rule | LineKind::TableRow | LineKind::TableRule
        ) {
            if line + 1 == self.lines().len() {
                self.insert("\n");
            }
            self.move_to(Pos::new(line + 1, 0));
        }
    }

    /// Puts paragraphs into the empty item at the caret, the first one there and each of the others into another one of
    /// its kind. False when there is none, or the text is anything else.
    pub(crate) fn fill_item(&mut self, text: &str) -> bool {
        let line = self.caret().line;
        let l = &self.lines()[line];
        let LineKind::Item(item) = l.kind() else {
            return false;
        };
        let words: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        let is_text = |l: &&str| {
            let facts = Facts::of(l, self.syntax());
            facts.kind == LineKind::Text && !facts.opens_code() && alignments(l).is_none()
        };
        let is_empty = self.selection().is_none() && l.text()[l.prefix()..].trim().is_empty();
        if self.as_text || !is_empty || words.len() < 2 || !words.iter().all(is_text) {
            return false;
        }
        let boxed = item.check.is_some();
        let mut start = l.text().to_string();
        // An empty box may have no space behind it.
        if !start.ends_with(' ') {
            start.push(' ');
        }
        let mut all = Vec::with_capacity(words.len());
        for w in words {
            let new = format!("{start}{}", as_text(w.trim(), !boxed, self.syntax()));
            if let Some(Continue::With(next)) = continue_list(&new) {
                start = next;
            }
            all.push(new);
        }
        let len = self.lines()[line].text().len();
        let (start, end) = (Pos::new(line, 0), Pos::new(line, len));
        self.change_between(start, end, &all.join(self.newline()), Run::Alone);
        true
    }

    fn clear_selection(&mut self) {
        if self.is_formatted() {
            return self.remove_selection();
        }
        if let Some((a, b)) = self.selection() {
            self.remove(a, b, Run::Alone);
        }
    }
}

/// The end of a piece that begins at or behind a byte and whose text ends at another.
fn end_behind(all: &[Piece], from: usize, at: usize) -> Option<usize> {
    let ends = |p: &&Piece| p.open.start >= from && p.text.end == at && !p.close.is_empty();
    let inner = |p: &Piece| end_behind(&p.inside, from, at);
    all.iter()
        .find_map(inner)
        .or_else(|| all.iter().find(ends).map(|p| p.close.end))
}

#[cfg(all(test, feature = "html"))]
mod tests {
    use std::cell::Cell;
    use std::sync::LazyLock;
    use std::time::{Duration, Instant};

    use super::*;

    thread_local! {
        /// How often the clock was looked at, and what it shows from the second time on.
        static LOOKS: Cell<u32> = const { Cell::new(0) };
        static LATER: Cell<u64> = const { Cell::new(0) };
    }

    fn clock() -> Instant {
        static START: LazyLock<Instant> = LazyLock::new(Instant::now);
        LOOKS.set(LOOKS.get() + 1);
        let later = if LOOKS.get() == 1 { 0 } else { LATER.get() };
        *START + Duration::from_millis(later)
    }

    fn pasted_after(milliseconds: u64, html: &str) -> String {
        LOOKS.set(0);
        LATER.set(milliseconds);
        let from = Formatted {
            html: html.into(),
            plain: "plain".into(),
        };
        let mut d = Document::new("");
        d.paste_by(&from, clock);
        assert!(LOOKS.get() > 1, "nobody looked at the clock");
        d.text()
    }

    #[test]
    fn a_paste_that_takes_half_a_second_is_plain_text() {
        // Words for the line at the caret, and blocks.
        let words = ("<b>a</b> b ".repeat(400), "**a** b ".repeat(400));
        let blocks = ("<h1>a</h1>".repeat(400), "# a\n\n".repeat(400));
        for (html, markdown) in [words, blocks] {
            assert_eq!(pasted_after(499, &html).trim_end(), markdown.trim_end());
            assert_eq!(pasted_after(501, &html), "plain");
        }
    }
}
