//! What the app needs to know about a note's Markdown: its title, preview line, tags, checklist
//! and how to style a line.

use std::ops::Range;

use markdown_text::{Document, Line, LineKind, Piece, PieceKind};

use crate::blocks::{self, Block};
use crate::reading::{self, Link, item};

/// How a stretch of a line is styled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpanKind {
    /// Heading text, with the level 1 to 6.
    Heading(u8),
    /// Syntax characters: `#`, `**`, list bullets, `[ ]`, backslashes.
    Marker,
    Bold,
    Italic,
    BoldItalic,
    Code,
    /// A web link, or a `[[note link]]`.
    Link,
    Tag,
    Quote,
    /// The text of a checked checklist item.
    Done,
    /// A line inside a fenced code block, or a fence line.
    Fence,
}

/// A styled byte range of one line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub kind: SpanKind,
}

/// Checked and total checklist items of a note.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Checklist {
    pub done: usize,
    pub total: usize,
}

/// A checklist line split into its marker (indent and bullet), whether it is checked, and its text:
/// `"  - [x] Coffee"` gives `("  - ", true, "Coffee")`. `None` for any other line.
pub fn checklist_parts(line: &str) -> Option<(&str, bool, &str)> {
    let it = item(line)?;
    let checked = it.check?;
    Some((&line[..it.bullet_end], checked, &line[it.text..]))
}

/// A note body that has been read, for all that the list shows of it.
pub struct Page(Document);

impl Page {
    pub fn read(body: &str) -> Page {
        Page(reading::read(body))
    }

    /// The first `# ` heading outside code, or `None`.
    pub fn title(&self) -> Option<String> {
        let mut titles = self.0.lines().iter();
        titles.find_map(|l| {
            let text = (l.kind() == LineKind::Heading(1)).then(|| plain_line(l))?;
            (!text.is_empty()).then_some(text)
        })
    }

    /// The first line when it is plain text: no list item, check box, quote, table, picture, card or rule.
    pub fn first_line(&self) -> Option<String> {
        let l = self.0.lines().first()?;
        let own = l.kind() == LineKind::Text
            && !is_separator(l.text())
            && crate::blocks::drawn_line(l.text(), 0).is_none();
        let text = own.then(|| plain_line(l))?;
        (!text.is_empty()).then_some(text)
    }

    /// The first line of plain text, for a file's name: signs alone may be the start of a list or a heading, and a web
    /// address alone is no name.
    pub fn first_words(&self) -> Option<String> {
        let is_address = |t: &str| t.contains("://") && !t.contains(char::is_whitespace);
        self.first_line()
            .filter(|t| t.chars().any(char::is_alphanumeric) && !is_address(t))
    }

    /// What a note with pictures and without a name is called: its first text, else `picture`, the words for one
    /// picture and for several. `None` without a picture.
    pub fn named_by_pictures(&self, picture: &[String; 2]) -> Option<String> {
        let is_picture = |l: &&Line| {
            l.kind() == LineKind::Text
                && matches!(blocks::drawn_line(l.text(), 0), Some(Block::Image { .. }))
        };
        let several = match self.0.lines().iter().filter(is_picture).count() {
            0 => return None,
            n => n > 1,
        };
        let words = Some(self.preview("")).filter(|t| !t.is_empty());
        Some(words.unwrap_or_else(|| picture[usize::from(several)].clone()))
    }

    /// What the list calls the note: with `first_line` its first line of plain text, else its `# ` heading, else
    /// the name of its file, `stem`.
    pub fn listed_as(&self, stem: &str, first_line: bool) -> String {
        first_line
            .then(|| self.first_line())
            .flatten()
            .or_else(|| self.title())
            .unwrap_or_else(|| stem.to_string())
    }

