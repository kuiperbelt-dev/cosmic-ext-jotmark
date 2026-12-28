//! The widgets that the component draws in the text itself: check boxes and tables.

use std::rc::Rc;

use cosmic::iced::advanced::graphics::text::Paragraph;
use cosmic::iced::advanced::text::{
    Alignment as TextAlignment, Ellipsize, LineHeight, Paragraph as _, Shaping, Span, Text,
    Wrapping,
};
use cosmic::iced::advanced::widget::{Tree, Widget, tree};
use cosmic::iced::advanced::{Clipboard, Layout, Shell, layout, mouse, renderer};
use cosmic::iced::widget::rich_text;
use cosmic::iced::{
    Alignment, Background, Border, Color, Event, Font, Length, Rectangle, Size, Vector, alignment,
};
use cosmic::widget::{checkbox, column, container, divider, row};
use cosmic::{Element, Renderer, Theme, theme};
use markdown_text::{Align, Document, Link, Style, alignments, cells, show_part};

use crate::draw::Grid;
use crate::look::{BODY, Look};
use crate::shaped::{color_of, font_of};

type OnLink<'a, Message> = Rc<dyn Fn(Link) -> Message + 'a>;

pub(crate) fn check<'a, Message: Clone + 'static>(
    done: bool,
    toggle: Option<Message>,
) -> Element<'a, Message> {
    let mut b = checkbox(done);
    if let Some(m) = toggle {
        b = b.on_toggle(move |_| m.clone());
    }
    b.into()
}

/// A table's text, taken from the document so that the element does not borrow it.
pub(crate) struct Table {
    align: Vec<Align>,
    /// The cells by rows. The first row is the head.
    rows: Vec<Vec<Cell>>,
}

impl Table {
    pub fn read(document: &Document, head: usize, look: &Look) -> Self {
        let lines = &document.lines()[head..document.lines()[head].block().end];
        let align = alignments(lines[1].text()).unwrap_or_default();
        let rows = lines
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != 1)
            .map(|(i, l)| {
                let base = Style {
                    bold: i == 0,
                    ..Style::default()
                };
                let mut found = cells(l.text()).into_iter();
                align
                    .iter()
                    .map(|_| match found.next() {
                        Some(c) => cell(l.text(), c, base, document, look),
                        None => Cell::default(),
                    })
                    .collect()
            })
            .collect();
        Table { align, rows }
    }

    /// `on_link` is for tables whose links open at a click.
    pub fn element<'a, Message: Clone + 'static>(
        self,
        on_link: Option<OnLink<'a, Message>>,
    ) -> Element<'a, Message> {
        let space = theme::spacing();
        let mut all = column::with_capacity(self.rows.len() * 2);
        for (i, cells) in self.rows.into_iter().enumerate() {
            let mut line = row::with_capacity(cells.len());
            for (cell, align) in cells.into_iter().zip(&self.align) {
                line = line.push(
                    container(cell.element(on_link.clone()))
                        .width(Length::FillPortion(1))
                        .align_x(match align {
                            Align::Left => Alignment::Start,
                            Align::Center => Alignment::Center,
                            Align::Right => Alignment::End,
                        })
                        .padding([space.space_xxs, space.space_xs]),
                );
            }
            if i > 0 {
                all = all.push(divider::horizontal::default());
            }
            all = all.push(line);
        }
        container(all)
            .width(Length::Fill)
            .class(theme::Container::custom(|t| {
                let c = t.cosmic();
                container::Style {
                    background: Some(Background::Color(c.primary_component_color().into())),
                    border: Border {
                        radius: c.corner_radii.radius_s.into(),
                        width: 1.0,
                        color: c.small_widget_divider().into(),
                    },
                    ..Default::default()
                }
            }))
            .into()
    }
}

/// The tops of a table's rows in its laid out element: every other child of its column is the line between two.
pub(crate) fn row_tops(table: &layout::Node) -> Vec<f32> {
    let Some(column) = table.children().first() else {
        return Vec::new();
    };
    let rows = column.children().iter().step_by(2);
    rows.map(|r| column.bounds().y + r.bounds().y).collect()
}

