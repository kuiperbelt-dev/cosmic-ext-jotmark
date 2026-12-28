//! The widget: what an app sets on it, its layout and its place among other widgets.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use cosmic::iced::advanced::widget::{Operation, Tree, Widget, operation::Focusable, tree};
use cosmic::iced::advanced::{
    Clipboard, Layout, Shell, input_method, layout, mouse, overlay, renderer,
};
use cosmic::iced::keyboard::Modifiers;
use cosmic::iced::widget::text_editor::KeyPress;
use cosmic::iced::{Event, Length, Padding, Point, Rectangle, Size, Vector, touch, window};
use cosmic::widget::Id;
use cosmic::{Element, Renderer, Theme};
use markdown_text::{Action, Clip, Edit, EditLink, Link, Pos};

use crate::binding::Binding;
use crate::bubble::{self, Bubble};
use crate::content::{CaretPlace, Content, Inner};
use crate::look::{Look, ROW};
use crate::parts::{self, Table};
use crate::view::{Gaps, Part, PartKind, Room};

/// A line that the app claimed with [`Syntax::embed`](markdown_text::Syntax::embed), for the element it gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Embedded {
    pub line: usize,
    /// For the messages of the element: the text may have changed above it when one comes in, and then
    /// [`Document::line_with_id`](markdown_text::Document::line_with_id) finds the line and `line` does not.
    pub id: u64,
    pub text: String,
}

thread_local! {
    /// The last time an editor took the keyboard because it appeared: how many there were, and the frame it was in.
    /// The frame tells the editors in the same window from those in others.
    static TAKEN: Cell<(u64, Option<Instant>)> = const { Cell::new((0, None)) };
}

/// A press of the right button.
#[derive(Clone, Debug, PartialEq)]
pub struct RightClick {
    /// From the left and top of the editor.
    pub at: Point,
    /// The nearest place in the text. The caret is there now, unless the press was on the selection.
    pub place: Pos,
    pub link: Option<Link>,
}

pub(crate) type Send<'a, T, Message> = Option<Rc<dyn Fn(T) -> Message + 'a>>;
type KeyBinding<'a, Message> = Box<dyn Fn(KeyPress) -> Option<Binding<Message>> + 'a>;

/// Shows a [`Content`] and turns keys and pointer into [`Action`]s for it.
///
/// It fills its place and scrolls; with [`height`](Self::height) `Length::Shrink` it is as tall as its text instead.
pub struct Editor<'a, Message> {
    pub(crate) content: &'a Content,
    id: Option<Id>,
    embed: Option<Box<dyn Fn(Embedded) -> Element<'a, Message> + 'a>>,
    autofocus: bool,
    pub(crate) placeholder: Option<String>,
    width: Length,
    height: Length,
    min_height: f32,
    max_height: f32,
    pub(crate) padding: Padding,
    pub(crate) field: bool,
    pub(crate) read_only: bool,
    pub(crate) tab_indents: bool,
    pub(crate) links_open_at_click: bool,
    pub(crate) marks: Vec<Range<Pos>>,
    gaps: Option<Gaps>,
    titled: bool,
    pub(crate) on_action: Send<'a, Action, Message>,
    pub(crate) key_binding: Option<KeyBinding<'a, Message>>,
    pub(crate) on_copy: Send<'a, Clip, Message>,
    pub(crate) on_paste: Option<Message>,
    pub(crate) on_link: Send<'a, Link, Message>,
    /// The words for opening a link and for editing it.
    link_bubble: [String; 2],
    pub(crate) on_edit_link: Send<'a, EditLink, Message>,
    links_as_text: bool,
    signs_at_caret: bool,
    pub(crate) on_right_click: Send<'a, RightClick, Message>,
    pub(crate) on_caret: Send<'a, Option<CaretPlace>, Message>,
    /// The widgets in the text, made during layout, when it is known which are near the visible part.
    pub(crate) parts: Vec<Part>,
    pub(crate) elements: Vec<Element<'a, Message>>,
    pub(crate) bubble: Option<Bubble<'a, Message>>,
}

