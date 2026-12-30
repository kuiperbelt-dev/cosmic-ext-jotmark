//! How note text is read. All that Jotmark knows of Markdown comes from `markdown-text`, the text of the editor, so a
//! note says the same in the list, the search, the links and the editor. This is the only module that asks it; the
//! others work with what they get here.
//!
//! Two things are Jotmark's own and unknown to that crate: pictures, and lines that stand for a thing of another app
//! (`blocks::scrap_link`).

use std::ops::Range;

use markdown_text::{self as md, Line, LineKind, Syntax};
pub use markdown_text::{Link, Style};
pub(crate) use markdown_text::{Piece, PieceKind};

/// What is read in a note beside plain Markdown. An editor for notes has to use the same.
pub const SYNTAX: Syntax = Syntax {
    note_links: true,
    tags: true,
    embed: None,
};

/// The lines of a text and what each of them is.
pub(crate) fn read(text: &str) -> md::Document {
    md::Document::with_syntax(text, SYNTAX)
}

/// HTML as Markdown. `None` when it says nothing that its text does not.
pub(crate) fn from_html(html: &str) -> Option<String> {
    md::from_html(html.as_bytes(), &SYNTAX).map(|made| made.markdown)
}

/// The parts of a line that are read by themselves: the text behind its bullet, `#` or `>`, or each cell of a table.
/// None in code.
pub(crate) fn stretches(line: &Line) -> Vec<Range<usize>> {
    match line.kind() {
        LineKind::Text | LineKind::Heading(_) | LineKind::Item(_) | LineKind::Quote => {
            std::iter::once(line.prefix()..line.text().len()).collect()
        }
        LineKind::TableHead | LineKind::TableRow => md::cells(line.text()),
        _ => Vec::new(),
    }
}

/// The parts of a list item.
pub(crate) struct Item {
    /// Byte length of the leading whitespace.
    pub indent: usize,
    /// Where the box or the text starts, after the bullet and its space.
    pub bullet_end: usize,
    /// `Some(checked)` for `[ ]` and `[x]`.
    pub check: Option<bool>,
    /// Where the text starts, after any box.
    pub text: usize,
}

pub(crate) fn item_of(line: &Line) -> Option<Item> {
    let LineKind::Item(item) = line.kind() else {
        return None;
    };
    let (text, prefix) = (line.text(), line.prefix());
    Some(Item {
        indent: text.len() - text.trim_start_matches([' ', '\t']).len(),
        bullet_end: match item.check {
            Some(_) => text[..prefix].trim_end().len() - "[ ]".len(),
            None => prefix,
        },
        check: item.check,
        text: prefix,
    })
}

/// Whether the `[[` at a byte would begin a link: not behind a backslash.
pub(crate) fn begins_note_link(line: &str, at: usize) -> bool {
    !is_escaped(line, at)
}

/// The parts of a line that is read alone.
pub(crate) fn item(line: &str) -> Option<Item> {
    item_of(&read(line).lines()[0])
}

/// A piece of text that looks the same throughout and leads to one place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inline {
    pub text: String,
    pub style: Style,
    pub link: Option<Link>,
}

/// A stretch of text as it is drawn, without its Markdown.
pub fn inline(text: &str) -> Vec<Inline> {
    let within = 0..text.len();
    let mut w = Walk {
        line: text,
        pictures: false,
        out: Vec::new(),
    };
    w.walk(
        within.clone(),
        &pieces(text, within),
        Style::default(),
        None,
    );
    w.out
}

/// A stretch of a line as the note list has it. A picture among the text is its name or description.
pub(crate) fn plain(line: &str, within: Range<usize>) -> String {
    let mut w = Walk {
        line,
        pictures: true,
        out: Vec::new(),
    };
    let pieces = pieces_and_pictures(line, within.clone());
    w.walk(within, &pieces, Style::default(), None);
    w.out.into_iter().map(|i| i.text).collect()
}

struct Walk<'a> {
    line: &'a str,
    /// The `!` of a picture is hidden.
    pictures: bool,
    out: Vec<Inline>,
}

