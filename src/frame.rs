//! What a card draws around its parts: a picture that covers its place is cut to it, and the card's edge lies over
//! the picture, with round corners and the border.

use cosmic::iced::advanced::layout::{Limits, Node};
use cosmic::iced::advanced::widget::{Operation, Tree};
use cosmic::iced::advanced::{Clipboard, Layout, Renderer as _, Shell, Widget, overlay, renderer};
use cosmic::iced::core::clipboard::DndDestinationRectangles;
use cosmic::iced::{Border, Color, Event, Length, Rectangle, Size, Vector, mouse};
use cosmic::{Element, Renderer, Theme};

use notes_core::NoteColor;

use crate::app::Message;

pub struct Frame {
    card: Element<'static, Message>,
    selected: bool,
    color: Option<NoteColor>,
}

impl Frame {
    pub fn new(card: Element<'static, Message>, selected: bool, color: Option<NoteColor>) -> Self {
        Frame {
            card,
            selected,
            color,
        }
    }
}

impl Widget<Message, Theme, Renderer> for Frame {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(self.card.as_widget())]
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.card));
    }

    fn size(&self) -> Size<Length> {
        self.card.as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let widget = self.card.as_widget_mut();
        widget.layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let widget = self.card.as_widget_mut();
        widget.operate(&mut tree.children[0], layout, renderer, operation);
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
        self.card.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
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
        let widget = self.card.as_widget();
        widget.mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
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
        let widget = self.card.as_widget();
        widget.draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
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
        let widget = self.card.as_widget_mut();
        widget.overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }

    fn drag_destinations(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        places: &mut DndDestinationRectangles,
    ) {
        let widget = self.card.as_widget();
        widget.drag_destinations(&tree.children[0], layout, renderer, places);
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
