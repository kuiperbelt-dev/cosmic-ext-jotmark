//! A part of the window that is built and laid out again only when what it shows has changed. The window's view is
//! made anew after every message, which for a list of thousands of rows costs far more than the message itself.

use cosmic::iced::advanced::layout::{Limits, Node};
use cosmic::iced::advanced::widget::operation::Focusable;
use cosmic::iced::advanced::widget::{Id, Operation, Tree, tree};
use cosmic::iced::advanced::{Clipboard, Layout, Shell, Widget, overlay, renderer};
use cosmic::iced::core::clipboard::DndDestinationRectangles;
use cosmic::iced::{Event, Length, Rectangle, Size, Vector, mouse, window};
use cosmic::{Element, Renderer, Theme};

type Build<'a, M> = Box<dyn FnOnce() -> Element<'static, M> + 'a>;

pub struct Kept<'a, M> {
    key: u64,
    build: Option<Build<'a, M>>,
}

/// What `build` makes, as wide as there is room and as high as it is. It is kept as long as `key` stays the same, so
/// `key` has to change with everything that `build` reads.
pub fn kept<'a, M: 'static>(
    key: u64,
    build: impl FnOnce() -> Element<'static, M> + 'a,
) -> Kept<'a, M> {
    Kept {
        key,
        build: Some(Box::new(build)),
    }
}

struct Shown<M> {
    element: Element<'static, M>,
    /// The states of the widgets in it. They are not among the window's own, which are taken apart and put together
    /// again for every view.
    tree: Tree,
    node: Node,
}

struct State<M> {
    key: u64,
    /// The width and height it was laid out for.
    limits: Option<Limits>,
    shown: Option<Shown<M>>,
}

/// Where the parts are in the window.
fn within<'b>(node: &'b Node, layout: Layout<'_>) -> Layout<'b> {
    let at = layout.position();
    Layout::with_offset(Vector::new(at.x, at.y), node).with_virtual_offset(layout.virtual_offset())
}

impl<M: 'static> Kept<'_, M> {
    fn state(tree: &Tree) -> Option<&Shown<M>> {
        tree.state.downcast_ref::<State<M>>().shown.as_ref()
    }
}

