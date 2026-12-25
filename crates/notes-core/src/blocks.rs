//! A note body as blocks for the rich view: headings, list items, tables, code, quotes and paragraphs, each with
//! the line it starts on so the view can edit the source or flip a checkbox there. One line is one paragraph or list
//! item, as the files are written.

use crate::markdown::{self, SpanKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Heading {
        line: usize,
        level: u8,
        text: String,
    },
    Item {
        line: usize,
        /// Nesting depth: two spaces or one tab per level.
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

fn cells(line: &str) -> Vec<String> {
    let t = line.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t
        .strip_suffix('|')
        .filter(|_| !t.ends_with("\\|"))
        .unwrap_or(t);
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                cur.push('|');
                chars.next();
            }
            '|' => out.push(std::mem::take(&mut cur).trim().to_string()),
            c => cur.push(c),
        }
    }
    out.push(cur.trim().to_string());
    out
}

/// The alignments of a table's delimiter row (`| --- | ---: |`), or `None` if the line is not one.
fn delimiter(line: &str) -> Option<Vec<Align>> {
    if !line.contains('-') {
        return None;
    }
    cells(line)
        .iter()
        .map(|c| {
            let core = c.trim_matches(':');
            if core.is_empty() || !core.bytes().all(|b| b == b'-') {
                return None;
            }
            Some(match (c.starts_with(':'), c.ends_with(':')) {
                (true, true) => Align::Center,
                (false, true) => Align::Right,
                _ => Align::Left,
            })
        })
        .collect()
}

fn list_item(line: &str, line_no: usize) -> Option<Block> {
    let indent_bytes = line.len() - line.trim_start_matches([' ', '\t']).len();
    let depth = line[..indent_bytes]
        .chars()
        .map(|c| if c == '\t' { 2 } else { 1 })
        .sum::<usize>()
        / 2;
    let rest = &line[indent_bytes..];
    let (number, after) = if let Some(r) = rest.strip_prefix(['-', '*', '+']) {
        (None, r.strip_prefix(' ')?)
    } else {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let tail = &rest[digits..];
        if digits == 0 || digits > 9 || !(tail.starts_with(". ") || tail.starts_with(") ")) {
            return None;
        }
        (Some(format!("{}.", &rest[..digits])), &tail[2..])
    };
    let (check, text) = match after.get(..3) {
        Some("[ ]") if after.len() == 3 || after[3..].starts_with(' ') => {
            (Some(false), &after[3..])
        }
        Some("[x]" | "[X]") if after.len() == 3 || after[3..].starts_with(' ') => {
            (Some(true), &after[3..])
        }
        _ => (None, after),
    };
    Some(Block::Item {
        line: line_no,
        depth,
        number,
        check,
        text: text.trim().to_string(),
    })
}

const IMAGE_EXTS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];

/// Whether a file name or path ends in an image type the view can draw.
pub fn is_image_name(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, e)| IMAGE_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

fn image_line(line: &str, line_no: usize) -> Option<Block> {
    let t = line.trim();
    let (target, alt, width) =
        if let Some(inner) = t.strip_prefix("![[").and_then(|r| r.strip_suffix("]]")) {
            if inner.contains("]]") {
                return None;
            }
            let (name, extra) = inner.split_once('|').unwrap_or((inner, ""));
            let width = extra.split('x').next().and_then(|w| w.trim().parse().ok());
            let alt = if width.is_some() || extra.is_empty() {
                name
            } else {
                extra
            };
            (name.trim().to_string(), alt.trim().to_string(), width)
        } else {
            let r = t.strip_prefix("![")?;
            let (alt, rest) = r.split_once("](")?;
            let path = rest.strip_suffix(')')?;
            if path.contains(')') || path.contains("://") {
                return None;
            }
            let path = path.trim().trim_matches(['<', '>']).replace("%20", " ");
            (path, alt.to_string(), None)
        };
    is_image_name(&target).then_some(Block::Image {
        line: line_no,
        target,
        alt,
        width,
    })
}

