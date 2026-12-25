//! Styles the editor's lines as Markdown with the theme's colors and fonts.

use std::ops::Range;

use cosmic::Theme;
use cosmic::iced::Font;
use cosmic::iced::advanced::text::{Highlighter, highlighter::Format};
use cosmic::iced::font::{Style, Weight};
use notes_core::markdown::{self, SpanKind};

/// Remembers, for each line, whether a fenced code block is open where the line starts.
pub struct MarkdownHighlighter {
    /// `fence_before[i]` is the state at the start of line `i`; always one entry longer than the lines seen.
    fence_before: Vec<bool>,
    current: usize,
}

impl Highlighter for MarkdownHighlighter {
    type Settings = ();
    type Highlight = SpanKind;
    type Iterator<'a> = std::vec::IntoIter<(Range<usize>, SpanKind)>;

    fn new(_: &()) -> Self {
        MarkdownHighlighter {
            fence_before: vec![false],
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

#[cfg(test)]
mod tests {
    use super::*;

    fn run(lines: &[&str]) -> Vec<Vec<SpanKind>> {
        let mut h = MarkdownHighlighter::new(&());
        lines
            .iter()
            .map(|l| h.highlight_line(l).map(|(_, k)| k).collect())
            .collect()
    }

    #[test]
    fn fence_state_flows_down_the_lines() {
        let r = run(&["```", "# not a heading", "```", "# heading"]);
        assert_eq!(r[1], vec![SpanKind::Fence]);
        assert_eq!(r[3], vec![SpanKind::Marker, SpanKind::Heading(1)]);
    }

    #[test]
    fn a_changed_line_restarts_from_the_state_before_it() {
        let mut h = MarkdownHighlighter::new(&());
        for l in ["a", "```", "x", "y"] {
            h.highlight_line(l).for_each(drop);
        }
        // Line 1 is edited so it no longer opens a fence.
        h.change_line(1);
        assert_eq!(h.current_line(), 1);
        h.highlight_line("plain").for_each(drop);
        let kinds: Vec<_> = h.highlight_line("# h").map(|(_, k)| k).collect();
        assert_eq!(kinds, vec![SpanKind::Marker, SpanKind::Heading(1)]);
    }
}
