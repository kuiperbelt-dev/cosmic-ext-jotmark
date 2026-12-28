//! The pieces of Markdown inside a line: bold, italic, struck out, highlighted, code, links, tags and signs behind a backslash, each with the places of its hidden start,
//! its text and its hidden end. Pieces lie inside pieces, as in a link with a bold word.

use std::cell::Cell;
use std::ops::Range;

use crate::read::Syntax;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PieceKind {
    Bold,
    Italic,
    /// `~~struck out~~`.
    Struck,
    /// `==highlighted==`.
    Highlight,
    Code,
    /// `[label](address)`.
    Web,
    /// An address as it stands in the text.
    Address,
    /// `[[Note]]`, `[[Note|shown]]`.
    Note,
    /// `#tag`, with its `#`.
    Tag,
    /// A sign after a backslash, which is no mark: `\*`. The backslash is what it hides.
    Escape,
}

/// Byte ranges of the line. `open` and `close` are empty for a piece that hides nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub kind: PieceKind,
    pub open: Range<usize>,
    pub text: Range<usize>,
    pub close: Range<usize>,
    pub inside: Vec<Piece>,
}

/// What a link leads to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Link {
    Web(String),
    /// The name of the note, without a `#heading` after it.
    Note(String),
    /// Without the `#`.
    Tag(String),
}

impl Piece {
    /// All of the piece, with what it hides.
    pub fn all(&self) -> Range<usize> {
        self.open.start..self.close.end
    }

    /// Whether its hidden characters say more than how it looks: where a link leads, under another text.
    pub(crate) fn hides_address(&self, line: &str) -> bool {
        match self.kind {
            PieceKind::Web => true,
            PieceKind::Note => line[self.open.clone()].contains('|'),
            _ => false,
        }
    }

    /// What a link to a note has in front of its own words: the name of the note and the `#heading` in it.
    pub(crate) fn target<'a>(&self, line: &'a str) -> &'a str {
        let inner = &line[self.open.start + 2..self.close.start];
        note_parts(inner).0
    }

    pub fn link(&self, line: &str) -> Option<Link> {
        Some(match self.kind {
            PieceKind::Web => Link::Web(address(&line[self.close.start + 2..self.close.end - 1])),
            PieceKind::Address => Link::Web(line[self.text.clone()].to_string()),
            PieceKind::Note => {
                let target = self.target(line);
                Link::Note(
                    target
                        .split('#')
                        .next()
                        .unwrap_or(target)
                        .trim()
                        .to_string(),
                )
            }
            PieceKind::Tag => Link::Tag(line[self.text.start + 1..self.text.end].to_string()),
            _ => return None,
        })
    }
}

/// The target and the words of a link to a note, from what is between its brackets. In a table the `|` between them has a
/// backslash before it, so that it does not end the cell.
pub(crate) fn note_parts(inner: &str) -> (&str, &str) {
    match inner.split_once('|') {
        Some((target, words)) => (target.strip_suffix('\\').unwrap_or(target), words),
        None => (inner, inner),
    }
}

/// Whether the sign at a byte stands behind a backslash that is not itself behind one.
fn is_escaped(line: &str, at: usize) -> bool {
    let before = line.as_bytes()[..at].iter().rev();
    before.take_while(|b| **b == b'\\').count() % 2 == 1
}

/// Where a link leads, from what is between its round brackets: `address`, `address "title"` or `<address>`.
fn address(inner: &str) -> String {
    let inner = inner.trim();
    let whole = inner.strip_prefix('<').and_then(|i| i.strip_suffix('>'));
    plain(whole.unwrap_or_else(|| inner[..inner.len() - title(inner).len()].trim_end()))
}

/// The title behind an address, with its quotes and the space before it. Empty when there is none.
pub(crate) fn title(inner: &str) -> &str {
    let quote = inner
        .chars()
        .next_back()
        .filter(|q| ['"', '\''].contains(q));
    let start = quote.and_then(|q| inner[..inner.len() - 1].find(&format!(" {q}")));
    start.map_or("", |s| &inner[s..])
}

/// `text` without the backslashes that stand before a sign.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text.chars().peekable();
    while let Some(c) = rest.next() {
        match rest.next_if(|n| c == '\\' && n.is_ascii_punctuation()) {
            Some(sign) => out.push(sign),
            None => out.push(c),
        }
    }
    out
}

/// The pieces in a range of a line, in order.
pub fn pieces(line: &str, within: Range<usize>, syntax: &Syntax) -> Vec<Piece> {
    let reader = Reader {
        line,
        syntax,
        path: Cell::new(0),
    };
    reader.read(within, true)
}

