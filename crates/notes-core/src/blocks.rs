//! A note body as blocks for the rich view: headings, list items, tables, code, quotes and paragraphs, each with
//! the line it starts on so the view can edit the source or flip a checkbox there. One line is one paragraph or list
//! item, as the files are written.

use std::ops::Range;

use markdown_text::{Line, LineKind, Piece, PieceKind};

use crate::reading;
pub use crate::reading::inline;

pub use markdown_text::Align;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Heading {
        line: usize,
        level: u8,
        text: String,
    },
    Item {
        line: usize,
        /// How many items it stands under.
        depth: usize,
        /// The number for an ordered item (`3.`), `None` for a bullet.
        number: Option<String>,
        /// `Some(checked)` for a checklist item.
        check: Option<bool>,
        text: String,
    },
    Table {
        line: usize,
        header: Vec<String>,
        align: Vec<Align>,
        rows: Vec<Vec<String>>,
    },
    Code {
        line: usize,
        text: String,
    },
    Quote {
        line: usize,
        text: String,
    },
    Rule {
        line: usize,
    },
    Paragraph {
        line: usize,
        text: String,
    },
    /// A line that is only an image: `![[name.png]]`, `![[name.png|300]]`, `![alt](path/name.png)` or
    /// `![alt|300](path/name.png)`.
    Image {
        line: usize,
        /// The file name or path as written.
        target: String,
        alt: String,
        /// Display width in pixels, when the link gives one.
        width: Option<u32>,
    },
    /// A line that is only a link to another app's thing: `[Buy milk](scrap://org.example.Todo/milk)`.
    Scrap {
        line: usize,
        /// The `scrap://` address as written. Whether it is a valid one is for the reader to say.
        url: String,
        /// The link text, without its Markdown escapes.
        title: String,
    },
}

impl Block {
    /// The line the block starts on, counted from 0.
    pub fn line(&self) -> usize {
        match self {
            Block::Heading { line, .. }
            | Block::Item { line, .. }
            | Block::Table { line, .. }
            | Block::Code { line, .. }
            | Block::Quote { line, .. }
            | Block::Rule { line }
            | Block::Paragraph { line, .. }
            | Block::Image { line, .. }
            | Block::Scrap { line, .. } => *line,
        }
    }
}

/// The cells of a table row, still with their Markdown. A `\|` in one is a `|`.
fn cells(line: &Line) -> Vec<String> {
    let text = |c: Range<usize>| line.text()[c].replace("\\|", "|");
    markdown_text::cells(line.text())
        .into_iter()
        .map(text)
        .collect()
}

const IMAGE_EXTS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];

/// Whether a file name or path ends in an image type the view can draw.
pub fn is_image_name(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, e)| IMAGE_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

/// The words of a picture without the size at their end, and the width in it: `Kitchen|300` or `Kitchen|300x200`.
fn split_width(words: &str) -> (&str, Option<u32>) {
    let number = |s: &str| s.trim().parse().ok().filter(|n| *n > 0);
    let Some((before, size)) = words.rsplit_once('|') else {
        return (words, None);
    };
    let (width, height) = size.split_once('x').unwrap_or((size, "1"));
    match (number(width), number(height)) {
        (Some(width), Some(_)) => (before, Some(width)),
        _ => (words, None),
    }
}

/// The picture that a line consists of, without the room around it.
fn only_picture(t: &str) -> Option<Piece> {
    if !t.starts_with("![") {
        return None;
    }
    let mut found = reading::pieces_and_pictures(t, 0..t.len());
    let p = found.pop()?;
    (found.is_empty() && p.all() == (1..t.len())).then_some(p)
}

/// The line of a picture with another width written into it, or with none. Everything else in it stays.
pub fn with_width(line: &str, width: Option<u32>) -> Option<String> {
    image_line(line, 0)?;
    let t = line.trim();
    let p = only_picture(t)?;
    let words = if p.kind == PieceKind::Note {
        p.open.start + 2..p.close.start
    } else {
        p.text.clone()
    };
    let (kept, _) = split_width(&t[words.clone()]);
    let size = width.map_or_else(String::new, |w| format!("|{w}"));
    let from = line.len() - line.trim_start().len();
    let (before, after) = (&line[..from + words.start], &line[from + words.end..]);
    Some(format!("{before}{kept}{size}{after}"))
}

fn image_line(line: &str, line_no: usize) -> Option<Block> {
    let t = line.trim();
    let p = &only_picture(t)?;
    let (target, alt, width) = if p.kind == PieceKind::Note {
        let inner = &t[p.open.start + 2..p.close.start];
        let (inner, width) = split_width(inner);
        let (name, words) = inner.split_once('|').unwrap_or((inner, ""));
        let alt = if words.is_empty() { name } else { words };
        (name.trim().to_string(), alt.trim().to_string(), width)
    } else {
        let path = reading::picture_path(t, p)?;
        let (words, width) = split_width(&t[p.text.clone()]);
        let words = p.text.start..p.text.start + words.len();
        (path, reading::plain(t, words), width)
    };
    is_image_name(&target).then_some(Block::Image {
        line: line_no,
        target,
        alt,
        width,
    })
}

/// The longest title written into a link line, in characters.
const TITLE_MAX: usize = 300;

