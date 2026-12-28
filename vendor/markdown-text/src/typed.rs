//! Typing and deleting in the formatted view. Each edit is done to the letters that are seen; `rewrite` finds the Markdown
//! for the result.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use crate::action::Edit;
use crate::document::Document;
use crate::drawn::Visible;
use crate::formatted::Sort;
use crate::history::Run;
use crate::inline::{HIGHLIGHT, ITALIC, Kind, Letters, Looks};
use crate::lines::Pos;
use crate::pieces::{Piece, PieceKind};
use crate::read::{Facts, LineKind};
use crate::rewrite::New;
use crate::seen::Seen;

impl Document {
    /// Does an edit in the formatted view. False for what is on show as it is, which is edited as such.
    pub(crate) fn edit_formatted(&mut self, edit: &Edit) -> bool {
        if self.sort(self.caret.line) == Sort::AsItIs && self.selection().is_none() {
            return false;
        }
        match edit {
            Edit::Insert(c) => self.type_text(&c.to_string(), true),
            Edit::Paste(text) if text.is_empty() => {}
            Edit::Paste(text) => {
                // An input method hands over a single sign in this way too.
                let mut chars = text.chars();
                let one = chars.next().filter(|_| chars.next().is_none());
                match one.filter(|c| !matches!(c, '\n' | '\r')) {
                    Some(c) => self.type_text(&c.to_string(), true),
                    None => self.step(|d| d.paste_markdown(text)),
                }
            }
            Edit::PasteFormatted(_) => return false,
            Edit::Enter if self.selection().is_some() => self.step(|d| {
                d.remove_selection();
                d.enter_formatted();
            }),
            Edit::Enter => self.enter_formatted(),
            Edit::Backspace | Edit::Delete if self.selection().is_some() => self.remove_selection(),
            Edit::Backspace => self.delete_letter(true),
            Edit::Delete => self.delete_letter(false),
            Edit::ToggleCheck { .. } => {}
        }
        true
    }

    /// Whether the caret is where text goes in as it is: in the words of a link to a note, which have rules of their own,
    /// and in a link that is open as text.
    pub(crate) fn is_in_note(&self) -> bool {
        let c = self.caret;
        self.open_link.is_some_and(|p| p.line == c.line)
            || self
                .label_around(c)
                .is_some_and(|p| p.kind == PieceKind::Note)
    }

    /// The web link that the caret is in the words of, as its number in the line.
    pub(crate) fn label_number(&self) -> Option<usize> {
        let (c, found) = (self.caret, self.pieces(self.caret.line));
        fn count(all: &[crate::pieces::Piece], col: usize, n: &mut usize) -> Option<usize> {
            all.iter().find_map(|p| {
                if p.kind != PieceKind::Web {
                    return count(&p.inside, col, n);
                }
                *n += 1;
                (p.text.start <= col && col <= p.text.end).then(|| *n - 1)
            })
        }
        count(&found, c.col, &mut 0)
    }

    fn type_text(&mut self, text: &str, by_hand: bool) {
        if let Some((a, b)) = self.selection() {
            let one_line = a.line == b.line && self.sort(a.line) == Sort::Text;
            if !one_line || !self.type_over(a, b, text) {
                self.step(|d| {
                    d.remove_selection();
                    d.type_text(text, false);
                });
                self.go_on_typing();
            }
            return;
        }
        match self.sort(self.caret.line) {
            Sort::Code => {
                let (held, c) = (self.take_by_hand(), self.caret);
                self.edit_code(c, c, text, Run::Typing);
                if by_hand {
                    self.note_typed(held, c.line, c.col, text.len());
                }
                return;
            }
            Sort::Thing | Sort::Fence => {
                self.step(|d| {
                    d.make_room();
                    d.type_text(text, by_hand);
                });
                return self.go_on_typing();
            }
            Sort::AsItIs => return self.put_typed(self.caret, self.caret, text),
            Sort::Text => {}
        }
        if self.is_in_note() {
            if !self.fit_into_name(text) {
                self.put_typed(self.caret, self.caret, text);
            }
            return;
        }
        self.give_room_behind_start(text);
        let (line, looks) = (self.caret.line, self.looks_to_type());
        let l = &self.lines()[line];
        let at = self.letters_of(line).of(self.caret.col);
        if at == 0 && matches!(l.kind(), LineKind::Heading(_)) && text.trim().is_empty() {
            // Spaces before the first letter of a heading are part of its start and not seen.
            let (start, link) = (Pos::new(line, l.prefix()), self.is_in_label());
            self.change_between(start, start, text, Run::Typing);
            return self.also(|d| d.put_at_letter(line, 0, looks, link));
        }
        if self.is_claimed_with(text) || self.is_name_with(text) {
            return;
        }
        let held = self.take_by_hand();
        let link = self.label_number();
        let (spaces, seen_len) = (self.spaces, self.letters_of(line).text.len());
        let new = |looks| New { text, looks, link };
        let found = self
            .looks_to_try(line, at, looks)
            .into_iter()
            .find_map(|looks| {
                let written = |n| self.with_letters(line, &(at..at), new(looks), n, true);
                written(spaces).or_else(|| written(0).filter(|_| spaces > 0))
            })
            .or_else(|| self.with_letters(line, &(at..at), new(looks), spaces, false));
        let (r, written) = found.unwrap_or_else(|| {
            let col = self.caret.col;
            (col..col, text.to_string())
        });
        self.swap_part(line, r, &written, Run::Typing);
        let is_space = text.trim().is_empty();
        let rest = seen_len - at;
        self.also(|d| d.put_before_rest(line, rest, looks, link.is_some()));
        // Spaces that the marks do not reach over yet.
        if self.typing.is_some() && is_space {
            self.spaces = spaces + text.len();
        }
        self.note_typed(held, line, at, text.len());
        if by_hand {
            if text.starts_with(['*', '_', '~', '=', '`', ')', ']']) {
                // What comes back when the format is undone has to be read alike too.
                self.agree();
            }
            self.take_for_markdown(text);
        }
    }