impl<'a, Message: Clone + 'static> Editor<'a, Message> {
    pub fn new(content: &'a Content) -> Self {
        Editor {
            content,
            id: None,
            embed: None,
            autofocus: false,
            placeholder: None,
            width: Length::Fill,
            height: Length::Fill,
            min_height: 0.0,
            max_height: f32::INFINITY,
            padding: Padding::ZERO,
            field: false,
            read_only: false,
            tab_indents: true,
            links_open_at_click: false,
            marks: Vec::new(),
            gaps: None,
            titled: false,
            on_action: None,
            key_binding: None,
            on_copy: None,
            on_paste: None,
            on_link: None,
            link_bubble: Default::default(),
            on_edit_link: None,
            links_as_text: false,
            signs_at_caret: false,
            on_right_click: None,
            on_caret: None,
            parts: Vec::new(),
            elements: Vec::new(),
            bubble: None,
        }
    }

    /// For giving it the keyboard with `focus`.
    pub fn id(mut self, id: Id) -> Self {
        self.id = Some(id);
        self
    }

    /// Has the keyboard when it first appears. A `focus` task from the app's `init` comes too early to do that: there is
    /// no window yet.
    pub fn autofocus(mut self) -> Self {
        self.autofocus = true;
        self
    }

    /// Without this the editor takes no input. Hand each action to [`Content::perform`].
    pub fn on_action(mut self, f: impl Fn(Action) -> Message + 'a) -> Self {
        self.on_action = Some(Rc::new(f));
        self
    }

    /// Lets the text be selected and copied but not changed. No Markdown opens, and links open at a click.
    pub fn read_only(mut self, on: bool) -> Self {
        self.read_only = on;
        self
    }

    /// The element for each line that [`Syntax::embed`](markdown_text::Syntax::embed) claims. It gets the width of the
    /// text and as much height as it wants.
    pub fn embed(mut self, f: impl Fn(Embedded) -> Element<'a, Message> + 'a) -> Self {
        self.embed = Some(Box::new(f));
        self
    }

    /// Shown while there is no text.
    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = Some(text.into());
        self
    }

    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    /// `Length::Shrink` makes it as tall as its text, up to `max_height`.
    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.height = height.into();
        self
    }

    pub fn min_height(mut self, height: f32) -> Self {
        self.min_height = height;
        self
    }

    /// Beyond this height it scrolls.
    pub fn max_height(mut self, height: f32) -> Self {
        self.max_height = height;
        self
    }

    pub fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.padding = padding.into();
        self
    }

    /// Looks like a text field of a form: as tall as its text, with libcosmic's frame around it. Tab goes on to the
    /// next field.
    pub fn as_field(mut self) -> Self {
        let space = cosmic::theme::spacing();
        self.field = true;
        self.tab_indents = false;
        self.height = Length::Shrink;
        self.padding([space.space_xxs, space.space_s])
    }

    /// Links open at a click and not at Ctrl and a click.
    pub fn links_open_at_click(mut self, on: bool) -> Self {
        self.links_open_at_click = on;
        self
    }

    pub fn on_link(mut self, f: impl Fn(Link) -> Message + 'a) -> Self {
        self.on_link = Some(Rc::new(f));
        self
    }

    /// Shows a bubble by a web or note link that the caret is in, with two buttons that have these words, such as
    /// "Open link" and "Edit". The first sends what `on_link` makes of the link. The second sends what
    /// [`on_edit_link`](Self::on_edit_link) makes of it, or without that shows the link as text. A button without words
    /// is left out. The bubble lies over all of the window, so give it no words while something of the app's own lies
    /// over the editor. There is none where links open at a click.
    pub fn link_bubble(mut self, open: impl Into<String>, edit: impl Into<String>) -> Self {
        self.link_bubble = [open.into(), edit.into()];
        self
    }

    /// Takes over the editing of a link: the app shows its label and address in two fields and hands them to
    /// [`Document::set_link`](markdown_text::Document::set_link). It is asked by "Edit" in the bubble, and by a key that is
    /// bound to `Action::Format(Command::Link)`, then also for the words that are to become a link.
    pub fn on_edit_link(mut self, f: impl Fn(EditLink) -> Message + 'a) -> Self {
        self.on_edit_link = Some(Rc::new(f));
        self
    }

    /// Shows the signs of the Markdown that the caret touches, and takes typed signs for Markdown at once. Without it no
    /// sign is ever on show: the text looks and is edited as in a word processor.
    pub fn signs_at_caret(mut self, on: bool) -> Self {
        self.signs_at_caret = on;
        self
    }

    /// Shows a link with its brackets and address while the caret is in it, as other Markdown, and not drawn. It goes
    /// with [`signs_at_caret`](Self::signs_at_caret) and does nothing without that.
    pub fn links_as_text(mut self, on: bool) -> Self {
        self.links_as_text = on;
        self
    }

    pub fn on_right_click(mut self, f: impl Fn(RightClick) -> Message + 'a) -> Self {
        self.on_right_click = Some(Rc::new(f));
        self
    }

    /// Told where the caret is each time its place changes, and `None` when the editor loses the keyboard.
    pub fn on_caret(mut self, f: impl Fn(Option<CaretPlace>) -> Message + 'a) -> Self {
        self.on_caret = Some(Rc::new(f));
        self
    }

    /// Takes over what a key does. [`Binding::from_key_press`] has the defaults.
    pub fn key_binding(mut self, f: impl Fn(KeyPress) -> Option<Binding<Message>> + 'a) -> Self {
        self.key_binding = Some(Box::new(f));
        self
    }

    /// Takes over copying and cutting: the app puts it on the clipboard, with formats of its own. See
    /// [`Offer`](crate::clipboard::Offer).
    pub fn on_copy(mut self, f: impl Fn(Clip) -> Message + 'a) -> Self {
        self.on_copy = Some(Rc::new(f));
        self
    }

    /// Takes over pasting: the app looks for formats of its own on the clipboard, and performs what
    /// [`clipboard::read`](crate::clipboard::read) gives when there are none. A paste as plain text is not sent to it.
    pub fn on_paste(mut self, message: Message) -> Self {
        self.on_paste = Some(message);
        self
    }

    /// Stretches of the text to mark, such as what a search found.
    pub fn marks(mut self, marks: Vec<Range<Pos>>) -> Self {
        self.marks = marks;
        self
    }

    /// Empty room between two lines that follow each other, in pixels: `f` gets the upper and the lower one. The lines of
    /// a table or a block of code never have any.
    pub fn gaps(mut self, f: Gaps) -> Self {
        self.gaps = Some(f);
        self
    }

    /// Draws the first line like a heading of the first level where it is plain text and not blank, for notes that begin
    /// with their title. It stays plain text in all else: its Markdown, commands and what is copied.
    pub fn first_line_is_title(mut self, on: bool) -> Self {
        self.titled = on;
        self
    }

    /// Whether Tab and Shift+Tab move list items and code in and out. Without it the keys are not taken, and an app moves
    /// the keyboard to the next field with them. On, but for [`as_field`](Self::as_field).
    pub fn tab_indents(mut self, on: bool) -> Self {
        self.tab_indents = on;
        self
    }

    pub(crate) fn edits(&self) -> bool {
        self.on_action.is_some() && !self.read_only
    }

    pub(crate) fn opens_links(&self) -> bool {
        self.on_link.is_some() && (self.read_only || self.links_open_at_click)
    }

    /// Where the pointer was at an event. iced hands all events of a batch the last place of the pointer, so a press
    /// followed at once by a drag would come out where the drag went.
    fn cursor_at_event(
        &self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) -> mouse::Cursor {
        let state = tree.state.downcast_mut::<State<Message>>();
        if let Event::Mouse(mouse::Event::CursorMoved { position })
        | Event::Touch(
            touch::Event::FingerPressed { position, .. }
            | touch::Event::FingerMoved { position, .. },
        ) = event
        {
            state.pointer = Some(*position);
        }
        match (cursor, state.pointer) {
            (mouse::Cursor::Available(_), Some(p)) => {
                mouse::Cursor::Available(p + layout.virtual_offset())
            }
            _ => cursor,
        }
    }

    /// The bubble for the link that the caret is in.
    fn make_bubble(&self, state: &mut State<Message>) -> Option<Bubble<'a, Message>> {
        let seen = &mut state.bubble;
        if self.opens_links() || !(state.focused && self.edits()) {
            return None;
        }
        let Inner { document, view, .. } = &*self.content.0.borrow();
        let revision = document.revision();
        let typed = seen
            .revision
            .replace(revision)
            .is_some_and(|r| r != revision);
        let at = document.caret();
        let around = document
            .link_around(at)
            .filter(|(_, l)| !matches!(l, Link::Tag(_)));
        // Before the text of a drawn link the caret is not in it.
        let shown = document.shown(at.line);
        let before = |r: &Range<usize>| {
            at.col == r.start && shown.to_source(shown.to_shown(at.col), false) != at.col
        };
        let around = around.filter(|(r, _)| !before(r));
        let Some((range, link)) = around else {
            seen.closed = None;
            return None;
        };
        let key = (at.line, range.start);
        if at.col != range.start {
            seen.typed_before = None;
        } else if typed {
            seen.typed_before = Some(key);
        }
        if seen.closed != Some(key) {
            seen.closed = None;
        }
        if seen.closed.is_some()
            || seen.typed_before == Some(key)
            || document.pointer_is_down()
            || document.selection().is_some()
        {
            return None;
        }
        let caret = view.caret(document);
        let middle = caret.y + caret.height / 2.0;
        let of_link = view.behind(
            document,
            Pos::new(at.line, range.start),
            Pos::new(at.line, range.end),
        );
        let left = of_link
            .iter()
            .filter(|r| (r.y..r.y + r.height).contains(&middle))
            .map(|r| r.x)
            .fold(caret.x, f32::min);
        let row = Rectangle {
            x: left + self.padding.left,
            y: caret.y + self.padding.top,
            ..caret
        };
        let [open, edit] = &self.link_bubble;
        let mut buttons = Vec::with_capacity(2);
        if let Some(f) = self.on_link.as_ref().filter(|_| !open.is_empty()) {
            buttons.push((open.as_str(), true, f(link)));
        }
        let address = Action::ShowAddress;
        let on_edit = match (&self.on_edit_link, &self.on_action) {
            (Some(f), _) => document.link_to_edit().map(|l| f(l)),
            // What shows its address already can be edited where it is.
            (None, Some(f)) if hides_address(&shown, &range) => Some(f(address)),
            _ => None,
        };
        if let Some(message) = on_edit.filter(|_| !edit.is_empty()) {
            buttons.push((edit.as_str(), false, message));
        }
        (!buttons.is_empty()).then(|| Bubble::new(buttons, key, row, seen))
    }

    fn element(&self, part: &Part, content: &RefCell<Inner>, look: &Look) -> Element<'a, Message> {
        let document =
            |f: &dyn Fn(&markdown_text::Document) -> Table| f(&content.borrow().document);
        match part.kind {
            PartKind::Check(done) => {
                let toggle = Action::Edit(Edit::ToggleCheck { id: part.id });
                let send = self.on_action.as_ref().filter(|_| self.edits());
                parts::check(done, send.map(|f| f(toggle)))
            }
            PartKind::Table => document(&|d| Table::read(d, part.line, look))
                .element(self.on_link.clone().filter(|_| self.opens_links())),
            PartKind::Embed => {
                let text = content.borrow().document.lines()[part.line]
                    .text()
                    .to_string();
                match &self.embed {
                    Some(f) => f(Embedded {
                        line: part.line,
                        id: part.id,
                        text,
                    }),
                    None => cosmic::widget::text::body(text).into(),
                }
            }
        }
    }
}

