//! One line as shaped text, and the way between its places and pixels. A very long line is shaped in chunks, so that a
//! letter typed in it costs one or two of them and not all.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::sync::atomic::{AtomicU32, Ordering};

use cosmic::iced::advanced::graphics::text::Paragraph;
use cosmic::iced::advanced::text::{
    Affinity, Alignment, Ellipsize, LineHeight, Paragraph as _, Shaping, Span, Text, Wrapping,
};
use cosmic::iced::font::{Style as FontStyle, Weight};
use cosmic::iced::{Font, Point, Rectangle, Size, alignment};
use unicode_segmentation::GraphemeCursor;

use markdown_text::{Item, Line, LineKind, Shown, Style, row_of};

use crate::look::{Look, size};

/// A visual row: its top, height and width, and the shown bytes it holds.
#[derive(Clone, Copy, Debug)]
struct Row {
    top: f32,
    height: f32,
    width: f32,
    start: usize,
    end: usize,
    /// The chunk it is in, and which of its rows it is.
    chunk: usize,
    nth: usize,
}

/// The shaped text of some of a line's rows. It may hold a row more, which is the first of the next chunk.
pub(crate) struct Chunk {
    pub paragraph: Paragraph,
    /// The shown bytes that count, and the top and height of their rows.
    bytes: Range<usize>,
    pub top: f32,
    pub height: f32,
}

/// A line longer than two of these is shaped in chunks of about this many bytes.
const CHUNK: usize = 2000;

type Styled = (Range<usize>, Style);

/// The chunks of long lines that were shaped lately, by what they hold.
#[derive(Default)]
pub(crate) struct Chunks {
    known: HashMap<u64, Known>,
    /// How many long lines have been shaped.
    turn: u64,
}

struct Known {
    text: String,
    spans: Vec<Styled>,
    kind: LineKind,
    paragraph: Paragraph,
    used: u64,
}

impl Chunks {
    /// Forgets all, for another width or look.
    pub fn clear(&mut self) {
        self.known.clear();
    }

    /// Ends the shaping of a line. A line is shaped as it is and as it is closed, so the last few turns stay.
    fn end_turn(&mut self) {
        self.turn += 1;
        let turn = self.turn;
        self.known.retain(|_, k| k.used + 4 > turn);
    }

    fn paragraph(
        &mut self,
        text: &str,
        spans: Vec<Styled>,
        kind: LineKind,
        shape: &dyn Fn(&str, &[Styled]) -> Paragraph,
    ) -> Paragraph {
        let mut key = DefaultHasher::new();
        text.hash(&mut key);
        let key = key.finish();
        if let Some(k) = self.known.get_mut(&key)
            && k.text == text
            && k.spans == spans
            && k.kind == kind
        {
            k.used = self.turn;
            return k.paragraph.clone();
        }
        let paragraph = shape(text, &spans);
        let known = Known {
            text: text.to_string(),
            spans,
            kind,
            paragraph: paragraph.clone(),
            used: self.turn,
        };
        self.known.insert(key, known);
        paragraph
    }
}

/// A height that no paragraph reaches, another one at each call.
///
/// The software renderer paints a place again only where the paragraph there is not equal to the one of the last frame,
/// and iced calls two paragraphs equal when font, size and bounds are: it does not look at the text. While a paragraph
/// is kept here after its line has changed, only its bounds can tell it from the new one.
fn height_of_its_own() -> f32 {
    static MADE: AtomicU32 = AtomicU32::new(0);
    let (least, most) = (1e9_f32.to_bits(), f32::MAX.to_bits());
    f32::from_bits(least + MADE.fetch_add(1, Ordering::Relaxed) % (most - least))
}

/// Whether a text may have a part that runs from right to left. Where its rows end depends on all of it then.
fn may_run_left(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(c, '\u{590}'..='\u{8ff}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}'
            | '\u{10800}'..='\u{10fff}' | '\u{1e800}'..='\u{1efff}')
    })
}