/// Splits a note body into blocks. Blank lines separate blocks and produce none.
pub fn blocks(body: &str) -> Vec<Block> {
    let lines: Vec<&str> = body.lines().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let fence = &trimmed[..3];
            let start = i;
            let mut text = Vec::new();
            i += 1;
            while i < lines.len() && !lines[i].trim_start().starts_with(fence) {
                text.push(lines[i]);
                i += 1;
            }
            i += 1;
            out.push(Block::Code {
                line: start,
                text: text.join("\n"),
            });
            continue;
        }
        if line.trim().is_empty() {
            i += 1;
            continue;
        }
        if line.contains('|')
            && let Some(align) = lines.get(i + 1).and_then(|l| delimiter(l))
            && align.len() == cells(line).len()
        {
            let header = cells(line);
            let start = i;
            i += 2;
            let mut rows = Vec::new();
            while i < lines.len() && lines[i].contains('|') && !lines[i].trim().is_empty() {
                let mut r = cells(lines[i]);
                r.resize(header.len(), String::new());
                rows.push(r);
                i += 1;
            }
            out.push(Block::Table {
                line: start,
                header,
                align,
                rows,
            });
            continue;
        }
        let hashes = line.bytes().take_while(|b| *b == b'#').count();
        if (1..=6).contains(&hashes) && (line.len() == hashes || line[hashes..].starts_with(' ')) {
            out.push(Block::Heading {
                line: i,
                level: hashes as u8,
                text: line[hashes..].trim().to_string(),
            });
        } else if matches!(line.trim(), "---" | "***" | "___") {
            out.push(Block::Rule { line: i });
        } else if let Some(b) = list_item(line, i) {
            out.push(b);
        } else if let Some(q) = line.strip_prefix('>') {
            out.push(Block::Quote {
                line: i,
                text: q.trim().to_string(),
            });
        } else if let Some(img) = image_line(line, i) {
            out.push(img);
        } else {
            out.push(Block::Paragraph {
                line: i,
                text: line.trim().to_string(),
            });
        }
        i += 1;
    }
    out
}

/// A piece of inline text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Inline {
    Text(String),
    Bold(String),
    Italic(String),
    Code(String),
    /// `[label](url)` or a bare address.
    Web {
        label: String,
        url: String,
    },
    /// `[[Target]]`, `[[Target|label]]`, `[[Target#Heading]]`; `target` is the note name only.
    Note {
        target: String,
        label: String,
    },
    Tag(String),
}

/// The note a `[[...]]` link names, without the `#heading` or `|label` parts, and the text to show.
pub fn wiki_parts(inner: &str) -> (String, String) {
    let (name, label) = match inner.split_once('|') {
        Some((n, l)) => (n, Some(l)),
        None => (inner, None),
    };
    let target = name.split_once('#').map_or(name, |(n, _)| n).trim();
    let shown = label.unwrap_or(name).trim();
    (target.to_string(), shown.to_string())
}