impl<M: 'static> Widget<M, Theme, Renderer> for Kept<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State<M>>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::<M> {
            key: self.key,
            limits: None,
            shown: None,
        })
    }

    fn diff(&mut self, _: &mut Tree) {}

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let state = tree.state.downcast_mut::<State<M>>();
        if (state.key != self.key || state.shown.is_none())
            && let Some(build) = self.build.take()
        {
            let mut element = build();
            let mut tree = match state.shown.take() {
                Some(old) => old.tree,
                None => Tree::new(element.as_widget()),
            };
            tree.diff(element.as_widget_mut());
            state.key = self.key;
            state.limits = None;
            state.shown = Some(Shown {
                element,
                tree,
                node: Node::default(),
            });
        }
        let Some(shown) = &mut state.shown else {
            return Node::default();
        };
        if state.limits.as_ref() != Some(limits) {
            let widget = shown.element.as_widget_mut();
            shown.node = widget.layout(&mut shown.tree, renderer, limits);
            state.limits = Some(*limits);
        }
        Node::new(shown.node.size())
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        if let Some(s) = &mut tree.state.downcast_mut::<State<M>>().shown {
            let layout = within(&s.node, layout);
            let widget = s.element.as_widget_mut();
            widget.operate(&mut s.tree, layout, renderer, operation);
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State<M>>();
        if let Some(s) = &mut state.shown {
            let layout = within(&s.node, layout);
            s.element.as_widget_mut().update(
                &mut s.tree,
                event,
                layout,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
        if shell.is_layout_invalid() {
            state.limits = None;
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
        Self::state(tree).map_or(mouse::Interaction::None, |s| {
            let layout = within(&s.node, layout);
            let widget = s.element.as_widget();
            widget.mouse_interaction(&s.tree, layout, cursor, viewport, renderer)
        })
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
        if let Some(s) = Self::state(tree) {
            let layout = within(&s.node, layout);
            let widget = s.element.as_widget();
            widget.draw(&s.tree, renderer, theme, style, layout, cursor, viewport);
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        let s = tree.state.downcast_mut::<State<M>>().shown.as_mut()?;
        let layout = within(&s.node, layout);
        let widget = s.element.as_widget_mut();
        widget.overlay(&mut s.tree, layout, renderer, viewport, translation)
    }

    fn drag_destinations(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        places: &mut DndDestinationRectangles,
    ) {
        if let Some(s) = Self::state(tree) {
            let layout = within(&s.node, layout);
            let widget = s.element.as_widget();
            widget.drag_destinations(&s.tree, layout, renderer, places);
        }
    }
}

impl<'a, M: 'static> From<Kept<'a, M>> for Element<'a, M> {
    fn from(kept: Kept<'a, M>) -> Self {
        Element::new(kept)
    }
}

/// A stretch of a long list, which is left alone by what cannot concern it while it is out of view: frames, and keys
/// unless one of its parts has the keyboard. With thousands of rows, asking each of them at every key is slow.
pub struct Stretch<'a, M> {
    element: Element<'a, M>,
}

pub fn stretch<'a, M: 'static>(element: impl Into<Element<'a, M>>) -> Stretch<'a, M> {
    Stretch {
        element: element.into(),
    }
}

#[derive(Default)]
struct Attention {
    /// One of its parts has the keyboard.
    keyboard: bool,
    /// One of its parts had something lying over the window, such as a menu.
    over: bool,
}

/// Finds out whether a part has the keyboard.
struct HasKeyboard(bool);

impl Operation for HasKeyboard {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
        self.0 |= state.is_focused();
    }
}

impl<M: 'static> Stretch<'_, M> {
    fn look_for_keyboard(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer) {
        let mut found = HasKeyboard(false);
        let widget = self.element.as_widget_mut();
        widget.operate(&mut tree.children[0], layout, renderer, &mut found);
        tree.state.downcast_mut::<Attention>().keyboard = found.0;
    }
}

impl<M: 'static> Widget<M, Theme, Renderer> for Stretch<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Attention>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Attention::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(self.element.as_widget())]
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.children[0].diff(self.element.as_widget_mut());
        // Its parts may be others now. The next key asks them.
        tree.state.downcast_mut::<Attention>().keyboard = true;
    }

    fn size(&self) -> Size<Length> {
        self.element.as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let widget = self.element.as_widget_mut();
        widget.layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let widget = self.element.as_widget_mut();
        widget.operate(&mut tree.children[0], layout, renderer, operation);
        self.look_for_keyboard(tree, layout, renderer);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        let attention = tree.state.downcast_ref::<Attention>();
        let skip = match event {
            Event::Window(window::Event::RedrawRequested(_)) => !attention.over,
            Event::Keyboard(_) | Event::InputMethod(_) => !attention.keyboard && !attention.over,
            _ => false,
        };
        if skip && !layout.bounds().intersects(viewport) {
            return;
        }
        self.element.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        // Only these can give the keyboard to a part.
        if matches!(
            event,
            Event::Keyboard(_)
                | Event::Touch(_)
                | Event::Mouse(mouse::Event::ButtonPressed(_) | mouse::Event::ButtonReleased(_))
        ) {
            self.look_for_keyboard(tree, layout, renderer);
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
        if !layout.bounds().intersects(viewport) {
            return mouse::Interaction::None;
        }
        let widget = self.element.as_widget();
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
        if layout.bounds().intersects(viewport) {
            let (widget, tree) = (self.element.as_widget(), &tree.children[0]);
            widget.draw(tree, renderer, theme, style, layout, cursor, viewport);
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        let attention = tree.state.downcast_mut::<Attention>();
        if !attention.over && !layout.bounds().intersects(viewport) {
            return None;
        }
        let widget = self.element.as_widget_mut();
        let over = widget.overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        );
        attention.over = over.is_some();
        over
    }

    fn drag_destinations(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        places: &mut DndDestinationRectangles,
    ) {
        let widget = self.element.as_widget();
        widget.drag_destinations(&tree.children[0], layout, renderer, places);
    }
}

impl<'a, M: 'static> From<Stretch<'a, M>> for Element<'a, M> {
    fn from(stretch: Stretch<'a, M>) -> Self {
        Element::new(stretch)
    }
}