    /// Puts text into the words of a link to a note, or beside them, where it cannot just stand in them as it is. False
    /// where it can.
    pub(crate) fn fit_into_name(&mut self, text: &str) -> bool {
        if self.open_link.is_some() || self.fits_name(text) {
            return false;
        }
        if !text.contains(['[', ']']) && self.write_name(text) {
            return true;
        }
        if self.is_completing_note() {
            return false;
        }
        self.step(|d| {
            d.leave_name();
            d.type_text(text, false);
        });
        self.go_on_typing();
        true
    }

    /// Types into the words of a link to a note where a sign would be a mark together with one outside of it then. Those
    /// in the name have no backslash, so what is outside is written anew. False where that is not needed.
    fn write_name(&mut self, text: &str) -> bool {
        let c = self.caret;
        let l = &self.lines()[c.line];
        let (old, prefix) = (l.text(), l.prefix());
        let raw = format!("{}{text}{}", &old[prefix..c.col], &old[c.col..]);
        let mut letters = Letters::read(old, prefix..old.len(), self.syntax());
        let name = letters
            .all
            .iter_mut()
            .find(|l| l.source.start < c.col && c.col < l.source.end);
        let Some(name) = name.filter(|l| l.kind == Kind::Whole && l.text.len() == l.source.len())
        else {
            return false;
        };
        name.text.insert_str(c.col - name.source.start, text);
        let new = self.write_line(&old[..prefix], letters, &raw);
        if new[prefix.min(new.len())..] == raw {
            return false;
        }
        let v = self.letters_of(c.line);
        let (at, looks, link) = (
            v.of(c.col) + text.len(),
            self.looks_to_type(),
            self.is_in_label(),
        );
        let (len, at_end) = (old.len(), old[c.col..].starts_with("]]"));
        self.swap_part(c.line, 0..len, &new, Run::Typing);
        self.also(|d| {
            d.put_at_letter(c.line, at, looks, link);
            let at = d.caret;
            if at_end && d.lines()[at.line].text()[..at.col].ends_with("]]") {
                d.put_caret(Pos::new(at.line, at.col - 2));
            }
        });
        true
    }

    /// The looks for a letter typed at a place, the ones that were asked for first. Slanted and highlighted text cannot
    /// end within a word, so a letter in a word may have to look like that.
    fn looks_to_try(&self, line: usize, at: usize, looks: Looks) -> Vec<Looks> {
        let l = &self.lines()[line];
        let seen = Seen::of(l.text(), l.prefix()..l.text().len(), self.syntax());
        let last = seen.text[..at].chars().next_back();
        let before = last.map(|c| seen.at(at - c.len_utf8()).0);
        let after = (at < seen.text.len()).then(|| seen.at(at).0);
        let whole = ITALIC | HIGHLIGHT;
        let near = [before, after].into_iter().flatten();
        let mut out = vec![looks];
        out.extend(near.clone().map(|n| looks & !whole | n & whole));
        out.extend(near);
        let mut tried = Vec::with_capacity(out.len());
        for l in out {
            if !tried.contains(&l) {
                tried.push(l);
            }
        }
        tried
    }

