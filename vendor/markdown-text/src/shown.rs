//! The text that a line shows when its Markdown is hidden, how each part of it looks, and the map between that text
//! and the source.

use std::ops::Range;

use crate::lines::Line;
use crate::pieces::{Piece, PieceKind, pieces};
use crate::read::{Align, Item, LineKind, Syntax};

/// How much of a line's Markdown is on show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reveal {
    Hidden,
    /// Every character.
    All,
    /// Only the pieces that the caret at this byte touches.
    At(usize, LinkMarks),
    /// Only the link that begins at this byte.
    Link(usize),
}

/// Which links count among those pieces. A link's text is edited while it is drawn, so its marks can stay hidden.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkMarks {
    Hidden,
    /// Only the link that begins at this byte.
    Of(usize),
    /// Links are as other pieces.
    Touched,
}

impl Reveal {
    /// Whether a piece shows its Markdown.
    pub(crate) fn opens(self, piece: &Piece) -> bool {
        let all = piece.all();
        match self {
            Reveal::Hidden => false,
            Reveal::All => true,
            Reveal::Link(start) => {
                matches!(piece.kind, PieceKind::Web | PieceKind::Note) && all.start == start
            }
            Reveal::At(c, links) => {
                let hidden = match (piece.kind, links) {
                    (PieceKind::Web | PieceKind::Note, LinkMarks::Hidden) => true,
                    (PieceKind::Web | PieceKind::Note, LinkMarks::Of(start)) => all.start != start,
                    _ => false,
                };
                !hidden && (all.start..=all.end).contains(&c)
            }
        }
    }
}

/// How a stretch of text looks. Styles add up, as in a bold link.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub struck: bool,
    pub highlight: bool,
    pub code: bool,
    /// The text of a link.
    pub link: bool,
    pub tag: bool,
    pub quote: bool,
    /// The text of a checked item.
    pub done: bool,
    /// Markdown characters on show.
    pub mark: bool,
}

/// Where a cell is in the row of a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InTable {
    pub column: usize,
    pub columns: usize,
    pub align: Align,
}

/// A line as it is shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub text: String,
    /// Styled ranges of `text`, in order and without gaps.
    pub spans: Vec<(Range<usize>, Style)>,
    /// The bullet, number or box is drawn, not written.
    pub lead: bool,
    /// For a cell of a table.
    pub cell: Option<InTable>,
    /// The parts of the source on show: where each starts there, where in `text`, and its length.
    map: Vec<(usize, usize, usize)>,
}

impl Shown {
    fn push(&mut self, source: &str, r: Range<usize>, style: Style) {
        if r.is_empty() {
            return;
        }
        let at = self.text.len();
        self.text.push_str(&source[r.clone()]);
        match self.map.last_mut() {
            Some((s, _, n)) if *s + *n == r.start => *n += r.len(),
            _ => self.map.push((r.start, at, r.len())),
        }
        match self.spans.last_mut() {
            Some((last, s)) if *s == style => last.end += r.len(),
            _ => self.spans.push((at..at + r.len(), style)),
        }
    }

    /// The place in the shown text of a source byte. A hidden byte goes to where its part is missing.
    pub fn to_shown(&self, source: usize) -> usize {
        for (s, at, n) in &self.map {
            if source < *s {
                return *at;
            }
            if source <= s + n {
                return at + (source - s);
            }
        }
        self.text.len()
    }

    /// The source byte of a place in the shown text. Where hidden text lies between two parts, `before` picks the end
    /// of the first.
    pub fn to_source(&self, shown: usize, before: bool) -> usize {
        let mut last = 0;
        for (s, at, n) in &self.map {
            if shown < *at || (shown == *at && before && *at > 0) {
                return last;
            }
            if shown < at + n {
                return s + (shown - at);
            }
            last = s + n;
        }
        last
    }
}

/// Writes pieces and the text between them.
struct Writer<'a> {
    line: &'a str,
    reveal: Reveal,
    out: Shown,
}

