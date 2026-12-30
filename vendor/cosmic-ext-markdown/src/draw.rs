//! Painting: what is behind the text, the text, the widgets in it, and the caret.

use cosmic::iced::advanced::text::Renderer as _;
use cosmic::iced::advanced::widget::Tree;
use cosmic::iced::advanced::{Layout, Renderer as _, mouse, renderer, text};
use cosmic::iced::{Background, Border, Color, Point, Rectangle, Size, Vector, alignment};
use cosmic::theme;
use cosmic::widget::text_input::StyleSheet;
use cosmic::{Renderer, Theme};
use markdown_text::{Document, LineKind, Style};

use crate::cells::DIVIDER;
use crate::content::Inner;
use crate::editor::{Editor, State};
use crate::events::BLINK;
use crate::look::{BODY, Look, ROW};
use crate::shaped::{Shaped, color_of};
use crate::view::{PartKind, View};

/// How strong the color behind selected text is.
const SELECTED: f32 = 0.4;
/// The same for text that the app marks.
const MARKED: f32 = 0.25;

/// The pixels of the screen, for the edges of what is drawn behind and beside text. Two rows with a ground in common, or
/// two words beside each other, end and begin on the same pixel. An edge between two pixels would be soft on both sides
/// of it, and what is behind would shine through there as a line.
#[derive(Clone, Copy)]
pub(crate) struct Grid {
    scale: f32,
    /// How far what the editor is in is scrolled: a place in the layout is drawn so much farther up and left.
    scrolled: Vector,
}

impl Grid {
    pub fn new(style: &renderer::Style, layout: &Layout<'_>) -> Self {
        Grid {
            scale: style.scale_factor as f32,
            scrolled: layout.virtual_offset(),
        }
    }

    /// The edge of a pixel that is nearest to a length from the edge of the window.
    fn near(&self, length: f32) -> f32 {
        // Places are quarters of a pixel, whose half pixels of the screen must not go one way here and one way there.
        const NO_TIE: f32 = 0.01;
        (length * self.scale + NO_TIE).round() / self.scale
    }

    pub fn snap(&self, r: Rectangle) -> Rectangle {
        let r = r - self.scrolled;
        let (x, y) = (self.near(r.x), self.near(r.y));
        let size = Size::new(self.near(r.x + r.width) - x, self.near(r.y + r.height) - y);
        Rectangle::new(Point::new(x, y), size) + self.scrolled
    }

    pub fn fill(&self, r: &mut Renderer, bounds: Rectangle, color: Color) {
        self.fill_round(r, bounds, color, [0.0; 4]);
    }

    pub fn fill_round(&self, r: &mut Renderer, bounds: Rectangle, color: Color, radius: [f32; 4]) {
        fill_round(r, self.snap(bounds), color, radius);
    }

    /// What is behind inline code: for each row a rounded ground, a bit lower than the row and a bit wider than the
    /// letters, but within `within` from left to right. The letters stay where they are without it.
    pub fn code(&self, r: &mut Renderer, rows: Vec<Rectangle>, within: Rectangle, color: Color) {
        /// Room beside the letters.
        const BESIDE: f32 = 2.0;
        let radius = theme::active().cosmic().corner_radii.radius_xs;
        for row in joined(rows) {
            let less = (row.height * 0.06).round();
            let left = (row.x - BESIDE).max(within.x);
            let right = (row.x + row.width + BESIDE).min(within.x + within.width);
            if right > left {
                let size = Size::new(right - left, row.height - 2.0 * less);
                let ground = Rectangle::new(Point::new(left, row.y + less), size);
                self.fill_round(r, ground, color, radius);
            }
        }
    }
}

/// Rectangles in the same row that touch, as one.
fn joined(rows: Vec<Rectangle>) -> Vec<Rectangle> {
    let mut out: Vec<Rectangle> = Vec::with_capacity(rows.len());
    for r in rows {
        match out.last_mut() {
            Some(last)
                if last.y == r.y
                    && last.x <= r.x + r.width + 0.5
                    && r.x <= last.x + last.width + 0.5 =>
            {
                *last = last.union(&r);
            }
            _ => out.push(r),
        }
    }
    out
}

fn fill(r: &mut Renderer, bounds: Rectangle, color: Color) {
    fill_round(r, bounds, color, [0.0; 4]);
}

fn fill_round(r: &mut Renderer, bounds: Rectangle, color: Color, radius: [f32; 4]) {
    r.fill_quad(
        renderer::Quad {
            bounds,
            border: Border {
                radius: radius.into(),
                ..Border::default()
            },
            ..Default::default()
        },
        Background::Color(color),
    );
}

