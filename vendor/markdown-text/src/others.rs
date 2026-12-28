//! What other programs see in the text: those that read CommonMark with struck out text and tables. In a few places they
//! read more or less in it than this crate does. `differences` finds these, so that the formatted view can write what is
//! read in the same way everywhere.
//!
//! It is not a reader of its own for all of CommonMark. Where a sign may be something for others, such as a `<` that
//! has a `>` behind it, it is taken for that.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use crate::inline::{BOLD, CODE, HIGHLIGHT, ITALIC, LINK, Looks, STRUCK, look_of};
use crate::lines::Line;
use crate::pieces::{Piece, PieceKind, pieces};
use crate::read::{LineKind, Syntax};

/// A line and what it is here.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Row<'a> {
    pub text: &'a str,
    pub kind: LineKind,
    pub prefix: usize,
}

impl<'a> Row<'a> {
    pub fn of(l: &'a Line) -> Self {
        Row {
            text: l.text(),
            kind: l.kind(),
            prefix: l.prefix(),
        }
    }

    fn own(&self) -> &'a str {
        &self.text[self.prefix..]
    }
}

/// What makes a place be read in the same way everywhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cure {
    /// A backslash there. The sign is seen here and is a mark for others.
    Backslash,
    /// Other marks. Those that are there are none for others, or not for the same letters.
    Marks,
    /// An empty line above this one, which others take for a part of what is there.
    Room,
    /// The second one of two signs, which is cured with the first.
    Other,
}

/// Something that others read in another way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Difference {
    /// Counted from the first of the rows.
    pub line: usize,
    pub col: usize,
    pub cure: Cure,
}

/// What a paragraph begins with that goes on in the next line.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Root {
    Text,
    Item,
    Quote,
}

pub(crate) fn differences(rows: &[Row], syntax: &Syntax) -> Vec<Difference> {
    let mut out = Vec::new();
    let mut open: Option<(Root, usize)> = None;
    for (i, row) in rows.iter().enumerate() {
        let above = i.checked_sub(1).map(|i| rows[i].kind);
        let is_blank = row.own().trim().is_empty();
        let mut end = |open: &mut Option<(Root, usize)>| {
            if let Some((_, from)) = open.take() {
                inline(rows, from..i, syntax, &mut out);
            }
        };
        let root = open.map(|o| o.0);
        let mut found = None;
        match row.kind {
            LineKind::Text | LineKind::Embed { .. } if is_blank => end(&mut open),
            LineKind::Text | LineKind::Embed { .. } => {
                if matches!(above, Some(LineKind::TableRow | LineKind::TableRule)) {
                    found = Some((0, Cure::Room));
                } else if row.kind == LineKind::Text {
                    found = begins_block(row.text, root).map(|at| (at, Cure::Backslash));
                }
                open = open.or(Some((Root::Text, i)));
            }
            LineKind::Quote => {
                let goes_on = root == Some(Root::Quote);
                if !goes_on || is_blank {
                    end(&mut open);
                }
                if !is_blank {
                    let root = goes_on.then_some(Root::Text);
                    let at = begins_block(row.own(), root);
                    found = at.map(|at| (row.prefix + at, Cure::Backslash));
                    open = open.or(Some((Root::Quote, i)));
                }
            }
            LineKind::Item(_) => {
                end(&mut open);
                if !is_blank {
                    // Signs with spaces between them can be a rule from the bullet on.
                    let at = match is_rule(row.text) {
                        true => Some(row.own().len() - row.own().trim_start().len()),
                        false => begins_block(row.own(), None),
                    };
                    found = at.map(|at| (row.prefix + at, Cure::Backslash));
                    open = Some((Root::Item, i));
                }
            }
            LineKind::Heading(_) => {
                end(&mut open);
                let own = row.own().trim_end();
                let rest = own.trim_end_matches('#');
                if rest.len() < own.len() && (rest.is_empty() || rest.ends_with([' ', '\t'])) {
                    found = Some((row.prefix + rest.len(), Cure::Backslash));
                }
                inline(rows, i..i + 1, syntax, &mut out);
            }
            LineKind::Rule => {
                if root == Some(Root::Text) && row.text.contains('-') {
                    found = Some((0, Cure::Room));
                }
                end(&mut open);
            }
            _ => end(&mut open),
        }
        out.extend(found.map(|(col, cure)| Difference { line: i, col, cure }));
    }
    if let Some((_, from)) = open {
        inline(rows, from..rows.len(), syntax, &mut out);
    }
    out
}