/// The bytes of the tag name that some text begins with. A number is none, and no color either: six or eight digits of
/// one, with a figure among them, since `#facade` is a word.
pub(crate) fn tag_name(text: impl Iterator<Item = char>) -> Option<usize> {
    let (mut chars, mut bytes) = (0, 0);
    let (mut number, mut figure, mut hex) = (true, false, true);
    for c in text.take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '/')) {
        chars += 1;
        bytes += c.len_utf8();
        number &= c.is_ascii_digit();
        figure |= c.is_ascii_digit();
        hex &= c.is_ascii_hexdigit();
    }
    let color = hex && figure && matches!(chars, 6 | 8);
    (!number && !color).then_some(bytes)
}

struct Reader<'a> {
    line: &'a str,
    syntax: &'a Syntax,
    /// Where the last word ends that has a path in it.
    path: Cell<usize>,
}

/// Whether what stands before a drive letter or a server lets a path begin there: anything but a letter or a figure.
pub(crate) fn before_path(before: Option<char>) -> bool {
    before.is_none_or(|c| !c.is_alphanumeric() && c != '\\')
}

/// Whether some text ends with the letter of a drive, which a colon and a backslash make the start of a path.
pub(crate) fn ends_with_drive(text: &str) -> bool {
    let mut back = text.chars().rev();
    back.next().is_some_and(|c| c.is_ascii_alphabetic()) && before_path(back.next())
}

/// What closes marks in the range that is read, looked for once. Without it each of many marks that nothing closes would
/// look through all that comes after it.
struct Ends<'a> {
    line: &'a str,
    within: Range<usize>,
    /// Marks that do not come any more, each with the byte from which that is so.
    gone: Vec<(&'static str, usize)>,
    /// For each `[` in order, the `]` that goes with it, and the same for round ones.
    brackets: [Option<Vec<(usize, usize)>>; 2],
    /// The runs of underscores that can end bold text, by start and length.
    runs: Option<Vec<(usize, usize)>>,
    /// Where the pairs of `~` and of `=` stand that can end what they are around.
    pairs: [Option<Vec<usize>>; 2],
    /// Where the last run of backslashes ends, and whether a sign follows it.
    slashes: (usize, bool),
}

impl<'a> Ends<'a> {
    fn new(line: &'a str, within: Range<usize>) -> Self {
        Ends {
            line,
            within,
            gone: Vec::new(),
            brackets: [None, None],
            runs: None,
            pairs: [None, None],
            slashes: (0, false),
        }
    }

    /// Whether two are one in the run of backslashes that a byte is in. They are where a sign follows, since the second
    /// could stand for it; before a letter both are on show. Four before a letter where a path may begin are the two of
    /// a server, for a text that is not to be read as a path.
    fn in_pairs(&mut self, at: usize) -> bool {
        if at >= self.slashes.0 {
            let rest = &self.line.as_bytes()[at..self.line.len()];
            let end = at + rest.iter().take_while(|b| **b == b'\\').count();

            let run = end - at;
            let server = run >= 4
                && run.is_multiple_of(2)
                && before_path(self.line[..at].chars().next_back());
            let next_is = |what: fn(char) -> bool| self.line[end..].starts_with(what);
            let pairs =
                next_is(|c| c.is_ascii_punctuation()) || server && next_is(char::is_alphanumeric);
            self.slashes = (end, pairs);
        }
        self.slashes.1
    }

    /// The next `mark` from a byte on that is not behind a backslash, counted from there.
    fn next_mark(&mut self, from: usize, mark: &'static str) -> Option<usize> {
        let mut at = from;
        loop {
            at += self.next(at, mark)?;
            if !is_escaped(self.line, at) {
                return Some(at - from);
            }
            at += 1;
        }
    }

    /// The next `mark` from a byte on, counted from there.
    fn next(&mut self, from: usize, mark: &'static str) -> Option<usize> {
        let known = self.gone.iter().position(|g| g.0 == mark);
        if known.is_some_and(|k| from >= self.gone[k].1) {
            return None;
        }
        let found = self.line[from..self.within.end].find(mark);
        if found.is_none() {
            match known {
                Some(k) => self.gone[k].1 = from,
                None => self.gone.push((mark, from)),
            }
        }
        found
    }

    /// The next backtick that has none beside it, counted from the byte.
    fn backtick(&mut self, from: usize) -> Option<usize> {
        let mut at = from;
        loop {
            at += self.next(at, "`")?;
            let rest = self.line[at..self.within.end].bytes();
            let run = rest.take_while(|b| *b == b'`').count();
            if run == 1 {
                return Some(at - from);
            }
            at += run;
        }
    }