/// Splits text into plain and styled pieces.
pub fn inline(text: &str) -> Vec<Inline> {
    let mut out = Vec::new();
    let mut pos = 0;
    let plain = |out: &mut Vec<Inline>, s: &str| {
        if !s.is_empty() {
            out.push(Inline::Text(s.to_string()));
        }
    };
    for (range, kind) in markdown::inline_spans(text) {
        plain(&mut out, &text[pos..range.start]);
        pos = range.end;
        let s = &text[range.clone()];
        match kind {
            SpanKind::Marker => {}
            SpanKind::Bold => out.push(Inline::Bold(s.to_string())),
            SpanKind::Italic => out.push(Inline::Italic(s.to_string())),
            SpanKind::Code => out.push(Inline::Code(s.trim_matches('`').to_string())),
            SpanKind::Tag => out.push(Inline::Tag(s[1..].to_string())),
            SpanKind::Link => {
                if let Some(inner) = s.strip_prefix("[[").and_then(|r| r.strip_suffix("]]")) {
                    let (target, label) = wiki_parts(inner);
                    out.push(Inline::Note { target, label });
                } else if let Some((label, url)) = s
                    .strip_prefix('[')
                    .and_then(|r| r.strip_suffix(')'))
                    .and_then(|r| r.split_once("]("))
                {
                    out.push(Inline::Web {
                        label: label.to_string(),
                        url: url.to_string(),
                    });
                } else {
                    out.push(Inline::Web {
                        label: s.to_string(),
                        url: s.to_string(),
                    });
                }
            }
            _ => plain(&mut out, s),
        }
    }
    plain(&mut out, &text[pos..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(line: usize, level: u8, text: &str) -> Block {
        Block::Heading {
            line,
            level,
            text: text.into(),
        }
    }

    #[test]
    fn headings_lose_their_markers_and_keep_their_line() {
        let b = blocks("# One\n\n## Two ##x\ntext\n#nospace");
        assert_eq!(b[0], h(0, 1, "One"));
        assert_eq!(b[1], h(2, 2, "Two ##x"));
        assert_eq!(
            b[2],
            Block::Paragraph {
                line: 3,
                text: "text".into()
            }
        );
        assert_eq!(
            b[3],
            Block::Paragraph {
                line: 4,
                text: "#nospace".into()
            }
        );
    }

    #[test]
    fn checklist_items_carry_state_depth_and_line() {
        let b = blocks("- [x] Done\n  - [ ] Sub\n1. First\n- plain\n- [ ]");
        let item = |line, depth, number: Option<&str>, check, text: &str| Block::Item {
            line,
            depth,
            number: number.map(String::from),
            check,
            text: text.into(),
        };
        assert_eq!(b[0], item(0, 0, None, Some(true), "Done"));
        assert_eq!(b[1], item(1, 1, None, Some(false), "Sub"));
        assert_eq!(b[2], item(2, 0, Some("1."), None, "First"));
        assert_eq!(b[3], item(3, 0, None, None, "plain"));
        assert_eq!(b[4], item(4, 0, None, Some(false), ""));
    }

    #[test]
    fn a_table_needs_its_delimiter_row_and_reads_alignment() {
        let b = blocks(
            "| Item | Cost | Note |\n| --- | ---: | :-: |\n| A | 1 | x |\n| B | 2 |\n\nafter",
        );
        assert_eq!(
            b[0],
            Block::Table {
                line: 0,
                header: vec!["Item".into(), "Cost".into(), "Note".into()],
                align: vec![Align::Left, Align::Right, Align::Center],
                rows: vec![
                    vec!["A".into(), "1".into(), "x".into()],
                    vec!["B".into(), "2".into(), "".into()],
                ],
            }
        );
        assert_eq!(b.len(), 2);
        let none = blocks("a | b\nno delimiter | here");
        assert!(none.iter().all(|b| matches!(b, Block::Paragraph { .. })));
    }

    #[test]
    fn an_escaped_pipe_stays_inside_its_cell() {
        let b = blocks("| a |\n| - |\n| x \\| y |");
        let Block::Table { rows, .. } = &b[0] else {
            panic!("not a table")
        };
        assert_eq!(rows[0], vec!["x | y".to_string()]);
    }

    #[test]
    fn code_blocks_keep_their_text_and_hide_block_syntax() {
        let b = blocks("```rust\n# not a heading\n- [ ] nor this\n```\nafter");
        assert_eq!(
            b[0],
            Block::Code {
                line: 0,
                text: "# not a heading\n- [ ] nor this".into()
            }
        );
        assert_eq!(b[1].line(), 4);
    }

    #[test]
    fn quotes_and_rules() {
        let b = blocks("> said\n---");
        assert_eq!(
            b[0],
            Block::Quote {
                line: 0,
                text: "said".into()
            }
        );
        assert_eq!(b[1], Block::Rule { line: 1 });
    }

    #[test]
    fn inline_pieces() {
        let got =
            inline("See [[Paint colors|colors]] and [site](https://x.org), **bold** `c` #home now");
        assert_eq!(
            got,
            vec![
                Inline::Text("See ".into()),
                Inline::Note {
                    target: "Paint colors".into(),
                    label: "colors".into()
                },
                Inline::Text(" and ".into()),
                Inline::Web {
                    label: "site".into(),
                    url: "https://x.org".into()
                },
                Inline::Text(", ".into()),
                Inline::Bold("bold".into()),
                Inline::Text(" ".into()),
                Inline::Code("c".into()),
                Inline::Text(" ".into()),
                Inline::Tag("home".into()),
                Inline::Text(" now".into()),
            ]
        );
    }

    #[test]
    fn wiki_links_drop_heading_and_alias_from_the_target() {
        assert_eq!(
            wiki_parts("Plan#Budget"),
            ("Plan".into(), "Plan#Budget".into())
        );
        assert_eq!(
            wiki_parts("Plan#Budget|money"),
            ("Plan".into(), "money".into())
        );
        assert_eq!(wiki_parts(" Plan "), ("Plan".into(), "Plan".into()));
    }

    #[test]
    fn an_image_line_is_an_image_block_in_both_spellings() {
        let b = blocks(
            "![[Pasted image 1.png]]\n![[wide.JPG|300]]\n![a cat](pics/cat%20one.webp)\n![[Other note]]\n![x](https://e.org/a.png)\ntext ![[a.png]]",
        );
        assert_eq!(
            b[0],
            Block::Image {
                line: 0,
                target: "Pasted image 1.png".into(),
                alt: "Pasted image 1.png".into(),
                width: None
            }
        );
        assert_eq!(
            b[1],
            Block::Image {
                line: 1,
                target: "wide.JPG".into(),
                alt: "wide.JPG".into(),
                width: Some(300)
            }
        );
        assert_eq!(
            b[2],
            Block::Image {
                line: 2,
                target: "pics/cat one.webp".into(),
                alt: "a cat".into(),
                width: None
            }
        );
        assert!(matches!(b[3], Block::Paragraph { .. }));
        assert!(matches!(b[4], Block::Paragraph { .. }));
        assert!(matches!(b[5], Block::Paragraph { .. }));
    }
}
