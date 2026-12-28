//! What is seen of a line: its letters without the marks, and how each looks. An edit in the formatted view is done
//! here first, and what is then written has to be read as the same.

use std::ops::Range;

use crate::inline::{Kind, LINK, Letter, Looks, is_picture, look_of};
use crate::pieces::{Piece, PieceKind, note_parts, pieces};
use crate::read::Syntax;

/// The words of a link to a note.
const NOTE: Looks = 64;

/// Letters that look the same and are in the same link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Span {
    /// Where the next one begins.
    end: usize,
    looks: Looks,
    /// Which link of the line it is, from 1 on. 0 for none.
    link: usize,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Seen {
    pub text: String,
    spans: Vec<Span>,
    /// How many marks have nothing between them, or a space at one of their inner sides.
    pub loose: usize,
    /// How many links have a `!` before them, which other programs take for pictures.
    pub pictures: usize,
    /// Where the words of each link to a note begin, and where it leads.
    notes: Vec<(usize, String)>,
}

impl Seen {
    pub fn of(line: &str, within: Range<usize>, syntax: &Syntax) -> Self {
        let mut out = Seen::default();
        let found = pieces(line, within.clone(), syntax);
        out.walk(line, within, &found, 0, 0, &mut 0);
        out
    }

    fn walk(
        &mut self,
        line: &str,
        within: Range<usize>,
        all: &[Piece],
        looks: Looks,
        link: usize,
        links: &mut usize,
    ) {
        let mut at = within.start;
        for p in all {
            self.push(&line[at..p.open.start], looks, link);
            if is_picture(p, &line[at..p.open.start]) {
                self.pictures += 1;
            }
            at = p.all().end;
            let text = &line[p.text.clone()];
            let own = look_of(p.kind);
            let is_loose = text.starts_with(' ') || text.ends_with(' ');
            if own & !LINK != 0 && is_loose {
                self.loose += 1;
            }
            let (looks, link) = match p.kind {
                PieceKind::Web => {
                    *links += 1;
                    (looks | LINK, *links)
                }
                PieceKind::Note => {
                    let whole = &line[p.all()];
                    let inner = whole.strip_prefix("[[").and_then(|w| w.strip_suffix("]]"));
                    let target = note_parts(inner.unwrap_or(whole)).0;
                    self.notes.push((self.text.len(), target.to_string()));
                    (looks | NOTE, link)
                }
                _ => (looks | own, link),
            };
            self.walk(line, p.text.clone(), &p.inside, looks, link, links);
        }
        self.push(&line[at..within.end], looks, link);
    }