/// Where to cut a chunk of about `most` bytes from a text: after a space, or between two characters where a word is that
/// long. A part of a joined emoji, or a word without the space after it, may break into rows elsewhere than the whole.
fn end_of_chunk(text: &str, from: usize, most: usize) -> usize {
    let end = text.floor_char_boundary(from + most);
    let part = &text[from..end];
    let space = part.rfind(' ').map(|i| i + 1).filter(|i| *i > most / 2);
    let whole = || {
        let mut last = GraphemeCursor::new(end - from, text.len() - from, true);
        let rest = &text[from..];
        match last.is_boundary(rest, 0) {
            Ok(true) => None,
            _ => last.prev_boundary(rest, 0).ok().flatten(),
        }
    };
    let length = space.or_else(whole).filter(|n| *n > 0);
    from + length.unwrap_or(part.len())
}

/// The spans within a range, counted from its start.
fn spans_in(spans: &[Styled], r: &Range<usize>) -> Vec<Styled> {
    let first = spans.partition_point(|(s, _)| s.end <= r.start);
    let within = spans[first..].iter().take_while(|(s, _)| s.start < r.end);
    within
        .map(|(s, style)| {
            let (a, b) = (s.start.max(r.start), s.end.min(r.end));
            (a - r.start..b - r.start, *style)
        })
        .collect()
}

pub(crate) struct Shaped {
    pub chunks: Vec<Chunk>,
    pub shown: Shown,
    pub kind: LineKind,
    rows: Vec<Row>,
    /// Where the text starts from the left.
    pub inset: f32,
    /// Where the bullet, number or box is, for a line that has one.
    pub lead: f32,
    pub right_to_left: bool,
}

/// cosmic-text ends a paragraph at these characters; a line here is always one paragraph. Each stands in for one of the
/// same length in bytes, so places in the text stay as they are.
fn one_paragraph(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\u{b}' | '\u{c}' | '\r' | '\u{1c}'..='\u{1e}' => ' ',
            '\u{85}' => '\u{a0}',
            '\u{2028}' | '\u{2029}' => '\u{2002}',
            c => c,
        })
        .collect()
}

pub(crate) fn font_of(style: Style, look: &Look) -> Font {
    let base = if style.code { look.mono } else { look.font };
    Font {
        weight: if style.bold {
            Weight::Bold
        } else {
            base.weight
        },
        style: if style.italic {
            FontStyle::Italic
        } else {
            base.style
        },
        ..base
    }
}

/// The color of a style, where it is not that of the text.
pub(crate) fn color_of(style: Style, look: &Look) -> Option<cosmic::iced::Color> {
    if style.mark || style.done {
        Some(look.dim)
    } else if style.link || style.tag {
        Some(look.accent)
    } else if style.quote {
        Some(look.dim)
    } else {
        None
    }
}

/// Room before the text of a list item. A number of three digits or more needs more than a bullet.
fn item_inset(item: Item, look: &Look) -> f32 {
    let digits = item.number.map_or(0, |n| n.max(1).ilog10() + 1);
    let more = digits.saturating_sub(2) as f32 * 9.0;
    (item.depth as f32 + 1.0) * look.indent + more
}

impl Shaped {
    /// `kind` is what the line looks like. A plain line that looks like a heading is bold as one.
    pub fn new(
        line: &Line,
        kind: LineKind,
        shown: Shown,
        width: f32,
        look: &Look,
        known: &mut Chunks,
    ) -> Self {
        Self::in_chunks((line, kind), shown, width, look, known, CHUNK)
    }

