//! Dragging a note to another place in the list or among the cards. Each row and card is a [`Spot`], which says
//! where a dragged note would land and draws a line there. The line and the drop both read [`Sort`], so a note
//! lands where it was shown. [`area`] takes the drop.

use std::cell::RefCell;
use std::rc::Rc;

use cosmic::iced::advanced::layout::{Limits, Node};
use cosmic::iced::advanced::widget::{Operation, Tree};
use cosmic::iced::advanced::{Clipboard, Layout, Shell, Widget, overlay, renderer};
use cosmic::iced::clipboard::dnd::{DndEvent, OfferEvent};
use cosmic::iced::core::clipboard::DndDestinationRectangles;
use cosmic::iced::{Border, Color, Event, Length, Point, Rectangle, Size, Vector, mouse, window};
use cosmic::widget::dnd_destination::DndDestination;
use cosmic::{Element, Renderer, Theme};

use crate::app::{Message, NoteDrag};

/// The id of the one place that takes the drop.
const AREA: u64 = 0x4a4f_5400_0000_0001;
/// The page scrolls while the pointer is this near its upper or lower edge.
const EDGE: f32 = 40.0;
/// How thick the line is.
const LINE: f32 = 3.0;

/// The drag that is under way.
#[derive(Debug, Default)]
pub struct Drag {
    /// The dragged note, and whether it is pinned.
    pub dragged: Option<(String, bool)>,
    /// The note it would land beside, and whether behind it.
    pub at: Option<(String, bool)>,
    /// The pointer, in the window.
    pub(crate) point: Point,
    /// -1 near the upper edge of the page, 1 near the lower, else 0.
    pub edge: i8,
    /// Let go: what is shown stands until the drop arrives.
    dropped: bool,
}

pub type Sort = Rc<RefCell<Drag>>;

impl Drag {
    pub fn start(&mut self, dragged: Option<(String, bool)>) {
        *self = Drag {
            dragged,
            ..Drag::default()
        };
    }

    /// The pointer is at `self.point`: if the note `rel` is under it, says where the dragged one would land.
    /// A drag does not cross the edge of the pinned notes, and a note does not land beside itself.
    pub(crate) fn claim(&mut self, rel: &str, pinned: bool, spot: Rectangle, page: Rectangle) {
        let Some((dragged, is_pinned)) = &self.dragged else {
            return;
        };
        if !spot.contains(self.point) || !page.contains(self.point) {
            return;
        }
        self.at = (dragged != rel && *is_pinned == pinned).then(|| {
            // Cards beside each other take a note left or right of them, others above or below.
            let after = if side_by_side(spot, page) {
                self.point.x > spot.center_x()
            } else {
                self.point.y > spot.center_y()
            };
            (rel.to_string(), after)
        });
    }
}

fn side_by_side(spot: Rectangle, page: Rectangle) -> bool {
    spot.width * 1.5 < page.width
}

/// -1, 0 or 1: how the page scrolls with the pointer at `point`.
fn edge_of(point: Point, page: Rectangle) -> i8 {
    if !page.contains(point) {
        0
    } else if point.y < page.y + EDGE {
        -1
    } else if point.y > page.y + page.height - EDGE {
        1
    } else {
        0
    }
}

/// `page` with its notes, which takes a dragged note where its line shows.
pub fn area<'a>(page: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    DndDestination::for_data::<NoteDrag>(page, |note, _| Message::SortDrop(note))
        .drag_id(AREA)
        .into()
}

/// The row or card of the note `rel`.
pub struct Spot {
    element: Element<'static, Message>,
    rel: String,
    pinned: bool,
    sort: Sort,
}

