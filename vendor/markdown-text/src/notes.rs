//! The words of a link to a note. While they are the name of the note, `[[Plan]]`, writing in them gives the link words
//! of its own, `[[Plan|new words]]`, so that it still leads to the note.

use std::ops::Range;

use crate::document::Document;
use crate::history::Run;
use crate::lines::Pos;
use crate::links::note_link;
use crate::pieces::{Piece, PieceKind, pieces};
use crate::rewrite::append;
use crate::seen::Seen;

impl Document {
    /// Whether the name of a note is being completed at the caret, such as with a list of names that the app has on
    /// show. As long as it is, what is typed into a link to a note is the name and not words for it.
    pub fn set_completing_note(&mut self, on: bool) {
        self.completing_note = on;
    }

    pub fn is_completing_note(&self) -> bool {
        self.completing_note
    }

    /// Changes that go into the words of drawn links to notes, with what keeps the name of each: the name goes in front
    /// of the words when they become others, and goes when they are the name again. `caret` is a byte of the new text.
    pub(crate) fn keep_names(
        &self,
        lines: [usize; 2],
        swaps: &mut Vec<(Range<usize>, String)>,
        caret: &mut usize,
    ) {
        if self.completing_note {
            return;
        }
        let place = swaps.first().map_or(0, |(r, _)| r.start);
        let lines = &lines[..if lines[0] == lines[1] { 1 } else { 2 }];
        for &line in lines {
            let source = self.lines()[line].text();
            let start = self.offset(Pos::new(line, 0));
            let links = self.drawn_links(line).into_iter();
            let is_written = |p: &Piece| self.written_link == Some(Pos::new(line, p.open.start));
            for p in links.filter(|p| p.kind == PieceKind::Note && !is_written(p)) {
                let words = start + p.text.start..start + p.text.end;
                let mut new = source[p.text.clone()].to_string();
                let within = |r: &Range<usize>| words.start <= r.start && r.end <= words.end;
                for (r, text) in swaps.iter().rev().filter(|(r, _)| within(r)) {
                    new.replace_range(r.start - words.start..r.end - words.start, text);
                }
                let name = p.target(source);
                let has_name = p.hides_address(source);
                if new.is_empty() || new == source[p.text.clone()] || (new == name) != has_name {
                    continue;
                }
                let before = start + p.open.start + 2;
                let text = if has_name {
                    String::new()
                } else {
                    format!("{name}|")
                };
                if words.start <= place {
                    *caret = *caret + text.len() - (words.start - before);
                }
                let at = swaps.partition_point(|(r, _)| r.start < words.start);
                swaps.insert(at, (before..words.start, text));
            }
        }
    }

    /// Goes out of the words of a link to a note, for signs that they cannot hold. Within the words the link becomes two,
    /// which lead to the same note, and the caret is between them.
    pub(crate) fn leave_name(&mut self) {
        let c = self.caret;
        let link = self.label_around(c);
        let Some(p) = link.filter(|p| p.kind == PieceKind::Note) else {
            return;
        };
        if c.col == p.text.start {
            return self.put_caret(Pos::new(c.line, p.open.start));
        }
        if c.col == p.text.end {
            return self.put_caret(Pos::new(c.line, p.close.end));
        }
        let l = &self.lines()[c.line];
        let (text, prefix) = (l.text(), l.prefix());
        let [first, second] = parted(text, &p, c.col);
        let raw = format!(
            "{}{first}{second}{}",
            &text[prefix..p.open.start],
            &text[p.close.end..]
        );
        // The marks of the two can be some together with those around them, so the line may have to be written anew.
        let mut letters = self.letters_beside(c, false);
        append(&mut letters, self.letters_beside(c, true));
        let new = self.write_line(&text[..prefix], letters, &raw);
        let (at, len) = (self.letters_of(c.line).of(c.col), text.len());
        let looks = self.looks_to_type();
        self.swap_part(c.line, 0..len, &new, Run::Alone);
        self.also(|d| d.put_at_letter(c.line, at, looks, false));
    }

    /// Whether text can go into the words of the link to a note at the caret as it is, with all that is on show before
    /// and the text on show afterward.
    pub(crate) fn fits_name(&self, text: &str) -> bool {
        let c = self.caret;
        let link = self.label_around(c);
        let Some(p) = link.filter(|p| p.kind == PieceKind::Note) else {
            return true;
        };
        let l = &self.lines()[c.line];
        let (line, prefix) = (l.text(), l.prefix());
        let seen = |line: &str| Seen::of(line, prefix..line.len(), self.syntax()).text;
        let mut want = seen(line);
        want.insert_str(self.letters_of(c.line).of(c.col), text);
        let words = format!(
            "{}{text}{}",
            &line[p.text.start..c.col],
            &line[c.col..p.text.end]
        );
        let (before, after) = (&line[..p.open.start], &line[p.close.end..]);
        // The name of the note goes in front of words of their own.
        seen(&format!(
            "{before}{}{after}",
            note_link(&words, p.target(line))
        )) == want
    }

    /// Text for the words of a link to a note, without the signs that would end it.
    pub(crate) fn for_note(&self, at: Pos, to: Pos, p: &Piece, text: &str) -> String {
        let clean = text.replace(['[', ']'], "");
        if !clean.contains('`') {
            return clean;
        }
        // With one before the link it would make code of what is between them.
        let l = &self.lines()[at.line];
        let end = to.col.min(p.text.end).max(at.col);
        let all = format!("{}{clean}{}", &l.text()[..at.col], &l.text()[end..]);
        let found = pieces(&all, l.prefix()..all.len(), self.syntax());
        fn has(all: &[Piece], start: usize) -> bool {
            all.iter()
                .any(|p| p.open.start == start || has(&p.inside, start))
        }
        if has(&found, p.open.start) {
            clean
        } else {
            clean.replace('`', "")
        }
    }

    /// Typed text. A link to a note that comes about around the caret is still being written, so it stays open as text
    /// until the caret leaves it. One that comes about with its last bracket is drawn, and what is changed in it until
    /// the caret leaves it is its name.
    pub(crate) fn put_typed(&mut self, a: Pos, b: Pos, text: &str) {
        let was_in = self.label_around(a).is_some();
        self.put(a, b, text, Run::Typing);
        let p = self.label_around(self.caret).filter(|_| !was_in);
        if let Some(p) = p.filter(|p| p.kind == PieceKind::Note) {
            self.open_link_at(Pos::new(self.caret.line, p.open.start));
        } else if text.ends_with(']') && !was_in {
            let c = self.caret;
            let links = self.drawn_links(c.line).into_iter();
            let mut ending = links.filter(|p| p.kind == PieceKind::Note && p.close.end == c.col);
            self.written_link = ending.next().map(|p| Pos::new(c.line, p.open.start));
        }
    }
}

/// The two links that a link to a note becomes when it is parted at a byte of its words.
pub(crate) fn parted(line: &str, p: &Piece, col: usize) -> [String; 2] {
    let part = |r: Range<usize>| {
        let words = &line[r];
        if words.is_empty() {
            String::new()
        } else {
            note_link(words, p.target(line))
        }
    };
    [part(p.text.start..col), part(col..p.text.end)]
}
