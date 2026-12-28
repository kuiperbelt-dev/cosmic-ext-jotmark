//! The text within a line as letters that each know how they look, and Markdown written from them. A command and a paste
//! change looks there and not among the marks, and what was written is read again before it counts.

use std::ops::Range;

use crate::limit::Limit;
use crate::pieces::{Piece, PieceKind, before_path, ends_with_drive, pieces, tag_name};
use crate::read::{Facts, LineKind, Syntax, alignments};

/// How a letter looks, as bits.
pub(crate) type Looks = u8;
pub(crate) const BOLD: Looks = 1;
pub(crate) const ITALIC: Looks = 2;
pub(crate) const STRUCK: Looks = 4;
pub(crate) const HIGHLIGHT: Looks = 8;
pub(crate) const CODE: Looks = 16;
/// Not written with marks around the text, but asked for in the same way.
pub(crate) const LINK: Looks = 32;

/// Fewer letters than this are written in no time, so the clock is not asked for them.
const LONG: usize = 1000;

/// The look that a piece gives its text.
pub(crate) fn look_of(kind: PieceKind) -> Looks {
    match kind {
        PieceKind::Bold => BOLD,
        PieceKind::Italic => ITALIC,
        PieceKind::Struck => STRUCK,
        PieceKind::Highlight => HIGHLIGHT,
        PieceKind::Code => CODE,
        PieceKind::Web => LINK,
        _ => 0,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Letter,
    /// A sign with the backslash before it.
    Escaped,
    /// A link to a note, a tag or a bare address, which stays as it is written.
    Whole,
}

/// One letter, or a thing that is not taken apart.
#[derive(Clone, Debug)]
pub(crate) struct Letter {
    /// What it is written as.
    pub text: String,
    /// Where it stands in the line that it was read from.
    pub source: Range<usize>,
    pub kind: Kind,
    pub looks: Looks,
    /// The web link that it is in, by its place in `Letters::links`.
    pub link: Option<usize>,
    /// A `!` that makes a picture of the link behind it, for other programs.
    pub picture: bool,
}

impl Letter {
    pub fn new(c: char, looks: Looks, link: Option<usize>) -> Self {
        Letter {
            text: c.to_string(),
            source: 0..0,
            kind: Kind::Letter,
            looks,
            link,
            picture: false,
        }
    }

    pub fn shown(&self) -> &str {
        match self.kind {
            Kind::Escaped => &self.text[1..],
            _ => &self.text,
        }
    }

    pub fn is_space(&self) -> bool {
        self.text.chars().all(char::is_whitespace)
    }

    fn first(&self) -> char {
        self.shown().chars().next().unwrap_or(' ')
    }
}

/// Whether other programs take a link for a picture, by the text before it.
pub(crate) fn is_picture(p: &Piece, before: &str) -> bool {
    matches!(p.kind, PieceKind::Web | PieceKind::Note) && before.ends_with('!')
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Letters {
    pub all: Vec<Letter>,
    /// The addresses as they are written between the brackets.
    pub links: Vec<String>,
    /// Slanted text was written with `_`, and is again where it can be.
    pub low: bool,
}

/// Whether code with these letters would end within them: at a backtick that has none beside it, or at one that would
/// stand beside its marks.
fn ends_code(part: &[Letter]) -> bool {
    if !part.iter().any(|l| l.text.contains('`')) {
        return false;
    }
    let text: String = part.iter().map(|l| l.text.as_str()).collect();
    let mut runs = text.split(|c| c != '`').filter(|r| !r.is_empty());
    text.starts_with('`') || text.ends_with('`') || runs.any(|r| r.len() == 1)
}

impl Letters {
    /// How many links are still pictures for other programs, as they were where they were read.
    pub fn pictures(&self) -> usize {
        let is_link = |l: &Letter| l.link.is_some() || l.text.starts_with("[[");
        let pairs = self.all.windows(2);
        pairs.filter(|w| w[0].picture && is_link(&w[1])).count()
    }

    /// The letters of a part of a line.
    pub fn read(line: &str, within: Range<usize>, syntax: &Syntax) -> Self {
        let found = pieces(line, within.clone(), syntax);
        let mut letters = Letters::default();
        letters.walk(line, within, &found, 0, None);
        letters
    }

    fn walk(
        &mut self,
        line: &str,
        within: Range<usize>,
        pieces: &[Piece],
        looks: Looks,
        link: Option<usize>,
    ) {
        let mut at = within.start;
        for p in pieces {
            self.plain(line, at..p.open.start, looks, link);
            if is_picture(p, &line[at..p.open.start])
                && let Some(sign) = self.all.last_mut()
            {
                sign.picture = true;
            }
            at = p.all().end;
            match p.kind {
                PieceKind::Escape => self.push(line, p.all(), Kind::Escaped, looks, link),
                PieceKind::Note | PieceKind::Tag | PieceKind::Address => {
                    self.push(line, p.all(), Kind::Whole, looks, link);
                }
                PieceKind::Web => {
                    self.links
                        .push(line[p.close.start + 2..p.close.end - 1].to_string());
                    let link = Some(self.links.len() - 1);
                    self.walk(line, p.text.clone(), &p.inside, looks, link);
                }
                kind => {
                    self.low |= kind == PieceKind::Italic && line[p.open.clone()].starts_with('_');
                    self.walk(line, p.text.clone(), &p.inside, looks | look_of(kind), link);
                }
            }
        }
        self.plain(line, at..within.end, looks, link);
    }

    fn plain(&mut self, line: &str, r: Range<usize>, looks: Looks, link: Option<usize>) {
        for (i, c) in line[r.clone()].char_indices() {
            let at = r.start + i;
            self.push(line, at..at + c.len_utf8(), Kind::Letter, looks, link);
        }
    }

    fn push(
        &mut self,
        line: &str,
        source: Range<usize>,
        kind: Kind,
        looks: Looks,
        link: Option<usize>,
    ) {
        self.all.push(Letter {
            text: line[source.clone()].to_string(),
            source,
            kind,
            looks,
            link,
            picture: false,
        });
    }

    /// Each visible character with its look, to compare two readings. Spaces have none: marks never start or end at one.
    /// Links are counted anew.
    fn seen(&self) -> Vec<(char, Looks, usize, bool)> {
        let mut out = Vec::new();
        let (mut last, mut count) = (None, 0);
        for l in &self.all {
            if l.link != last {
                last = l.link;
                count += usize::from(l.link.is_some());
            }
            let link = if l.link.is_some() { count } else { 0 };
            // An address is one however it came to stand there.
            let whole = l.kind == Kind::Whole && l.link.is_none() && l.text.starts_with(['#', '[']);
            out.extend(l.shown().chars().map(|c| {
                if c.is_whitespace() {
                    (c, 0, 0, false)
                } else {
                    (c, l.looks, link, whole)
                }
            }));
        }
        out
    }

    /// How many visible bytes are before or up to a byte of the line. A letter that the byte is inside of counts only
    /// with `up_to`.
    pub fn visible(&self, col: usize, up_to: bool) -> usize {
        let within = |l: &&Letter| match up_to {
            true => l.source.start < col,
            false => l.source.end <= col,
        };
        self.all
            .iter()
            .take_while(within)
            .map(|l| l.shown().len())
            .sum()
    }

    /// The letter that has a visible byte.
    pub fn with_visible(&self, n: usize) -> Option<&Letter> {
        let mut end = 0;
        self.all.iter().find(|l| {
            end += l.shown().len();
            n < end
        })
    }

    pub fn looks_like(&self, other: &Letters) -> bool {
        self.seen() == other.seen()
    }

    /// The same where letters have come to stand beside each other or were parted: then a tag may be longer or shorter
    /// than it was, or none.
    pub fn looks_like_joined(&self, other: &Letters) -> bool {
        let seen = |l: &Letters| -> Vec<(char, Looks, usize)> {
            let all = l.seen().into_iter();
            all.map(|(c, looks, link, _)| (c, looks, link)).collect()
        };
        seen(self) == seen(other)
    }

    /// Takes looks away where no Markdown can say them: from spaces at the ends, from code with a backtick in it, and
    /// from slanted or highlighted text that ends within a word. A link needs something to be seen of it.
    fn settle(&mut self) {
        // A tag or an address in code is only letters. A link to a note cannot be in code.
        let taken = std::mem::take(&mut self.all);
        for mut l in taken {
            if l.kind != Kind::Whole || l.looks & CODE == 0 {
                self.all.push(l);
            } else if l.text.starts_with("[[") {
                l.looks &= !CODE;
                self.all.push(l);
            } else {
                let letters = l.text.chars().map(|c| Letter::new(c, l.looks, l.link));
                self.all.extend(letters);
            }
        }
        let all = &mut self.all;
        for (from, to, _) in links(all) {
            // One that is written so already leads somewhere, and that is not for others to lose.
            let is_new = |l: &Letter| l.source.is_empty();
            let spaces = all[from..to].iter().all(Letter::is_space);
            if spaces && all[from..to].iter().any(is_new) {
                all[from..to].iter_mut().for_each(|l| l.link = None);
            }
        }
        let word = |l: Option<&Letter>| {
            l.is_some_and(|l| l.first().is_alphanumeric() && l.kind != Kind::Whole)
        };
        // A tag or an address before it ends like a word.
        let ends_word =
            |l: Option<&Letter>| l.is_some_and(|l| l.shown().ends_with(char::is_alphanumeric));
        for look in [BOLD, ITALIC, STRUCK, HIGHLIGHT, CODE] {
            for (from, to) in stretches(all, |l| l.looks & look != 0) {
                let start = (from..to).find(|i| !all[*i].is_space()).unwrap_or(to);
                let end = (start..to)
                    .rfind(|i| !all[*i].is_space())
                    .map_or(start, |i| i + 1);
                let part = &all[start..end];
                let within_word = part.is_empty()
                    || (ends_word(all[..start].last()) && word(part.first()))
                    || (word(all.get(end)) && word(part.last()));
                let bad = match look {
                    ITALIC | HIGHLIGHT => within_word,
                    CODE => ends_code(part),
                    _ => false,
                };
                for (i, l) in all[from..to].iter_mut().enumerate() {
                    if bad || !(start..end).contains(&(from + i)) {
                        l.looks &= !look;
                    }
                }
            }
        }
    }

    /// Takes away what can stand in the way of the rest, the least of it first. False when nothing is left to take.
    fn give_up(&mut self, turn: usize) -> bool {
        let all = &mut self.all;
        match turn {
            0 => {
                // Slanted and highlighted text has to end where a word does.
                let word = |l: Option<&Letter>| l.is_some_and(|l| l.first().is_alphanumeric());
                for look in [ITALIC, HIGHLIGHT] {
                    for (from, to) in stretches(all, |l| l.looks & look != 0) {
                        if word(all[..from].last()) || word(all.get(to)) {
                            all[from..to].iter_mut().for_each(|l| l.looks &= !look);
                        }
                    }
                }
            }
            1 => all.iter_mut().for_each(|l| l.looks &= !CODE),
            2 => all.iter_mut().for_each(|l| l.looks = 0),
            _ => return false,
        }
        true
    }

    /// The Markdown of the letters. `check` says whether it is read as it should be where it goes; the ways to write it
    /// are tried from the plainest on. With `give_up`, looks that cannot stand beside each other are left out at last.
    pub fn write(
        &mut self,
        ways: &[Escaping],
        give_up: bool,
        syntax: &Syntax,
        limit: &Limit,
        check: impl Fn(&str, &Letters) -> bool,
    ) -> Option<String> {
        self.settle();
        let slants = if self.low { ['_', '*'] } else { ['*', '_'] };
        for turn in 0.. {
            let ends = |l: &[Letter]| l[0].first() == ']' && l[1].first() == '(';
            let address = self.all.windows(2).rposition(ends);
            let several = ['*', '_'].map(|sign| {
                let is = |l: &&Letter| l.kind == Kind::Letter && l.first() == sign;
                self.all.iter().filter(is).nth(1).is_some()
            });
            for escaping in ways {
                for slant in slants {
                    if self.all.len() > LONG && limit.is_over() {
                        return None;
                    }
                    // Paths as they are, and if that does not do, so that they are none.
                    for paths in [true, false] {
                        let (text, has_path) = Writer {
                            letters: self,
                            escaping: *escaping,
                            slant,
                            syntax,
                            out: String::new(),
                            open: Vec::new(),
                            address,
                            several,
                            slashes: (0, false),
                            paths,
                            path: 0,
                            has_path: false,
                            web: 0,
                            colon: usize::MAX,
                        }
                        .write();
                        if check(&text, self) {
                            return Some(text);
                        }
                        if !has_path {
                            break;
                        }
                    }
                }
            }
            if !give_up || !self.give_up(turn) {
                break;
            }
        }
        None
    }
}

/// Runs of letters for which something holds.
fn stretches(all: &[Letter], holds: impl Fn(&Letter) -> bool) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (i, _) in all.iter().enumerate().filter(|(_, l)| holds(l)) {
        match out.last_mut() {
            Some((_, end)) if *end == i => *end += 1,
            _ => out.push((i, i + 1)),
        }
    }
    out
}

/// The links in the letters, in order.
fn links(all: &[Letter]) -> Vec<(usize, usize, usize)> {
    let mut out: Vec<(usize, usize, usize)> = Vec::new();
    for (i, link) in all
        .iter()
        .enumerate()
        .filter_map(|(i, l)| Some((i, l.link?)))
    {
        match out.last_mut() {
            Some((_, end, of)) if *end == i && *of == link => *end += 1,
            _ => out.push((i, i + 1, link)),
        }
    }
    out
}

/// Which signs get a backslash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Escaping {
    /// Those that have one.
    Kept,
    /// Those that could be read as marks, here or by another program.
    Needed,
    /// Every sign that is a mark anywhere.
    All,
}