impl Walk<'_> {
    fn text(&mut self, r: Range<usize>, style: Style, link: Option<&Link>) {
        if r.is_empty() {
            return;
        }
        let text = &self.line[r];
        match self.out.last_mut() {
            Some(l) if l.style == style && l.link.as_ref() == link => l.text.push_str(text),
            _ => self.out.push(Inline {
                text: text.to_string(),
                style,
                link: link.cloned(),
            }),
        }
    }

    fn walk(&mut self, within: Range<usize>, pieces: &[Piece], style: Style, link: Option<&Link>) {
        let mut at = within.start;
        for p in pieces {
            let mut inner = style;
            match p.kind {
                PieceKind::Bold => inner.bold = true,
                PieceKind::Italic => inner.italic = true,
                PieceKind::Struck => inner.struck = true,
                PieceKind::Highlight => inner.highlight = true,
                PieceKind::Code => inner.code = true,
                PieceKind::Web | PieceKind::Address | PieceKind::Note => inner.link = true,
                PieceKind::Tag => inner.tag = true,
                PieceKind::Escape => {}
            }
            let bang = usize::from(self.pictures && is_picture(self.line, p));
            self.text(at..p.open.start - bang, style, link);
            let own = p.link(self.line);
            self.walk(p.text.clone(), &p.inside, inner, own.as_ref().or(link));
            at = p.all().end;
        }
        self.text(at..within.end, style, link);
    }
}

/// Where the name stands in a link to a note, with the spaces around it.
pub(crate) fn note_name(line: &str, p: &Piece) -> Range<usize> {
    let spaces = |s: &str| s.len() - s.trim_start().len();
    let from = p.open.start + 2;
    let Some(Link::Note(name)) = p.link(line) else {
        return from..from;
    };
    let end = from + spaces(&line[from..]) + name.len();
    from..end + spaces(&line[end..])
}

fn is_escaped(line: &str, at: usize) -> bool {
    let before = line.as_bytes()[..at].iter().rev();
    before.take_while(|b| **b == b'\\').count() % 2 == 1
}

/// Whether a piece is the link in `![[picture.png]]` or `![words](picture.png)`.
pub(crate) fn is_picture(line: &str, p: &Piece) -> bool {
    matches!(p.kind, PieceKind::Note | PieceKind::Web)
        && line[..p.open.start].ends_with('!')
        && !is_escaped(line, p.open.start - 1)
}

pub(crate) fn pieces(line: &str, within: Range<usize>) -> Vec<Piece> {
    md::pieces(line, within, &SYNTAX)
}

/// The pieces of a stretch, and the pictures that are no links to the editor: those without words, `![](a.png)`, and
/// those that are the words of a link, `[![a](a.png)](https://example.org)`.
pub(crate) fn pieces_and_pictures(line: &str, within: Range<usize>) -> Vec<Piece> {
    let found = pieces(line, within.clone());
    add_pictures(line, within, found)
}

fn add_pictures(line: &str, within: Range<usize>, mut found: Vec<Piece>) -> Vec<Piece> {
    let mut next = line[within.clone()].find("![").map(|n| within.start + n);
    if next.is_none() {
        return found;
    }
    for p in &mut found {
        if p.kind != PieceKind::Code {
            p.inside = add_pictures(line, p.text.clone(), std::mem::take(&mut p.inside));
        }
    }
    let mut out = Vec::with_capacity(found.len());
    let mut found = found.into_iter().peekable();
    while let Some(bang) = next {
        let open = bang + 1;
        next = line[open..within.end].find("![").map(|n| open + n);
        // Another picture does not begin within the words or the address of one, which keeps this quick.
        let end = next.unwrap_or(within.end);
        while let Some(p) = found.next_if(|p| p.all().end <= open) {
            out.push(p);
        }
        if is_escaped(line, bang) || found.peek().is_some_and(|p| p.all().start <= open) {
            continue;
        }
        if let Some(p) = picture(line, open, end) {
            while found.next_if(|q| q.all().start < p.all().end).is_some() {}
            out.push(p);
        }
    }
    out.extend(found);
    out
}