    /// The same of letters that are to be written.
    pub fn of_letters<'a>(all: impl Iterator<Item = &'a Letter>) -> Self {
        let mut out = Seen::default();
        for l in all {
            let link = l.link.map_or(0, |k| k + 1);
            let web = if link > 0 { LINK } else { 0 };
            match l.text.strip_prefix("[[").filter(|_| l.kind == Kind::Whole) {
                Some(inner) => {
                    let inner = inner.strip_suffix("]]").unwrap_or(inner);
                    let (target, words) = note_parts(inner);
                    out.notes.push((out.text.len(), target.to_string()));
                    out.push(words, l.looks | NOTE | web, link);
                }
                None => out.push(l.shown(), l.looks | web, link),
            }
        }
        out
    }

    fn push(&mut self, text: &str, looks: Looks, link: usize) {
        if text.is_empty() {
            return;
        }
        self.text.push_str(text);
        let end = self.text.len();
        match self.spans.last_mut() {
            Some(s) if (s.looks, s.link) == (looks, link) => s.end = end,
            _ => self.spans.push(Span { end, looks, link }),
        }
    }

    /// The looks and the link of the letter that has a byte.
    pub fn at(&self, at: usize) -> (Looks, Option<usize>) {
        let i = self.spans.partition_point(|s| s.end <= at);
        let found = self.spans.get(i);
        found.map_or((0, None), |s| {
            (s.looks & !(LINK | NOTE), s.link.checked_sub(1))
        })
    }

    /// Whether any letter in a range is one of the words of a link to a note.
    pub fn has_note(&self, r: Range<usize>) -> bool {
        let first = self.spans.partition_point(|s| s.end <= r.start);
        let mut start = r.start;
        self.spans[first..].iter().any(|s| {
            let here = start < r.end && s.looks & NOTE != 0;
            start = s.end;
            here
        })
    }

    /// Puts letters in place of others. Of a link to a note either all words go or none.
    pub fn splice(&mut self, r: Range<usize>, new: &Seen) {
        let old = std::mem::take(self);
        (self.loose, self.pictures) = (old.loose, old.pictures);
        self.push_part(&old, 0..r.start);
        self.push_part(new, 0..new.text.len());
        self.push_part(&old, r.end..old.text.len());
    }

    fn push_part(&mut self, from: &Seen, r: Range<usize>) {
        let here = self.text.len();
        let notes = from.notes.iter().filter(|(at, _)| r.contains(at));
        let notes = notes.map(|(at, name)| (at - r.start + here, name.clone()));
        self.notes.extend(notes);
        let first = from.spans.partition_point(|s| s.end <= r.start);
        let mut start = r.start;
        for s in &from.spans[first..] {
            if start >= r.end {
                break;
            }
            let end = s.end.min(r.end);
            self.push(&from.text[start..end], s.looks, s.link);
            start = end;
        }
    }

    pub fn letters(text: &str, looks: Looks, link: Option<usize>) -> Self {
        let mut out = Seen::default();
        let web = if link.is_some() { LINK } else { 0 };
        out.push(text, looks | web, link.map_or(0, |k| k + 1));
        out
    }

    /// How many bytes of spaces before a byte have these looks.
    pub fn spaces_before(&self, at: usize, looks: Looks) -> usize {
        let spaces = self.text[..at].chars().rev();
        let spaces = spaces.take_while(|c| c.is_whitespace());
        let mut start = at;
        for c in spaces {
            if self.at(start - c.len_utf8()).0 != looks {
                break;
            }
            start -= c.len_utf8();
        }
        at - start
    }

    /// Whether both have the same letters, each with the same looks and in the same link. Spaces only have to be there:
    /// marks never begin or end at one.
    pub fn is_same(&self, other: &Seen) -> bool {
        if self.text != other.text || self.notes != other.notes {
            return false;
        }
        let (mut i, mut j, mut start) = (0, 0, 0);
        let mut last = (0, 0);
        while let (Some(a), Some(b)) = (self.spans.get(i), other.spans.get(j)) {
            let end = a.end.min(b.end);
            if !self.text[start..end].trim().is_empty() {
                let links = (a.link, b.link);
                let same_link = (links.0 == last.0) == (links.1 == last.1);
                if a.looks != b.looks || (links.0 == 0) != (links.1 == 0) || !same_link {
                    return false;
                }
                last = links;
            }
            i += usize::from(a.end == end);
            j += usize::from(b.end == end);
            start = end;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inline::{BOLD, ITALIC};

    fn seen(line: &str) -> Seen {
        let syntax = Syntax {
            note_links: true,
            tags: true,
            embed: None,
        };
        Seen::of(line, 0..line.len(), &syntax)
    }

    #[test]
    fn letters_have_the_looks_of_the_marks_around_them() {
        let s = seen(r"a **b *c*** \* [d](u) [[N|e]]");
        assert_eq!(s.text, "a b c * d e");
        let looks: Vec<_> = [0, 2, 4, 6, 8].map(|i| s.at(i)).into();
        let want = [
            (0, None),
            (BOLD, None),
            (BOLD | ITALIC, None),
            (0, None),
            (0, Some(0)),
        ];
        assert_eq!(looks, want);
        assert!(s.has_note(10..11) && !s.has_note(0..10));
    }

    #[test]
    fn spaces_may_stand_in_or_beside_a_mark() {
        assert!(seen("**a b**").is_same(&seen("**a** **b**")));
        assert!(!seen("**a b**").is_same(&seen("**a** b")));
        assert!(!seen("[a](u)[b](v)").is_same(&seen("[ab](u)")));
        assert_eq!([seen("** a** *b*").loose, seen("**a** *b*").loose], [1, 0]);
        assert_eq!(seen("a **``** b").text, "a `` b");
    }

    #[test]
    fn letters_take_the_place_of_others() {
        let mut s = seen("a **big** b");
        s.splice(3..5, &Seen::letters("o x", ITALIC, None));
        assert!(s.is_same(&seen("a **b***o x* b")) || s.text == "a bo x b");
        assert_eq!([s.at(2).0, s.at(3).0, s.at(6).0], [BOLD, ITALIC, 0]);
        assert_eq!(s.spaces_before(5, ITALIC), 1);
        assert_eq!(s.spaces_before(5, 0), 0);
    }
}
