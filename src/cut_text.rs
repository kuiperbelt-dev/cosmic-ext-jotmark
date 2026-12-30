//! Text on a card: paragraphs that wrap and share a number of lines, with a "…" where the text is cut. The toolkit's own
//! sign for that puts a space before each wrapped line.

use cosmic::iced::advanced::layout::{Limits, Node};
use cosmic::iced::advanced::text::{Paragraph as _, Renderer as _, Text};
use cosmic::iced::advanced::widget::{Tree, tree};
use cosmic::iced::advanced::{Layout, Widget, renderer};
use cosmic::iced::core::text::{Alignment, Ellipsize, LineHeight, Shaping, Wrapping};
use cosmic::iced::{Font, Length, Point, Rectangle, Size, alignment, mouse};
use cosmic::{Element, Renderer, Theme};

/// The height of a line of text on a card.
pub const LINE: f32 = 21.0;
const SIZE: f32 = 14.0;
/// More letters than a line of a card can hold.
const LINE_LETTERS: usize = 160;

type Paragraph = <Renderer as cosmic::iced::advanced::text::Renderer>::Paragraph;

/// Paragraphs of text, each with its font, in at most `most` lines in all.
pub struct CutText {
    parts: Vec<(String, Font)>,
    most: usize,
}

#[derive(Default)]
struct Shaped {
    parts: Vec<(String, Font)>,
    most: usize,
    width: f32,
    paragraphs: Vec<Paragraph>,
}

impl CutText {
    pub fn new(parts: impl IntoIterator<Item = (String, Font)>, most: usize) -> Self {
        // A paragraph is one run of words here, whatever stands between them.
        let one = |(t, font): (String, Font)| {
            let words: Vec<&str> = t.split_whitespace().collect();
            (words.join(" "), font)
        };
        CutText {
            parts: parts.into_iter().map(one).collect(),
            most,
        }
    }
}

fn shape(words: &str, font: Font, width: f32) -> Paragraph {
    Paragraph::with_text(Text {
        content: words,
        bounds: Size::new(width, f32::INFINITY),
        size: SIZE.into(),
        line_height: LineHeight::Absolute(LINE.into()),
        font,
        align_x: Alignment::Default,
        align_y: alignment::Vertical::Top,
        shaping: Shaping::Advanced,
        wrapping: Wrapping::WordOrGlyph,
        ellipsize: Ellipsize::None,
    })
}

fn lines_of(p: &Paragraph) -> usize {
    (p.min_height() / LINE).round().max(1.0) as usize
}

/// `words` in at most `most` lines, cut with a "…" when they need more, or when `goes_on` says that more follows.
fn cut(words: &str, font: Font, width: f32, most: usize, goes_on: bool) -> Paragraph {
    let end = words
        .char_indices()
        .nth(most * LINE_LETTERS)
        .map_or(words.len(), |(at, _)| at);
    let whole = shape(&words[..end], font, width);
    if end == words.len() && lines_of(&whole) <= most && !goes_on {
        return whole;
    }
    let ends: Vec<usize> = words[..end]
        .char_indices()
        .map(|(at, c)| at + c.len_utf8())
        .collect();
    let with_sign = |letters: usize| {
        let at = letters.checked_sub(1).map_or(0, |l| ends[l]);
        let kept = words[..at].trim_end_matches(|c: char| c.is_whitespace() || ",;:.".contains(c));
        shape(&format!("{kept}\u{2026}"), font, width)
    };
    let (mut fits, mut too_long) = (0, ends.len() + 1);
    while too_long - fits > 1 {
        let half = usize::midpoint(fits, too_long);
        if lines_of(&with_sign(half)) <= most {
            fits = half;
        } else {
            too_long = half;
        }
    }
    with_sign(fits)
}

impl<M> Widget<M, Theme, Renderer> for CutText {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Shaped>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Shaped::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, _renderer: &Renderer, limits: &Limits) -> Node {
        let shaped = tree.state.downcast_mut::<Shaped>();
        let width = limits.max().width;
        let same = shaped.width == width && shaped.most == self.most && shaped.parts == self.parts;
        if !same {
            let mut paragraphs = Vec::with_capacity(self.parts.len().min(self.most));
            let mut left = self.most;
            for (i, (words, font)) in self.parts.iter().enumerate() {
                if left == 0 {
                    break;
                }
                let mut p = cut(words, *font, width, left, false);
                if lines_of(&p) == left && i + 1 < self.parts.len() {
                    p = cut(words, *font, width, left, true);
                }
                left -= lines_of(&p).min(left);
                paragraphs.push(p);
            }
            *shaped = Shaped {
                parts: self.parts.clone(),
                most: self.most,
                width,
                paragraphs,
            };
        }
        let lines: usize = shaped.paragraphs.iter().map(lines_of).sum();
        Node::new(Size::new(width, lines as f32 * LINE))
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let mut top = bounds.y;
        for p in &tree.state.downcast_ref::<Shaped>().paragraphs {
            renderer.fill_paragraph(p, Point::new(bounds.x, top), style.text_color, *viewport);
            top += lines_of(p) as f32 * LINE;
        }
    }
}

impl<'a, M: 'a> From<CutText> for Element<'a, M> {
    fn from(text: CutText) -> Self {
        Element::new(text)
    }
}
