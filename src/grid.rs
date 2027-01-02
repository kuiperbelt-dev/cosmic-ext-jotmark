//! The notes as cards in columns. Each card goes into the shortest column, a heading runs across all of them. Only the
//! cards near the visible part are built; the height of every card that was once measured is kept, so that a folder of
//! thousands of notes costs what is on show.

use std::collections::{BTreeMap, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};

use cosmic::iced::advanced::layout::{Limits, Node};
use cosmic::iced::advanced::widget::{Operation, Tree, tree};
use cosmic::iced::advanced::{Clipboard, Layout, Shell, Widget, overlay, renderer};
use cosmic::iced::core::clipboard::DndDestinationRectangles;
use cosmic::iced::{Event, Length, Point, Rectangle, Size, Vector, mouse};
use cosmic::{Element, Renderer, Theme, theme};

use crate::app::{App, Message};
use crate::listing::Row;
use crate::note_cards;

/// The narrowest a card gets while there is room for two: cards are stretched from here to about 280.
const NARROWEST: f32 = 220.0;
/// The most heights that are remembered.
const HEIGHTS: usize = 20_000;

/// How many columns fit in `width`.
fn columns(width: f32, gap: f32) -> usize {
    (((width + gap) / (NARROWEST + gap)).floor() as usize).max(1)
}

pub struct Grid<'a> {
    app: &'a App,
}

impl<'a> Grid<'a> {
    pub fn new(app: &'a App) -> Self {
        Grid { app }
    }
}

struct Shown {
    element: Element<'static, Message>,
    tree: Tree,
    node: Node,
}

struct State {
    key: u64,
    width: f32,
    /// What each row's height depends on.
    idents: Vec<u64>,
    heights: HashMap<u64, f32>,
    /// Where the first rows stand. The rest are placed when the view comes near them.
    placed: Vec<Rectangle>,
    columns: Vec<f32>,
    shown: BTreeMap<usize, Shown>,
    /// The cards in `shown` show what the window no longer does.
    stale: bool,
    /// From where to where cards are built.
    range: (f32, f32),
    /// The notes last reported as built.
    told: Vec<String>,
}

impl Default for State {
    fn default() -> Self {
        State {
            key: 0,
            width: 0.0,
            idents: Vec::new(),
            heights: HashMap::new(),
            placed: Vec::new(),
            columns: Vec::new(),
            shown: BTreeMap::new(),
            stale: false,
            // A first guess, until the window has drawn once.
            range: (0.0, 1600.0),
            told: Vec::new(),
        }
    }
}

impl State {
    fn bottom(&self) -> f32 {
        self.columns.iter().copied().fold(0.0, f32::max)
    }
}

