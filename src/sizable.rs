//! A picture of a note: a double click opens it, and its lower right corner makes it larger or smaller.

use cosmic::iced::advanced::mouse::{Click, click};
use cosmic::iced::advanced::widget::{Tree, Widget, tree};
use cosmic::iced::advanced::{Clipboard, Layout, Renderer as _, Shell, layout, renderer, text};
use cosmic::iced::keyboard::{self, key};
use cosmic::iced::widget::image::Handle;
use cosmic::iced::{
    Border, Color, ContentFit, Event, Length, Pixels, Point, Rectangle, Size, alignment, mouse,
    touch, window,
};
use cosmic::{Element, Renderer, Theme, widget};
use cosmic_ext_parts::transfer::{self, Load};

/// The narrowest a picture is dragged.
const LEAST: f32 = 48.0;
/// The room to press the handle in, inwards from the corner.
const PRESS: f32 = 24.0;
/// The two lines drawn there: how long and wide they are, and how far from the edges of the picture.
const MARK: f32 = 16.0;
const LINE: f32 = 3.0;
const INSET: f32 = 5.0;
/// This near to its own size a dragged picture takes it.
const SNAP: f32 = 8.0;

type OnSize<'a, Message> = Box<dyn Fn(Option<u32>) -> Message + 'a>;

pub struct Sizable<'a, Message> {
    picture: Element<'a, Message>,
    handle: Handle,
    width: Option<u32>,
    on_size: Option<OnSize<'a, Message>>,
    on_open: Option<Message>,
}

impl<'a, Message: 'a> Sizable<'a, Message> {
    /// `width` is the one written in the note; without one a picture is as wide as it is itself. It is never drawn
    /// wider than there is room.
    pub fn new(handle: &Handle, width: Option<u32>) -> Self {
        let picture = widget::image(handle.clone())
            .content_fit(ContentFit::Fill)
            .width(Length::Fill)
            .height(Length::Fill);
        Self {
            picture: picture.into(),
            handle: handle.clone(),
            width,
            on_size: None,
            on_open: None,
        }
    }

    /// Lets the picture be dragged. Sends the new width once the drag has ended, `None` for its own size.
    pub fn on_size(mut self, f: impl Fn(Option<u32>) -> Message + 'a) -> Self {
        self.on_size = Some(Box::new(f));
        self
    }

    /// Lets the picture be dragged out of `window` by anything but its corner, as soon as a press moves. `unselect` is
    /// sent as the drag starts, for a picture in a text, which has followed the press that far.
    pub fn on_drag(
        mut self,
        window: Option<window::Id>,
        unselect: Option<Message>,
        load: impl Fn() -> Option<Load> + 'a,
    ) -> Self
    where
        Message: Clone + 'static,
    {
        let source = transfer::source(self.picture, window, load).at_once();
        self.picture = match unselect {
            Some(message) => source.on_start(message).into(),
            None => source.into(),
        };
        self
    }

    /// Sent for a double click anywhere on the picture but the corner that drags it.
    pub fn on_open(mut self, message: Message) -> Self {
        self.on_open = Some(message);
        self
    }
}

#[derive(Clone, Copy)]
struct Drag {
    from: Point,
    /// The size at the press, the width now, and the one the picture has by itself in this room.
    size: Size,
    width: f32,
    own: f32,
    most: f32,
}

impl Drag {
    /// The corner stays as near to the pointer as the picture's proportions allow.
    fn follow(&mut self, at: Point) {
        let Size { width, height } = self.size;
        let by = at - self.from;
        let part = (by.x * width + by.y * height) / (width * width + height * height);
        let wide = (width * (1.0 + part)).clamp(LEAST.min(self.most), self.most);
        self.width = if (wide - self.own).abs() <= SNAP {
            self.own
        } else {
            wide.round()
        };
    }

    fn result(&self) -> Option<u32> {
        (self.width != self.own).then_some(self.width as u32)
    }
}