    /// The first line of text after the title, for the note list. `title` is the displayed title. The file name of a
    /// picture is no text.
    pub fn preview(&self, title: &str) -> String {
        let mut skipped_title = false;
        for l in self.0.lines() {
            if l.kind() == LineKind::Code || is_separator(l.text()) {
                continue;
            }
            let text = plain_line(l);
            let is_file = || {
                let drawn = blocks::drawn_line(l.text(), 0);
                blocks::is_image_name(&text) && matches!(drawn, Some(Block::Image { .. }))
            };
            if text.is_empty() || is_file() {
                continue;
            }
            if !skipped_title && text == title {
                skipped_title = true;
                continue;
            }
            return text;
        }
        String::new()
    }

    /// Checklist counts.
    pub fn checklist(&self) -> Checklist {
        let mut c = Checklist::default();
        for l in self.0.lines() {
            if let LineKind::Item(markdown_text::Item {
                check: Some(done), ..
            }) = l.kind()
            {
                c.total += 1;
                c.done += usize::from(done);
            }
        }
        c
    }

    /// `#tag` words in the text, without the `#`, in order of first appearance, outside code.
    pub fn inline_tags(&self) -> Vec<String> {
        fn collect(line: &str, pieces: &[Piece], tags: &mut Vec<String>) {
            for p in pieces {
                if let Some(Link::Tag(tag)) = p.link(line)
                    && !tags.contains(&tag)
                {
                    tags.push(tag);
                }
                collect(line, &p.inside, tags);
            }
        }
        let mut tags = Vec::new();
        for l in self.0.lines().iter().filter(|l| l.text().contains('#')) {
            for part in reading::stretches(l) {
                collect(l.text(), &reading::pieces(l.text(), part), &mut tags);
            }
        }
        tags
    }

    /// The lines of the text without their Markdown.
    pub fn plain_lines(&self) -> impl Iterator<Item = String> {
        self.0.lines().iter().map(plain_line)
    }

    /// The lines, without their Markdown, that have a word which the text as written does not: `foo\_bar` and
    /// `**bo**ld`. A search of the text as written misses those words.
    pub fn parted_words(&self) -> String {
        let mut out = String::new();
        for l in self.0.lines() {
            let line = l.text();
            if !may_part_words(line) {
                continue;
            }
            let plain = plain_line(l);
            if plain.split_whitespace().any(|w| !line.contains(w)) {
                out.push_str(&plain);
                out.push('\n');
            }
        }
        out
    }
}

/// Whether Markdown could hide something within a word of a line. Marks with a space at either side stand at the edge of
/// a word, so most lines are not read again. True for some lines where nothing is hidden.
fn may_part_words(line: &str) -> bool {
    if line.contains('\\') || line.contains("](") || line.contains("[[") {
        return true;
    }
    let is_mark = |b: &u8| b"*_~=`".contains(b);
    let mut before = b' ';
    let mut rest = line.as_bytes();
    while let Some(&first) = rest.first() {
        if !is_mark(&first) {
            before = first;
            rest = &rest[1..];
            continue;
        }
        let run = rest.iter().take_while(|b| is_mark(b)).count();
        let after = rest.get(run).copied().unwrap_or(b' ');
        // Of several kinds of marks in a row some can be words.
        let several = run > 2 || first != rest[run - 1];
        if several || (before != b' ' && after != b' ') {
            return true;
        }
        before = first;
        rest = &rest[run..];
    }
    false
}

/// Whether a line is a row of three or more signs that people part text with, such as `*****` and `- - -`.
fn is_separator(line: &str) -> bool {
    let mut signs = line.chars().filter(|c| !c.is_whitespace());
    signs.clone().nth(2).is_some() && signs.all(|c| "*_-=~+#".contains(c))
}

/// The first `# ` heading outside code, or `None`.
pub fn title(body: &str) -> Option<String> {
    Page::read(body).title()
}

/// Whether the line that names a new note is finished: another line follows it, empty or not. The line is the first,
/// when it is plain text, else the first `# ` heading.
pub fn title_is_finished(body: &str) -> bool {
    let page = Page::read(body);
    let lines = page.0.lines();
    let at = match page.first_words() {
        Some(_) => Some(0),
        None => lines
            .iter()
            .position(|l| l.kind() == LineKind::Heading(1) && !plain_line(l).is_empty()),
    };
    at.is_some_and(|at| at + 1 < lines.len())
}