/// What the editor remembers from one view to the next.
pub(crate) struct State<Message> {
    pub focused: bool,
    /// It has the keyboard since it appeared, and the others in the window do not know that yet.
    appeared: bool,
    /// How often the keyboard had been taken so when this editor last looked or got it.
    taken: u64,
    /// The Markdown at the caret was on show at the last layout.
    pub active: bool,
    pub window_focused: bool,
    /// The caret blinks from here: the first frame after a key or after the keyboard came. `None` until that frame.
    pub typed_at: Option<Instant>,
    pub now: Instant,
    /// The next frame that was asked for.
    wake: Option<Instant>,
    pub last_click: Option<mouse::Click>,
    /// Where the pointer is in the window, by the events so far.
    pointer: Option<Point>,
    pub preedit: Option<input_method::Preedit>,
    pub modifiers: Modifiers,
    /// Where the pointer is during a drag over the text, and the last frame since it began.
    pub drag: Option<(Point, Option<Instant>)>,
    /// The link that was pressed, and where. It opens if the pointer comes up there.
    pub link: Option<(Point, Link)>,
    /// A drag of the scroll bar, with the pointer's place on it.
    pub bar: Option<f32>,
    pub touch: Option<Touch>,
    /// Actions were sent that the document has not carried out yet.
    pub sent: bool,
    /// Keys that wait for that, because the clipboard needs the text as it is after them.
    pub waiting: VecDeque<Waiting<Message>>,
    pub caret: Option<CaretPlace>,
    pub bubble: bubble::State,
    /// Which part each child of the tree belongs to.
    parts: Vec<(u64, PartKind)>,
}