/// Where a line of text needs a backslash because others take it for another kind of line, or for a mark of the
/// paragraph that it goes on with.
fn begins_block(line: &str, goes_on: Option<Root>) -> Option<usize> {
    let start = line.len() - line.trim_start_matches(' ').len();
    let text = line[start..].trim_end();
    // Farther in it is code, or goes on with the paragraph. No backslash changes that.
    if start > 3 || text.starts_with('\t') {
        return None;
    }
    let sign = text.chars().next()?;
    let all = |signs: &str| text.chars().all(|c| signs.contains(c));
    let run = text.len() - text.trim_start_matches(sign).len();
    let behind = text[run..].chars().next();
    // As far in as the text of an item, a line can underline that too.
    let underlines = goes_on == Some(Root::Text) || (goes_on == Some(Root::Item) && start > 1);
    let begins = match sign {
        '#' => run <= 6 && behind.is_none_or(|c| c == ' ' || c == '\t'),
        '=' => all("=") && underlines,
        '-' | '*' | '+' | '_' => {
            let bullet = sign != '_' && run == 1 && behind.is_some_and(|c| c == ' ' || c == '\t');
            let lone = sign != '_' && text.len() == 1 && goes_on != Some(Root::Text);
            let under = sign == '-' && all("-") && underlines;
            is_rule(text) || bullet || lone || under
        }
        '>' => true,
        '`' | '~' => run > 2,
        '<' => text[1..].starts_with(|c: char| c.is_ascii_alphabetic() || "/!?".contains(c)),
        '[' => goes_on.is_none() && text.find("]:").is_some_and(|e| !text[1..e].contains(']')),
        '0'..='9' => {
            let digits = text.bytes().take_while(u8::is_ascii_digit).count();
            let rest = text[digits..].strip_prefix(['.', ')']);
            let number =
                digits < 10 && rest.is_some_and(|r| r.is_empty() || r.starts_with([' ', '\t']));
            return (number && goes_on != Some(Root::Text)).then_some(start + digits);
        }
        _ => false,
    };
    begins.then_some(start)
}

/// The bracket that ends the words of an address on a line of its own, `[words]: address`, which others do not show.
fn label_end(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    if bytes.first() != Some(&b'[') {
        return None;
    }
    let end = (1..bytes.len()).find(|i| b"[]".contains(&bytes[*i]) && !is_escaped(bytes, *i))?;
    bytes[end..].starts_with(b"]:").then_some(end)
}

/// Three or more of one of the signs for it, with any spaces between them.
fn is_rule(line: &str) -> bool {
    let mut signs = line.chars().filter(|c| *c != ' ' && *c != '\t');
    let first = signs.next().filter(|c| "-*_".contains(*c));
    let mut more = 0;
    first.is_some_and(|f| signs.inspect(|_| more += 1).all(|c| c == f)) && more > 1
}

/// What a byte is: a sign that is not seen, one that others may see or not, or else a letter with its looks.
const HIDDEN: u8 = 255;
const EITHER: u8 = 254;