impl Grid<'_> {
    fn gap() -> f32 {
        theme::spacing().space_xs.into()
    }

    fn card_width(width: f32) -> (usize, f32) {
        let gap = Self::gap();
        let n = columns(width, gap);
        (n, ((width - gap * (n - 1) as f32) / n as f32).floor())
    }

    /// Everything a row's height depends on, as one number.
    fn idents(&self, width: f32) -> Vec<u64> {
        let app = self.app;
        let mut look = DefaultHasher::new();
        format!("{:?}", (theme::spacing(), cosmic::font::default())).hash(&mut look);
        (&app.nav, &app.query, width.to_bits(), app.x.cards.changes).hash(&mut look);
        let look = look.finish();
        app.rows
            .iter()
            .map(|r| {
                let mut h = DefaultHasher::new();
                look.hash(&mut h);
                match r {
                    Row::Heading(heading) => format!("{heading:?}").hash(&mut h),
                    Row::Note(rel) => {
                        rel.hash(&mut h);
                        let note = app.vault().note(rel);
                        note.map(|n| (n.modified, &n.title, &n.preview, &n.tags))
                            .hash(&mut h);
                        // A mark beside the title takes room from it.
                        let marks = (
                            app.is_unsaved(rel),
                            app.s.conflicts.iter().any(|c| c.path == *rel),
                            app.s.status.is_some() && app.s.pending.contains(rel),
                        );
                        marks.hash(&mut h);
                    }
                }
                h.finish()
            })
            .collect()
    }

    fn element(&self, i: usize) -> Element<'static, Message> {
        match &self.app.rows[i] {
            Row::Heading(h) => crate::view::heading_row(*h),
            Row::Note(rel) => note_cards::card(self.app, rel),
        }
    }

    /// Builds the card of row `i` and lays it out, keeping the state it had.
    fn build(&self, renderer: &Renderer, i: usize, width: f32, old: Option<Tree>) -> Shown {
        let mut element = self.element(i);
        let mut tree = old.unwrap_or_else(|| Tree::new(element.as_widget()));
        tree.diff(element.as_widget_mut());
        let limits = Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
        let node = element.as_widget_mut().layout(&mut tree, renderer, &limits);
        Shown {
            element,
            tree,
            node,
        }
    }

    /// Places rows until every column reaches `to`, or row `through` has its place.
    fn place(&self, state: &mut State, renderer: &Renderer, to: f32, through: usize) {
        let gap = Self::gap();
        let (n, width) = Self::card_width(state.width);
        if state.columns.len() != n {
            state.columns = vec![0.0; n];
        }
        while state.placed.len() < self.app.rows.len() {
            let i = state.placed.len();
            let lowest = state.columns.iter().copied().fold(f32::INFINITY, f32::min);
            if lowest > to && i > through {
                break;
            }
            let heading = matches!(self.app.rows[i], Row::Heading(_));
            let wide = if heading { state.width } else { width };
            let ident = state.idents[i];
            let height = match state.heights.get(&ident) {
                Some(h) => *h,
                None => {
                    let old = state.shown.remove(&i).map(|s| s.tree);
                    let built = self.build(renderer, i, wide, old);
                    let height = built.node.size().height;
                    if state.heights.len() >= HEIGHTS {
                        state.heights.clear();
                    }
                    state.heights.insert(ident, height);
                    let y = state.bottom();
                    if y + height >= state.range.0 && lowest <= state.range.1 {
                        state.shown.insert(i, built);
                    }
                    height
                }
            };
            let rect = if heading {
                let y = state.bottom();
                state.columns.fill(y + height + gap);
                Rectangle::new(Point::new(0.0, y), Size::new(state.width, height))
            } else {
                let mut at = 0;
                for (c, y) in state.columns.iter().enumerate() {
                    if *y < state.columns[at] {
                        at = c;
                    }
                }
                let y = state.columns[at];
                state.columns[at] += height + gap;
                let x = at as f32 * (width + gap);
                Rectangle::new(Point::new(x, y), Size::new(width, height))
            };
            state.placed.push(rect);
        }
    }

    /// The cards of the range are built, and no others.
    fn fill(&self, state: &mut State, renderer: &Renderer) {
        let (from, to) = state.range;
        let near: Vec<usize> = (0..state.placed.len())
            .filter(|&i| {
                let r = state.placed[i];
                r.y + r.height >= from && r.y <= to
            })
            .collect();
        let mut old = std::mem::take(&mut state.shown);
        for i in near {
            let rect = state.placed[i];
            let mut shown = match old.remove(&i) {
                Some(s) if !state.stale => s,
                other => self.build(renderer, i, rect.width, other.map(|s| s.tree)),
            };
            shown.node.move_to_mut(rect.position());
            state.shown.insert(i, shown);
        }
        state.stale = false;
    }

    /// The height of all rows, those not placed yet by the measure of those that are.
    fn total(&self, state: &State) -> f32 {
        let bottom = state.bottom();
        let (placed, all) = (state.placed.len(), self.app.rows.len());
        if placed == 0 || placed >= all {
            return (bottom - Self::gap()).max(0.0);
        }
        bottom + bottom / placed as f32 * (all - placed) as f32
    }
}