pub(crate) struct Touch {
    pub finger: touch::Finger,
    pub last: Point,
    pub start: Point,
    pub scrolls: bool,
}

pub(crate) enum Waiting<Message> {
    Key(KeyPress),
    Binding(Binding<Message>),
    /// Of the mouse or a finger, with the keys that were held with it.
    Pointer(Event, mouse::Cursor, Modifiers),
    /// The keyboard went elsewhere.
    Leave,
}

impl<Message> State<Message> {
    fn new(focused: bool) -> Self {
        let now = Instant::now();
        State {
            focused,
            appeared: focused,
            taken: TAKEN.get().0,
            active: false,
            window_focused: true,
            typed_at: None,
            now,
            wake: None,
            last_click: None,
            pointer: None,
            preedit: None,
            modifiers: Modifiers::default(),
            drag: None,
            link: None,
            bar: None,
            touch: None,
            sent: false,
            waiting: VecDeque::new(),
            caret: None,
            bubble: bubble::State::default(),
            parts: Vec::new(),
        }
    }

    /// Puts the trees of the parts that are still there where they are now, so that each keeps its state.
    fn sort_trees(&mut self, trees: &mut Vec<Tree>, parts: &[Part]) {
        let key = |p: &Part| {
            let kind = match p.kind {
                PartKind::Check(_) => PartKind::Check(false),
                k => k,
            };
            (p.id, kind)
        };
        let keys: Vec<_> = parts.iter().map(key).collect();
        if self.parts == keys {
            return;
        }
        let mut old: Vec<_> = self.parts.drain(..).zip(trees.drain(..)).collect();
        for k in &keys {
            let found = old.iter().position(|(o, _)| o == k);
            trees.push(found.map_or_else(Tree::empty, |i| old.swap_remove(i).1));
        }
        self.parts = keys;
    }
}