fn faded(color: Color, a: f32) -> Color {
    Color { a, ..color }
}

/// The colors and places that all of the painting uses.
struct Brush<'a> {
    document: &'a Document,
    view: &'a View,
    look: Look,
    /// The left and top of the text's visible part.
    origin: Vector,
    width: f32,
    text: Color,
    accent: Color,
    card: Color,
    line: Color,
    /// Between the rows of a table.
    divider: Color,
    clip: Rectangle,
    /// The editor from its left to its right edge.
    bounds: Rectangle,
    grid: Grid,
}

impl<Message: Clone + 'static> Editor<'_, Message> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let state = tree.state.downcast_ref::<State<Message>>();
        if self.field {
            self.frame(renderer, theme, bounds, state.focused);
        }
        let Inner { document, view, .. } = &*self.content.0.borrow();
        let c = theme.cosmic();
        let corner = bounds.position() + Vector::new(self.padding.left, self.padding.top);
        let brush = Brush {
            document,
            view,
            look: Look::now(),
            origin: corner - Point::ORIGIN,
            width: bounds.width - self.padding.x(),
            text: style.text_color,
            accent: c.accent.base.into(),
            card: c.primary_component_color().into(),
            line: c.small_widget_divider().into(),
            divider: theme.current_container().divider.into(),
            clip,
            bounds,
            grid: Grid::new(style, &layout),
        };
        let grid = brush.grid;
        let open = document.open_lines();
        let over = open.start < document.lines().len()
            && matches!(document.lines()[open.start].kind(), LineKind::Embed { .. })
            && !document.is_as_text()
            && !open.is_empty();
        renderer.with_layer(clip, |r| {
            // An editor as tall as its text can be longer than what is in view of it.
            let from = clip.y - corner.y;
            let seen = view.between(from.max(0.0), (from + clip.height).min(view.height));
            brush.blocks(r, seen.clone());
            for m in &self.marks {
                for q in view.behind(document, m.start, m.end) {
                    grid.fill(r, q + brush.origin, faded(brush.accent, MARKED));
                }
            }
            for i in seen {
                if !(over && open.contains(&i)) {
                    brush.line(r, i);
                }
            }
            if document.is_empty()
                && let Some(p) = &self.placeholder
            {
                let size = Size::new(brush.width, view.height);
                brush.label(r, p, Point::ORIGIN, size, brush.look.dim);
            }
        });
        renderer.with_layer(clip, |r| {
            let children = self.elements.iter().zip(&tree.children);
            for ((e, t), l) in children.zip(layout.children()) {
                if !l.bounds().intersects(&clip) {
                    continue;
                }
                let l = l.with_virtual_offset(layout.virtual_offset());
                e.as_widget().draw(t, r, theme, style, l, cursor, viewport);
            }
        });
        renderer.with_layer(clip, |r| {
            // A picture is drawn above all else in its layer, so what says that it is selected comes here.
            if let Some((a, b)) = document.selection() {
                for (part, l) in self.parts.iter().zip(layout.children()) {
                    let start = markdown_text::Pos::new(part.line, 0);
                    if part.kind == PartKind::Embed && a <= start && start < b {
                        grid.fill(r, l.bounds(), faded(brush.accent, SELECTED));
                    }
                }
            }
            if over && let Some(s) = view.shaped(open.start) {
                if view.over(open.start) {
                    // The line lies on the element, which stays where it is.
                    let at = Point::new(0.0, view.text_top(document, open.start));
                    let size = Size::new(brush.width, s.height());
                    let radius = c.corner_radii.radius_xs;
                    fill_round(
                        r,
                        Rectangle::new(at + brush.origin, size),
                        brush.card,
                        radius,
                    );
                }
                brush.line(r, open.start);
            }
            let shown = (state.blinking().as_millis() / BLINK.as_millis()).is_multiple_of(2);
            if state.focused && state.window_focused && !self.read_only && shown {
                let at = view.caret(document) + brush.origin;
                // On a whole pixel, or it is a gray smear over two.
                let x = at.x.round();
                fill(r, Rectangle { x, ..at }, brush.text);
            }
            if let Some((top, height)) = self.bar(bounds) {
                let at = bounds.position() + Vector::new(bounds.width - 5.0, top.round());
                let bar = Rectangle::new(at, Size::new(4.0, height.round()));
                fill_round(r, bar, faded(brush.look.dim, 0.5), [2.0; 4]);
            }
        });
    }

    /// The frame of libcosmic's text fields.
    fn frame(&self, r: &mut Renderer, theme: &Theme, bounds: Rectangle, focused: bool) {
        let class = theme::TextInput::Default;
        let look = if self.on_action.is_none() {
            theme.disabled(&class)
        } else if focused {
            theme.focused(&class)
        } else {
            theme.active(&class)
        };
        r.fill_quad(
            renderer::Quad {
                bounds,
                border: Border {
                    radius: look.border_radius,
                    width: look.border_width,
                    color: look.border_color,
                },
                ..Default::default()
            },
            look.background,
        );
    }
}