impl Writer<'_> {
    fn text(&mut self, within: Range<usize>, pieces: &[Piece], style: Style) {
        let mut at = within.start;
        for p in pieces {
            self.out.push(self.line, at..p.open.start, style);
            let open = self.reveal.opens(p);
            let mark = Style {
                mark: true,
                ..style
            };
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
            if open {
                self.out.push(self.line, p.open.clone(), mark);
            }
            self.text(p.text.clone(), &p.inside, inner);
            if open {
                self.out.push(self.line, p.close.clone(), mark);
            }
            at = p.all().end;
        }
        self.out.push(self.line, at..within.end, style);
    }
}

/// A stretch of a line as it is shown.
pub fn show_part(line: &str, within: Range<usize>, style: Style, syntax: &Syntax) -> Shown {
    part(line, within, Reveal::Hidden, style, syntax)
}

fn part(line: &str, within: Range<usize>, reveal: Reveal, style: Style, syntax: &Syntax) -> Shown {
    let mut w = Writer {
        line,
        reveal,
        out: Shown::default(),
    };
    let inside = pieces(line, within.clone(), syntax);
    w.text(within, &inside, style);
    w.out
}

/// The text of a cell of a table, which is all behind the start of `own`, with its places at those that `place` gives.
pub(crate) fn show_cell(
    own: &Line,
    reveal: Reveal,
    is_head: bool,
    syntax: &Syntax,
    place: &dyn Fn(usize) -> usize,
) -> Shown {
    let (text, within) = (own.text(), own.prefix()..own.text().len());
    let style = Style {
        bold: is_head,
        ..Style::default()
    };
    let mut out = part(text, within.clone(), reveal, style, syntax);
    let mut map = Vec::with_capacity(out.map.len().max(1));
    for (from, at, len) in out.map {
        // A bar has a backslash before it in the line, so a new part begins with each.
        let ends = text[from..from + len].match_indices('|').map(|(i, _)| i);
        let mut start = 0;
        for end in ends.filter(|i| *i > 0).chain([len]) {
            let bar = usize::from(text[from + start..].starts_with('|'));
            map.push((place(from + start) + bar, at + start, end - start));
            start = end;
        }
    }
    if map.is_empty() {
        map.push((place(within.start), 0, 0));
    }
    out.map = map;
    out
}