    /// The `]` for the `[` at a byte, or the `)` for the `(`. Brackets between them come in pairs, and those after a
    /// backslash do not count.
    fn bracket(&mut self, at: usize) -> Option<usize> {
        let round = self.line.as_bytes()[at] == b'(';
        let (opens, closes) = if round { (b'(', b')') } else { (b'[', b']') };
        let (line, within) = (self.line, self.within.clone());
        let all = self.brackets[usize::from(round)].get_or_insert_with(|| {
            let mut pairs = Vec::new();
            // The open ones, and whether each counts for those around it.
            let mut open: Vec<(usize, bool)> = Vec::new();
            let mut escaped = false;
            for (i, b) in line.bytes().enumerate().take(within.end).skip(within.start) {
                match b {
                    b if b == opens => open.push((i, !escaped)),
                    b if b == closes && !escaped => {
                        while let Some((start, counts)) = open.pop() {
                            pairs.push((start, i));
                            if counts {
                                break;
                            }
                        }
                    }
                    _ => {}
                }
                escaped = b == b'\\' && !escaped;
            }
            pairs.sort_unstable();
            pairs
        });
        let i = all.binary_search_by_key(&at, |p| p.0).ok()?;
        Some(all[i].1)
    }

    /// Where the `__` stands that ends bold text whose first byte is `text`: after a letter and not in the middle of a
    /// word. Of a longer run of underscores the last two do; `in_italic`, an odd one is left for the italic text around
    /// it.
    fn underscores(&mut self, text: usize, in_italic: bool) -> Option<usize> {
        let (line, within) = (self.line, self.within.clone());
        if line[text..within.end].starts_with(' ') {
            return None;
        }
        let all = self.runs.get_or_insert_with(|| {
            let range = &line[within.clone()];
            let mut runs = Vec::new();
            let mut i = 0;
            while let Some(next) = range[i..].find("__") {
                i += next;
                if is_escaped(range, i) {
                    i += 1;
                    continue;
                }
                let run = underscores(&range[i..]);
                let after = range[i + run..].chars().next();
                if !range[..i].ends_with(' ') && after.is_none_or(|c| !c.is_alphanumeric()) {
                    runs.push((within.start + i, run));
                }
                i += run;
            }
            runs
        });
        let (start, run) = *all.get(all.partition_point(|r| r.0 <= text))?;
        let left = usize::from(in_italic && run % 2 == 1);
        Some(start + run - 2 - left)
    }

    /// Where the pair of `sign` stands that ends the text whose first byte is `text`: neither of them has a space at its
    /// inner side, and a pair is exactly two. Highlighted text ends with a word, so that `a==b` stays what it is.
    fn pair(&mut self, text: usize, sign: char) -> Option<usize> {
        let (line, within) = (self.line, self.within.clone());
        if line[text..within.end].starts_with([' ', sign]) {
            return None;
        }
        let range = &line[within.clone()];
        let all = self.pairs[usize::from(sign == '=')].get_or_insert_with(|| {
            let mut ends = Vec::new();
            let mut i = 0;
            while let Some(next) = range[i..].find(sign) {
                i += next;
                if is_escaped(range, i) {
                    i += 1;
                    continue;
                }
                let run = range[i..].len() - range[i..].trim_start_matches(sign).len();
                let after = range[i + run..].chars().next();
                let word_ends = sign != '=' || after.is_none_or(|c| !c.is_alphanumeric());
                if run == 2 && !range[..i].ends_with(' ') && word_ends {
                    ends.push(within.start + i);
                }
                i += run;
            }
            ends
        });
        all.get(all.partition_point(|e| *e <= text)).copied()
    }

    /// Where the first single `mark` stands from a byte on that is not part of bold text, if it can end italic text
    /// there.
    fn italic(&mut self, text: usize, mark: char) -> Option<usize> {
        let end = self.within.end;
        let mut i = text;
        loop {
            i += self.line[i..end].find(mark)?;
            if is_escaped(self.line, i) {
                i += 1;
                continue;
            }
            let rest = &self.line[i..end];
            let bold = match mark {
                '*' if rest.starts_with("**") => {
                    let close = self.next_mark(i + 2, "**").filter(|e| *e > 0);
                    close.map(|e| e + 4)
                }
                '_' if rest.starts_with("__") => {
                    let close = self.underscores(i + 2, true).map(|e| e + 2 - i);
                    Some(close.unwrap_or_else(|| underscores(rest)))
                }
                _ => None,
            };
            match bold {
                Some(len) => i += len,
                None => break,
            }
        }
        let inner = &self.line[text..i];
        let after = self.line[i + 1..end].chars().next();
        let ok = i > text
            && !inner.starts_with(' ')
            && !inner.ends_with(' ')
            && after.is_none_or(|c| !c.is_alphanumeric());
        ok.then_some(i)
    }
}