impl<Message> State<Message> {
    /// How long the caret has been blinking at the last frame.
    pub fn blinking(&self) -> Duration {
        let since = self.typed_at.unwrap_or(self.now);
        self.now.saturating_duration_since(since)
    }

    /// Asks for a frame at a time, or at an earlier one that was asked for and is still to come. That frame asks again.
    ///
    /// iced's event loop never puts off the time that it sleeps until. When that has come and the window has asked for a
    /// later one meanwhile, the loop runs without a pause until then.
    pub fn wake_at(&mut self, at: Instant, shell: &mut Shell<'_, Message>) {
        let before = self.wake.filter(|w| *w > self.now);
        let at = before.map_or(at, |w| w.min(at));
        self.wake = Some(at);
        shell.request_redraw_at(at);
    }

    /// Gives the keyboard up. What waits is still carried out.
    pub fn leave(&mut self) {
        self.focused = false;
        self.appeared = false;
        self.drag = None;
        self.preedit = None;
    }

    /// Settles who has the keyboard after an editor with `autofocus` appeared beside one that had it.
    fn settle_keyboard(&mut self, event: &Event, shell: &mut Shell<'_, Message>) {
        let frame = match event {
            Event::Window(window::Event::RedrawRequested(now)) => Some(*now),
            _ => None,
        };
        let (count, at) = TAKEN.get();
        if count > self.taken {
            self.taken = count;
            if self.focused && (at == Some(self.now) || at == frame) {
                self.unfocus();
                shell.invalidate_layout();
                shell.request_redraw();
            }
        }
        if self.appeared && frame.is_some() {
            self.appeared = false;
            self.taken = count + 1;
            TAKEN.set((count + 1, frame));
            cosmic::widget::text_input::notify_focus_change();
            shell.request_redraw();
        }
    }
}