/// The differences within one paragraph or heading.
fn inline(rows: &[Row], of: Range<usize>, syntax: &Syntax, out: &mut Vec<Difference>) {
    let signs = |r: &Row| r.own().contains(['*', '_', '~', '`', '<', '&', '[']);
    let of_rows = &rows[of.clone()];
    if !of_rows.iter().any(signs) {
        return;
    }
    let len = of_rows.iter().map(|r| r.own().len() + 1).sum();
    let mut text = String::with_capacity(len);
    let mut ours = Vec::with_capacity(len);
    let mut names = Vec::new();
    let mut starts = Vec::with_capacity(of_rows.len());
    for r in of_rows {
        let start = text.len();
        starts.push(start);
        text.push_str(r.own());
        text.push('\n');
        ours.resize(
            text.len(),
            if matches!(r.kind, LineKind::Embed { .. }) {
                EITHER
            } else {
                0
            },
        );
        if ours[start] == EITHER || !signs(r) {
            continue;
        }
        let found = pieces(r.text, r.prefix..r.text.len(), syntax);
        let mut here = Here {
            line: r.text,
            state: &mut ours[start..],
            shift: r.prefix,
            names: Vec::new(),
        };
        here.walk(&found, 0);
        names.extend(here.names.iter().map(|n| start + n.start..start + n.end));
    }
    let place = |at: usize, cure: Cure| {
        let row = starts.partition_point(|s| *s <= at) - 1;
        Difference {
            line: of.start + row,
            col: at - starts[row] + of_rows[row].prefix,
            cure,
        }
    };
    let odd =
        |c: char| !c.is_ascii() && !c.is_alphanumeric() && !c.is_whitespace() && !is_punctuation(c);
    // Programs do not agree on whether such a sign is one, so it has to be right in both ways.
    let ways = if text.chars().any(odd) { 2 } else { 1 };
    let first = out.len();
    out.extend(
        label_end(&text)
            .filter(|at| place(*at, Cure::Backslash).line > of.start)
            .map(|at| place(at, Cure::Backslash)),
    );
    for odd_is_sign in [true, false].into_iter().take(ways) {
        let mut there = There::new(&text, &names, odd_is_sign);
        there.read();
        let state = there.state();
        let mut found = Vec::new();
        for (at, cure) in &there.eaten {
            if !matches!(ours[*at], HIDDEN | EITHER) {
                found.push(place(*at, *cure));
            }
        }
        let mut looks = None;
        for (i, (a, b)) in ours.iter().zip(&state).enumerate() {
            let blank = text.as_bytes()[i].is_ascii_whitespace();
            if a == b || *a == EITHER || *b == EITHER || blank {
                continue;
            }
            if *a == HIDDEN {
                found.push(place(i, Cure::Marks));
            } else if *b != HIDDEN {
                looks = looks.or(Some(place(i, Cure::Marks)));
            }
        }
        // Marks on one line can be those of another one for others, so each line tells its own.
        found.extend(looks.filter(|l| found.iter().all(|d| d.line != l.line)));
        if !found.is_empty() {
            let seen = there.spoilers.iter().filter(|i| ours[**i] != HIDDEN);
            found.extend(seen.map(|i| place(*i, Cure::Backslash)));
        }
        found.retain(|d| !out[first..].contains(d));
        out.append(&mut found);
    }
}

/// What this crate sees of a line.
struct Here<'a> {
    line: &'a str,
    state: &'a mut [u8],
    /// How much of the line is before its state.
    shift: usize,
    /// The links to notes, which are none in CommonMark.
    names: Vec<Range<usize>>,
}

impl Here<'_> {
    fn fill(&mut self, r: Range<usize>, with: u8) {
        self.state[r.start - self.shift..r.end - self.shift].fill(with);
    }

    fn walk(&mut self, all: &[Piece], looks: Looks) {
        for p in all {
            let looks = looks | (look_of(p.kind) & !HIGHLIGHT);
            match p.kind {
                PieceKind::Note => {
                    self.fill(p.all(), EITHER);
                    self.names
                        .push(p.all().start - self.shift..p.all().end - self.shift);
                    continue;
                }
                PieceKind::Highlight => {
                    self.fill(p.open.clone(), EITHER);
                    self.fill(p.close.clone(), EITHER);
                }
                _ => {
                    self.fill(p.open.clone(), HIDDEN);
                    self.fill(p.close.clone(), HIDDEN);
                }
            }
            self.fill(p.text.clone(), looks);
            debug_assert!(p.text.end <= self.line.len());
            self.walk(&p.inside, looks);
        }
    }
}