/// Something that begins at a letter and ends before another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Span {
    from: usize,
    to: usize,
    what: What,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    Look(Looks),
    Link(usize),
}

struct Writer<'a> {
    letters: &'a Letters,
    escaping: Escaping,
    /// The sign for slanted text.
    slant: char,
    syntax: &'a Syntax,
    out: String,
    open: Vec<Span>,
    /// The last place where `](` stands, which would end the text of a link.
    address: Option<usize>,
    /// Whether there are two `*` or more, and two `_`. One alone is no mark.
    several: [bool; 2],
    /// Where the last run of backslashes ends, and whether a sign follows it.
    slashes: (usize, bool),
    /// Whether a path is written as it is, without a backslash that is not its own.
    paths: bool,
    /// Where the last word ends that is written so.
    path: usize,
    /// Whether something in the text is a path, or would be one.
    has_path: bool,
    /// Where the last bare address ends. No sign in one is hidden, also no backslash.
    web: usize,
    /// The colon of an address that is to be none.
    colon: usize,
}

impl Writer<'_> {
    /// The text, and whether it can be another one where no path is written as it is.
    fn write(mut self) -> (String, bool) {
        let all = &self.letters.all;
        let spans = self.spans();
        let mut next = 0;
        let mut active: Vec<Span> = Vec::new();
        for i in 0..=all.len() {
            while self.open.iter().any(|s| s.to <= i) {
                self.close();
            }
            active.retain(|s| s.to > i);
            while spans.get(next).is_some_and(|s| s.from <= i) {
                active.push(spans[next]);
                next += 1;
            }
            let Some(letter) = all.get(i) else { break };
            // Marks open at a letter and not at a space.
            let opens = |s: &Span| match s.what {
                What::Look(CODE) => true,
                What::Link(_) if all[s.from..s.to].iter().all(Letter::is_space) => true,
                _ => !letter.is_space(),
            };
            let is_code = |s: &Span| s.what == What::Look(CODE);
            let mut new: Vec<Span> = active.iter().copied().filter(opens).collect();
            new.retain(|s| !self.open.contains(s));
            if new.iter().any(|s| !is_code(s)) && self.open.last().is_some_and(is_code) {
                // Nothing begins inside of code.
                new.extend(self.open.last().copied());
                self.close();
            }
            // What ends last is around the others.
            new.sort_by_key(|s| {
                let link = matches!(s.what, What::Link(_));
                (is_code(s), std::cmp::Reverse(s.to), !link)
            });
            for s in new {
                self.out.push_str(match s.what {
                    What::Link(_) => "[",
                    What::Look(l) => self.mark(l),
                });
                self.open.push(s);
            }
            self.letter(i);
        }
        (self.out, self.has_path)
    }

    /// The looks and links as spans, by where they begin. A look that goes over the edge of a link ends there and begins
    /// anew.
    fn spans(&self) -> Vec<Span> {
        let all = &self.letters.all;
        let mut out = Vec::new();
        let mut edges = Vec::new();
        for (from, to, link) in links(all) {
            let what = What::Link(link);
            out.push(Span { from, to, what });
            edges.push((from, to));
        }
        for look in [BOLD, ITALIC, STRUCK, HIGHLIGHT, CODE] {
            for (from, to) in stretches(all, |l| l.looks & look != 0) {
                let mut cuts = vec![from, to];
                let first = edges.partition_point(|e| e.1 <= from);
                let last = edges.partition_point(|e| e.0 < to);
                for (a, b) in &edges[first..last.max(first)] {
                    let (starts, ends) = (from < *a && *a < to, from < *b && *b < to);
                    if starts && to < *b {
                        cuts.push(*a);
                    }
                    if ends && *a < from {
                        cuts.push(*b);
                    }
                }
                cuts.sort_unstable();
                for c in cuts.windows(2) {
                    let end = (c[0]..c[1]).rfind(|i| !all[*i].is_space());
                    let what = What::Look(look);
                    out.extend(end.map(|end| Span {
                        from: c[0],
                        to: end + 1,
                        what,
                    }));
                }
            }
        }
        out.sort_by_key(|s| s.from);
        out
    }

    fn mark(&self, look: Looks) -> &'static str {
        match look {
            BOLD => "**",
            ITALIC if self.slant == '*' => "*",
            ITALIC => "_",
            STRUCK => "~~",
            HIGHLIGHT => "==",
            _ => "`",
        }
    }

    fn close(&mut self) {
        match self.open.pop().map(|s| s.what) {
            Some(What::Look(l)) => self.out.push_str(self.mark(l)),
            Some(What::Link(l)) => {
                self.out.push_str("](");
                self.out.push_str(&self.letters.links[l]);
                self.out.push(')');
            }
            None => {}
        }
    }

    fn letter(&mut self, i: usize) {
        let l = &self.letters.all[i];
        let code = l.looks & CODE != 0;
        if !code && l.kind != Kind::Whole && self.escaping != Escaping::Kept && i >= self.path {
            self.begin_path(i);
        }
        if !code && l.kind != Kind::Whole && self.escaping != Escaping::Kept && i >= self.web {
            self.begin_address(i);
        }
        if i < self.path.max(self.web) {
            return self.out.push_str(l.shown());
        }
        if i == self.colon {
            return self.out.push_str("\\:");
        }
        if !code && l.first() == '\\' && l.kind != Kind::Whole && self.escaping != Escaping::Kept {
            // How many are written for it depends on what comes behind it now.
            let two = self.sign_follows(i);
            return self.out.push_str(if two { r"\\" } else { r"\" });
        }
        if l.kind == Kind::Letter && !code && self.needs_backslash(i) {
            self.out.push('\\');
        }
        self.out.push_str(if code { l.shown() } else { &l.text });
    }

    /// Notes where a bare address ends that begins at a letter. Where every sign gets a backslash its colon does too, and
    /// then it is none.
    fn begin_address(&mut self, i: usize) {
        let all = &self.letters.all;
        let l = &all[i];
        if l.first() != 'h' || l.link.is_some() {
            return;
        }
        let same = |o: &&Letter| o.looks == l.looks && o.link.is_none() && !o.is_space();
        let begins = |start: &str| {
            let mut own = all[i..].iter().take_while(same).map(Letter::first);
            start.chars().all(|c| own.next() == Some(c))
        };
        let Some(start) = ["http://", "https://"].into_iter().find(|s| begins(s)) else {
            return;
        };
        if self.escaping == Escaping::All {
            self.colon = i + start.len() - 3;
        } else {
            self.web = i + all[i..].iter().take_while(same).count();
        }
    }

    /// Notes where the word ends when a path begins at a letter and may be written as one. If it may not, its colon gets
    /// a backslash, or the two of its server are written as four.
    fn begin_path(&mut self, i: usize) {
        let all = &self.letters.all;
        let l = &all[i];
        let same = |o: &&Letter| o.looks == l.looks && o.link == l.link;
        let mut path = false;
        match l.first() {
            ':' if ends_with_drive(&self.out) => {
                let next = all.get(i + 1).filter(same).map(Letter::first);
                path = next == Some('\\');
                // The backslash can also be one that a sign gets here.
                let maybe = next.is_some_and(|c| c.is_ascii_punctuation());
                self.has_path |= maybe;
                if maybe && !self.paths && l.kind == Kind::Letter {
                    self.out.push('\\');
                }
            }
            '\\' if i >= self.slashes.0 && before_path(self.out.chars().next_back()) => {
                let run = all[i..].iter().take_while(same);
                let end = i + run.take_while(|o| o.first() == '\\').count();
                let next = all.get(end).filter(same).map(Letter::first);
                if (end - i).is_multiple_of(2) && next.is_some_and(char::is_alphanumeric) {
                    path = end - i == 2;
                    self.has_path |= path;
                    if !(path && self.paths) {
                        self.slashes = (end, true);
                    }
                }
            }
            _ => {}
        }
        if path && self.paths {
            let word = all[i..].iter().take_while(|l| !l.is_space());
            self.path = i + word.count();
        }
    }

    /// Whether a sign comes behind a backslash and those that follow it. The mark that ends its stretch is one.
    fn sign_follows(&mut self, i: usize) -> bool {
        if i < self.slashes.0 {
            return self.slashes.1;
        }
        let all = &self.letters.all;
        let l = &all[i];
        let same = |o: &Letter| o.looks == l.looks && o.link == l.link;
        let run = all[i..].iter();
        let run = run.take_while(|o| same(o) && o.first() == '\\');
        let end = i + run.count();
        let follows = match all.get(end) {
            // Marks can end before a space and never begin there.
            Some(o) if o.is_space() => {
                l.looks & !o.looks != 0 || (l.link.is_some() && l.link != o.link)
            }
            Some(o) => !same(o) || o.first().is_ascii_punctuation(),
            None => l.looks != 0 || l.link.is_some(),
        };
        self.slashes = (end, follows);
        follows
    }

    fn needs_backslash(&self, i: usize) -> bool {
        let all = &self.letters.all;
        let l = &all[i];
        let c = l.first();
        if !c.is_ascii_punctuation() || self.escaping == Escaping::Kept {
            return false;
        }
        let same = |o: &&Letter| o.looks == l.looks && o.link == l.link;
        let next = all.get(i + 1);
        // At the end of its stretch a mark may follow.
        let next_same = next.filter(same).map(Letter::first);
        let before = i.checked_sub(1).map(|i| &all[i]);
        let before_same = before.filter(same).map(Letter::first);
        if self.escaping == Escaping::All {
            return "`*_[]~=#<>&!|".contains(c);
        }
        let space = |c: Option<char>| c.is_none_or(char::is_whitespace);
        let apart = space(next.map(Letter::first)) && space(before.map(Letter::first));
        let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        match c {
            '`' => true,
            '*' => !apart && self.several[0],
            '_' => {
                let within = word(before_same) && word(next_same);
                !apart && !within && self.several[1]
            }
            '~' => next_same == Some('~') || before_same == Some('~'),
            '=' => {
                next_same == Some('=') && !space(before.map(Letter::first)) || {
                    next_same == Some('=') && !space(all.get(i + 2).map(Letter::first))
                }
            }
            '[' | ']' if l.link.is_some() => true,
            '[' => next_same == Some('[') || self.address.is_some_and(|a| i < a),
            '#' => {
                self.syntax.tags
                    && !word(before.map(Letter::first))
                    && next_same.is_some()
                    && tag_name(all[i + 1..].iter().map(Letter::first)).is_some()
            }
            '<' => next_same.is_some_and(|n| n.is_ascii_alphabetic() || "/!?".contains(n)),
            '&' => {
                let near = &all[i..all.len().min(i + 13)];
                let rest: String = near.iter().map(Letter::shown).collect();
                let end = rest.find(';').filter(|e| (3..12).contains(e));
                let name = |c: char| c.is_ascii_alphanumeric() || c == '#';
                end.is_some_and(|e| rest[1..e].chars().all(name))
            }
            '!' => next.is_some_and(|n| n.first() == '[' || (n.link.is_some() && l.link.is_none())),
            _ => false,
        }
    }
}

/// A line of text that would be a heading, an item, a line of a table or another kind of line gets a backslash before
/// the sign that makes it one. `item` is for the text of a list item, which may not begin with a box.
pub(crate) fn as_text(line: &str, item: bool, syntax: &Syntax) -> String {
    let start = line.len() - line.trim_start().len();
    let trimmed = line.trim();
    let boxed = item
        && ["[ ]", "[x]", "[X]"]
            .iter()
            .any(|b| line.starts_with(b) && !line[3..].starts_with(|c: char| c != ' '));
    let facts = Facts::of(line, syntax);
    let under = !trimmed.is_empty() && trimmed.bytes().all(|b| b == b'=' || b == b'-');
    let other = boxed
        || facts.opens_code()
        || alignments(line).is_some()
        || under
        || !matches!(facts.kind, LineKind::Text | LineKind::Embed { .. });
    if !other {
        return line.to_string();
    }
    let digits = line[start..].bytes().take_while(u8::is_ascii_digit).count();
    let at = start + digits;
    format!("{}\\{}", &line[..at], &line[at..])
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYNTAX: Syntax = Syntax {
        note_links: true,
        tags: true,
        embed: None,
    };

    /// Letters from parts, each with its looks and the address it leads to.
    fn letters(parts: &[(&str, Looks, &str)]) -> Letters {
        let mut out = Letters::default();
        for (text, looks, link) in parts {
            let link = (!link.is_empty()).then(|| {
                if out.links.last().map(String::as_str) != Some(*link) {
                    out.links.push(link.to_string());
                }
                out.links.len() - 1
            });
            let all = text.chars().map(|c| Letter::new(c, *looks, link));
            out.all.extend(all);
        }
        out
    }

    fn written(parts: &[(&str, Looks, &str)]) -> String {
        let ways = [Escaping::Needed, Escaping::All];
        letters(parts)
            .write(&ways, true, &SYNTAX, &Limit::none(), |text, want| {
                Letters::read(text, 0..text.len(), &SYNTAX).looks_like(want)
            })
            .expect("it can be written")
    }

    #[test]
    fn looks_are_written_with_their_marks() {
        assert_eq!(
            written(&[("a ", 0, ""), ("bold", BOLD, ""), (" z", 0, "")]),
            "a **bold** z"
        );
        assert_eq!(
            written(&[
                ("a ", BOLD, ""),
                ("b", BOLD | ITALIC, ""),
                (" c", ITALIC, "")
            ]),
            "**a *b*** *c*"
        );
        assert_eq!(
            written(&[("see ", BOLD, ""), ("the page", BOLD, "u"), (" now", 0, "")]),
            "**see [the page](u)** now"
        );
        // Bold text that ends inside of the link.
        assert_eq!(
            written(&[("a ", BOLD, ""), ("b", BOLD, "u"), (" c", 0, "u")]),
            "**a** [**b** c](u)"
        );
        assert_eq!(
            written(&[
                ("x", CODE, ""),
                ("y", CODE | BOLD, ""),
                (" ", 0, ""),
                ("z", STRUCK | HIGHLIGHT, "")
            ]),
            "`x`**`y`** ~~==z==~~"
        );
    }

    #[test]
    fn spaces_at_the_ends_stay_outside() {
        assert_eq!(
            written(&[("a", 0, ""), (" b ", BOLD, ""), ("c", 0, "")]),
            "a **b** c"
        );
        assert_eq!(
            written(&[("a", 0, ""), ("  ", BOLD, ""), ("c", 0, "")]),
            "a  c"
        );
    }

    #[test]
    fn what_no_markdown_can_say_is_left_out() {
        // Slanted within a word, and code with a backtick.
        assert_eq!(written(&[("H", ITALIC, ""), ("ello", 0, "")]), "Hello");
        assert_eq!(written(&[("a`b", CODE, "")]), r"a\`b");
        // Other code on the line stays, and so does code with several backticks in a row within it.
        for (text, want) in [
            ("a`b", r"a\`b `c`"),
            ("``b", r"\`\`b `c`"),
            ("b``", r"b\`\` `c`"),
            ("a``b", "`a``b` `c`"),
        ] {
            let parts = [(text, CODE, ""), (" ", 0, ""), ("c", CODE, "")];
            assert_eq!(written(&parts), want);
        }
        assert_eq!(written(&[("H", BOLD, ""), ("ello", 0, "")]), "**H**ello");
    }

    #[test]
    fn slanted_text_beside_bold_has_another_sign() {
        assert_eq!(
            written(&[("(a)", ITALIC, ""), ("(b)", BOLD, "")]),
            "_(a)_**(b)**"
        );
    }

    #[test]
    fn signs_get_a_backslash_where_they_would_be_marks() {
        let plain = |t: &str| written(&[(t, 0, "")]);
        for same in [
            "2 * 3 * 4",
            "5*3",
            "snake_case_name",
            "a == b == c",
            "C# is #1",
            "red is #ff0000",
            "a < b & c",
            "[1] and (b)",
            "R&D; no",
            "~5",
            r"C:\dir",
            "a|b",
            "wow!",
            "1 - 2",
            "https://x.org/a_b_c",
        ] {
            assert_eq!(plain(same), same);
        }
        for (text, want) in [
            ("*a* b", r"\*a\* b"),
            ("a*b*c", r"a\*b\*c"),
            ("_a_", r"\_a\_"),
            ("`a`", r"\`a\`"),
            ("[a](b)", r"\[a](b)"),
            ("[[Plan]]", r"\[[Plan]]"),
            ("~~a~~", r"\~\~a\~\~"),
            ("==a==", r"\==a\=="),
            ("#home", r"\#home"),
            ("<b> &amp; ![a](b)", r"\<b> \&amp; \!\[a](b)"),
            (r"a\*b", r"a\\*b"),
            (r"\\server\a", r"\\server\a"),
            (r"end\", r"end\"),
            (r"\\*a*", r"\\\\\*a\*"),
            (r"C:\_a\.b", r"C:\_a\.b"),
            (r"\\server\_a", r"\\server\_a"),
            // In a path a sign that would be a mark cannot be told from one, so it is not written as a path.
            (r"C:\a\(*b*)", r"C\:\a\\(\*b\*)"),
            ("C:*b*", r"C\:\*b\*"),
            (r"\\server\(*b*)", r"\\\\server\\(\*b\*)"),
        ] {
            assert_eq!(plain(text), want);
        }
        assert_eq!(written(&[("a [1]", 0, "u")]), r"[a \[1\]](u)");
        assert_eq!(written(&[("end\\", BOLD, "")]), r"**end\\**");
        assert_eq!(written(&[("so!", 0, ""), ("a", 0, "u")]), r"so\![a](u)");
        assert_eq!(written(&[("a\\", 0, ""), (" b", 0, "u")]), r"a\ [b](u)");
    }

    #[test]
    fn a_line_that_is_only_text_stays_only_text() {
        let text = |l: &str| as_text(l, false, &SYNTAX);
        for (line, want) in [
            ("# a", r"\# a"),
            ("- a", r"\- a"),
            ("12. a", r"12\. a"),
            ("3) a", r"3\) a"),
            ("  + a", r"  \+ a"),
            ("> a", r"\> a"),
            ("---", r"\---"),
            ("===", r"\==="),
            ("```", r"\```"),
            ("~~~ x", r"\~~~ x"),
            ("-|-", r"\-|-"),
            ("a - b", "a - b"),
            ("#tag", "#tag"),
            ("1.5 l", "1.5 l"),
            ("[ ] a", "[ ] a"),
            ("", ""),
        ] {
            assert_eq!(text(line), want);
            let again = Facts::of(&text(line), &SYNTAX);
            assert!(
                again.kind == LineKind::Text && !again.opens_code(),
                "{line}"
            );
        }
        assert_eq!(as_text("[ ] a", true, &SYNTAX), r"\[ ] a");
        assert_eq!(as_text("[x]", true, &SYNTAX), r"\[x]");
        assert_eq!(as_text("[x]y", true, &SYNTAX), "[x]y");
    }

    /// Any looks over any text come out as they went in, but for what is left out on purpose.
    #[test]
    fn what_is_written_is_read_as_it_was() {
        come_back(&[
            "a", "B ", " ", "*", "**", "_", "`", "~", "==", "[", "](", ")", "\\", "#x", "!", "é ",
            "word ", "<b>", "&amp;", "(", "1. ", "[[", "]]", "-",
        ]);
        come_back(&[
            "C:\\",
            "\\\\server",
            "\\\\",
            "\\",
            "C",
            ":",
            "x",
            " ",
            "*",
            "_",
            "(",
            "[",
            "`",
            "]]",
            "==",
            "\\_",
            "\\.",
            "#ff0000",
            "\"",
            ".",
            "7",
        ]);
    }

    fn come_back(words: &[&str]) {
        let mut state = 88172645463325252u64;
        let mut roll = |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 9) as usize % n
        };
        let mut less = 0;
        let rounds = std::env::var("ROUNDS").map_or(20_000, |r| r.parse().expect("a number"));
        for _ in 0..rounds {
            let mut parts = Vec::new();
            for _ in 0..1 + roll(6) {
                let some = if roll(4) == 0 { roll(32) as Looks } else { 0 };
                let looks = some | [0, BOLD, ITALIC, 0][roll(4)];
                let link = ["", "", "", "u", "v"][roll(5)];
                parts.push((words[roll(words.len())], looks, link));
            }
            let ways = [Escaping::Needed, Escaping::All];
            let mut l = letters(&parts);
            l.settle();
            let whole = l.clone();
            let found = l.write(&ways, true, &SYNTAX, &Limit::none(), |text, want| {
                Letters::read(text, 0..text.len(), &SYNTAX).looks_like(want)
            });
            assert!(found.is_some(), "{parts:?}");
            less += usize::from(!l.looks_like(&whole));
        }
        assert!(less < rounds / 6, "{less} lost a look");
    }
}