impl<Message> Focusable for State<Message> {
    fn is_focused(&self) -> bool {
        self.focused
    }

    fn focus(&mut self) {
        self.focused = true;
        self.taken = TAKEN.get().0;
        self.typed_at = None;
    }

    fn unfocus(&mut self) {
        self.leave();
        if !self.waiting.is_empty() {
            // A press among what waits takes the keyboard back when its turn comes.
            self.waiting.push_back(Waiting::Leave);
        }
    }
}

/// Whether a part of a link is hidden: some of its bytes are not on show.
fn hides_address(shown: &markdown_text::Shown, r: &Range<usize>) -> bool {
    shown.to_shown(r.end) - shown.to_shown(r.start) < r.len()
}

/// The height that the app gave for the line of an element, or that of a row.
fn claimed(document: &markdown_text::Document, part: &Part) -> f32 {
    match document.lines()[part.line].kind() {
        markdown_text::LineKind::Embed { height } => height.max(ROW),
        _ => ROW,
    }
}

impl<Message: Clone + 'static> Widget<Message, Theme, Renderer> for Editor<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State<Message>>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::<Message>::new(self.autofocus))
    }

    /// A new view: the app has dealt with all that was sent before it.
    fn diff(&mut self, tree: &mut Tree) {
        tree.state.downcast_mut::<State<Message>>().sent = false;
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.width, self.height)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let state = tree.state.downcast_mut::<State<Message>>();
        match self.content.0.borrow_mut().keyboard.take() {
            Some(true) if self.edits() && !state.focused => {
                state.focus();
                cosmic::widget::text_input::notify_focus_change();
            }
            Some(false) => state.leave(),
            _ => {}
        }
        let active = state.focused && self.edits();
        state.active = active;
        let content = &self.content.0;
        let limits = limits
            .width(self.width)
            .height(self.height)
            .min_height(self.min_height)
            .max_height(self.max_height);
        let most = limits.max();
        let look = Look::now();
        // A page that is scrolled has room without end; there is nothing to fill.
        let grows = self.height == Length::Shrink || !most.height.is_finite();
        let inner = limits.shrink(self.padding).max();
        let room = Room {
            size: inner,
            grows,
            look,
            gaps: self.gaps,
            titled: self.titled,
        };
        {
            let Inner {
                document, corner, ..
            } = &mut *content.borrow_mut();
            *corner = Vector::new(self.padding.left, self.padding.top);
            document.set_signs_at_caret(self.signs_at_caret);
            document.set_links_as_text(self.links_as_text);
            document.set_active(active);
        }
        let mut nodes = Vec::new();
        for _ in 0..4 {
            {
                let Inner { document, view, .. } = &mut *content.borrow_mut();
                view.relayout(document, room);
                self.parts = view.parts(document);
            }
            self.elements = self
                .parts
                .iter()
                .map(|p| self.element(p, content, &look))
                .collect();
            let state = tree.state.downcast_mut::<State<Message>>();
            state.sort_trees(&mut tree.children, &self.parts);
            tree.diff_children(&mut self.elements);
            nodes.clear();
            let mut changed = false;
            let trees = self.elements.iter_mut().zip(&mut tree.children);
            for (part, (element, tree)) in self.parts.iter().zip(trees) {
                let width = (inner.width - part.x).max(1.0);
                let room = layout::Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
                let mut node = element.as_widget_mut().layout(tree, renderer, &room);
                if !node.size().height.is_finite() {
                    // It fills what it is given, so it gets what the app said it takes.
                    let height = claimed(&content.borrow().document, part);
                    let room = layout::Limits::new(Size::ZERO, Size::new(width, height));
                    node = element.as_widget_mut().layout(tree, renderer, &room);
                }
                let rows = if part.kind == PartKind::Table {
                    parts::row_tops(&node)
                } else {
                    Vec::new()
                };
                changed |= content
                    .borrow_mut()
                    .view
                    .measured(part, node.size().height, rows);
                nodes.push(node);
            }
            if !changed {
                break;
            }
        }
        content.borrow_mut().view.settle();
        self.bubble = self.make_bubble(tree.state.downcast_mut());
        let view = &content.borrow().view;
        let nodes = self.parts.iter().zip(nodes).map(|(part, node)| {
            let y = match part.kind {
                PartKind::Check(_) => view.top(part.line) + (ROW - node.size().height) / 2.0,
                _ => view.top(part.line),
            };
            node.move_to(Point::new(self.padding.left + part.x, self.padding.top + y))
        });
        let height = if grows {
            (view.height + self.padding.y())
                .clamp(limits.min().height.min(most.height), most.height)
        } else {
            most.height
        };
        layout::Node::with_children(Size::new(most.width, height), nodes.collect())
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        if self.on_action.is_some() {
            let state = tree.state.downcast_mut::<State<Message>>();
            operation.focusable(self.id.as_ref(), layout.bounds(), state);
        }
        operation.traverse(&mut |operation| {
            let children = self.elements.iter_mut().zip(&mut tree.children);
            for ((e, t), l) in children.zip(layout.children()) {
                let l = l.with_virtual_offset(layout.virtual_offset());
                e.as_widget_mut().operate(t, l, renderer, operation);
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
        let cursor = self.cursor_at_event(tree, event, layout, cursor);
        let state = tree.state.downcast_mut::<State<Message>>();
        if self.on_action.is_some() {
            state.settle_keyboard(event, shell);
        }
        // A widget that is scrolled out of view has its place outside of the editor and must not be pressed there.
        let press = matches!(
            event,
            Event::Mouse(mouse::Event::ButtonPressed(_) | mouse::Event::WheelScrolled { .. })
                | Event::Touch(touch::Event::FingerPressed { .. })
        );
        let pointer = if press && !cursor.is_over(layout.bounds()) {
            mouse::Cursor::Unavailable
        } else {
            cursor
        };
        let children = self.elements.iter_mut().zip(&mut tree.children);
        let mut taken_by = None;
        for (((e, t), l), part) in children.zip(layout.children()).zip(&self.parts) {
            let l = l.with_virtual_offset(layout.virtual_offset());
            e.as_widget_mut()
                .update(t, event, l, pointer, renderer, clipboard, shell, viewport);
            if taken_by.is_none() && shell.is_event_captured() {
                taken_by = Some(part.kind);
            }
        }
        let state = tree.state.downcast_mut::<State<Message>>();
        match taken_by {
            Some(by) => self.on_taken(state, event, by == PartKind::Embed, shell),
            None if shell.is_event_captured() => {}
            None => self.on_event(state, event, layout.bounds(), cursor, clipboard, shell),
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
        self.paint(tree, renderer, theme, style, layout, cursor, viewport);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let Some(at) = cursor.position_in(layout.bounds()) else {
            return mouse::Interaction::default();
        };
        let children = self.elements.iter().zip(&tree.children);
        let inner = children
            .zip(layout.children())
            .map(|((e, t), l)| {
                let l = l.with_virtual_offset(layout.virtual_offset());
                e.as_widget()
                    .mouse_interaction(t, l, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default();
        let state = tree.state.downcast_ref::<State<Message>>();
        if inner != mouse::Interaction::default() || self.on_action.is_none() {
            inner
        } else if self.on_bar(at, layout.bounds()) || state.bar.is_some() {
            mouse::Interaction::default()
        } else if self.link_under(state, at).is_some() {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::Text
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
        let state = tree.state.downcast_mut::<State<Message>>();
        let mut all = Vec::new();
        let bounds = layout.bounds();
        let scrolls = self.bar(bounds).is_some();
        let area = bubble::in_view(bounds, viewport, translation);
        let has_keys = state.focused && state.window_focused;
        state.bubble.shown = false;
        if self.bubble.is_none() || !has_keys {
            state.bubble.pressed = None;
        }
        if let (Some(b), Some(area)) = (&mut self.bubble, area)
            && has_keys
            && state.bubble.closed.is_none()
            && state.bubble.is_time(state.now)
        {
            let row = b.row + (bounds.position() - Point::ORIGIN) + translation;
            if area.contains(row.center()) || area.contains(Point::new(row.x, row.center_y())) {
                state.bubble.shown = true;
                all.push(overlay::Element::new(Box::new(bubble::Over {
                    bubble: b,
                    state: &mut state.bubble,
                    pointer: &mut state.pointer,
                    row,
                    area,
                    on_action: self.on_action.clone().filter(|_| scrolls),
                })));
            }
        }
        let children = self.elements.iter_mut().zip(&mut tree.children);
        for ((e, t), l) in children.zip(layout.children()) {
            let l = l.with_virtual_offset(layout.virtual_offset());
            let over = e
                .as_widget_mut()
                .overlay(t, l, renderer, viewport, translation);
            all.extend(over);
        }
        (!all.is_empty()).then(|| overlay::Group::with_children(all).overlay())
    }

    fn id(&self) -> Option<Id> {
        self.id.clone()
    }

    fn set_id(&mut self, id: Id) {
        self.id = Some(id);
    }

    fn drag_destinations(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        rectangles: &mut cosmic::iced::core::clipboard::DndDestinationRectangles,
    ) {
        let children = self.elements.iter().zip(&tree.children);
        for ((e, t), l) in children.zip(layout.children()) {
            let l = l.with_virtual_offset(layout.virtual_offset());
            e.as_widget().drag_destinations(t, l, renderer, rectangles);
        }
    }
}

impl<'a, Message: Clone + 'static> From<Editor<'a, Message>> for Element<'a, Message> {
    fn from(editor: Editor<'a, Message>) -> Self {
        Element::new(editor)
    }
}
