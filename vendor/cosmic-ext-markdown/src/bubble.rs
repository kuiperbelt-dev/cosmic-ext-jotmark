//! The bubble below a link that the caret is in, with buttons that open the link and edit it. It lies over the window and not in the
//! text, so that a field of one row can have it too. There it covers a row that a click may be meant for, so it comes
//! only when the caret rests, and can be pressed only once it has been there for a moment.

use std::rc::Rc;
use std::time::{Duration, Instant};

use cosmic::iced::advanced::widget::Tree;
use cosmic::iced::advanced::{
    Clipboard, Layout, Renderer as _, Shell, layout, mouse, overlay, renderer,
};
use cosmic::iced::{
    Alignment, Background, Border, Event, Point, Rectangle, Size, Vector, touch, window,
};
use cosmic::widget::{button, icon, row, text};
use cosmic::{Element, Renderer, Theme, theme};
use markdown_text::Action;

use crate::events::scrolled_by;

/// The least height that is easy to hit.
const HEIGHT: f32 = 32.0;
const ICON: u16 = 16;
/// How long the caret rests in a link that keys brought it to until the bubble comes. Who types or walks through the
/// text does not get to see it.
const REST: Duration = Duration::from_millis(500);
/// How long the bubble is there until it can be pressed. A press before that was meant for what it covers, and goes
/// there.
const SETTLE: Duration = Duration::from_millis(500);

/// A link by its line and the byte it starts at.
pub(crate) type Key = (usize, usize);

/// What is under the link of the caret, made during layout.
pub(crate) struct Bubble<'a, Message> {
    pub key: Key,
    /// The part of the caret's row that the link takes, from the left and top of the editor.
    pub row: Rectangle,
    buttons: Vec<Button<'a, Message>>,
}

struct Button<'a, Message> {
    content: Element<'a, Message>,
    on_press: Message,
}

#[derive(Default)]
pub(crate) struct State {
    /// Of the content of each button.
    trees: Vec<Tree>,
    /// The link whose bubble was sent away. It stays away until the caret was elsewhere.
    pub closed: Option<Key>,
    /// The link that something was typed in front of. It has none until the caret moves into it.
    pub typed_before: Option<Key>,
    /// The text at the last layout, by its revision.
    pub revision: Option<u64>,
    /// It is in the window now.
    pub shown: bool,
    /// The link that the last frames had a bubble for.
    of: Option<Key>,
    /// From when on it is shown and from when on it can be pressed, once a frame has seen the caret in the link.
    due: Option<(Instant, Instant)>,
    /// The caret was put where it is by a press and not by a key.
    by_press: bool,
    /// It can be pressed.
    ready: bool,
    /// The button under the pointer, and the one that was pressed.
    hovered: Option<usize>,
    pub pressed: Option<usize>,
}

impl State {
    /// A press put the caret somewhere.
    pub fn on_press(&mut self) {
        self.closed = None;
        self.by_press = true;
    }

    /// A key was pressed, `now` being the last frame. While the bubble waits to come, it waits anew.
    pub fn on_key(&mut self, now: Instant) {
        self.by_press = false;
        if !self.is_time(now) {
            self.due = None;
        }
    }

    /// A frame, and the link that has a bubble at it. Gives the time of the next one that matters to it.
    pub fn on_frame(&mut self, now: Instant, of: Option<Key>) -> Option<Instant> {
        if self.of != of {
            (self.of, self.due) = (of, None);
        }
        self.ready = false;
        of?;
        let by_press = std::mem::take(&mut self.by_press);
        let (shown, ready) = *self.due.get_or_insert_with(|| {
            let shown = if by_press { now } else { now + REST };
            (shown, shown + SETTLE)
        });
        self.ready = now >= ready;
        [shown, ready].into_iter().find(|t| *t > now)
    }

    /// Whether it is to be seen at the time of a frame.
    pub fn is_time(&self, now: Instant) -> bool {
        self.due.is_some_and(|(shown, _)| now >= shown)
    }
}

