//! A note body as blocks for the rich view: headings, list items, tables, code, quotes and paragraphs, each with
//! the line it starts on so the view can edit the source or flip a checkbox there. One line is one paragraph or list
//! item, as the files are written.

use std::ops::Range;

use markdown_text::{Line, LineKind, PieceKind};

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
    /// A line that is only an image: `![[name.png]]`, `![[name.png|300]]` or `![alt](path/name.png)`.
    Image {
        line: usize,
        /// The file name or path as written.
        target: String,
        alt: String,
        /// Display width in pixels, when the link gives one.
        width: Option<u32>,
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
            | Block::Image { line, .. } => *line,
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

fn image_line(line: &str, line_no: usize) -> Option<Block> {
    let t = line.trim();
    if !t.starts_with("![") {
        return None;
    }
    let found = reading::pieces_and_pictures(t, 0..t.len());
    let [p] = found.as_slice() else {
        return None;
    };
    if p.all() != (1..t.len()) {
        return None;
    }
    let (target, alt, width) = if p.kind == PieceKind::Note {
        let inner = &t[p.open.start + 2..p.close.start];
        let (name, extra) = inner.split_once('|').unwrap_or((inner, ""));
        let width = extra.split('x').next().and_then(|w| w.trim().parse().ok());
        let alt = if width.is_some() || extra.is_empty() {
            name
        } else {
            extra
        };
        (name.trim().to_string(), alt.trim().to_string(), width)
    } else {
        let path = reading::picture_path(t, p)?;
        (path, reading::plain(t, p.text.clone()), None)
    };
    is_image_name(&target).then_some(Block::Image {
        line: line_no,
        target,
        alt,
        width,
    })
}

/// A line of text that is drawn as something else: a picture.
pub fn drawn_line(text: &str, line: usize) -> Option<Block> {
    image_line(text, line)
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