    /// Puts text in place of letters of one line, with the looks of the first of them.
    fn type_over(&mut self, a: Pos, b: Pos, text: &str) -> bool {
        let line = a.line;
        let v = self.letters_of(line);
        let r = v.of(a.col)..v.of(b.col);
        let l = &self.lines()[line];
        let seen = Seen::of(l.text(), l.prefix()..l.text().len(), self.syntax());
        if r.is_empty()
            || self.cuts_note(line, &v, &r)
            || self.open_link.is_some_and(|p| p.line == line)
        {
            return false;
        }
        let (looks, link) = seen.at(r.start);
        let new = New { text, looks, link };
        let found = [true, false]
            .into_iter()
            .find_map(|strict| self.with_letters(line, &r, new, 0, strict));
        let Some((part, written)) = found else {
            return false;
        };
        let rest = v.text.len() - r.end;
        self.swap_part(line, part, &written, Run::Typing);
        self.also(|d| d.put_before_rest(line, rest, looks, link.is_some()));
        true
    }

    /// A box, and the `#` of a heading, may have no space behind it while there is no text. It needs one before a letter.
    fn give_room_behind_start(&mut self, text: &str) {
        let l = &self.lines()[self.caret.line];
        let needs = match l.kind() {
            LineKind::Heading(_) => true,
            LineKind::Item(i) => i.check.is_some(),
            LineKind::Quote => text.starts_with(' '),
            _ => false,
        };
        let prefix = l.prefix();
        let c = self.caret;
        let is_first = c.col == prefix || self.letters_of(c.line).of(c.col) == 0;
        if needs && !l.text()[..prefix].ends_with(' ') && is_first {
            let start = Pos::new(c.line, prefix);
            self.change_between(start, start, " ", Run::Typing);
            // It may be among the marks that the text begins with.
            self.also(|d| d.put_caret(Pos::new(c.line, c.col.max(prefix) + 1)));
        }
    }

    /// Types text that makes the line one of the app's own. It stays text until the caret leaves it.
    fn is_claimed_with(&mut self, text: &str) -> bool {
        let c = self.caret;
        let l = &self.lines()[c.line];
        let plain = l.kind() == LineKind::Text && self.syntax().embed.is_some();
        if !plain || !self.letters_of(c.line).hidden.is_empty() {
            return false;
        }
        let new = format!("{}{text}{}", &l.text()[..c.col], &l.text()[c.col..]);
        if !matches!(Facts::of(&new, self.syntax()).kind, LineKind::Embed { .. }) {
            return false;
        }
        self.claimed = Some(c.line);
        self.change_between(c, c, text, Run::Typing);
        true
    }

    /// Types the first letters of a name between brackets that are there already. The link stays open as text until the
    /// caret leaves it.
    fn is_name_with(&mut self, text: &str) -> bool {
        let c = self.caret;
        let l = self.lines()[c.line].text();
        if !l[..c.col].ends_with("[[") || !l[c.col..].starts_with("]]") || !self.syntax().note_links
        {
            return false;
        }
        self.put_typed(c, c, text);
        true
    }

    // Deleting

    fn delete_letter(&mut self, back: bool) {
        let c = self.caret;
        match self.sort(c.line) {
            Sort::Text => {}
            Sort::Code => return self.delete_in_code(back),
            Sort::Thing | Sort::Fence => return self.delete_thing(back),
            Sort::AsItIs => return self.delete(back),
        }
        let v = self.letters_of(c.line);
        let at = v.of(c.col);
        let letter = if back {
            let last = v.text[..at].graphemes(true).next_back();
            last.map(|g| at - g.len()..at)
        } else {
            let next = v.text[at..].graphemes(true).next();
            next.map(|g| at..at + g.len())
        };
        let Some(r) = letter else {
            return self.delete_at_edge(back);
        };
        let link = self.label_number().is_some();
        self.remove_letters(c.line, r, (self.looks_to_type(), link), Run::Deleting);
    }

    /// Where the words of each link to a note are among the letters of a line.
    fn note_words(&self, line: usize, v: &Visible) -> Vec<Range<usize>> {
        fn gather(all: &[Piece], v: &Visible, out: &mut Vec<Range<usize>>) {
            for p in all {
                if p.kind == PieceKind::Note {
                    out.push(v.of(p.text.start)..v.of(p.text.end));
                }
                gather(&p.inside, v, out);
            }
        }
        let mut out = Vec::new();
        if self.lines()[line].text().contains("[[") {
            gather(&self.pieces(line), v, &mut out);
        }
        out
    }