/// The picture whose `[` is at `open`.
fn picture(line: &str, open: usize, end: usize) -> Option<Piece> {
    let first = |line: &str, within: Range<usize>| {
        let from = within.start;
        let p = pieces(line, within).into_iter().next()?;
        let link = matches!(p.kind, PieceKind::Note | PieceKind::Web);
        (link && p.open.start == from).then_some(p)
    };
    if !line[open..end].starts_with("[](") {
        return first(line, open..end);
    }
    // Read as a link that has a word.
    let probe = format!("[x{}", &line[open + 1..end]);
    let p = first(&probe, 0..probe.len())?;
    Some(Piece {
        kind: PieceKind::Web,
        open: open..open + 1,
        text: open + 1..open + 1,
        close: open + 1..open + p.close.end - 1,
        inside: Vec::new(),
    })
}

/// The file that a picture written as `![words](path)` names, below the vault or the note's folder. A web address is
/// none.
pub(crate) fn picture_path(line: &str, p: &Piece) -> Option<String> {
    match p.link(line)? {
        Link::Web(path) if !path.contains("://") => Some(path.replace("%20", " ")),
        _ => None,
    }
}

/// Where a link with this between its round brackets leads. `None` when that is no link.
fn leads_to(address: &str) -> Option<Link> {
    let link = format!("[x]({address})");
    let p = pieces(&link, 0..link.len()).into_iter().next()?;
    (p.all() == (0..link.len()))
        .then(|| p.link(&link))
        .flatten()
}

/// Whether text leads to itself when it is written as the address of a link.
pub(crate) fn is_address(text: &str) -> bool {
    leads_to(text) == Some(Link::Web(text.to_string()))
}

/// The address of a web link where it stands in its line, without a title behind it.
pub(crate) fn address(line: &str, p: &Piece) -> Range<usize> {
    let all = p.close.start + 2..p.close.end - 1;
    let inner = &line[all.clone()];
    let lead = inner.len() - inner.trim_start().len();
    // The shortest part up to a space that already leads where all of it does.
    let whole = p.link(line);
    let spaces = inner.char_indices().filter(|(_, c)| c.is_whitespace());
    let end = spaces
        .map(|(i, _)| i)
        .find(|i| *i > lead && leads_to(&inner[lead..*i]) == whole)
        .unwrap_or(inner.len());
    all.start + lead..all.start + end
}

/// A part of a line that shows `text` as it is: a backslash stands before each sign that would be read as Markdown.
/// Links and tags in it stay what they are.
pub(crate) fn as_text(text: &str) -> String {
    escape(text, Vec::new())
}

/// The same for a whole line. The bullet, number and box of a list item stay too.
pub(crate) fn as_text_line(line: &str) -> String {
    let start = line.len() - line.trim_start().len();
    let trimmed = &line[start..];
    let document = read(trimmed);
    let l = &document.lines()[0];
    // A row of dashes makes a heading or a table of the line above it, and other programs read `===` so as well.
    let under = !trimmed.is_empty() && trimmed.trim_end().bytes().all(|b| b == b'=');
    let block = matches!(
        l.kind(),
        LineKind::Heading(_) | LineKind::Quote | LineKind::Rule | LineKind::Fence
    );
    if block || under || md::alignments(trimmed).is_some() {
        return format!("{}{}", &line[..start], escape(trimmed, vec![0]));
    }
    let text = start + l.prefix();
    format!("{}{}", &line[..text], as_text(&line[text..]))
}

/// Writes `text` with a backslash before the bytes in `marked` and before every other sign that needs one.
fn escape(text: &str, mut marked: Vec<usize>) -> String {
    marked.extend(backtick_runs(text));
    let (written, hidden) = escape_from(text, marked.clone());
    if hidden {
        return written;
    }
    // In a file path a backslash is on show, so a sign there can only get one when the text is no path.
    let paths = path_starts(text);
    escape_from(text, marked.into_iter().chain(paths).collect()).0
}