impl Reader<'_> {
    /// `links`: whether a link may start here, which it may not inside another one.
    fn read(&self, within: Range<usize>, links: bool) -> Vec<Piece> {
        let mut out = Vec::new();
        let mut i = within.start;
        let mut ends = Ends::new(self.line, within.clone());
        while i < within.end {
            let rest = &self.line[i..within.end];
            let c = rest.chars().next().unwrap_or(' ');
            if matches!(c, ':' | '\\') {
                self.begin_path(i);
            }
            // Letters are by far the most common and start nothing but an address.
            let found = if c.is_alphanumeric() && c != 'h' {
                None
            } else {
                self.piece(&mut ends, i, c, links)
            };
            match found {
                Some(p) => {
                    i = p.close.end;
                    out.push(p);
                }
                // In a path the backslash is on show, and the sign after it is still no mark.
                None if c == '\\' && i < self.path.get() && is_sign(rest, 1) => i += 2,
                None => i += c.len_utf8(),
            }
        }
        out
    }

    /// Notes the word when a path begins at its `:` or `\`: `C:\` or `\\server`.
    fn begin_path(&self, i: usize) {
        if i < self.path.get() {
            return;
        }
        let (before, rest) = self.line.split_at(i);
        let server = |s: &str| s.starts_with(char::is_alphanumeric);
        let begins = match rest.strip_prefix(r"\\") {
            Some(rest) => server(rest) && before_path(before.chars().next_back()),
            None => rest.starts_with(r":\") && ends_with_drive(before),
        };
        if begins {
            let word = rest.find(char::is_whitespace).unwrap_or(rest.len());
            self.path.set(i + word);
        }
    }

    /// The piece that starts at byte `i` with the character `c`, if one does.
    fn piece(&self, ends: &mut Ends<'_>, i: usize, c: char, links: bool) -> Option<Piece> {
        let rest = &self.line[i..ends.within.end];
        let make = |kind, open: usize, text: usize, close: usize, inside| Piece {
            kind,
            open: i..i + open,
            text: i + open..i + open + text,
            close: i + open + text..i + open + text + close,
            inside,
        };
        let inner = |open: usize, text: usize, links| self.read(i + open..i + open + text, links);
        let starts_word = || {
            let before = self.line[..i].chars().next_back();
            before.is_none_or(|p| !p.is_alphanumeric())
        };
        // The rest of a run of signs that began nothing.
        let in_run = i > ends.within.start
            && matches!(c, '_' | '~' | '=' | '`')
            && self.line[..i].ends_with(c)
            && !is_escaped(self.line, i - 1);
        match c {
            _ if in_run => None,
            '\\' => {
                let sign = i >= self.path.get() && is_sign(rest, 1);
                let hides = sign && (!rest[1..].starts_with('\\') || ends.in_pairs(i));
                hides.then(|| make(PieceKind::Escape, 1, 1, 0, Vec::new()))
            }
            '`' => {
                // Several of them in a row are only signs.
                if rest[1..].starts_with('`') {
                    return None;
                }
                let end = ends.backtick(i + 1)?;
                Some(make(PieceKind::Code, 1, end, 1, Vec::new()))
            }
            '[' if links && self.syntax.note_links && rest.starts_with("[[") => {
                // It ends before the next one begins, which is what a name never holds.
                let next = ends.next(i + 1, "[[").map(|n| 1 + n);
                let inside = match next {
                    Some(next) => rest.get(2..next)?.split_once("]]")?.0,
                    None => &rest[2..2 + ends.next(i + 2, "]]")?],
                };
                let name = inside.find('|').map_or(0, |b| b + 1);
                let shown = inside.len() - name;
                // Of a link without a text nothing would be seen.
                if shown == 0 {
                    return None;
                }
                Some(make(PieceKind::Note, 2 + name, shown, 2, Vec::new()))
            }
            '[' if links => {
                let label = ends.bracket(i)? - i;
                if !rest[label..].starts_with("](") || label == 1 {
                    return None;
                }
                // Within `<` and `>` a round bracket is only a sign.
                let pointed = rest[label + 2..].strip_prefix('<').and_then(|inner| {
                    let end = inner.find(['<', '>'])?;
                    inner[end..]
                        .starts_with(">)")
                        .then_some(label + 3 + end + 1)
                });
                let end = pointed.or_else(|| Some(ends.bracket(i + label + 1)? - i))?;
                let address = end - label;
                let inside = inner(1, label - 1, false);
                Some(make(PieceKind::Web, 1, label - 1, address + 1, inside))
            }
            '*' if rest.starts_with("**") => {
                let mut end = ends.next_mark(i + 2, "**").filter(|e| *e > 0)?;
                // In `***both***` the last two marks close the bold.
                if rest[2 + end + 2..].starts_with('*') {
                    end += 1;
                }
                Some(make(PieceKind::Bold, 2, end, 2, inner(2, end, links)))
            }
            '_' if starts_word() && rest.starts_with("__") => {
                let end = ends.underscores(i + 2, false)? - i - 2;
                Some(make(PieceKind::Bold, 2, end, 2, inner(2, end, links)))
            }
            '~' | '=' if rest[1..].starts_with(c) && (c == '~' || starts_word()) => {
                let kind = if c == '~' {
                    PieceKind::Struck
                } else {
                    PieceKind::Highlight
                };
                let end = ends.pair(i + 2, c)? - i - 2;
                Some(make(kind, 2, end, 2, inner(2, end, links)))
            }
            '*' | '_' if starts_word() => {
                let end = ends.italic(i + 1, c)? - i - 1;
                Some(make(PieceKind::Italic, 1, end, 1, inner(1, end, links)))
            }
            '#' if links && self.syntax.tags && starts_word() => {
                let len = tag_name(rest[1..].chars())?;
                Some(make(PieceKind::Tag, 0, 1 + len, 0, Vec::new()))
            }
            'h' if links && (rest.starts_with("http://") || rest.starts_with("https://")) => {
                let len = rest.find(char::is_whitespace).unwrap_or(rest.len());
                Some(make(PieceKind::Address, 0, len, 0, Vec::new()))
            }
            _ => None,
        }
    }
}

