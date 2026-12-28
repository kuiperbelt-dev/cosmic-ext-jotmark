//! The text as lines, each with its own line ending, so that joining them gives the text back byte for byte.

use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::read::{self, Facts, LineKind, Syntax};

/// A place in the text: a line, and a byte in it that is never inside a character or a line ending.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pos {
    pub line: usize,
    pub col: usize,
}

impl Pos {
    pub fn new(line: usize, col: usize) -> Self {
        Pos { line, col }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ending {
    /// The last line of the text.
    #[default]
    None,
    Lf,
    CrLf,
}

impl Ending {
    pub fn as_str(self) -> &'static str {
        match self {
            Ending::None => "",
            Ending::Lf => "\n",
            Ending::CrLf => "\r\n",
        }
    }
}

/// Lines of all documents count here, so that what is kept for a line is never taken for that of another text.
static LINES_MADE: AtomicU64 = AtomicU64::new(0);

/// One line of the text and what it is.
#[derive(Clone, Debug)]
pub struct Line {
    text: String,
    ending: Ending,
    id: u64,
    pub(crate) facts: Facts,
    pub(crate) kind: LineKind,
    pub(crate) block: Range<usize>,
}

impl Line {
    /// Without its line ending.
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn ending(&self) -> Ending {
        self.ending
    }

    /// Stays the same while the text of the line does, wherever the line moves. A changed line has a new one. No two
    /// lines have the same, in this document or another; only a clone of a document has those of the first.
    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn kind(&self) -> LineKind {
        self.kind
    }

    /// The bytes of indent, bullet, box, `#` or `>` before the line's own text.
    pub fn prefix(&self) -> usize {
        match self.kind {
            LineKind::Heading(_) | LineKind::Item(_) | LineKind::Quote => self.facts.prefix,
            _ => 0,
        }
    }

    /// The lines that open together with this one: a whole table or code block, or the line alone.
    pub fn block(&self) -> Range<usize> {
        self.block.clone()
    }

    fn full_len(&self) -> usize {
        self.text.len() + self.ending.as_str().len()
    }