/// The backticks that stand two or more in a row, outside links and addresses. The editor reads them as signs, and
/// other programs as the ends of code, so each gets a backslash.
fn backtick_runs(text: &str) -> Vec<usize> {
    let links: Vec<Range<usize>> = pieces(text, 0..text.len())
        .iter()
        .filter(|p| {
            matches!(
                p.kind,
                PieceKind::Web | PieceKind::Address | PieceKind::Note
            )
        })
        .map(Piece::all)
        .collect();
    let bytes = text.as_bytes();
    let tick = |at: usize| bytes.get(at) == Some(&b'`');
    (0..bytes.len())
        .filter(|i| tick(*i) && (tick(i + 1) || *i > 0 && tick(i - 1)))
        .filter(|i| !links.iter().any(|l| l.contains(i)))
        .collect()
}

/// The same, and whether every backslash that was added is hidden.
fn escape_from(text: &str, mut marked: Vec<usize>) -> (String, bool) {
    /// Adds the bytes of the signs that are read as marks, or as backslashes that hide.
    fn signs(pieces: &[Piece], out: &mut Vec<usize>) {
        for p in pieces {
            match p.kind {
                PieceKind::Web | PieceKind::Address | PieceKind::Note | PieceKind::Tag => {}
                _ => {
                    out.extend(p.open.clone().chain(p.close.clone()));
                    signs(&p.inside, out);
                }
            }
        }
    }
    marked.sort_unstable();
    marked.dedup();
    loop {
        let mut out = String::with_capacity(text.len() + marked.len());
        let mut at = 0;
        // Where each backslash that was added stands in what is written.
        let mut added = Vec::with_capacity(marked.len());
        for m in &marked {
            out.push_str(&text[at..*m]);
            added.push(out.len());
            out.push('\\');
            at = *m;
        }
        out.push_str(&text[at..]);
        let mut found = Vec::new();
        signs(&pieces(&out, 0..out.len()), &mut found);
        let known = marked.len();
        let mut hidden = 0;
        let mut run_end = 0;
        for f in found {
            let before = added.partition_point(|a| *a < f);
            if added.get(before) == Some(&f) {
                hidden += 1;
                continue;
            }
            let sign = f - before;
            marked.push(sign);
            // Before a letter backslashes hide only in even runs, so all of a run get one.
            if sign >= run_end && text[sign..].starts_with('\\') {
                run_end = sign + slashes(&text[sign..]);
                if text[run_end..].starts_with(char::is_alphanumeric) {
                    marked.extend(sign..run_end);
                }
            }
        }
        marked.sort_unstable();
        marked.dedup();
        // What is read otherwise now that those are escaped is found in the next round.
        if marked.len() == known {
            return (out, hidden == known);
        }
    }
}

/// How many backslashes a text begins with.
fn slashes(text: &str) -> usize {
    text.bytes().take_while(|b| *b == b'\\').count()
}

/// The signs outside links that make a file path of what follows them, or would with a backslash after them: the colon
/// of a drive, and the two backslashes of a server.
fn path_starts(text: &str) -> Vec<usize> {
    let links: Vec<Range<usize>> = pieces(text, 0..text.len())
        .iter()
        .filter(|p| p.link(text).is_some())
        .map(Piece::all)
        .collect();
    let in_link = |at: usize| {
        let next = links.partition_point(|l| l.end <= at);
        links.get(next).is_some_and(|l| l.start <= at)
    };
    let mut out = Vec::new();
    for (at, sign) in text.match_indices([':', '\\']) {
        let mut before = text[..at].chars().rev();
        let mut apart = || {
            before
                .next()
                .is_none_or(|c| !c.is_alphanumeric() && c != '\\')
        };
        let rest = &text[at + 1..];
        if in_link(at) {
            continue;
        }
        if sign == ":" {
            let drive = text[..at].ends_with(|c: char| c.is_ascii_alphabetic());
            if drive && rest.starts_with(|c: char| c.is_ascii_punctuation()) {
                apart();
                if apart() {
                    out.push(at);
                }
            }
        } else if apart()
            && rest
                .strip_prefix('\\')
                .is_some_and(|r| r.starts_with(char::is_alphanumeric))
        {
            out.extend([at, at + 1]);
        }
    }
    out
}