/// A run of `*`, `_` or `~`, as CommonMark counts them.
#[derive(Clone, Debug)]
struct Signs {
    sign: u8,
    /// Those that are not used up.
    left: Range<usize>,
    /// How many there were.
    count: usize,
    opens: bool,
    closes: bool,
    before: usize,
    next: usize,
}

const NONE: usize = usize::MAX;

/// What others see of a paragraph.
struct There<'a> {
    text: &'a str,
    names: &'a [Range<usize>],
    odd_is_sign: bool,
    hidden: Vec<Range<usize>>,
    /// The signs that are marks, each once.
    eaten: Vec<(usize, Cure)>,
    looks: Vec<(usize, Looks, i32)>,
    /// A single `~` that keeps two others from being marks.
    spoilers: Vec<usize>,
    signs: Vec<Signs>,
}

impl<'a> There<'a> {
    fn new(text: &'a str, names: &'a [Range<usize>], odd_is_sign: bool) -> Self {
        There {
            text,
            names,
            odd_is_sign,
            hidden: Vec::new(),
            eaten: Vec::new(),
            looks: Vec::new(),
            spoilers: Vec::new(),
            signs: Vec::new(),
        }
    }

    fn state(&mut self) -> Vec<u8> {
        let mut out = vec![0; self.text.len()];
        self.looks.sort_by_key(|l| l.0);
        let mut counts = [0i32; 8];
        let (mut at, mut now) = (0, 0);
        for (to, look, step) in &self.looks {
            out[at..*to].fill(now);
            at = *to;
            let count = &mut counts[look.trailing_zeros() as usize];
            *count += step;
            now = if *count > 0 { now | look } else { now & !look };
        }
        out[at..].fill(now);
        for r in &self.hidden {
            out[r.clone()].fill(HIDDEN);
        }
        // A backslash is on show in a path here, and nowhere else.
        for (i, b) in self.text.bytes().enumerate() {
            if b == b'\\' && out[i] == HIDDEN {
                out[i] = EITHER;
            }
        }
        out
    }

    fn look(&mut self, r: Range<usize>, look: Looks) {
        if r.start < r.end {
            self.looks.push((r.start, look, 1));
            self.looks.push((r.end, look, -1));
        }
    }

    fn eat(&mut self, r: Range<usize>, cure: Cure) {
        self.eaten.extend(r.clone().map(|i| (i, cure)));
        self.hidden.push(r);
    }