fn cell(
    line: &str,
    within: std::ops::Range<usize>,
    style: Style,
    document: &Document,
    look: &Look,
) -> Cell {
    let shown = show_part(line, within, style, document.syntax());
    let grounds = shown.spans.iter().enumerate().flat_map(|(i, (_, style))| {
        let marked = style
            .highlight
            .then_some((i, Ground::Marked(look.highlight)));
        let code = style.code.then_some((i, Ground::Code(look.code)));
        marked.into_iter().chain(code)
    });
    let grounds = grounds.collect();
    let spans = shown.spans.iter().map(|(r, style)| {
        // The link is looked up at its text, whose place in the source is known.
        let link = (style.link || style.tag)
            .then(|| markdown_text::pieces(line, 0..line.len(), document.syntax()))
            .and_then(|all| link_at(&all, line, shown.to_source(r.start, false)));
        Span::new(shown.text[r.clone()].replace("\\|", "|"))
            .font(font_of(*style, look))
            .color_maybe(color_of(*style, look))
            .underline(style.link)
            .strikethrough(style.struck)
            .link_maybe(link)
    });
    let spans = spans.collect();
    Cell { spans, grounds }
}

/// What is behind a word, in its color.
#[derive(Clone, Copy)]
enum Ground {
    Marked(Color),
    Code(Color),
}

/// The styled text of a cell, and which of its spans have something behind them.
#[derive(Default)]
struct Cell {
    spans: Vec<Span<'static, Link, Font>>,
    grounds: Vec<(usize, Ground)>,
}

impl Cell {
    fn element<'a, Message: 'static>(
        self,
        on_link: Option<OnLink<'a, Message>>,
    ) -> Element<'a, Message> {
        let mut text = rich_text(self.spans.clone())
            .size(BODY.0)
            .line_height(LineHeight::Absolute(BODY.1.into()));
        if let Some(f) = on_link {
            text = text.on_link_click(move |l| f(l));
        }
        if self.grounds.is_empty() {
            return text.into();
        }
        Element::new(OnGround {
            text: text.into(),
            cell: self,
        })
    }
}

/// Text of a cell with grounds behind some of its words. `rich_text` has them too, but with edges between two pixels of the
/// screen, where two rows with the same ground show a line between them.
struct OnGround<'a, Message> {
    text: Element<'a, Message>,
    cell: Cell,
}

/// The same text as in `rich_text`, which does not tell where its words are, with what it was shaped from.
#[derive(Default)]
struct Placed {
    spans: Vec<Span<'static, Link, Font>>,
    room: Size,
    paragraph: Paragraph,
}

impl<Message> Widget<Message, Theme, Renderer> for OnGround<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Placed>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Placed::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.text)]
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.text));
    }

    fn size(&self) -> Size<Length> {
        self.text.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let placed = tree.state.downcast_mut::<Placed>();
        let room = limits.max();
        if placed.room != room || placed.spans != self.cell.spans {
            placed.paragraph = Paragraph::with_spans(Text {
                content: &self.cell.spans[..],
                bounds: room,
                size: BODY.0.into(),
                line_height: LineHeight::Absolute(BODY.1.into()),
                font: cosmic::font::default(),
                align_x: TextAlignment::Default,
                align_y: alignment::Vertical::Top,
                shaping: Shaping::Advanced,
                wrapping: Wrapping::default(),
                ellipsize: Ellipsize::default(),
            });
            placed.room = room;
            placed.spans.clone_from(&self.cell.spans);
        }
        let text = self.text.as_widget_mut();
        text.layout(&mut tree.children[0], renderer, limits)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let paragraph = &tree.state.downcast_ref::<Placed>().paragraph;
        let grid = Grid::new(style, &layout);
        let bounds = layout.bounds();
        let corner = Vector::new(bounds.x, bounds.y);
        for (span, ground) in &self.cell.grounds {
            let rows = paragraph.span_bounds(*span).into_iter();
            let rows: Vec<Rectangle> = rows.map(|r| r + corner).collect();
            match ground {
                Ground::Marked(color) => {
                    for row in rows {
                        grid.fill(renderer, row, *color);
                    }
                }
                // A cell has room at its sides.
                Ground::Code(color) => grid.code(renderer, rows, bounds.expand(BODY.0), *color),
            }
        }
        let text = self.text.as_widget();
        let tree = &tree.children[0];
        text.draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let text = self.text.as_widget_mut();
        let tree = &mut tree.children[0];
        text.update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let text = self.text.as_widget();
        text.mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }
}

fn link_at(all: &[markdown_text::Piece], line: &str, at: usize) -> Option<Link> {
    let p = all.iter().find(|p| p.all().contains(&at))?;
    p.link(line).or_else(|| link_at(&p.inside, line, at))
}