impl<Message: Clone + 'static> Bubble<'_, Message> {
    /// `buttons` have their words, whether they show the sign for a link, and what they send.
    pub fn new(
        buttons: Vec<(&str, bool, Message)>,
        key: Key,
        row: Rectangle,
        state: &mut State,
    ) -> Self {
        let make = |(words, sign, on_press): (&str, bool, Message)| {
            let content = row::with_capacity(2)
                .push_maybe(sign.then(|| icon(button::link::icon()).size(ICON)))
                .push(text::body(words.to_string()))
                .spacing(theme::spacing().space_xxs)
                .align_y(Alignment::Center);
            Button {
                content: content.into(),
                on_press,
            }
        };
        let mut buttons: Vec<_> = buttons.into_iter().map(make).collect();
        state.trees.resize_with(buttons.len(), Tree::empty);
        for (b, tree) in buttons.iter_mut().zip(&mut state.trees) {
            tree.diff(&mut b.content);
        }
        Bubble { key, row, buttons }
    }
}

/// Where the bubble goes for a row of text: below it, or above it where there is no room; within `area`, or within the
/// window where the area has room for neither. Never on the row itself.
fn place(
    row: Rectangle,
    size: Size,
    area: Rectangle,
    window: Rectangle,
    gap: f32,
) -> Option<Point> {
    let below = row.y + row.height + gap;
    let above = row.y - gap - size.height;
    [area, window].into_iter().find_map(|r| {
        let fits = |y: &f32| *y >= r.y && y + size.height <= r.y + r.height;
        let y = [below, above].into_iter().find(fits)?;
        let x = row.x.min(r.x + r.width - size.width).max(r.x);
        Some(Point::new(x.round(), y.round()))
    })
}

pub(crate) struct Over<'a, 'b, Message> {
    pub bubble: &'b mut Bubble<'a, Message>,
    pub state: &'b mut State,
    /// Where the pointer is in the window, by the events so far.
    pub pointer: &'b mut Option<Point>,
    /// The row and the visible part of the editor, in the window.
    pub row: Rectangle,
    pub area: Rectangle,
    /// For the wheel, where the editor scrolls.
    pub on_action: Option<Rc<dyn Fn(Action) -> Message + 'a>>,
}

impl<Message: Clone + 'static> Over<'_, '_, Message> {
    fn press(&mut self, on: Option<usize>, shell: &mut Shell<'_, Message>) {
        self.state.pressed = on;
        shell.capture_event();
        shell.request_redraw();
    }

    fn release(&mut self, over: Option<usize>, shell: &mut Shell<'_, Message>) {
        if let Some(pressed) = self.state.pressed.take() {
            if over == Some(pressed)
                && let Some(b) = self.bubble.buttons.get(pressed)
            {
                shell.publish(b.on_press.clone());
            }
            shell.capture_event();
            shell.request_redraw();
        }
    }
}