    /// Whether a range of letters has a part of the words of a link to a note, and not all of them.
    fn cuts_note(&self, line: usize, v: &Visible, r: &Range<usize>) -> bool {
        let mut words = self.note_words(line, v).into_iter();
        words.any(|w| {
            let meets = w.start < r.end && r.start < w.end;
            meets && !(r.start <= w.start && w.end <= r.end)
        })
    }

    /// Where the words of a link to a note begin or end within a range of letters that has only a part of them.
    fn note_edges(&self, line: usize, v: &Visible, r: &Range<usize>) -> Vec<usize> {
        let words = self.note_words(line, v).into_iter();
        let within = |at: &usize| r.start < *at && *at < r.end;
        words
            .filter_map(|w| match (r.start <= w.start, w.end <= r.end) {
                (true, false) => Some(w.start),
                (false, true) => Some(w.end),
                _ => None,
            })
            .filter(within)
            .collect()
    }

    /// Takes letters out of a line of text. The next one gets the looks.
    fn remove_letters(
        &mut self,
        line: usize,
        r: Range<usize>,
        (looks, link): (Looks, bool),
        run: Run,
    ) {
        let v = self.letters_of(line);
        let is_open = self.open_link.is_some_and(|p| p.line == line);
        let edges = self.note_edges(line, &v, &r);
        if is_open || (edges.is_empty() && self.cuts_note(line, &v, &r)) {
            let a = *self.sides(line, &v, r.start).last().unwrap_or(&0);
            let b = self.sides(line, &v, r.end)[0];
            return self.remove(Pos::new(line, a), Pos::new(line, b), run);
        }
        if !edges.is_empty() {
            // What goes of the words of a link that stays is for the link.
            return self.step(|d| {
                let mut end = r.end;
                for edge in edges.into_iter().rev().chain([r.start]) {
                    d.remove_letters(line, edge..end, (looks, link), run);
                    end = edge;
                }
            });
        }
        let l = &self.lines()[line];
        let mut seen = Seen::of(l.text(), l.prefix()..l.text().len(), self.syntax());
        if self.spaces > 0 && r.start >= self.spaces {
            // Those that were typed with looks which the text does not say.
            let end = self.letters_of(line).of(self.caret.col);
            let typed = end - self.spaces..end;
            let same = Seen::letters(&seen.text[typed.clone()], looks, None);
            seen.splice(typed, &same);
        }
        let held = self.take_by_hand();
        let nothing = New {
            text: "",
            looks: 0,
            link: None,
        };
        let Some((part, written)) = self.with_letters(line, &r, nothing, 0, false) else {
            let l = &self.lines()[line];
            let prefix = l.prefix();
            if l.kind() == LineKind::Quote && !l.text()[..prefix].ends_with(' ') {
                // The space that is the first letter now would be a part of the start.
                let start = Pos::new(line, prefix);
                self.step(|d| {
                    d.change_between(start, start, " ", run);
                    d.remove_letters(line, r, (looks, link), run);
                });
            }
            return;
        };
        self.swap_part(line, part, &written, run);
        let rest = v.text.len() - r.end;
        self.also(|d| d.put_before_rest(line, rest, looks, link));
        seen.splice(r.clone(), &Seen::default());
        if self.typing.is_some() {
            self.spaces = seen.spaces_before(r.start, looks);
        }
        self.note_gone(held, line, r);
    }

    pub(crate) fn remove_selection(&mut self) {
        if let Some((a, b)) = self.selection() {
            self.remove_selected(a, b);
            self.anchor = None;
            self.snap_caret();
        }
    }

    fn remove_selected(&mut self, a: Pos, b: Pos) {
        let (looks, link) = self.first_looks(a);
        if a.line == b.line && self.sort(a.line) == Sort::Text {
            let v = self.letters_of(a.line);
            let r = v.of(a.col)..v.of(b.col);
            if r.is_empty() {
                return self.move_to(b);
            }
            return self.remove_letters(a.line, r, (looks, link), Run::Alone);
        }
        self.remove_between(a, b, false, looks);
    }

    /// The looks of the first letter behind a place, and whether it is one of a web link.
    fn first_looks(&self, a: Pos) -> (Looks, bool) {
        if self.sort(a.line) != Sort::Text {
            return (0, false);
        }
        let l = &self.lines()[a.line];
        let seen = Seen::of(l.text(), l.prefix()..l.text().len(), self.syntax());
        let at = self.letters_of(a.line).of(a.col);
        if at < seen.text.len() {
            let (looks, link) = seen.at(at);
            (looks, link.is_some())
        } else {
            (self.looks_to_type(), false)
        }
    }
}