    fn in_chunks(
        (line, kind): (&Line, LineKind),
        shown: Shown,
        width: f32,
        look: &Look,
        known: &mut Chunks,
        mut most: usize,
    ) -> Self {
        let (text_size, row_height) = size(kind);
        let room = match kind {
            LineKind::Item(item) if shown.lead => item_inset(item, look),
            LineKind::Code | LineKind::Fence => look.code_pad,
            LineKind::Quote => look.bar + look.code_pad,
            _ => 0.0,
        };
        let text = one_paragraph(&shown.text);
        let title = kind != line.kind();
        let bold = |(r, style): &Styled| {
            let bold = style.bold || title;
            (r.clone(), Style { bold, ..*style })
        };
        let styles: Vec<Styled> = shown.spans.iter().map(bold).collect();
        let right = if matches!(kind, LineKind::Code | LineKind::Fence) {
            look.code_pad
        } else {
            0.0
        };
        let row_width = (width - room - right).max(40.0);
        let shape = |text: &str, spans: &[Styled]| {
            let spans: Vec<Span<'_, (), Font>> = spans
                .iter()
                .map(|(r, style)| {
                    Span::new(&text[r.clone()])
                        .font(font_of(*style, look))
                        .color_maybe(color_of(*style, look))
                })
                .collect();
            Paragraph::with_spans(Text {
                content: &spans[..],
                bounds: Size::new(row_width, height_of_its_own()),
                size: text_size.into(),
                line_height: LineHeight::Absolute(row_height.into()),
                font: look.font,
                align_x: Alignment::Default,
                align_y: alignment::Vertical::Top,
                shaping: Shaping::Advanced,
                wrapping: Wrapping::WordOrGlyph,
                ellipsize: Ellipsize::None,
            })
        };
        let long = text.len() / 2 > most && !may_run_left(&text);
        let (mut chunks, mut rows) = (Vec::new(), Vec::new());
        let (mut from, mut top) = (0, 0.0);
        loop {
            let to = if long && (text.len() - from) / 2 > most {
                end_of_chunk(&text, from, most)
            } else {
                text.len()
            };
            let bytes = from..to;
            let paragraph = if long {
                let spans = spans_in(&styles, &bytes);
                known.paragraph(&text[bytes], spans, kind, &shape)
            } else {
                shape(&text, &styles)
            };
            let before = rows.len();
            let runs = paragraph.buffer().layout_runs().enumerate();
            rows.extend(runs.map(|(nth, r)| Row {
                top: top + r.line_top,
                height: r.line_height,
                width: r.line_w,
                start: from + r.glyphs.iter().map(|g| g.start).min().unwrap_or(0),
                end: from + r.glyphs.iter().map(|g| g.end).max().unwrap_or(0),
                chunk: chunks.len(),
                nth,
            }));
            let mut next = to;
            if to < text.len() {
                // The last row is not complete. The next chunk starts with it, or with the last one before it that
                // starts with a word.
                let made = &rows[before..];
                let word = |r: &Row| text[..r.start].ends_with(' ');
                let Some(last) = made.len().checked_sub(1).filter(|n| *n > 0) else {
                    rows.truncate(before);
                    most *= 2;
                    continue;
                };
                let keep = (1..=last).rev().find(|i| word(&made[*i])).unwrap_or(last);
                next = made[keep].start;
                rows.truncate(before + keep);
            }
            let height = rows[before..].iter().map(|r| r.height).sum();
            chunks.push(Chunk {
                paragraph,
                bytes: from..next,
                top,
                height,
            });
            top += height;
            from = next;
            if to == text.len() {
                break;
            }
        }
        if long {
            known.end_turn();
        }
        if rows.is_empty() {
            rows.push(Row {
                top: 0.0,
                height: row_height,
                width: 0.0,
                start: 0,
                end: 0,
                chunk: 0,
                nth: 0,
            });
        }
        let first = &chunks[0].paragraph;
        let right_to_left = first.is_rtl(0) == Some(true);
        // iced shrinks a paragraph that runs from right to left to its longest row.
        let inset = if right_to_left {
            (row_width - first.min_bounds().width).max(0.0)
        } else {
            room
        };
        let lead = match kind {
            LineKind::Item(_) if right_to_left => width - room,
            LineKind::Item(item) => item.depth as f32 * look.indent,
            LineKind::Quote if right_to_left => width - look.bar,
            _ => 0.0,
        };
        Shaped {
            chunks,
            shown,
            kind,
            rows,
            inset,
            lead,
            right_to_left,
        }
    }