impl<Message: Clone + 'static> overlay::Overlay<Message, Theme, Renderer>
    for Over<'_, '_, Message>
{
    fn layout(&mut self, renderer: &Renderer, bounds: Size) -> layout::Node {
        let space = theme::spacing();
        let pad = f32::from(space.space_xs);
        let limits = layout::Limits::new(Size::ZERO, Size::new(bounds.width - 2.0 * pad, HEIGHT));
        let mut buttons = Vec::with_capacity(self.bubble.buttons.len());
        let mut width = 0.0;
        for (b, tree) in self.bubble.buttons.iter_mut().zip(&mut self.state.trees) {
            let inner = b.content.as_widget_mut().layout(tree, renderer, &limits);
            let size = Size::new(inner.size().width + 2.0 * pad, HEIGHT);
            let y = ((HEIGHT - inner.size().height) / 2.0).round();
            let inner = inner.move_to(Point::new(pad, y));
            let node = layout::Node::with_children(size, vec![inner]);
            buttons.push(node.move_to(Point::new(width, 0.0)));
            width += size.width;
        }
        let size = Size::new(width, HEIGHT);
        let window = Rectangle::with_size(bounds);
        let area = self.area.intersection(&window).unwrap_or_default();
        let gap = space.space_xxxs.into();
        match place(self.row, size, area, window, gap) {
            Some(at) => layout::Node::with_children(size, buttons).move_to(at),
            None => layout::Node::with_children(Size::ZERO, buttons),
        }
    }

    fn update(
        &mut self,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) {
        // All events of a batch come with the last place of the pointer.
        if let Event::Mouse(mouse::Event::CursorMoved { position })
        | Event::Touch(
            touch::Event::FingerPressed { position, .. }
            | touch::Event::FingerMoved { position, .. },
        ) = event
        {
            *self.pointer = Some(*position);
        }
        let at = cursor.position().map(|p| self.pointer.unwrap_or(p));
        let at = at.filter(|p| self.state.ready && layout.bounds().contains(*p));
        let over = at.is_some();
        let button = at.and_then(|p| layout.children().position(|b| b.bounds().contains(p)));
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. })
                if over =>
            {
                self.press(button, shell);
            }
            Event::Mouse(mouse::Event::ButtonPressed(_)) if over => shell.capture_event(),
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerLifted { .. }) => self.release(button, shell),
            Event::Touch(touch::Event::FingerLost { .. }) => self.state.pressed = None,
            Event::Mouse(mouse::Event::WheelScrolled { delta }) if over => {
                if let Some(f) = &self.on_action {
                    shell.publish(f(Action::Scroll(scrolled_by(delta))));
                    shell.capture_event();
                }
            }
            Event::Window(window::Event::RedrawRequested(_)) => self.state.hovered = button,
            _ => {}
        }
        if button != self.state.hovered {
            shell.request_redraw();
        }
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        let bounds = layout.bounds();
        let c = theme.cosmic();
        let look = &c.background(false).component;
        if bounds.width <= 0.0 {
            return;
        }
        let border = Border {
            radius: c.corner_radii.radius_s.into(),
            width: 1.0,
            color: look.divider.into(),
        };
        let quad = |bounds, border| renderer::Quad {
            bounds,
            border,
            ..Default::default()
        };
        renderer.fill_quad(quad(bounds, border), Background::Color(look.base.into()));
        let style = renderer::Style {
            icon_color: look.on.into(),
            text_color: look.on.into(),
            ..*style
        };
        let all = self.bubble.buttons.iter().zip(&self.state.trees);
        for (i, ((b, tree), at)) in all.zip(layout.children()).enumerate() {
            let room = at.bounds().shrink(1.0);
            if i > 0 {
                let line = Rectangle {
                    x: at.bounds().x,
                    width: 1.0,
                    ..room
                };
                let color = Background::Color(look.divider.into());
                renderer.fill_quad(quad(line, Border::default()), color);
            }
            let ground = match (self.state.hovered == Some(i), self.state.pressed) {
                (true, Some(p)) if p == i => Some(look.pressed),
                (true, None) => Some(look.hover),
                _ => None,
            };
            if let Some(ground) = ground {
                let border = Border {
                    radius: c.corner_radii.radius_s.into(),
                    ..Border::default()
                };
                renderer.fill_quad(quad(room, border), Background::Color(ground.into()));
            }
            for inner in at.children() {
                let content = b.content.as_widget();
                content.draw(tree, renderer, theme, &style, inner, cursor, &bounds);
            }
        }
    }

    fn mouse_interaction(
        &self,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
    ) -> mouse::Interaction {
        if self.state.ready && cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
        }
    }

    /// Below what else the app puts over its window.
    fn index(&self) -> f32 {
        0.5
    }
}

/// The part of the editor that is in view, in the window. `viewport` is what is in view of what the editor is in, and
/// `translation` how far that is moved.
pub(crate) fn in_view(
    bounds: Rectangle,
    viewport: &Rectangle,
    translation: Vector,
) -> Option<Rectangle> {
    (bounds + translation).intersection(viewport)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(row: (f32, f32), area: (f32, f32)) -> Option<(f32, f32)> {
        let rect = |x, y, w, h| Rectangle::new(Point::new(x, y), Size::new(w, h));
        let row = rect(row.0, row.1, 50.0, 20.0);
        let area = rect(10.0, area.0, 280.0, area.1);
        let window = rect(0.0, 0.0, 300.0, 200.0);
        place(row, Size::new(100.0, 32.0), area, window, 4.0).map(|p| (p.x, p.y))
    }

    #[test]
    fn it_goes_where_there_is_room_and_never_on_the_row() {
        let tall = (10.0, 150.0);
        assert_eq!(at((40.0, 50.0), tall), Some((40.0, 74.0)));
        // 130 + 20 + 4 + 32 is more than 160.
        assert_eq!(at((40.0, 130.0), tall), Some((40.0, 94.0)));
        // Moved in at the right and at the left.
        assert_eq!(at((250.0, 50.0), tall), Some((190.0, 74.0)));
        assert_eq!(at((-30.0, 50.0), tall), Some((10.0, 74.0)));
        // An editor of one row: below it, or above it at the foot of the window.
        assert_eq!(at((40.0, 58.0), (50.0, 36.0)), Some((40.0, 82.0)));
        assert_eq!(at((40.0, 170.0), (162.0, 36.0)), Some((40.0, 134.0)));
    }
}