/// The line that stands for a thing in a note: a Markdown link whose text is the title and nothing else. `url` is
/// a `scrap://` address, percent-encoded so that it holds no spaces or parentheses.
pub fn scrap_line(title: &str, url: &str) -> String {
    let title: String = title
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(TITLE_MAX)
        .collect();
    let mut out = String::from("[");
    for c in title.trim().chars() {
        // Everything that Markdown, or Obsidian, would read as something other than itself.
        if r"\`*_[]()<>#~|&$%=^".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out.push_str("](");
    out.push_str(url);
    out.push(')');
    out
}

/// The title and address of a line that is only a thing link.
pub fn scrap_link(line: &str) -> Option<(String, &str)> {
    let rest = line.trim().strip_prefix('[')?;
    let mut title = String::new();
    let mut chars = rest.char_indices().peekable();
    let close = loop {
        let (i, c) = chars.next()?;
        match c {
            '\\' => match chars.peek() {
                Some(&(_, next)) if next.is_ascii_punctuation() => {
                    title.push(next);
                    chars.next();
                }
                _ => title.push(c),
            },
            ']' => break i,
            c => title.push(c),
        }
    };
    let url = rest[close + 1..].strip_prefix('(')?.strip_suffix(')')?;
    let scheme = url.get(..8)?;
    let plain = !url.contains(|c: char| c.is_whitespace() || c == '(' || c == ')');
    (scheme.eq_ignore_ascii_case("scrap://") && plain).then_some((title, url))
}

/// A line of text that is drawn as something else: a picture, or a thing of another app.
pub fn drawn_line(text: &str, line: usize) -> Option<Block> {
    image_line(text, line).or_else(|| {
        let (title, url) = scrap_link(text)?;
        let url = url.to_string();
        Some(Block::Scrap { line, url, title })
    })
}

/// Whether a line of a note body is code, or a fence around it.
pub fn is_code(body: &str, line: usize) -> bool {
    let document = reading::read(body);
    let kind = document.lines().get(line).map(Line::kind);
    matches!(kind, Some(LineKind::Code | LineKind::Fence))
}

/// Splits a note body into blocks. Blank lines separate blocks and produce none.
pub fn blocks(body: &str) -> Vec<Block> {
    let document = reading::read(body);
    let lines = document.lines();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = i;
        let l = &lines[line];
        let all = &lines[l.block()];
        i = l.block().end;
        let text = l.text()[l.prefix()..].trim().to_string();
        out.push(match l.kind() {
            LineKind::Fence | LineKind::Code => {
                let inside = all.iter().filter(|l| l.kind() == LineKind::Code);
                let mut text: Vec<&str> = inside.map(Line::text).collect();
                // The end of the body behind a line ending is no line of the code.
                let open = all.last().is_some_and(|l| l.kind() == LineKind::Code);
                if open && i == lines.len() && text.last() == Some(&"") {
                    text.pop();
                }
                Block::Code {
                    line,
                    text: text.join("\n"),
                }
            }
            LineKind::TableHead | LineKind::TableRule | LineKind::TableRow => {
                let header = cells(l);
                let rows = all.iter().skip(2).map(|l| {
                    let mut row = cells(l);
                    row.resize(header.len(), String::new());
                    row
                });
                Block::Table {
                    line,
                    rows: rows.collect(),
                    align: markdown_text::alignments(all[1].text()).unwrap_or_default(),
                    header,
                }
            }
            LineKind::Heading(level) => Block::Heading { line, level, text },
            LineKind::Rule => Block::Rule { line },
            LineKind::Item(item) => Block::Item {
                line,
                depth: item.depth,
                number: item.number.map(|n| format!("{n}.")),
                check: item.check,
                text,
            },
            LineKind::Quote => Block::Quote { line, text },
            LineKind::Text | LineKind::Embed { .. } => {
                if text.is_empty() {
                    continue;
                }
                drawn_line(&text, line).unwrap_or(Block::Paragraph { line, text })
            }
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_width_of_a_picture_is_written_and_read_and_all_else_in_its_line_stays() {
        for (line, sized, plain) in [
            ("![[a b.png]]", "![[a b.png|420]]", "![[a b.png]]"),
            ("  ![[a.png|300]] ", "  ![[a.png|420]] ", "  ![[a.png]] "),
            (
                "![[a.png|My *cat*|300x200]]",
                "![[a.png|My *cat*|420]]",
                "![[a.png|My *cat*]]",
            ),
            ("![[a.png|v2]]", "![[a.png|v2|420]]", "![[a.png|v2]]"),
            (
                "![](x/a%20b.png)",
                "![|420](x/a%20b.png)",
                "![](x/a%20b.png)",
            ),
            (
                "![cat|30](a.png \"t\")",
                "![cat|420](a.png \"t\")",
                "![cat](a.png \"t\")",
            ),
        ] {
            assert_eq!(with_width(line, Some(420)).as_deref(), Some(sized));
            assert_eq!(with_width(line, None).as_deref(), Some(plain));
            let read = |line: &str| match drawn_line(line, 0) {
                Some(Block::Image {
                    target, alt, width, ..
                }) => (target, alt, width),
                other => panic!("{line}: {other:?}"),
            };
            let (now, old) = (read(sized), read(plain));
            assert_eq!((now.0, now.1, now.2), (old.0, old.1, Some(420)), "{line}");
        }
        assert_eq!(with_width("see ![[a.png]]", Some(420)), None);
    }
}