    pub fn height(&self) -> f32 {
        self.rows.iter().map(|r| r.height).sum()
    }

    /// The width of its longest row.
    pub fn text_width(&self) -> f32 {
        self.rows.iter().map(|r| r.width).fold(0.0, f32::max)
    }

    pub fn row_bytes(&self) -> Vec<Range<usize>> {
        self.rows.iter().map(|r| r.start..r.end).collect()
    }

    /// The left edge of a shown byte in a row.
    pub fn x(&self, row: usize, at: usize) -> f32 {
        let r = &self.rows[row];
        let chunk = &self.chunks[r.chunk];
        let run = chunk.paragraph.buffer().layout_runs().nth(r.nth);
        let at = at.saturating_sub(chunk.bytes.start);
        let x = run.and_then(|r| r.cursor_position(&cosmic_text::Cursor::new(0, at)));
        self.inset + x.unwrap_or(r.width)
    }

    /// The caret's place in the line for a shown byte.
    pub fn caret(&self, at: usize, before: bool) -> Rectangle {
        let i = row_of(&self.row_bytes(), at, before);
        let r = self.rows[i];
        Rectangle::new(Point::new(self.x(i, at), r.top), Size::new(1.0, r.height))
    }

    /// The shown byte nearest to `x` in a row, and whether it belongs to what is before it.
    pub fn hit(&self, row: usize, x: f32) -> (usize, bool) {
        let r = self.rows[row.min(self.rows.len() - 1)];
        let x = (x - self.inset).max(0.0);
        let chunk = &self.chunks[r.chunk];
        let y = r.top - chunk.top + r.height / 2.0;
        match chunk.paragraph.buffer().hit(x, y) {
            Some(c) => (
                chunk.bytes.start + c.index,
                c.affinity == cosmic_text::Affinity::Before,
            ),
            None => (0, false),
        }
    }

    pub fn row_at(&self, y: f32) -> usize {
        self.rows.iter().rposition(|r| r.top <= y).unwrap_or(0)
    }

    /// Whether a point is on the text itself and not beside it.
    pub fn covers(&self, x: f32, y: f32) -> bool {
        let r = &self.rows[self.row_at(y)];
        let near = self.behind(r.start..r.end).into_iter();
        near.filter(|b| b.y == r.top)
            .any(|b| (b.x..=b.x + b.width).contains(&x))
    }