#[derive(Default)]
struct State {
    drag: Option<Drag>,
    over: bool,
    click: Option<Click>,
    /// The last press beside the corner, and whether the release after it is the end of a double click.
    body_click: Option<Click>,
    opened: bool,
    /// A press beside the corner is held: the one that may become a drag out.
    held: bool,
    /// The width of the picture by itself in the room it has, and the room.
    own: f32,
    most: f32,
}

fn corner(bounds: Rectangle, side: f32) -> Rectangle {
    let side = side.min(bounds.width).min(bounds.height);
    Rectangle::new(
        Point::new(
            bounds.x + bounds.width - side,
            bounds.y + bounds.height - side,
        ),
        Size::new(side, side),
    )
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Sizable<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.picture)]
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.picture));
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        use cosmic::iced::advanced::image::Renderer as _;
        let real = renderer.measure_image(&self.handle).unwrap_or_default();
        let real = Size::new(real.width.max(1) as f32, real.height.max(1) as f32);
        let state = tree.state.downcast_mut::<State>();
        state.most = limits.max().width;
        state.own = real.width.min(state.most);
        let width = match (state.drag, self.width) {
            (Some(drag), _) => drag.width,
            (None, Some(width)) => width as f32,
            (None, None) => state.own,
        };
        let width = width.min(state.most).max(1.0);
        let size = Size::new(width, (width * real.height / real.width).max(1.0));
        let node = self.picture.as_widget_mut().layout(
            &mut tree.children[0],
            renderer,
            &layout::Limits::new(size, size),
        );
        layout::Node::with_children(size, vec![node])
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
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        let pressed = matches!(
            event,
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
        );
        if pressed {
            let beside = |at| !(self.on_size.is_some() && corner(bounds, PRESS).contains(at));
            state.held = cursor.position_over(bounds).is_some_and(beside);
        }
        // What the drag out begins in hears of such a press alone, so that resizing never becomes one.
        if state.held
            && let Some(inner) = layout.children().next()
        {
            let inner = inner.with_virtual_offset(layout.virtual_offset());
            self.picture.as_widget_mut().update(
                &mut tree.children[0],
                event,
                inner,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
        if matches!(
            event,
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
        ) {
            state.held = false;
        }
        if let Some(on_open) = &self.on_open {
            match event {
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                | Event::Touch(touch::Event::FingerPressed { .. }) => {
                    let beside = cursor.position().filter(|at| {
                        bounds.contains(*at)
                            && !(self.on_size.is_some() && corner(bounds, PRESS).contains(*at))
                    });
                    state.opened = false;
                    if let Some(at) = beside {
                        // The first press is left to what the picture is in.
                        let click = Click::new(at, mouse::Button::Left, state.body_click);
                        state.body_click = Some(click);
                        if click.kind() == click::Kind::Double {
                            state.opened = true;
                            shell.publish(on_open.clone());
                            shell.capture_event();
                            return;
                        }
                    }
                }
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                | Event::Touch(touch::Event::FingerLifted { .. })
                    if state.opened =>
                {
                    state.opened = false;
                    shell.capture_event();
                    return;
                }
                _ => {}
            }
        }
        let Some(on_size) = &self.on_size else {
            return;
        };
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. }) => {
                let Some(at) = cursor
                    .position()
                    .filter(|at| corner(bounds, PRESS).contains(*at))
                else {
                    return;
                };
                shell.capture_event();
                let click = Click::new(at, mouse::Button::Left, state.click);
                state.click = Some(click);
                if click.kind() == click::Kind::Double {
                    state.drag = None;
                    if self.width.is_some() {
                        shell.publish(on_size(None));
                    }
                    return;
                }
                state.drag = Some(Drag {
                    from: at,
                    size: bounds.size(),
                    width: bounds.width,
                    own: state.own,
                    most: state.most,
                });
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::CursorMoved { .. })
            | Event::Touch(touch::Event::FingerMoved { .. }) => {
                if let (Some(drag), Some(at)) = (&mut state.drag, cursor.land().position()) {
                    let before = drag.width;
                    // A press that does not move leaves a size that is not a whole number alone.
                    if at != drag.from {
                        drag.follow(at);
                    }
                    if drag.width != before {
                        shell.invalidate_layout();
                        shell.request_redraw();
                    }
                    shell.capture_event();
                    return;
                }
                let over = cursor.is_over(bounds);
                if over != state.over {
                    state.over = over;
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerLifted { .. }) => {
                let Some(drag) = state.drag.take() else {
                    return;
                };
                if drag.width != drag.size.width && drag.result() != self.width {
                    shell.publish(on_size(drag.result()));
                }
                state.over = cursor.is_over(bounds);
                shell.capture_event();
                shell.invalidate_layout();
                shell.request_redraw();
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(key::Named::Escape),
                ..
            })
            | Event::Touch(touch::Event::FingerLost { .. })
            | Event::Window(window::Event::Unfocused)
                if state.drag.is_some() =>
            {
                state.drag = None;
                // The editor has to hear of the others too.
                if matches!(event, Event::Keyboard(_)) {
                    shell.capture_event();
                }
                shell.invalidate_layout();
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::CursorLeft) if state.over && state.drag.is_none() => {
                state.over = false;
                shell.request_redraw();
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<State>();
        let on_corner = || cursor.is_over(corner(layout.bounds(), PRESS));
        if self.on_size.is_some() && (state.drag.is_some() || on_corner()) {
            mouse::Interaction::ResizingDiagonallyDown
        } else {
            mouse::Interaction::default()
        }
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
        let bounds = layout.bounds();
        if let Some(inner) = layout.children().next() {
            self.picture.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                inner,
                cursor,
                viewport,
            );
        }
        let state = tree.state.downcast_ref::<State>();
        if self.on_size.is_none() || !(state.drag.is_some() || state.over) {
            return;
        }
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let cosmic = theme.cosmic();
        renderer.with_layer(clip, |renderer| {
            let quad = |bounds: Rectangle, border: Border| renderer::Quad {
                bounds,
                border,
                ..renderer::Quad::default()
            };
            let mark = corner(bounds, MARK + INSET);
            let (right, bottom) = (mark.x + MARK, mark.y + MARK);
            // White with a dark edge, so that it shows on any picture.
            for (edge, color) in [
                (1.5, Color::from_rgba(0.0, 0.0, 0.0, 0.7)),
                (0.0, Color::WHITE),
            ] {
                for (width, height) in [(MARK, LINE), (LINE, MARK)] {
                    let line = Rectangle::new(
                        Point::new(right - width, bottom - height),
                        Size::new(width, height),
                    );
                    let round = Border {
                        radius: (LINE / 2.0 + edge).into(),
                        ..Border::default()
                    };
                    renderer.fill_quad(quad(line.expand(edge), round), color);
                }
            }
            let Some(drag) = state.drag else { return };
            let words = (drag.width as u32).to_string();
            let label = Size::new(8.0 * words.len() as f32 + 14.0, 22.0);
            if bounds.width < label.width + 2.0 * PRESS || bounds.height < label.height + PRESS {
                return;
            }
            let place = Rectangle::new(
                Point::new(
                    bounds.x + bounds.width - PRESS - 4.0 - label.width,
                    bounds.y + bounds.height - label.height - 6.0,
                ),
                label,
            );
            let round = Border {
                radius: cosmic.corner_radii.radius_s.into(),
                ..Border::default()
            };
            renderer.fill_quad(quad(place, round), Color::from(cosmic.bg_color()));
            text::Renderer::fill_text(
                renderer,
                text::Text {
                    content: words,
                    bounds: label,
                    size: Pixels(13.0),
                    line_height: text::LineHeight::default(),
                    font: cosmic::font::default(),
                    align_x: text::Alignment::Center,
                    align_y: alignment::Vertical::Center,
                    shaping: text::Shaping::Basic,
                    wrapping: text::Wrapping::None,
                    ellipsize: text::Ellipsize::None,
                },
                place.center(),
                Color::from(cosmic.on_bg_color()),
                clip,
            );
        });
    }
}

impl<'a, Message: Clone + 'a> From<Sizable<'a, Message>> for Element<'a, Message> {
    fn from(sizable: Sizable<'a, Message>) -> Self {
        Element::new(sizable)
    }
}