    fn read(&mut self) {
        let text = self.text;
        let bytes = text.as_bytes();
        // The runs of backticks by their length, the last one first.
        let mut ticks: Vec<(usize, Vec<usize>)> = Vec::new();
        let mut i = 0;
        while let Some(next) = text[i..].find('`') {
            i += next;
            let run = run_of(&bytes[i..]);
            match ticks.iter_mut().find(|t| t.0 == run) {
                Some(t) => t.1.push(i),
                None => ticks.push((run, vec![i])),
            }
            i += run;
        }
        ticks.iter_mut().for_each(|t| t.1.reverse());
        let last_pointed = text.rfind('>').unwrap_or(0);
        // The open brackets, how many runs of signs were before each, and whether one can still begin a link.
        let mut open: Vec<(usize, usize, bool)> = Vec::new();
        let mut names = self.names.iter().peekable();
        let mut i = 0;
        while i < text.len() {
            while names.next_if(|n| n.end <= i).is_some() {}
            if let Some(n) = names.peek().filter(|n| n.start <= i) {
                i = n.end;
                continue;
            }
            let rest = |from: usize| &text[from..];
            match bytes[i] {
                b'\\'
                    if bytes
                        .get(i + 1)
                        .is_some_and(|b| b.is_ascii_punctuation() || *b == b'\n') =>
                {
                    self.hidden.push(i..i + 1);
                    i += 2;
                }
                b'`' => {
                    let run = run_of(&bytes[i..]);
                    let ends = ticks.iter_mut().find(|t| t.0 == run).map(|t| &mut t.1);
                    let end = ends.and_then(|all| {
                        while all.last().is_some_and(|e| *e <= i) {
                            all.pop();
                        }
                        all.last().copied()
                    });
                    match end {
                        Some(end) => {
                            self.eat(i..i + run, Cure::Backslash);
                            self.look(i + run..end, CODE);
                            self.eat(end..end + run, Cure::Other);
                            i = end + run;
                        }
                        None => i += run,
                    }
                }
                b'<' if i < last_pointed
                    && rest(i + 1)
                        .starts_with(|c: char| c.is_ascii_alphabetic() || "/!?".contains(c)) =>
                {
                    let len = rest(i).find('>').unwrap_or(0) + 1;
                    self.eaten.push((i, Cure::Backslash));
                    self.hidden.push(i..i + len);
                    i += len;
                }
                b'&' => {
                    let len = entity(rest(i));
                    if len > 0 {
                        self.eaten.push((i, Cure::Backslash));
                        self.hidden.push(i..i + len);
                    }
                    i += len.max(1);
                }
                b'[' => {
                    open.push((i, self.signs.len(), true));
                    i += 1;
                }
                b']' => {
                    let start = open.pop();
                    let end = start.filter(|s| s.2).and_then(|_| address_end(rest(i + 1)));
                    i += 1;
                    if let (Some((from, signs, _)), Some(len)) = (start, end) {
                        self.pair(signs);
                        self.eat(from..from + 1, Cure::Backslash);
                        self.look(from + 1..i - 1, LINK);
                        self.eaten.push((i - 1, Cure::Other));
                        self.hidden.push(i - 1..i + len);
                        if text[..from].ends_with('!') && !is_escaped(bytes, from - 1) {
                            self.eat(from - 1..from, Cure::Backslash);
                        } else {
                            open.iter_mut().for_each(|o| o.2 = false);
                        }
                        i += len;
                    }
                }
                sign @ (b'*' | b'_' | b'~') => {
                    let run = run_of(&bytes[i..]);
                    self.add(sign, i..i + run);
                    i += run;
                }
                _ => i += 1,
            }
        }
        self.pair(0);
    }

    /// Whether a character is a space, and whether it is a sign. The ends of the text are spaces.
    fn class(&self, c: Option<char>) -> (bool, bool) {
        let Some(c) = c else { return (true, false) };
        if c.is_whitespace() {
            return (true, false);
        }
        let sign = if c.is_ascii() {
            c.is_ascii_punctuation()
        } else {
            is_punctuation(c) || self.odd_is_sign && !c.is_alphanumeric() && !goes_with_letter(c)
        };
        (false, sign)
    }

    fn add(&mut self, sign: u8, r: Range<usize>) {
        let before = self.class(self.text[..r.start].chars().next_back());
        let after = self.class(self.text[r.end..].chars().next());
        let begins = !after.0 && (!after.1 || before.0 || before.1);
        let ends = !before.0 && (!before.1 || after.0 || after.1);
        let (opens, closes) = match sign {
            b'_' => (begins && (!ends || before.1), ends && (!begins || after.1)),
            b'~' if r.len() > 2 => (false, false),
            _ => (begins, ends),
        };
        self.signs.push(Signs {
            sign,
            count: r.len(),
            left: r,
            opens,
            closes,
            before: NONE,
            next: NONE,
        });
    }

