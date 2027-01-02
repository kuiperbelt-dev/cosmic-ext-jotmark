//! What a card draws around its parts: a picture that covers its place is cut to it, and the card's edge lies over
//! the picture, with round corners and the border. A button over the card shows while the pointer is on the card.

use cosmic::iced::advanced::layout::{Limits, Node};
use cosmic::iced::advanced::widget::{Operation, Tree};
use cosmic::iced::advanced::{Clipboard, Layout, Renderer as _, Shell, Widget, overlay, renderer};
use cosmic::iced::core::clipboard::DndDestinationRectangles;
use cosmic::iced::{Border, Color, Event, Length, Point, Rectangle, Size, Vector, mouse};
use cosmic::{Element, Renderer, Theme};

use notes_core::NoteColor;

use crate::app::Message;

pub struct Frame {
    /// The card, and then the button where there is one.
    parts: Vec<Element<'static, Message>>,
    selected: bool,
    color: Option<NoteColor>,
    /// How far the button is from the top, and from the right.
    corner: (f32, f32),
}

impl Frame {
    pub fn new(card: Element<'static, Message>, selected: bool, color: Option<NoteColor>) -> Self {
        Frame {
            parts: vec![card],
            selected,
            color,
            corner: (0.0, 0.0),
        }
    }

    /// `button` at the card's right side. It is there while the pointer is on the card or the card is selected. The
    /// keyboard does not stop at it: what it opens is in the window's menus too.
    pub fn more(mut self, button: Element<'static, Message>, top: f32, right: f32) -> Self {
        self.parts.truncate(1);
        self.parts.push(button);
        self.corner = (top, right);
        self
    }

    fn shows_more(&self, layout: Layout<'_>, cursor: mouse::Cursor) -> bool {
        self.parts.len() > 1 && (self.selected || cursor.is_over(layout.bounds()))
    }
}

/// Where part `i` of the card at `layout` is.
fn part(layout: Layout<'_>, i: usize) -> Layout<'_> {
    layout.child(i).with_virtual_offset(layout.virtual_offset())
}

impl Widget<Message, Theme, Renderer> for Frame {
    fn children(&self) -> Vec<Tree> {
        self.parts
            .iter()
            .map(|p| Tree::new(p.as_widget()))
            .collect()
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(&mut self.parts);
    }

    fn size(&self) -> Size<Length> {
        self.parts[0].as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let mut nodes = Vec::with_capacity(self.parts.len());
        for (p, tree) in self.parts.iter_mut().zip(&mut tree.children) {
            nodes.push(p.as_widget_mut().layout(tree, renderer, limits));
        }
        let size = nodes[0].size();
        if let Some(more) = nodes.get_mut(1) {
            let x = size.width - more.size().width - self.corner.1;
            more.move_to_mut(Point::new(x, self.corner.0));
        }
        Node::with_children(size, nodes)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let widget = self.parts[0].as_widget_mut();
        widget.operate(&mut tree.children[0], part(layout, 0), renderer, operation);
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
        // The button lies on top, so it is asked first.
        for i in (0..self.parts.len()).rev() {
            self.parts[i].as_widget_mut().update(
                &mut tree.children[i],
                event,
                part(layout, i),
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
            if shell.is_event_captured() {
                return;
            }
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
        let widget = self.parts[0].as_widget();
        widget.mouse_interaction(
            &tree.children[0],
            part(layout, 0),
            cursor,
            viewport,
            renderer,
        )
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
        let widget = self.parts[0].as_widget();
        widget.draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            part(layout, 0),
            cursor,
            viewport,
        );
        let bounds = layout.bounds();
        let Some(seen) = bounds.intersection(viewport) else {
            return;
        };
        let c = theme.cosmic();
        let radius = c.corner_radii.radius_m;
        let wide = radius[0];
        // A layer of its own lies over pictures.
        renderer.with_layer(seen, |renderer| {
            // A ring around the card, of which only the corners fall within it.
            if wide > 0.0 {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: bounds.expand(wide),
                        border: Border {
                            radius: radius.map(|r| r + wide).into(),
                            width: wide,
                            color: c.bg_color().into(),
                        },
                        ..renderer::Quad::default()
                    },
                    Color::TRANSPARENT,
                );
            }
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    border: Border {
                        radius: radius.into(),
                        width: if self.selected || self.color.is_some() {
                            2.0
                        } else {
                            1.0
                        },
                        color: match self.color {
                            Some(color) => crate::colors::shade(color, theme),
                            None if self.selected => c.accent.base.into(),
                            None => c.primary(false).divider.into(),
                        },
                    },
                    ..renderer::Quad::default()
                },
                Color::TRANSPARENT,
            );
            if self.shows_more(layout, cursor) {
                self.parts[1].as_widget().draw(
                    &tree.children[1],
                    renderer,
                    theme,
                    style,
                    part(layout, 1),
                    cursor,
                    viewport,
                );
            }
        });
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let parts = self.parts.iter_mut().zip(&mut tree.children).enumerate();
        let over: Vec<_> = parts
            .filter_map(|(i, (p, tree))| {
                let layout = part(layout, i);
                let widget = p.as_widget_mut();
                widget.overlay(tree, layout, renderer, viewport, translation)
            })
            .collect();
        (!over.is_empty()).then(|| overlay::Group::with_children(over).overlay())
    }

    fn drag_destinations(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        places: &mut DndDestinationRectangles,
    ) {
        let widget = self.parts[0].as_widget();
        widget.drag_destinations(&tree.children[0], part(layout, 0), renderer, places);
    }
}

impl From<Frame> for Element<'static, Message> {
    fn from(frame: Frame) -> Self {
        Element::new(frame)
    }
}

/// A picture that covers its place reaches past it, and the software renderer cuts a picture only at a layer.
pub struct Cut {
    picture: Element<'static, Message>,
}

impl Cut {
    pub fn new(picture: Element<'static, Message>) -> Self {
        Cut { picture }
    }
}

impl Widget<Message, Theme, Renderer> for Cut {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(self.picture.as_widget())]
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.picture));
    }

    fn size(&self) -> Size<Length> {
        self.picture.as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let widget = self.picture.as_widget_mut();
        widget.layout(&mut tree.children[0], renderer, limits)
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
        let Some(seen) = layout.bounds().intersection(viewport) else {
            return;
        };
        renderer.with_layer(seen, |renderer| {
            let widget = self.picture.as_widget();
            widget.draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout,
                cursor,
                &seen,
            );
        });
    }
}

impl From<Cut> for Element<'static, Message> {
    fn from(cut: Cut) -> Self {
        Element::new(cut)
    }
}