impl Brush<'_> {
    fn label(&self, r: &mut Renderer, content: &str, at: Point, bounds: Size, color: Color) {
        r.fill_text(
            text::Text {
                content: content.to_string(),
                bounds,
                size: BODY.0.into(),
                line_height: text::LineHeight::Absolute(ROW.into()),
                font: self.look.font,
                align_x: text::Alignment::Default,
                align_y: alignment::Vertical::Top,
                shaping: text::Shaping::Advanced,
                wrapping: text::Wrapping::WordOrGlyph,
                ellipsize: text::Ellipsize::None,
            },
            at + self.origin,
            color,
            self.clip,
        );
    }

    /// What is behind the code blocks and tables that have a line in view. Each is one shape, not one for each of its
    /// lines.
    fn blocks(&self, r: &mut Renderer, seen: std::ops::Range<usize>) {
        let radius = theme::active().cosmic().corner_radii.radius_s;
        let mut next = seen.start;
        while next < seen.end {
            let line = &self.document.lines()[next];
            let block = line.block();
            let code = matches!(line.kind(), LineKind::Fence | LineKind::Code);
            let table = self.document.draws_cells(block.start);
            next = block.end.max(next + 1);
            if !code && !table {
                continue;
            }
            // Edges out of view stay near it, so that a line more or less there paints nothing here anew.
            let (from, to) = (
                self.clip.y - 2.0 * ROW,
                self.clip.y + self.clip.height + 2.0 * ROW,
            );
            let top = (self.view.top(block.start) + self.origin.y).max(from);
            let bottom = (self.view.bottom(block.end - 1) + self.origin.y).min(to);
            let size = Size::new(self.width, bottom - top);
            let place = Rectangle::new(Point::new(self.origin.x, top), size);
            if table {
                let border = Border {
                    radius: radius.into(),
                    width: 1.0,
                    color: self.line,
                };
                let quad = renderer::Quad {
                    bounds: self.grid.snap(place),
                    border,
                    ..Default::default()
                };
                r.fill_quad(quad, Background::Color(self.card));
            } else {
                self.grid.fill_round(r, place, self.card, radius);
            }
        }
    }

    /// One row of a drawn table: the line above it and its cells.
    fn row(&self, r: &mut Renderer, i: usize) {
        let (top, bottom) = (self.view.top(i), self.view.bottom(i));
        let all = Rectangle::new(
            Point::new(0.0, top) + self.origin,
            Size::new(self.width, bottom - top),
        );
        if self.document.lines()[i].kind() == LineKind::TableRow {
            let line = self.grid.snap(all);
            fill(
                r,
                Rectangle {
                    height: DIVIDER,
                    ..line
                },
                self.divider,
            );
        }
        let len = self.document.lines()[i].text().len();
        let selected = self
            .document
            .selection()
            .filter(|(a, b)| (a.line, a.col) <= (i, len) && (i, 0) <= (b.line, b.col));
        let whole =
            selected.is_some_and(|(a, b)| (a.line, a.col) <= (i, 0) && (i, len) <= (b.line, b.col));
        if whole {
            self.grid.fill(r, all, faded(self.accent, SELECTED));
        }
        for (place, s) in self.view.cells(self.document, i) {
            self.behind_words(r, s, place, true);
            if let Some((a, b)) = selected.filter(|_| !whole) {
                let from = if a.line == i { a.col } else { 0 };
                let to = if b.line == i { b.col } else { len };
                for q in s.behind(s.shown.to_shown(from)..s.shown.to_shown(to)) {
                    let place = q + place + self.origin;
                    self.grid.fill(r, place, faded(self.accent, SELECTED));
                }
            }
            self.words(r, s, place);
        }
    }

    /// What is behind highlighted words and, with `code`, behind code in text.
    fn behind_words(&self, r: &mut Renderer, s: &Shaped, place: Vector, code: bool) {
        for (range, style) in &s.shown.spans {
            let rows = || {
                let rows = s.behind(range.clone()).into_iter();
                rows.map(|q| q + place + self.origin)
            };
            if style.highlight {
                rows().for_each(|q| self.grid.fill(r, q, self.look.highlight));
            }
            if code && style.code {
                self.grid
                    .code(r, rows().collect(), self.bounds, self.look.code);
            }
        }
    }

    /// One line of the text with what is behind and through it.
    fn line(&self, r: &mut Renderer, i: usize) {
        if self.document.draws_cells(i) {
            return self.row(r, i);
        }
        let line = &self.document.lines()[i];
        let (row_top, bottom) = (self.view.top(i), self.view.bottom(i));
        let top = self.view.text_top(self.document, i);
        let at = |x: f32, y: f32| Point::new(x, y) + self.origin;
        let Some(s) = self.view.shaped(i).filter(|_| bottom > row_top) else {
            return;
        };
        // In a code block, and in a table that is open as text, all of the line is code.
        let words = matches!(
            line.kind(),
            LineKind::Text | LineKind::Heading(_) | LineKind::Item(_) | LineKind::Quote
        );
        let place = Vector::new(0.0, top);
        self.behind_words(r, s, place, words);
        self.selection(r, i, s, top);
        match line.kind() {
            LineKind::Quote => {
                let size = Size::new(self.look.bar, s.height());
                let bar = Rectangle::new(at(s.lead, top), size);
                self.grid.fill(r, bar, self.accent);
            }
            LineKind::Rule if s.shown.text.is_empty() => {
                let y = ((row_top + bottom) / 2.0).round();
                let size = Size::new(self.width, 1.0);
                fill(r, Rectangle::new(at(0.0, y), size), self.line);
            }
            LineKind::Item(item) if s.shown.lead && item.check.is_none() => {
                let sign = match item.number {
                    Some(n) => format!("{n}."),
                    None => "\u{2022}".to_string(),
                };
                let place = Point::new(s.lead + 4.0, top);
                self.label(r, &sign, place, Size::new(200.0, ROW), self.text);
            }
            _ => {}
        }
        self.words(r, s, place);
    }

    /// The letters of some shaped text, with the lines under and through them.
    fn words(&self, r: &mut Renderer, s: &Shaped, corner: Vector) {
        let at = |x: f32, y: f32| Point::new(x, y) + corner + self.origin;
        for c in &s.chunks {
            let place = at(s.inset, c.top);
            let clip = if s.chunks.len() == 1 {
                Some(self.clip)
            } else {
                // The row after the last that counts is drawn with the next chunk.
                let rows = Rectangle::new(at(0.0, c.top), Size::new(self.width, c.height));
                self.clip.intersection(&rows)
            };
            if let Some(clip) = clip {
                r.fill_paragraph(&c.paragraph, place, self.text, clip);
            }
        }
        for (range, style) in &s.shown.spans {
            for (color, height) in self.strokes(*style) {
                for q in s.behind(range.clone()) {
                    let y = (q.y + q.height * height).round();
                    let size = Size::new(q.width, 1.0);
                    let line = Rectangle::new(at(q.x, y), size);
                    let ends = self.grid.snap(line);
                    let (x, width) = (ends.x, ends.width);
                    fill(r, Rectangle { x, width, ..line }, color);
                }
            }
        }
    }

    /// The lines under and through text of a style, each with how far down its row it is.
    fn strokes(&self, style: Style) -> impl Iterator<Item = (Color, f32)> {
        let under = (style.link && !style.mark && !style.done).then_some((self.look.accent, 0.8));
        let color = color_of(style, &self.look).unwrap_or(self.text);
        let struck = (style.done || style.struck) && !style.mark;
        under.into_iter().chain(struck.then_some((color, 0.55)))
    }

    fn selection(&self, r: &mut Renderer, i: usize, s: &Shaped, top: f32) {
        let Some((a, b)) = self.document.selection() else {
            return;
        };
        if !(a.line..=b.line).contains(&i) {
            return;
        }
        let from = if i == a.line {
            s.shown.to_shown(a.col)
        } else {
            0
        };
        let to = if i == b.line {
            s.shown.to_shown(b.col)
        } else {
            s.shown.text.len()
        };
        let color = faded(self.accent, SELECTED);
        let len = self.document.lines()[i].text().len();
        let whole = (i > a.line || a.col == 0) && (i < b.line || b.col == len);
        if self.document.is_thing(i) && whole {
            let at = Point::new(0.0, top) + self.origin;
            let all = Rectangle::new(at, Size::new(self.width, s.height()));
            return self.grid.fill(r, all, color);
        }
        for q in s.behind(from..to) {
            self.grid
                .fill(r, q + Vector::new(0.0, top) + self.origin, color);
        }
        if s.shown.text.is_empty() && i != b.line {
            // An empty line shows that its line ending is selected.
            let at = Point::new(s.inset, top) + self.origin;
            let end = Rectangle::new(at, Size::new(6.0, s.height()));
            self.grid.fill(r, end, color);
        }
    }
}