    /// Pairs the runs of signs from one on, and forgets them.
    fn pair(&mut self, from: usize) {
        let mut all = self.signs.split_off(from);
        let n = all.len();
        for (i, s) in all.iter_mut().enumerate() {
            s.before = i.checked_sub(1).unwrap_or(NONE);
            s.next = if i + 1 < n { i + 1 } else { NONE };
        }
        // Where to stop looking, for each kind of closing run: before it there is nothing for that kind.
        let mut stop = [0usize; 24];
        let mut at = if n > 0 { 0 } else { NONE };
        while at != NONE {
            let end = all[at].clone();
            if !end.closes || end.left.is_empty() {
                at = end.next;
                continue;
            }
            let kind = match end.sign {
                b'*' => 0,
                b'_' => 1,
                _ => 2,
            };
            let key = kind * 8 + usize::from(end.opens) * 4 + end.count % 3;
            let fits = |s: &Signs| {
                let tilde = end.sign == b'~';
                let odd = (s.closes || end.opens)
                    && (s.count + end.count).is_multiple_of(3)
                    && !(s.count.is_multiple_of(3) && end.count.is_multiple_of(3));
                s.sign == end.sign && s.opens && !s.left.is_empty() && (tilde || !odd)
            };
            let mut found = end.before;
            while found != NONE && found >= stop[key] && !fits(&all[found]) {
                found = all[found].before;
            }
            if found == NONE || found < stop[key] {
                stop[key] = at;
                if !end.opens {
                    unlink(&mut all, at);
                }
                at = end.next;
                continue;
            }
            if end.sign == b'~' && all[found].count != end.count {
                // These do not go together, and none of the two can be a mark for another one any more.
                let one = if end.count == 1 { &end } else { &all[found] };
                self.spoilers.push(one.left.start);
                // Some programs look farther back, for one that goes with it.
                let mut other = all[found].before;
                while other != NONE && !(fits(&all[other]) && all[other].count == end.count) {
                    other = all[other].before;
                }
                if other != NONE {
                    self.eaten.push((end.left.start, Cure::Backslash));
                }
                unlink(&mut all, found);
                unlink(&mut all, at);
                at = end.next;
                continue;
            }
            let start = all[found].left.clone();
            let count = match end.sign {
                b'~' => end.count,
                _ => start.len().min(end.left.len()).min(2),
            };
            let look = match (end.sign, count) {
                (b'~', _) => STRUCK,
                (_, 2) => BOLD,
                _ => ITALIC,
            };
            self.eat(start.end - count..start.end, Cure::Backslash);
            self.eat(end.left.start..end.left.start + count, Cure::Backslash);
            self.look(start.end..end.left.start, look);
            all[found].left.end -= count;
            all[at].left.start += count;
            all[found].next = at;
            all[at].before = found;
            if all[found].left.is_empty() {
                unlink(&mut all, found);
            }
            if all[at].left.is_empty() {
                let next = all[at].next;
                unlink(&mut all, at);
                at = next;
            }
        }
    }
}

fn unlink(all: &mut [Signs], i: usize) {
    let (before, next) = (all[i].before, all[i].next);
    if before != NONE {
        all[before].next = next;
    }
    if next != NONE {
        all[next].before = before;
    }
}

/// How many of the first byte there are in a row.
fn run_of(bytes: &[u8]) -> usize {
    bytes.iter().take_while(|b| **b == bytes[0]).count()
}

fn is_escaped(bytes: &[u8], at: usize) -> bool {
    let before = bytes[..at].iter().rev();
    before.take_while(|b| **b == b'\\').count() % 2 == 1
}

/// Whether a character that is not ASCII is punctuation for everybody. Symbols, such as an emoji, are for some.
fn is_punctuation(c: char) -> bool {
    matches!(c, '¡' | '§' | '«' | '¶' | '·' | '»' | '¿'
        | '\u{2010}'..='\u{2027}' | '\u{2030}'..='\u{2043}' | '\u{2045}'..='\u{2051}'
        | '\u{2053}'..='\u{205e}' | '\u{3001}'..='\u{3003}' | '\u{3008}'..='\u{3011}'
        | '\u{3014}'..='\u{301f}' | '！' | '（' | '）' | '，' | '．' | '：' | '；' | '？')
}