/// The first line of text after the title, for the note list. `title_text` is the displayed title.
pub fn preview(body: &str, title_text: &str) -> String {
    Page::read(body).preview(title_text)
}

/// Checklist counts for the note.
pub fn checklist(body: &str) -> Checklist {
    Page::read(body).checklist()
}

/// `#tag` words in the text, without the `#`, in order of first appearance, outside code.
pub fn inline_tags(body: &str) -> Vec<String> {
    Page::read(body).inline_tags()
}

/// A line that is read alone, without its Markdown: markers, emphasis, link targets.
pub fn plain(line: &str) -> String {
    plain_line(&reading::read(line).lines()[0])
}

/// The same for a line of a text. Code stays as it is, and lines that are drawn and have no text are empty.
fn plain_line(l: &Line) -> String {
    let line = l.text();
    let text = match l.kind() {
        LineKind::Code => line.to_string(),
        LineKind::TableHead | LineKind::TableRow => {
            let mut out = String::new();
            let mut at = 0;
            for cell in reading::stretches(l) {
                out.push_str(&line[at..cell.start]);
                at = cell.end;
                out.push_str(&reading::plain(line, cell).replace("\\|", "|"));
            }
            out + &line[at..]
        }
        LineKind::Fence | LineKind::Rule | LineKind::TableRule => String::new(),
        LineKind::Text => match blocks::drawn_line(line, 0) {
            Some(Block::Image { alt: words, .. } | Block::Scrap { title: words, .. }) => words,
            _ => reading::plain(line, 0..line.len()),
        },
        LineKind::Quote => {
            let text = line[l.prefix()..].trim_start_matches(['>', ' ']);
            reading::plain(line, line.len() - text.len()..line.len())
        }
        _ => reading::plain(line, l.prefix()..line.len()),
    };
    text.trim().to_string()
}

fn put(out: &mut Vec<Span>, range: Range<usize>, kind: Option<SpanKind>) {
    if let Some(kind) = kind.filter(|_| !range.is_empty()) {
        out.push(Span { range, kind });
    }
}

/// Adds the styled stretches of a part of a line, in order. They do not overlap: what lies inside another look has its
/// own.
fn put_inline(out: &mut Vec<Span>, within: Range<usize>, pieces: &[Piece], kind: Option<SpanKind>) {
    let mut at = within.start;
    for p in pieces {
        let all = p.all();
        put(out, at..all.start, kind);
        at = all.end;
        let inner = match (p.kind, kind) {
            // Of these the marks look as the text does.
            (PieceKind::Code, _) => {
                put(out, all, Some(SpanKind::Code));
                continue;
            }
            (PieceKind::Web | PieceKind::Address | PieceKind::Note, _) => {
                put(out, all, Some(SpanKind::Link));
                continue;
            }
            (PieceKind::Tag, _) => Some(SpanKind::Tag),
            (PieceKind::Bold, Some(SpanKind::Italic | SpanKind::BoldItalic))
            | (PieceKind::Italic, Some(SpanKind::Bold | SpanKind::BoldItalic)) => {
                Some(SpanKind::BoldItalic)
            }
            (PieceKind::Bold, _) => Some(SpanKind::Bold),
            (PieceKind::Italic, _) => Some(SpanKind::Italic),
            (PieceKind::Struck | PieceKind::Highlight | PieceKind::Escape, _) => kind,
        };
        put(out, p.open.clone(), Some(SpanKind::Marker));
        put_inline(out, p.text.clone(), &p.inside, inner);
        put(out, p.close.clone(), Some(SpanKind::Marker));
    }
    put(out, at..within.end, kind);
}

/// The character of the code fence that is open before a line.
pub type Fence = Option<char>;