fn is_sign(text: &str, at: usize) -> bool {
    let sign = text.as_bytes().get(at);
    sign.is_some_and(u8::is_ascii_punctuation)
}

fn underscores(text: &str) -> usize {
    text.bytes().take_while(|b| *b == b'_').count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use PieceKind::*;

    const ALL: Syntax = Syntax {
        note_links: true,
        tags: true,
        embed: None,
    };

    /// Each piece as its kind and what it hides and shows, with the pieces inside it indented by `>`.
    fn read(line: &str) -> Vec<String> {
        fn walk(line: &str, all: &[Piece], deep: usize, out: &mut Vec<String>) {
            for p in all {
                out.push(format!(
                    "{}{:?} {}~{}~{}",
                    ">".repeat(deep),
                    p.kind,
                    &line[p.open.clone()],
                    &line[p.text.clone()],
                    &line[p.close.clone()]
                ));
                walk(line, &p.inside, deep + 1, out);
            }
        }
        let mut out = Vec::new();
        walk(line, &pieces(line, 0..line.len(), &ALL), 0, &mut out);
        out
    }

    #[test]
    fn each_piece_knows_what_it_hides() {
        assert_eq!(
            read("é **b** and *i* or _j_, `c**d`, [site](https://x.org/a), [[Plan]], #home."),
            [
                "Bold **~b~**",
                "Italic *~i~*",
                "Italic _~j~_",
                "Code `~c**d~`",
                "Web [~site~](https://x.org/a)",
                "Note [[~Plan~]]",
                "Tag ~#home~",
            ]
        );
        assert_eq!(read("[[Plan#Cost|money]]"), ["Note [[Plan#Cost|~money~]]"]);
        assert_eq!(
            read("see https://x.org/#a now"),
            ["Address ~https://x.org/#a~"]
        );
    }

    #[test]
    fn a_backslash_before_the_bar_is_no_part_of_the_name() {
        let lead = |line: &str| {
            let all = pieces(line, 0..line.len(), &ALL);
            all.iter().filter_map(|p| p.link(line)).collect::<Vec<_>>()
        };
        let plan = [Link::Note("Plan".to_string())];
        assert_eq!(lead(r"| [[Plan\|words]] | b |"), plan);
        assert_eq!(lead(r"| [[Plan#Cost\|words]] |"), plan);
        assert_eq!(lead("[[Plan|words]]"), plan);
        assert_eq!(read(r"[[Plan\|words]]"), [r"Note [[Plan\|~words~]]"]);
    }

    #[test]
    fn the_name_of_a_note_begins_at_the_last_two_brackets() {
        let plan = ["Note [[~Plan~]]"];
        for line in [
            "[[open [[Plan]]",
            "[[[Plan]]]",
            "[[[[Plan]]]]",
            "[[a [[b [[Plan]] c",
        ] {
            assert_eq!(read(line), plan, "{line}");
        }
        assert_eq!(
            read("related: [[[Plan]], [[Other]]]"),
            ["Note [[~Plan~]]", "Note [[~Other~]]"]
        );
        assert_eq!(read("[[Plan]][[Home]]").len(), 2);
        assert_eq!(read(r"[[open \[[Plan]]"), [r"Escape \~[~"]);
        assert_eq!(read("[[a [b] c]]"), ["Note [[~a [b] c~]]"]);
        for line in ["[[Plan|]]", "[[open", "[[open [[Plan", "[[a [[]]"] {
            assert_eq!(read(line), [""; 0], "{line}");
        }
        // A bar without a backslash ends the cell.
        let line = "| [[Plan|words]] |";
        for cell in crate::read::cells(line) {
            assert_eq!(pieces(line, cell, &ALL), []);
        }
    }

    #[test]
    fn a_color_is_no_tag() {
        for text in ["#ff0000", "#1A2B3C", "#ff000080", "#2024", "#000000"] {
            assert_eq!(read(text), [""; 0], "{text}");
            assert_eq!(read(&format!("a ({text}), b")), [""; 0], "{text}");
        }
        for text in [
            "#a11",
            "#e2e",
            "#0af",
            "#cafe",
            "#decade",
            "#facade",
            "#ff0000/x",
            "#ff00001",
        ] {
            assert_eq!(read(text), [format!("Tag ~{text}~")]);
        }
    }

    /// What is seen of a line.
    fn seen(line: &str) -> String {
        let shown = crate::shown::show_part(line, 0..line.len(), Default::default(), &ALL);
        shown.text
    }

    #[test]
    fn a_path_keeps_its_backslashes() {
        for path in [
            r"C:\Users\sam\.cargo\bin\_tmp",
            r"see c:\a\.b\-c and D:\#x\[1]\*.dll",
            r"\\server\_share\.snapshots",
            r"\\192.168.1.5\_a",
            r#"run "C:\a\.b" or (C:\a\.b) or '\\nas\_b'."#,
            r"C:\_a C:\_b",
            r"C:\*.dll and C:\*.exe",
        ] {
            assert_eq!(seen(path), path);
        }
        assert_eq!(seen(r"**C:\a\.b** ==\\nas\_b=="), r"C:\a\.b \\nas\_b");
        assert_eq!(seen(r"[C:\a\.b](u) \- c"), r"C:\a\.b - c");
        // A backslash still keeps the sign after it from being a mark, and one alone is none.
        assert_eq!(seen(r"C:\_a_ C:\b*c* *d*"), r"C:\_a_ C:\b*c* d");
    }

    #[test]
    fn a_backslash_elsewhere_is_hidden_before_a_sign() {
        for (line, want) in [
            (r"1\. 2 \* 3 \#no", "1. 2 * 3 #no"),
            (r"C:\a \_b\_", r"C:\a _b_"),
            (r"C\:\a\.b", r"C:\a.b"),
            (r"abc:\_d", "abc:_d"),
            (r"C: \_d", "C: _d"),
            (r"\\\*a\*", r"\*a*"),
            (r"a\\b\_c", r"a\\b_c"),
            // Two backslashes, each behind another one.
            (r"\\\\server\\\_a\_", r"\\server\_a_"),
        ] {
            assert_eq!(seen(line), want, "{line}");
        }
    }

    #[test]
    fn styles_lie_inside_styles() {
        assert_eq!(
            read("[a **b *c*** d](u)"),
            [
                "Web [~a **b *c*** d~](u)",
                ">Bold **~b *c*~**",
                ">>Italic *~c~*"
            ]
        );
        assert_eq!(read("***x***"), ["Bold **~*x*~**", ">Italic *~x~*"]);
        assert_eq!(
            read("*a **b** c*"),
            ["Italic *~a **b** c~*", ">Bold **~b~**"]
        );
        assert_eq!(
            read("**see [x](y) #t**"),
            ["Bold **~see [x](y) #t~**", ">Web [~x~](y)", ">Tag ~#t~"]
        );
        assert_eq!(read("[#no https://a.b](u)"), ["Web [~#no https://a.b~](u)"]);
    }

    #[test]
    fn two_underscores_are_bold_and_never_inside_a_word() {
        assert_eq!(
            read("a __b c__, (__d__) __**e**__"),
            [
                "Bold __~b c~__",
                "Bold __~d~__",
                "Bold __~**e**~__",
                ">Bold **~e~**"
            ]
        );
        assert_eq!(read("___x___"), ["Bold __~_x_~__", ">Italic _~x~_"]);
        assert_eq!(
            read("_a __b__ c_"),
            ["Italic _~a __b__ c~_", ">Bold __~b~__"]
        );
        assert_eq!(read("_a __b___"), ["Italic _~a __b__~_", ">Bold __~b~__"]);
        assert_eq!(read("__a _b___"), ["Bold __~a _b_~__", ">Italic _~b~_"]);
        assert_eq!(read("**a __b__**"), ["Bold **~a __b__~**", ">Bold __~b~__"]);
        // The two in the middle of a word do not end it.
        assert_eq!(read("__a__b c__"), ["Bold __~a__b c~__"]);
        assert_eq!(
            read("[__x__](a__b__c)"),
            ["Web [~__x__~](a__b__c)", ">Bold __~x~__"]
        );
        for line in [
            "snake__case__name",
            "a __b__c",
            "x__b__",
            "Name ____ and ____, date ______",
            "__ a __",
            "__a",
            "____",
            "_a__",
            "__a_",
        ] {
            assert_eq!(read(line), [""; 0], "{line}");
        }
    }

    #[test]
    fn two_tildes_strike_out_and_two_equal_signs_highlight() {
        assert_eq!(
            read("a ~~b c~~ un~~real~~ ==d **e**== (==f==)"),
            [
                "Struck ~~~b c~~~",
                "Struck ~~~real~~~",
                "Highlight ==~d **e**~==",
                ">Bold **~e~**",
                "Highlight ==~f~==",
            ]
        );
        assert_eq!(
            read("**~~a~~ b** ~~==c==~~ [~~d~~](u)"),
            [
                "Bold **~~~a~~ b~**",
                ">Struck ~~~a~~~",
                "Struck ~~~==c==~~~",
                ">Highlight ==~c~==",
                "Web [~~~d~~~](u)",
                ">Struck ~~~d~~~",
            ]
        );
        // The first pair that can end it does.
        assert_eq!(read("~~a ~~b~~"), ["Struck ~~~a ~~b~~~"]);
        assert_eq!(read(r"~~a\~~~ b"), [r"Struck ~~~a\~~~~", r">Escape \~~~"]);
        for line in [
            "a ~b~ c",
            "~~ a ~~",
            "~~a ~~",
            "a ~~~b~~~",
            "~~~~",
            "~~a",
            "a == b == c",
            "if a==b && c==d",
            "x ==b==c",
            "===a===",
            "==a",
            "====",
        ] {
            assert_eq!(read(line), [""; 0], "{line}");
        }
    }

    #[test]
    fn what_only_looks_like_markdown_is_text() {
        for line in [
            "a snake_case_name here",
            "2 * 3 * 4",
            "****",
            "** b",
            "#123 a#b",
            "[a] and (b)",
            "`open",
            "[[open",
            "* a*",
            "*a*b",
        ] {
            assert_eq!(read(line), [""; 0], "{line}");
        }
        assert_eq!(read("[ ] [a](b)"), ["Web [~a~](b)"]);
        assert_eq!(
            read(r"[a \] b](c)"),
            [r"Web [~a \] b~](c)", r">Escape \~]~"]
        );
        // The outer one is never closed, the inner one is.
        assert_eq!(read("[x [a](b) c](d"), ["Web [~a~](b)"]);
        assert_eq!(read(r"[a \[b] c](d)"), [r"Escape \~[~"]);
    }

    #[test]
    fn a_sign_behind_a_backslash_is_no_mark() {
        assert_eq!(read(r"\*a*"), [r"Escape \~*~"]);
        assert_eq!(
            read(r"\*\*a\*\* \_b\_ \`c\`").len(),
            8,
            "each sign by itself"
        );
        assert_eq!(
            read(r"**a \** b**"),
            [r"Bold **~a \** b~**", r">Escape \~*~"]
        );
        assert_eq!(read(r"*a \* b*"), [r"Italic *~a \* b~*", r">Escape \~*~"]);
        assert_eq!(read(r"_a \_ b_"), [r"Italic _~a \_ b~_", r">Escape \~_~"]);
        assert_eq!(read(r"__a\__ b__"), [r"Bold __~a\__ b~__", r">Escape \~_~"]);
        // The second backslash is the sign that the first stands for.
        assert_eq!(read(r"\\*a*"), [r"Escape \~\~", "Italic *~a~*"]);
        assert_eq!(
            read(r"\_\_a_ \__b_"),
            [
                r"Escape \~_~",
                r"Escape \~_~",
                r"Escape \~_~",
                "Italic _~b~_"
            ]
        );
        assert_eq!(
            read(r"\[a](b) \#home \[[Plan]]"),
            [r"Escape \~[~", r"Escape \~#~", r"Escape \~[~"]
        );
        assert_eq!(read(r"https\://x.org"), [r"Escape \~:~"]);
        // No sign follows, or code is around it.
        for line in [r"C:\dir\é", r"end\", r"a \ b"] {
            assert_eq!(read(line), [""; 0], "{line}");
        }
        assert_eq!(read(r"`a\*b\` c"), [r"Code `~a\*b\~`"]);
    }

    #[test]
    fn two_backslashes_are_one_only_before_a_sign() {
        for line in [r"\\server\share", r"a \\ b", r"end\\", r"a\\\\é", r"\\\a"] {
            assert_eq!(read(line), [""; 0], "{line}");
        }
        assert_eq!(read(r"\\\*a"), [r"Escape \~\~", r"Escape \~*~"]);
        assert_eq!(read(r"\\\\_"), [r"Escape \~\~", r"Escape \~\~"]);
        assert_eq!(read(r"**a\\**"), [r"Bold **~a\\~**", r">Escape \~\~"]);
    }

    #[test]
    fn an_address_goes_on_after_a_bracket_behind_a_backslash() {
        let line = r"[a](http://x/b_\(c\)\d) e";
        let all = pieces(line, 0..line.len(), &ALL);
        assert_eq!(
            all[0].link(line),
            Some(Link::Web(r"http://x/b_(c)\d".into()))
        );
        assert_eq!(all.len(), 1);
    }

    #[test]
    fn round_brackets_in_an_address_come_in_pairs() {
        for (line, address) in [
            ("[a](https://x.org/A_(b)) c)", "https://x.org/A_(b)"),
            ("[a](x(y(z))w)", "x(y(z))w"),
            (r"[a](x\(y)", "x(y"),
            ("[a](<x(y>) b)", "x(y"),
            ("[a](<x y>)", "x y"),
            ("[a](u \"t (1)\")", "u"),
            ("[a](u 't')", "u"),
            ("[a](my file)", "my file"),
            ("([a](u))", "u"),
            ("**[a](u(v))**", "u(v)"),
        ] {
            let mut all = pieces(line, 0..line.len(), &ALL);
            if all[0].kind == Bold {
                all = all.remove(0).inside;
            }
            assert_eq!(all[0].link(line), Some(Link::Web(address.into())), "{line}");
        }
        // Standard Markdown takes none of these for a link.
        for line in ["[a](x(y)", "[a](<x(y) b", "[a]("] {
            assert_eq!(read(line), [""; 0], "{line}");
        }
    }

    #[test]
    fn notes_and_tags_are_off_until_asked_for() {
        let line = "[[Plan]] #home **b**";
        let got = pieces(line, 0..line.len(), &Syntax::default());
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].kind, Bold);
    }

    #[test]
    fn marks_that_nothing_closes_are_read_quickly() {
        for part in [
            "__a ", "_a __b ", "*a **b ", "[", "[a](b ", "[[a ", "`a", "**a *b ", "\\[", "_a__",
            "\\*", "\\", "**\\*", "*a \\*", "~~a ", "==a ", "~~", "~~a==", "[a](<b ", "[a](b(",
        ] {
            let line = part.repeat(1_000_000 / part.len());
            let start = std::time::Instant::now();
            let _ = pieces(&line, 0..line.len(), &ALL);
            // One that closes at the very end is no better.
            let _ = pieces(&format!("{line}>)"), 0..line.len() + 2, &ALL);
            // A few milliseconds, against a minute where each looks through all the rest.
            let time = start.elapsed();
            assert!(time.as_secs() < 3, "{part}: {time:?}");
        }
    }

    #[test]
    fn links_say_where_they_lead() {
        let line = "[a](https://x.org) [[Plan#Cost|m]] #trip/2027 http://y.z **b**";
        let got: Vec<_> = pieces(line, 0..line.len(), &ALL)
            .iter()
            .map(|p| p.link(line))
            .collect();
        assert_eq!(
            got,
            [
                Some(Link::Web("https://x.org".into())),
                Some(Link::Note("Plan".into())),
                Some(Link::Tag("trip/2027".into())),
                Some(Link::Web("http://y.z".into())),
                None
            ]
        );
    }
}