    /// Rectangles behind a range of shown bytes.
    pub fn behind(&self, r: Range<usize>) -> Vec<Rectangle> {
        let touched = self.chunks.iter().filter(|c| {
            let one = self.chunks.len() == 1;
            one || (c.bytes.start < r.end && r.start < c.bytes.end)
        });
        touched
            .flat_map(|c| {
                let at = |i: usize| i.clamp(c.bytes.start, c.bytes.end) - c.bytes.start;
                let (from, to) = (at(r.start), at(r.end));
                let all = c
                    .paragraph
                    .highlight(0, (from, Affinity::After), (to, Affinity::Before));
                all.into_iter().map(|b| Rectangle {
                    x: b.x + self.inset,
                    y: b.y + c.top,
                    ..b
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use markdown_text::Document;

    fn shaped(text: &str, width: f32, known: &mut Chunks, most: usize) -> Shaped {
        let mut d = Document::new(text);
        d.set_active(false);
        let look = Look::now();
        let line = (&d.lines()[0], d.lines()[0].kind());
        Shaped::in_chunks(line, d.shown(0), width, &look, known, most)
    }

    #[test]
    fn a_line_in_chunks_is_laid_out_as_in_one() {
        let words =
            "Some **bold** words, a [link](https://x.org) and `code` 日本語 for a row or two; ";
        let one_word = "x".repeat(3000);
        for (text, width) in [
            (words.repeat(40), 300.0),
            (words.repeat(40), 5000.0),
            (format!("> {}", words.repeat(40)), 210.0),
            (
                format!("{}{one_word} {}", words.repeat(9), words.repeat(9)),
                300.0,
            ),
        ] {
            let known = &mut Chunks::default();
            let whole = shaped(&text, width, known, usize::MAX);
            let parts = shaped(&text, width, known, 300);
            assert_eq!((whole.chunks.len(), parts.chunks.len() > 1), (1, true));
            let rows = |s: &Shaped| -> Vec<_> {
                let row = |r: &Row| (r.start, r.end, r.top, r.width.round());
                s.rows.iter().map(row).collect()
            };
            assert_eq!(rows(&whole), rows(&parts));
            let near = |a: f32, b: f32| (a - b).abs() < 0.3;
            for at in (0..whole.shown.text.len()).step_by(37) {
                if !whole.shown.text.is_char_boundary(at) {
                    continue;
                }
                let (a, b) = (whole.caret(at, false), parts.caret(at, false));
                assert!(near(a.x, b.x) && a.y == b.y, "{at}: {a:?} {b:?}");
                let row = whole.row_at(a.y);
                assert_eq!(whole.hit(row, a.x + 1.0), parts.hit(row, a.x + 1.0));
            }
            let (a, b) = (whole.behind(100..2900), parts.behind(100..2900));
            assert_eq!(a.len(), b.len());
            for (a, b) in a.iter().zip(&b) {
                assert!(near(a.x, b.x) && a.y == b.y && near(a.width, b.width));
            }
        }
    }

    #[test]
    fn a_letter_in_a_long_line_shapes_only_what_is_near_it() {
        let known = &mut Chunks::default();
        let text = "Some **bold** words. ".repeat(2000);
        shaped(&text, 300.0, known, CHUNK);
        let before: Vec<u64> = known.known.keys().copied().collect();
        // One letter less in the first row moves no word to another.
        shaped(&text.replacen("words.", "words", 1), 300.0, known, CHUNK);
        let new = known.known.keys().filter(|k| !before.contains(k)).count();
        assert_eq!((new, before.len() > 3), (1, true));
    }

    #[test]
    fn chunks_end_where_the_rows_stay_as_they_are() {
        assert_eq!(end_of_chunk("one two three", 0, 9), 8);
        assert_eq!(end_of_chunk("one two three", 4, 6), 8);
        // No space in the later half: the whole of what is there, but never a part of a character.
        assert_eq!(end_of_chunk("a twothree four", 0, 8), 8);
        let family = "👨\u{200d}👩\u{200d}👧";
        assert_eq!(end_of_chunk(&format!("abcdefg{family}{family}"), 0, 30), 25);
        let parts = [
            "word ",
            "👨\u{200d}👩\u{200d}👧",
            "🇩🇪🇫🇷",
            "e\u{301}",
            "日本語",
            "**bold** ",
            "longer-one ",
        ];
        for few in 1..=parts.len() {
            let text: String = (0..700).map(|i| parts[i * i % 11 % few]).collect();
            for width in [120.0, 210.0, 300.0] {
                let known = &mut Chunks::default();
                let whole = shaped(&text, width, known, usize::MAX);
                let some = shaped(&text, width, known, 300);
                assert_eq!(whole.row_bytes(), some.row_bytes(), "{few} at {width}");
            }
        }
    }

    #[test]
    fn text_from_right_to_left_stays_whole() {
        let text = "שלום עולם ".repeat(900);
        let s = shaped(&text, 300.0, &mut Chunks::default(), CHUNK);
        assert_eq!((s.chunks.len(), s.right_to_left), (1, true));
    }
}
