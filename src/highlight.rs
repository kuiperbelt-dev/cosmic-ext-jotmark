//! Styles the editor's lines as Markdown with the theme's colors and fonts.

use std::ops::Range;

use cosmic::Theme;
use cosmic::iced::Font;
use cosmic::iced::advanced::text::{Highlighter, highlighter::Format};
use cosmic::iced::font::{Style, Weight};
use notes_core::markdown::{self, Fence, SpanKind};

/// Remembers, for each line, which code fence is open where the line starts.
pub struct MarkdownHighlighter {
    /// `fence_before[i]` is the state at the start of line `i`; always one entry longer than the lines seen.
    fence_before: Vec<Fence>,
    current: usize,
}

impl Highlighter for MarkdownHighlighter {
    type Settings = ();
    type Highlight = SpanKind;
    type Iterator<'a> = std::vec::IntoIter<(Range<usize>, SpanKind)>;

    fn new(_: &()) -> Self {
        MarkdownHighlighter {
            fence_before: vec![None],
            current: 0,
        }
    }

    fn update(&mut self, _: &()) {}

    fn change_line(&mut self, line: usize) {
        self.current = self.current.min(line);
        self.fence_before.truncate(self.current + 1);
    }

    fn highlight_line(&mut self, line: &str) -> Self::Iterator<'_> {
        let fenced = self.fence_before[self.current];
        let (spans, after) = markdown::spans(line, fenced);
        self.fence_before.truncate(self.current + 1);
        self.fence_before.push(after);
        self.current += 1;
        spans
            .into_iter()
            .map(|s| (s.range, s.kind))
            .collect::<Vec<_>>()
            .into_iter()
    }

    fn current_line(&self) -> usize {
        self.current
    }
}

fn weight(w: Weight) -> Font {
    Font {
        weight: w,
        ..cosmic::font::default()
    }
}

/// Color and font for a kind of span.
pub fn format(kind: &SpanKind, theme: &Theme) -> Format<Font> {
    let c = theme.cosmic();
    let dim = Some(c.palette.neutral_8.into());
    let accent = Some(c.accent_text_color().into());
    match kind {
        SpanKind::Heading(_) => Format {
            color: None,
            font: Some(weight(Weight::Bold)),
        },
        SpanKind::Marker => Format {
            color: dim,
            font: None,
        },
        SpanKind::Bold => Format {
            color: None,
            font: Some(weight(Weight::Bold)),
        },
        SpanKind::Italic => Format {
            color: None,
            font: Some(Font {
                style: Style::Italic,
                ..cosmic::font::default()
            }),
        },
        SpanKind::BoldItalic => Format {
            color: None,
            font: Some(Font {
                style: Style::Italic,
                ..weight(Weight::Bold)
            }),
        },
        SpanKind::Code => Format {
            color: None,
            font: Some(cosmic::font::mono()),
        },
        SpanKind::Fence => Format {
            color: dim,
            font: Some(cosmic::font::mono()),
        },
        SpanKind::Link | SpanKind::Tag => Format {
            color: accent,
            font: None,
        },
        SpanKind::Quote => Format {
            color: dim,
            font: Some(Font {
                style: Style::Italic,
                ..cosmic::font::default()
            }),
        },
        SpanKind::Done => Format {
            color: dim,
            font: None,
        },
    }
}