    fn full(&self) -> String {
        format!("{}{}", self.text, self.ending.as_str())
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Lines {
    all: Vec<Line>,
}

/// `text` cut into lines without their endings. There is always one line more than there are endings.
fn cut(text: &str) -> impl Iterator<Item = (&str, Ending)> {
    text.split_inclusive('\n')
        .chain(text.is_empty().then_some(""))
        .chain(text.ends_with('\n').then_some(""))
        .map(|l| match l.strip_suffix('\n') {
            None => (l, Ending::None),
            Some(l) => match l.strip_suffix('\r') {
                Some(l) => (l, Ending::CrLf),
                None => (l, Ending::Lf),
            },
        })
}

impl Lines {
    pub fn new(text: &str, syntax: &Syntax) -> Self {
        let mut lines = Lines {
            all: Self::make(text, syntax),
        };
        read::mark(&mut lines.all);
        lines
    }

    fn make(text: &str, syntax: &Syntax) -> Vec<Line> {
        cut(text)
            .map(|(l, ending)| {
                let facts = Facts::of(l, syntax);
                Line {
                    text: l.to_string(),
                    ending,
                    id: LINES_MADE.fetch_add(1, Ordering::Relaxed),
                    kind: facts.kind,
                    facts,
                    block: 0..0,
                }
            })
            .collect()
    }

    /// Reads every line again, for another syntax.
    pub fn reread(&mut self, syntax: &Syntax) {
        for l in &mut self.all {
            l.facts = Facts::of(&l.text, syntax);
        }
        read::mark(&mut self.all);
    }

    pub fn all(&self) -> &[Line] {
        &self.all
    }

    pub fn text(&self) -> String {
        let mut s = String::with_capacity(self.len_bytes());
        for l in &self.all {
            s.push_str(&l.text);
            s.push_str(l.ending.as_str());
        }
        s
    }

    fn len_bytes(&self) -> usize {
        self.all.iter().map(Line::full_len).sum()
    }

    pub fn end(&self) -> Pos {
        let line = self.all.len() - 1;
        Pos::new(line, self.all[line].text.len())
    }

    /// The nearest place that exists: inside the text and not inside a character.
    pub fn clamp(&self, p: Pos) -> Pos {
        let Some(l) = self.all.get(p.line) else {
            return self.end();
        };
        let mut col = p.col.min(l.text.len());
        while !l.text.is_char_boundary(col) {
            col -= 1;
        }
        Pos::new(p.line, col)
    }

    pub fn offset(&self, p: Pos) -> usize {
        self.all[..p.line].iter().map(Line::full_len).sum::<usize>() + p.col
    }

    /// The line that holds the byte, and the byte's place in the line with its ending.
    fn locate(&self, offset: usize) -> (usize, usize) {
        self.locate_from((0, 0), offset)
    }

    /// The same, looked for from a line whose first byte is known and not behind it.
    fn locate_from(&self, (line, start): (usize, usize), offset: usize) -> (usize, usize) {
        let mut rest = offset - start;
        for (i, l) in self.all.iter().enumerate().skip(line) {
            let n = l.full_len();
            if rest < n || i + 1 == self.all.len() {
                return (i, rest.min(n));
            }
            rest -= n;
        }
        (0, 0)
    }

    pub fn pos(&self, offset: usize) -> Pos {
        let (line, col) = self.locate(offset);
        self.clamp(Pos::new(line, col))
    }

    pub fn slice(&self, r: Range<usize>) -> String {
        let (a, from) = self.locate(r.start);
        let (b, to) = self.locate(r.end);
        if a == b {
            return self.all[a].full()[from..to].to_string();
        }
        let mut s = self.all[a].full()[from..].to_string();
        for l in &self.all[a + 1..b] {
            s.push_str(&l.text);
            s.push_str(l.ending.as_str());
        }
        s.push_str(&self.all[b].full()[..to]);
        s
    }

    #[cfg(test)]
    pub fn splice(&mut self, r: Range<usize>, new: &str, syntax: &Syntax) {
        self.splice_all([(r, new)], syntax);
    }

    /// Puts new text in place of ranges of bytes, one after the other, each as it is after those before it.
    pub fn splice_all<'a>(
        &mut self,
        swaps: impl IntoIterator<Item = (Range<usize>, &'a str)>,
        syntax: &Syntax,
    ) {
        let mut near = (0, 0);
        for (r, new) in swaps {
            near = self.swap(r, new, near, syntax);
        }
        read::mark(&mut self.all);
    }

    /// The only code that changes the text. The kinds of the lines are not settled after it. `near` is a line to look
    /// from and the byte that it starts at, and what comes back is the same for the changed line.
    fn swap(
        &mut self,
        r: Range<usize>,
        new: &str,
        near: (usize, usize),
        syntax: &Syntax,
    ) -> (usize, usize) {
        let near = if near.1 <= r.start { near } else { (0, 0) };
        let (a, from) = self.locate_from(near, r.start);
        let start = r.start - from;
        let (mut b, to) = self.locate_from((a, start), r.end);
        let mut s = String::from(&self.all[a].full()[..from]);
        s.push_str(new);
        s.push_str(&self.all[b].full()[to..]);
        if !s.ends_with('\n') && b + 1 < self.all.len() {
            b += 1;
            s.push_str(&self.all[b].full());
        }
        let mut made = Self::make(&s, syntax);
        if b + 1 < self.all.len() {
            // The text after the last ending is the next line, which is there already.
            made.pop();
        }
        let mut taken = None;
        if self.all[a].text == made[0].text {
            made[0].id = self.all[a].id;
            taken = Some(a);
        }
        let last = made.len() - 1;
        if (last > 0 || taken.is_none()) && taken != Some(b) && self.all[b].text == made[last].text
        {
            made[last].id = self.all[b].id;
        }
        self.all.splice(a..=b, made);
        (a, start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(t: &str) -> Lines {
        Lines::new(t, &Syntax::default())
    }

    fn cut_up(l: &Lines) -> Vec<(&str, Ending)> {
        l.all().iter().map(|l| (l.text(), l.ending())).collect()
    }

    #[test]
    fn endings_belong_to_their_lines_and_come_back() {
        for t in [
            "",
            "a",
            "a\n",
            "a\r\nb\nc",
            "\n\n",
            "\r\n\r\n",
            "a\rb\n",
            "a\r\r\n",
        ] {
            assert_eq!(lines(t).text(), t);
        }
        assert_eq!(
            cut_up(&lines("a\r\nb\n")),
            [("a", Ending::CrLf), ("b", Ending::Lf), ("", Ending::None)]
        );
        assert_eq!(cut_up(&lines("")), [("", Ending::None)]);
    }

    #[test]
    fn a_splice_leaves_the_other_endings_alone() {
        let mut l = lines("one\r\ntwo\nthree\r\nfour");
        l.splice(4..7, "X\nY", &Syntax::default());
        assert_eq!(l.text(), "one\rX\nYo\nthree\r\nfour");
        assert_eq!(l.all().len(), 4);
        l.splice(4..7, "\ntw", &Syntax::default());
        assert_eq!(l.text(), "one\r\ntwo\nthree\r\nfour");
        assert_eq!(l.all()[0].text(), "one");
        l.splice(0..20, "", &Syntax::default());
        assert_eq!(cut_up(&l), [("", Ending::None)]);
    }

    #[test]
    fn a_line_keeps_its_id_while_its_text_stays() {
        let mut l = lines("card\nnext\nend");
        let ids: Vec<u64> = l.all().iter().map(Line::id).collect();
        l.splice(4..4, "\nnew", &Syntax::default());
        assert_eq!(l.text(), "card\nnew\nnext\nend");
        assert_eq!(l.all()[0].id(), ids[0]);
        assert_eq!(l.all()[2].id(), ids[1]);
        l.splice(5..5, "x", &Syntax::default());
        assert_eq!(l.all()[2].id(), ids[1]);
        assert!(!ids.contains(&l.all()[1].id()));
        // A line pushed down by an Enter at its start.
        l.splice(0..0, "\n", &Syntax::default());
        assert_eq!(l.all()[1].id(), ids[0]);
        // A line that moves up when those above it go.
        l.splice(0..11, "", &Syntax::default());
        assert_eq!(l.text(), "next\nend");
        assert_eq!([l.all()[0].id(), l.all()[1].id()], [ids[1], ids[2]]);
    }

    #[test]
    fn places_and_bytes_match() {
        let l = lines("aé\r\n\nb");
        assert_eq!(l.offset(Pos::new(2, 1)), 7);
        assert_eq!(l.pos(7), Pos::new(2, 1));
        assert_eq!(l.pos(5), Pos::new(1, 0));
        // Between \r and \n, and inside é.
        assert_eq!(l.pos(4), Pos::new(0, 3));
        assert_eq!(l.pos(2), Pos::new(0, 1));
        assert_eq!(l.clamp(Pos::new(9, 9)), Pos::new(2, 1));
        assert_eq!(l.slice(1..6), "é\r\n\n");
    }
}