/// Where a built card is in the window.
fn within<'b>(node: &'b Node, layout: Layout<'_>) -> Layout<'b> {
    let at = layout.position();
    Layout::with_offset(Vector::new(at.x, at.y), node).with_virtual_offset(layout.virtual_offset())
}

impl Widget<Message, Theme, Renderer> for Grid<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn diff(&mut self, _: &mut Tree) {}

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let state = tree.state.downcast_mut::<State>();
        let width = limits.max().width;
        let key = self.app.list_key();
        if state.key != key || state.width != width || state.idents.len() != self.app.rows.len() {
            state.key = key;
            state.width = width;
            state.idents = self.idents(width);
            state.placed.clear();
            state.columns.clear();
            state.stale = true;
            // Rows that are gone leave nothing behind.
            state.shown.split_off(&self.app.rows.len());
        }
        let to = state.range.1;
        self.place(state, renderer, to, 0);
        self.fill(state, renderer);
        Node::new(Size::new(width, self.total(state)))
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let open = self.app.open_rel();
        let selected = self
            .app
            .rows
            .iter()
            .position(|r| matches!(r, Row::Note(n) if Some(n.as_str()) == open));
        if let Some(i) = selected
            && state.idents.len() == self.app.rows.len()
        {
            self.place(state, renderer, 0.0, i);
            let at = layout.position();
            let rect = state.placed[i] + Vector::new(at.x, at.y);
            operation.container(Some(&self.app.selected_row_id), rect);
        }
        operation.traverse(&mut |operation| {
            for s in state.shown.values_mut() {
                let layout = within(&s.node, layout);
                let widget = s.element.as_widget_mut();
                widget.operate(&mut s.tree, layout, renderer, operation);
            }
        });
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
        for s in state.shown.values_mut() {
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
        let top = (viewport.y - layout.bounds().y).max(0.0);
        let bottom = top + viewport.height;
        let (from, to) = state.range;
        if top < from || bottom > to {
            let around = viewport.height / 2.0;
            state.range = ((top - around).max(0.0), bottom + around);
            shell.invalidate_layout();
            shell.request_redraw();
        }
        let built: Vec<String> = state
            .shown
            .keys()
            .filter_map(|&i| match self.app.rows.get(i) {
                Some(Row::Note(rel)) => Some(rel.clone()),
                _ => None,
            })
            .collect();
        if built != state.told {
            state.told.clone_from(&built);
            shell.publish(Message::CardsShown(built));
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
        let state = tree.state.downcast_ref::<State>();
        state
            .shown
            .values()
            .map(|s| {
                let layout = within(&s.node, layout);
                let widget = s.element.as_widget();
                widget.mouse_interaction(&s.tree, layout, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default()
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
        for s in tree.state.downcast_ref::<State>().shown.values() {
            let layout = within(&s.node, layout);
            if layout.bounds().intersects(viewport) {
                let widget = s.element.as_widget();
                widget.draw(&s.tree, renderer, theme, style, layout, cursor, viewport);
            }
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let state = tree.state.downcast_mut::<State>();
        let at = layout.position();
        let over: Vec<_> = state
            .shown
            .values_mut()
            .filter_map(|s| {
                let layout = Layout::with_offset(Vector::new(at.x, at.y), &s.node)
                    .with_virtual_offset(layout.virtual_offset());
                let widget = s.element.as_widget_mut();
                widget.overlay(&mut s.tree, layout, renderer, viewport, translation)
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
        for s in tree.state.downcast_ref::<State>().shown.values() {
            let layout = within(&s.node, layout);
            let widget = s.element.as_widget();
            widget.drag_destinations(&s.tree, layout, renderer, places);
        }
    }
}

impl<'a> From<Grid<'a>> for Element<'a, Message> {
    fn from(grid: Grid<'a>) -> Self {
        Element::new(grid)
    }
}