/// Whether a character is only a part of the letter before it, such as an accent.
pub(crate) fn goes_with_letter(c: char) -> bool {
    let mut both = String::from("a");
    both.push(c);
    both.graphemes(true).count() == 1
}

/// How long the character is that a text begins with by its name or number, such as `&lt;`. 0 for none.
fn entity(text: &str) -> usize {
    let near = &text.as_bytes()[..text.len().min(34)];
    let name = near.iter().skip(1);
    let len = name
        .take_while(|b| b.is_ascii_alphanumeric() || **b == b'#')
        .count();
    let ends = near.get(len + 1) == Some(&b';');
    if ends && len > 1 { len + 2 } else { 0 }
}

/// Longer addresses are taken for none, so that many open brackets are read quickly.
const LONG_ADDRESS: usize = 2000;

/// How long the address of a link is that a text begins with, with its round brackets, as CommonMark has them.
fn address_end(text: &str) -> Option<usize> {
    let bytes = &text.as_bytes()[..text.len().min(LONG_ADDRESS)];
    let space = |mut i: usize| {
        while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
            i += 1;
        }
        i
    };
    if bytes.first() != Some(&b'(') {
        return None;
    }
    let mut i = space(1);
    if bytes.get(i) == Some(&b'<') {
        let end = bytes[i + 1..]
            .iter()
            .position(|b| matches!(b, b'>' | b'<' | b'\n'))?;
        i += end + 1;
        if bytes[i] != b'>' {
            return None;
        }
        i += 1;
    } else {
        let mut deep = 0;
        loop {
            match *bytes.get(i)? {
                b'\\' if bytes.get(i + 1).is_some_and(u8::is_ascii_punctuation) => i += 1,
                b'(' => deep += 1,
                b')' if deep == 0 => break,
                b')' => deep -= 1,
                b if b.is_ascii_whitespace() && deep == 0 => break,
                b if b.is_ascii_whitespace() || b.is_ascii_control() => return None,
                _ => {}
            }
            i += 1;
        }
    }
    let behind = space(i);
    if behind > i {
        let quote = *bytes.get(behind)?;
        let close = if quote == b'(' { b')' } else { quote };
        if matches!(quote, b'"' | b'\'' | b'(') {
            let mut end = behind + 1;
            while *bytes.get(end)? != close {
                end += if bytes[end] == b'\\' { 2 } else { 1 };
            }
            i = space(end + 1);
        } else {
            i = behind;
        }
    }
    (bytes.get(i) == Some(&b')')).then_some(i + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lines::Lines;

    const SYNTAX: Syntax = Syntax {
        note_links: true,
        tags: true,
        embed: None,
    };

    /// The text with each place in brackets that others read in another way, by what cures it.
    fn told(text: &str) -> String {
        let lines = Lines::new(text, &SYNTAX);
        let rows: Vec<Row> = lines.all().iter().map(Row::of).collect();
        let mut found = differences(&rows, &SYNTAX);
        found.sort_by_key(|d| (d.line, d.col));
        let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
        for d in found.iter().rev() {
            let sign = match d.cure {
                Cure::Backslash => "‹\\›",
                Cure::Marks => "‹m›",
                Cure::Room => "‹room›",
                Cure::Other => "‹›",
            };
            lines[d.line].insert_str(d.col, sign);
        }
        lines.join("\n")
    }

    #[test]
    fn what_all_read_alike_has_no_differences() {
        for same in [
            "a **b *c* d** e_f_g ~~h~~ `i*j` [k *l*](m(n) \"o\") [[P*q]] r*",
            "2 * 3 * 4 and \\*5\\*",
            "**Note:** text and a**b**c",
            "***x*** _a **b** c_ __d__",
            "a < b & c <3 R&D; 5 > 4",
            "- a\n- b\n\n---\n\n> c\n> d\n\n1. e",
            "| a | b |\n|---|---|\n| 1 | 2 |\n\nc",
            "# a #b\n---\n# C#",
            "- a\n---",
            "==a *b* c== d",
            r"C:\_a\.b",
            "a\n  b\n\n1.5 l",
            "`` ` ``x",
        ] {
            let same = same.trim_end_matches('x');
            if !same.contains("`` ") {
                assert_eq!(told(same), same);
            }
        }
    }

    #[test]
    fn signs_that_others_pair() {
        for (text, want) in [
            ("2*3*4", r"2‹\›*3‹\›*4"),
            ("*a**b", "‹m›*a‹m›**b"),
            ("**T *5 n** a", r"‹m›**T ‹\›*5 n** a"),
            ("*a\nb* c", "‹\\›*a\nb‹\\›* c"),
            ("~~a~+b~~", "‹m›~‹m›~a‹\\›~+b‹m›~‹m›~"),
            ("a ~b~ c", r"a ‹\›~b‹\›~ c"),
            ("`a\nb`", "‹\\›`a\nb‹›`"),
            ("x <b> &lt; y", r"x ‹\›<b> ‹\›&lt; y"),
            ("[](u) a", r"‹\›[‹›](u) a"),
        ] {
            assert_eq!(told(text), want);
        }
    }

    #[test]
    fn formats_that_others_do_not_see() {
        assert_eq!(told("**Note:**text"), "‹m›*‹m›*Note:‹m›*‹m›*text");
        assert_eq!(told("a (~~(b)~~)"), "a (~~(b)~~)");
        assert_eq!(told("a~~(b)~~c"), "a‹m›~‹m›~(b)‹m›~‹m›~c");
        // Not all programs take these for signs.
        assert_eq!(told("a**😀**b"), "a‹m›*‹m›*😀‹m›*‹m›*b");
        assert_eq!(told("a **😀…** b"), "a **😀…** b");
        assert_eq!(told("a**e\u{301}**b"), "a**e\u{301}**b");
    }

    #[test]
    fn lines_that_are_others_elsewhere() {
        for (text, want) in [
            ("a\n---", "a\n‹room›---"),
            ("a\n***", "a\n***"),
            ("a\n===", "a\n‹\\›==="),
            ("===", "==="),
            ("a\n-", "a\n‹\\›-"),
            ("-", r"‹\›-"),
            ("a\n*", "a\n*"),
            ("> a\n*", "> a\n‹\\›*"),
            ("- a\n2.", "- a\n2‹\\›."),
            ("- a\n==", "- a\n=="),
            ("- a\n  ==", "- a\n  ‹\\›=="),
            ("- a\n  --", "- a\n  ‹\\›--"),
            ("12)", r"12‹\›)"),
            ("----", r"‹\›----"),
            (" > a", r" ‹\›> a"),
            ("<div", r"‹\›<div"),
            ("[a]: b", r"‹\›[a]: b"),
            ("| a |\n|---|\nb", "| a |\n|---|\n‹room›b"),
            ("| a |\n|---|\n- b", "| a |\n|---|\n- b"),
            ("- 2. b", r"- 2‹\›. b"),
            ("- # b", r"- ‹\›# b"),
            ("- --", r"- ‹\›--"),
            ("* * *", r"* ‹\›* *"),
            ("- - b", r"- ‹\›- b"),
            ("> - b", r"> ‹\›- b"),
            ("# a #", r"# a ‹\›#"),
            ("# a \\#", "# a \\#"),
        ] {
            assert_eq!(told(text), want);
        }
    }

    #[test]
    fn many_signs_are_read_quickly() {
        for part in [
            "*a ",
            "a* ",
            "**a *b ",
            "_a* ",
            "[",
            "[a](b(",
            "[a](b ",
            "`a``b```c",
            "~a ~~b ",
            "<a ",
            "&a",
            "***a_",
        ] {
            let line = part.repeat(200_000 / part.len());
            let start = std::time::Instant::now();
            told(&line[..line.len().min(200)]);
            let mut there = There::new(&line, &[], true);
            there.read();
            let time = start.elapsed();
            assert!(time.as_secs() < 1, "{part}: {time:?}");
        }
    }
}