/// Styles one line of the body. `open` is the code fence that is open before the line; the second value is the same
/// after it.
pub fn spans(line: &str, open: Fence) -> (Vec<Span>, Fence) {
    let mut out = Vec::new();
    let read = reading::read(line);
    let l = &read.lines()[0];
    let fence = line
        .trim_start()
        .chars()
        .next()
        .filter(|_| l.kind() == LineKind::Fence);
    if open.is_some() || fence.is_some() {
        put(&mut out, 0..line.len(), Some(SpanKind::Fence));
        let after = match open {
            None => fence,
            Some(_) if open == fence => None,
            Some(_) => open,
        };
        return (out, after);
    }
    let text = l.prefix()..line.len();
    let (mark, look) = match l.kind() {
        LineKind::Heading(level) => (0..text.start, Some(SpanKind::Heading(level))),
        LineKind::Item(it) => {
            let indent = reading::item_of(l).map_or(0, |i| i.indent);
            let done = (it.check == Some(true)).then_some(SpanKind::Done);
            (indent..text.start, done)
        }
        LineKind::Quote => (0..text.start, Some(SpanKind::Quote)),
        LineKind::Rule => (0..0, Some(SpanKind::Marker)),
        _ => (0..0, None),
    };
    put(&mut out, mark, Some(SpanKind::Marker));
    if look.is_some() {
        put(&mut out, text, look);
    } else {
        let pieces = reading::pieces(line, text.clone());
        put_inline(&mut out, text, &pieces, None);
    }
    (out, None)
}

/// Where a list line continues after Enter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Continue {
    /// Start the next line with this text (indent, bullet, unchecked box).
    Prefix(String),
    /// The item is empty: remove the marker and end the list.
    End,
}

/// What Enter does at the end of `line`, if it is a list item.
pub fn continue_list(line: &str) -> Option<Continue> {
    let it = item(line)?;
    if line[it.text.min(line.len())..].trim().is_empty() {
        return Some(Continue::End);
    }
    let marker = &line[it.indent..it.bullet_end];
    let next = match marker.trim_end().strip_suffix(['.', ')']) {
        Some(num) if num.bytes().all(|b| b.is_ascii_digit()) => {
            let n: u64 = num.parse().unwrap_or(0) + 1;
            format!("{n}{}", &marker[num.len()..])
        }
        _ => marker.to_string(),
    };
    let boxed = if it.check.is_some() { "[ ] " } else { "" };
    Some(Continue::Prefix(format!(
        "{}{}{}",
        &line[..it.indent],
        next,
        boxed
    )))
}

/// The line as a checklist item and back: text becomes `- [ ] text`, a bullet gains a box, an item
/// with a box loses it.
pub fn toggle_checklist(line: &str) -> String {
    match item(line) {
        Some(it) if it.check.is_some() => {
            format!(
                "{}{}{}",
                &line[..it.indent],
                &line[it.indent..it.bullet_end],
                &line[it.text..]
            )
        }
        Some(it) => format!("{}[ ] {}", &line[..it.bullet_end], &line[it.bullet_end..]),
        None => {
            let indent = line.len() - line.trim_start().len();
            format!("{}- [ ] {}", &line[..indent], &line[indent..])
        }
    }
}

/// The line with its checkbox flipped, or `None` when it has no checkbox.
pub fn toggle_check(line: &str) -> Option<String> {
    let it = item(line)?;
    let done = it.check?;
    let at = it.bullet_end + 1;
    let mark = if done { " " } else { "x" };
    Some(format!("{}{}{}", &line[..at], mark, &line[at + 1..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checklist_toggling() {
        assert_eq!(toggle_checklist("text"), "- [ ] text");
        assert_eq!(toggle_checklist("  text"), "  - [ ] text");
        assert_eq!(toggle_checklist("- bullet"), "- [ ] bullet");
        assert_eq!(toggle_checklist("- [x] boxed"), "- boxed");
        assert_eq!(toggle_checklist("1. [ ] n"), "1. n");
        assert_eq!(toggle_check("- [ ] a"), Some("- [x] a".into()));
        assert_eq!(toggle_check("  - [X] a"), Some("  - [ ] a".into()));
        assert_eq!(toggle_check("- a"), None);
    }
}
