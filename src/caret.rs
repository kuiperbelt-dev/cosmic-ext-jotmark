//! Where the editor's caret is. The editor says so only to the input method, so this wraps it, reads that
//! request and reports each change.

use cosmic::iced::advanced::widget::{Operation, Tree, Widget, tree};
use cosmic::iced::advanced::{Clipboard, InputMethod, Layout, Shell, layout, overlay, renderer};
use cosmic::iced::{Event, Length, Point, Rectangle, Size, Vector, mouse, window};
use cosmic::{Element, Renderer, Theme};

/// The caret's line inside the wrapped area, and the size of that area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Caret {
    pub x: f32,
    pub top: f32,
    pub bottom: f32,
    pub area: Size,
}

/// The room a popup wants below the caret before it goes above it instead.
const ROOM: f32 = 280.0;

/// Where a popup of `width` goes: its left edge, then either its top edge from the top of the area or, above
/// the caret, its bottom edge from the bottom.
pub fn popup_place(c: Caret, width: f32) -> (f32, Result<f32, f32>) {
    let left = c.x.min(c.area.width - width).max(0.0);
    let below = c.area.height - c.bottom;
    let y = if below >= ROOM || below >= c.top {
        Ok(c.bottom + 4.0)
    } else {
        Err(c.area.height - c.top + 4.0)
    };
    (left, y)
}

pub struct CaretProbe<'a, Message> {
    content: Element<'a, Message>,
    on_change: fn(Option<Caret>) -> Message,
}

impl<'a, Message> CaretProbe<'a, Message> {
    pub fn new(
        content: impl Into<Element<'a, Message>>,
        on_change: fn(Option<Caret>) -> Message,
    ) -> Self {
        Self {
            content: content.into(),
            on_change,
        }
    }
}

#[derive(Default)]
struct Last(Option<Caret>);

impl<Message> Widget<Message, Theme, Renderer> for CaretProbe<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Last>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Last::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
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
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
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
        let asked_before = matches!(shell.input_method(), InputMethod::Enabled { .. });
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        // The request is made while drawing a frame and at no other time.
        if !matches!(event, Event::Window(window::Event::RedrawRequested(_))) {
            return;
        }
        let bounds = layout.bounds();
        let now = match shell.input_method() {
            InputMethod::Enabled { cursor, .. } if !asked_before => {
                let origin: Point = bounds.position();
                Some(Caret {
                    x: cursor.x - origin.x,
                    top: cursor.y - origin.y,
                    bottom: cursor.y + cursor.height - origin.y,
                    area: bounds.size(),
                })
            }
            _ => None,
        };
        let last = tree.state.downcast_mut::<Last>();
        if last.0 != now {
            last.0 = now;
            shell.publish((self.on_change)(now));
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn overlay<'a>(
        &'a mut self,
        tree: &'a mut Tree,
        layout: Layout<'a>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'a, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }

    fn drag_destinations(
        &self,
        state: &Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        dnd_rectangles: &mut cosmic::iced::core::clipboard::DndDestinationRectangles,
    ) {
        self.content.as_widget().drag_destinations(
            &state.children[0],
            layout,
            renderer,
            dnd_rectangles,
        );
    }
}

impl<'a, Message: 'a> From<CaretProbe<'a, Message>> for Element<'a, Message> {
    fn from(probe: CaretProbe<'a, Message>) -> Self {
        Element::new(probe)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, top: f32) -> Caret {
        Caret {
            x,
            top,
            bottom: top + 20.0,
            area: Size::new(600.0, 500.0),
        }
    }

    #[test]
    fn the_popup_goes_under_the_caret_and_stays_inside_the_area() {
        assert_eq!(popup_place(at(50.0, 40.0), 340.0), (50.0, Ok(64.0)));
        // Near the right edge it moves left; near the bottom it goes above the line.
        assert_eq!(popup_place(at(590.0, 460.0), 340.0), (260.0, Err(44.0)));
        // Little room below, but less above.
        assert_eq!(popup_place(at(0.0, 100.0), 340.0), (0.0, Ok(124.0)));
    }
}