/// The shown form of a line.
pub fn show(line: &Line, reveal: Reveal, syntax: &Syntax) -> Shown {
    let text = line.text();
    let kind = line.kind();
    let all = 0..text.len();
    let mut out = Shown::default();
    let whole = match kind {
        LineKind::Code => Some(Style {
            code: true,
            ..Style::default()
        }),
        LineKind::TableHead | LineKind::TableRule | LineKind::TableRow
            if reveal != Reveal::Hidden =>
        {
            Some(Style {
                code: true,
                ..Style::default()
            })
        }
        LineKind::Rule | LineKind::Fence | LineKind::Embed { .. } if reveal != Reveal::Hidden => {
            Some(Style {
                mark: true,
                ..Style::default()
            })
        }
        LineKind::Text | LineKind::Heading(_) | LineKind::Item(_) | LineKind::Quote => None,
        _ => return out,
    };
    if let Some(style) = whole {
        out.push(text, all, style);
        return out;
    }
    let prefix = line.prefix();
    let mark = Style {
        mark: true,
        ..Style::default()
    };
    let prefix_open = match reveal {
        Reveal::Hidden | Reveal::Link(_) => false,
        Reveal::All => true,
        Reveal::At(c, _) => c < prefix,
    };
    if prefix_open {
        out.push(text, 0..prefix, mark);
    }
    out.lead = matches!(kind, LineKind::Item(_)) && !prefix_open;
    let style = Style {
        bold: matches!(kind, LineKind::Heading(_)),
        quote: kind == LineKind::Quote,
        italic: kind == LineKind::Quote,
        done: matches!(
            kind,
            LineKind::Item(Item {
                check: Some(true),
                ..
            })
        ),
        ..Style::default()
    };
    let inside = pieces(text, prefix..text.len(), syntax);
    let mut w = Writer {
        line: text,
        reveal,
        out,
    };
    w.text(prefix..text.len(), &inside, style);
    let mut out = w.out;
    if out.map.is_empty() {
        // Nothing but the hidden prefix: the caret belongs after it.
        out.map.push((prefix, 0, 0));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lines::Lines;

    const LINE: &str = "A **bold** and [a *b*](https://x.org) end";

    fn touched(col: usize) -> Reveal {
        Reveal::At(col, LinkMarks::Touched)
    }

    fn shown(line: &str, reveal: Reveal) -> Shown {
        let lines = Lines::new(line, &Syntax::default());
        show(&lines.all()[0], reveal, &Syntax::default())
    }

    #[test]
    fn hidden_marks_leave_the_text_and_map_back() {
        let s = shown(LINE, Reveal::Hidden);
        assert_eq!(s.text, "A bold and a b end");
        assert_eq!(s.to_source(3, false), 5); // the o of bold
        assert_eq!(s.to_source(6, true), 8); // right after bold, inside the marks
        assert_eq!(s.to_source(6, false), 10); // the space after them
        assert_eq!(s.to_source(15, false), 38); // the e of end
        assert_eq!(s.to_shown(38), 15);
        assert_eq!(s.to_shown(25), 14); // in the address
    }

    #[test]
    fn styles_add_up() {
        let s = shown("# a [**b** c](u)", Reveal::Hidden);
        let bold = Style {
            bold: true,
            ..Style::default()
        };
        let link = Style { link: true, ..bold };
        assert_eq!(s.spans, [(0..2, bold), (2..5, link)]);
        let s = shown("[a **b**](u)", Reveal::Hidden);
        assert!(!s.spans[0].1.bold && s.spans[0].1.link);
        assert!(s.spans[1].1.bold && s.spans[1].1.link);
    }

    #[test]
    fn only_the_touched_pieces_open() {
        assert_eq!(shown(LINE, touched(5)).text, "A **bold** and a b end");
        assert_eq!(shown(LINE, touched(2)).text, "A **bold** and a b end");
        assert_eq!(shown(LINE, touched(10)).text, "A **bold** and a b end");
        assert_eq!(shown(LINE, touched(1)).text, "A bold and a b end");
        // In the link but not in the italic word, then in both.
        assert_eq!(
            shown(LINE, touched(16)).text,
            "A bold and [a b](https://x.org) end"
        );
        assert_eq!(
            shown(LINE, touched(19)).text,
            "A bold and [a *b*](https://x.org) end"
        );
        assert_eq!(shown(LINE, Reveal::All).text, LINE);
        // Drawn links stay closed, and what is in them opens as elsewhere.
        for (links, text) in [
            (LinkMarks::Hidden, "A bold and a *b* end"),
            (LinkMarks::Of(2), "A bold and a *b* end"),
            (LinkMarks::Of(15), "A bold and [a *b*](https://x.org) end"),
        ] {
            assert_eq!(shown(LINE, Reveal::At(19, links)).text, text);
        }
    }

    #[test]
    fn a_backslash_before_a_sign_is_hidden() {
        let line = r"2 \* 3 and \# no";
        let s = shown(line, Reveal::Hidden);
        assert_eq!((s.text.as_str(), s.spans.len()), ("2 * 3 and # no", 1));
        assert_eq!([s.to_source(2, true), s.to_source(2, false)], [2, 3]);
        assert_eq!([s.to_shown(2), s.to_shown(3), s.to_shown(4)], [2, 2, 3]);
        assert_eq!(shown(line, touched(4)).text, r"2 \* 3 and # no");
        assert_eq!(shown(r"\# no", Reveal::Hidden).text, "# no");
        assert_eq!(shown(r"1\. no", Reveal::Hidden).text, "1. no");
    }

    #[test]
    fn a_prefix_opens_only_with_the_caret_in_it() {
        assert_eq!(shown("## Two", touched(3)).text, "Two");
        assert_eq!(shown("## Two", touched(2)).text, "## Two");
        assert_eq!(shown("> said", touched(0)).text, "> said");
        let s = shown("- [ ] ", Reveal::Hidden);
        assert_eq!((s.text.as_str(), s.lead), ("", true));
        assert_eq!(s.to_source(0, false), 6);
        assert!(!shown("- [ ] a", touched(0)).lead);
    }

    #[test]
    fn rules_and_fences_show_when_open() {
        assert_eq!(shown("---", Reveal::Hidden).text, "");
        assert_eq!(shown("---", touched(3)).text, "---");
        assert_eq!(shown("```rust", Reveal::Hidden).text, "");
    }
}