impl Spot {
    pub fn around(
        element: Element<'static, Message>,
        rel: &str,
        pinned: bool,
        sort: Sort,
    ) -> Element<'static, Message> {
        Element::new(Spot {
            element,
            rel: rel.to_string(),
            pinned,
            sort,
        })
    }

    fn follow(
        &self,
        event: &Event,
        shell: &mut Shell<'_, Message>,
        spot: Rectangle,
        page: Rectangle,
    ) {
        let mut drag = self.sort.borrow_mut();
        if drag.dragged.is_none() {
            return;
        }
        let before = (drag.at.clone(), drag.edge);
        match event {
            Event::Dnd(DndEvent::Offer(id, offer)) => match offer {
                OfferEvent::Enter { x, y, .. } | OfferEvent::Motion { x, y }
                    if *id == Some(u128::from(AREA)) =>
                {
                    drag.dropped = false;
                    drag.point = Point::new(*x as f32, *y as f32);
                    drag.edge = edge_of(drag.point, page);
                    drag.claim(&self.rel, self.pinned, spot, page);
                }
                OfferEvent::Drop if *id == Some(u128::from(AREA)) => {
                    drag.dropped = true;
                    drag.edge = 0;
                }
                // Outside the notes nothing is shown, and letting go there changes nothing.
                OfferEvent::Enter { .. }
                | OfferEvent::Motion { .. }
                | OfferEvent::Leave
                | OfferEvent::LeaveDestination
                    if !drag.dropped =>
                {
                    drag.at = None;
                    drag.edge = 0;
                }
                _ => return,
            },
            // The page may have scrolled under a pointer that rests.
            Event::Window(window::Event::RedrawRequested(_)) if drag.edge != 0 => {
                drag.claim(&self.rel, self.pinned, spot, page);
            }
            _ => return,
        }
        if drag.edge != before.1 {
            shell.publish(Message::SortEdge(drag.edge));
        }
        if drag.at != before.0 || drag.edge != before.1 {
            shell.request_redraw();
        }
    }
}

/// Where a layout stands in the window: inside a page that scrolls, layouts are placed as if it had not.
fn in_window(r: Rectangle, offset: Vector) -> Rectangle {
    Rectangle {
        x: r.x - offset.x,
        y: r.y - offset.y,
        ..r
    }
}

impl Widget<Message, Theme, Renderer> for Spot {
    fn tag(&self) -> cosmic::iced::advanced::widget::tree::Tag {
        self.element.as_widget().tag()
    }

    fn state(&self) -> cosmic::iced::advanced::widget::tree::State {
        self.element.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.element.as_widget().children()
    }

    fn diff(&mut self, tree: &mut Tree) {
        self.element.as_widget_mut().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        self.element.as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        self.element.as_widget_mut().layout(tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.element
            .as_widget_mut()
            .operate(tree, layout, renderer, operation);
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
        self.element.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
        let offset = layout.virtual_offset();
        let spot = in_window(layout.bounds(), offset);
        self.follow(event, shell, spot, in_window(*viewport, offset));
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.element
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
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
        self.element
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
        let drag = self.sort.borrow();
        let Some((_, after)) = drag.at.as_ref().filter(|(rel, _)| *rel == self.rel) else {
            return;
        };
        let b = layout.bounds();
        let line = if side_by_side(b, *viewport) {
            let x = if *after { b.x + b.width - LINE } else { b.x };
            Rectangle {
                x,
                width: LINE,
                ..b
            }
        } else {
            let y = if *after { b.y + b.height - LINE } else { b.y };
            Rectangle {
                y,
                height: LINE,
                ..b
            }
        };
        let color: Color = theme.cosmic().accent.base.into();
        // A layer of its own: a card's picture would else lie over the line.
        renderer::Renderer::with_layer(renderer, *viewport, |renderer| {
            renderer::Renderer::fill_quad(
                renderer,
                renderer::Quad {
                    bounds: line,
                    border: Border {
                        radius: (LINE / 2.0).into(),
                        ..Border::default()
                    },
                    ..renderer::Quad::default()
                },
                color,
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
        self.element
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
    }

    fn drag_destinations(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        places: &mut DndDestinationRectangles,
    ) {
        self.element
            .as_widget()
            .drag_destinations(tree, layout, renderer, places);
    }
}
