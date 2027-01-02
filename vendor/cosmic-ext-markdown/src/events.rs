//! What the editor does with keys, pointer, touch and input methods. The text changes only by what the app does with
//! the actions sent from here.

use std::time::{Duration, Instant};

use cosmic::iced::advanced::input_method::{self, InputMethod};
use cosmic::iced::advanced::mouse::{self, click};
use cosmic::iced::advanced::widget::operation::Focusable;
use cosmic::iced::advanced::{Clipboard, Shell};
use cosmic::iced::widget::text_editor::{KeyPress, Status};
use cosmic::iced::{Event, Point, Rectangle, Vector, keyboard, touch, window};
use markdown_text::{Action, Command, Edit, Link};

use crate::binding::Binding;
use crate::content::CaretPlace;
use crate::editor::{Editor, RightClick, State, Touch, Waiting};

pub(crate) const BLINK: Duration = Duration::from_millis(500);
/// A press that moves less than this is a click or a tap.
const STILL: f32 = 6.0;
/// What one notch of a wheel scrolls.
const NOTCH: f32 = 60.0;
/// The strip at the right edge that takes the scroll bar.
const BAR: f32 = 10.0;

fn place(p: Point) -> markdown_text::Point {
    markdown_text::Point { x: p.x, y: p.y }
}

/// How far down a turn of the wheel scrolls.
pub(crate) fn scrolled_by(delta: &mouse::ScrollDelta) -> f32 {
    match delta {
        mouse::ScrollDelta::Lines { y, .. } => -y * NOTCH,
        mouse::ScrollDelta::Pixels { y, .. } => -y,
    }
}

/// How far to scroll for a pointer held `beyond` the edge, for a time. The farther out, the faster.
fn pull(beyond: f32, time: Duration) -> f32 {
    // A pause between two frames is no reason to jump.
    let time = time.as_secs_f32().min(0.05);
    beyond.signum() * (beyond.abs() * 8.0).clamp(60.0, 1600.0) * time
}

impl<Message: Clone + 'static> Editor<'_, Message> {
    fn send(&self, state: &mut State<Message>, shell: &mut Shell<'_, Message>, action: Action) {
        if self.read_only && action.is_edit() {
            return;
        }
        if let Some(f) = &self.on_action {
            state.sent = true;
            shell.publish(f(action));
        }
    }

    /// The point in the text's visible part.
    fn inside(&self, at: Point) -> Point {
        at - Vector::new(self.padding.left, self.padding.top)
    }

    /// Where the scroll bar is in the editor, when there is more text than fits: its top and height.
    pub(crate) fn bar(&self, bounds: Rectangle) -> Option<(f32, f32)> {
        let view = &self.content.0.borrow().view;
        let most = view.most_scroll();
        if most <= 0.0 {
            return None;
        }
        let height = (bounds.height * view.height / (view.height + most)).max(24.0);
        Some((view.scroll / most * (bounds.height - height), height))
    }

    pub(crate) fn on_bar(&self, at: Point, bounds: Rectangle) -> bool {
        at.x > bounds.width - BAR && self.bar(bounds).is_some()
    }

    /// The link that a click at a point of the editor opens.
    pub(crate) fn link_under(&self, state: &State<Message>, at: Point) -> Option<Link> {
        self.on_link.as_ref()?;
        if !self.opens_links() && !state.modifiers.command() {
            return None;
        }
        let inner = self.content.0.borrow();
        let at = inner.view.text_under(&inner.document, self.inside(at))?;
        inner.document.link_at(at)
    }

    pub(crate) fn on_event(
        &self,
        state: &mut State<Message>,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) {
        if self.on_action.is_none() {
            return;
        }
        if self.waits(state, event, bounds, cursor, shell) {
            return;
        }
        match event {
            Event::Window(e) => self.on_window(state, e, bounds, clipboard, shell),
            Event::Mouse(e) => self.on_mouse(state, e, bounds, cursor, shell),
            Event::Touch(e) => self.on_touch(state, *e, bounds, cursor, shell),
            Event::InputMethod(e) if state.focused && !self.read_only => {
                match e {
                    input_method::Event::Opened | input_method::Event::Closed => {
                        state.preedit = None;
                    }
                    input_method::Event::Preedit(text, selection) => {
                        state.preedit = (!text.is_empty()).then(|| input_method::Preedit {
                            content: text.clone(),
                            selection: selection.clone(),
                            text_size: None,
                        });
                    }
                    input_method::Event::Commit(text) => {
                        state.bubble.on_key(state.now);
                        state.typed_at = None;
                        let paste = Edit::Paste(std::sync::Arc::new(text.clone()));
                        let commit = Binding::Action(Action::Edit(paste));
                        self.act(state, commit, bounds, clipboard, shell);
                    }
                }
                shell.capture_event();
                shell.request_redraw();
            }
            Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => state.modifiers = *m,
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modified_key,
                physical_key,
                modifiers,
                text,
                ..
            }) => {
                let press = KeyPress {
                    key: key.clone(),
                    modified_key: modified_key.clone(),
                    physical_key: *physical_key,
                    modifiers: *modifiers,
                    text: text.clone(),
                    status: if state.focused {
                        Status::Focused {
                            is_hovered: cursor.is_over(bounds),
                        }
                    } else {
                        Status::Active
                    },
                };
                if state.bubble.shown
                    && *key == keyboard::Key::Named(keyboard::key::Named::Escape)
                    && let Some(b) = &self.bubble
                {
                    state.bubble.closed = Some(b.key);
                    state.bubble.shown = false;
                    shell.capture_event();
                    shell.request_redraw();
                    return;
                }
                state.bubble.on_key(state.now);
                if !state.waiting.is_empty() && state.focused {
                    state.waiting.push_back(Waiting::Key(press));
                    shell.capture_event();
                    return;
                }
                if let Some(b) = self.binding(press) {
                    if !matches!(b, Binding::Unfocus) {
                        shell.capture_event();
                    }
                    self.act(state, b, bounds, clipboard, shell);
                    state.typed_at = None;
                    shell.request_redraw();
                }
            }
            _ => {}
        }
    }

    fn binding(&self, press: KeyPress) -> Option<Binding<Message>> {
        let tab = press.key == keyboard::Key::Named(keyboard::key::Named::Tab);
        let found = match &self.key_binding {
            Some(f) => f(press),
            None => Binding::from_key_press(press),
        };
        let moves = |b: &Binding<Message>| {
            matches!(
                b,
                Binding::Action(Action::Format(Command::Indent | Command::Outdent))
            )
        };
        found.filter(|b| !(tab && moves(b)) || (self.tab_indents && !self.read_only))
    }

    /// Does what a key is bound to, or puts it behind what waits already.
    fn act(
        &self,
        state: &mut State<Message>,
        binding: Binding<Message>,
        bounds: Rectangle,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) {
        state.waiting.push_back(Waiting::Binding(binding));
        self.go_on(state, bounds, clipboard, shell);
    }

    /// Puts a press, or what belongs to one, behind what waits already. False when nothing waits, and for a press
    /// elsewhere, which takes the keyboard away at once.
    fn waits(
        &self,
        state: &mut State<Message>,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
        shell: &mut Shell<'_, Message>,
    ) -> bool {
        if state.waiting.is_empty() {
            return false;
        }
        let over = cursor.position_in(bounds);
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(button)) => {
                let Some(at) = over else { return false };
                let known = matches!(button, mouse::Button::Left | mouse::Button::Right);
                if !known {
                    return false;
                }
                if !self.on_bar(at, bounds) {
                    state.focus();
                }
                shell.capture_event();
            }
            Event::Touch(touch::Event::FingerPressed { .. }) if over.is_none() => return false,
            Event::Touch(touch::Event::FingerPressed { .. }) => shell.capture_event(),
            Event::Mouse(mouse::Event::WheelScrolled { .. }) => {
                if over.is_none() || self.bar(bounds).is_none() {
                    return false;
                }
                shell.capture_event();
            }
            Event::Mouse(_) | Event::Touch(_) => {}
            _ => return false,
        }
        let waiting = Waiting::Pointer(event.clone(), cursor, state.modifiers);
        state.waiting.push_back(waiting);
        shell.request_redraw();
        true
    }

    /// A widget in the text took an event. A press on an element of the app's takes the keyboard along, which may
    /// belong to a field in it now; and a drag from the text ends wherever the pointer comes up.
    pub(crate) fn on_taken(
        &self,
        state: &mut State<Message>,
        event: &Event,
        element: bool,
        shell: &mut Shell<'_, Message>,
    ) {
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(_))
            | Event::Touch(touch::Event::FingerPressed { .. })
                if element && state.focused =>
            {
                state.unfocus();
                shell.invalidate_layout();
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if !state.waiting.is_empty() {
                    let nowhere = mouse::Cursor::Unavailable;
                    let release = Waiting::Pointer(event.clone(), nowhere, state.modifiers);
                    state.waiting.push_back(release);
                    return;
                }
                self.let_go(state, shell);
                state.link = None;
            }
            Event::Touch(
                touch::Event::FingerLifted { id, .. } | touch::Event::FingerLost { id, .. },
            ) => {
                state.touch.take_if(|t| t.finger == *id);
            }
            _ => {}
        }
    }

    /// The left button comes up: ends a drag of the scroll bar or in the text. True for the scroll bar.
    fn let_go(&self, state: &mut State<Message>, shell: &mut Shell<'_, Message>) -> bool {
        if state.bar.take().is_some() {
            return true;
        }
        if state.drag.take().is_some() {
            self.send(state, shell, Action::Release);
        }
        false
    }

    /// Does what waits, in order. Copying, cutting and the link command need the selection, so they wait until the document has carried
    /// out what was sent before them, and everything behind them waits too.
    fn go_on(
        &self,
        state: &mut State<Message>,
        bounds: Rectangle,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) {
        while let Some(next) = state.waiting.pop_front() {
            let binding = match next {
                Waiting::Binding(b) => b,
                Waiting::Key(press) => match self.binding(press) {
                    Some(b) => b,
                    None => continue,
                },
                Waiting::Pointer(event, cursor, held) => {
                    let held_now = std::mem::replace(&mut state.modifiers, held);
                    match &event {
                        Event::Mouse(e) => self.on_mouse(state, e, bounds, cursor, shell),
                        Event::Touch(e) => self.on_touch(state, *e, bounds, cursor, shell),
                        _ => {}
                    }
                    state.modifiers = held_now;
                    continue;
                }
                Waiting::Leave => {
                    state.leave();
                    shell.invalidate_layout();
                    shell.request_redraw();
                    continue;
                }
            };
            match binding {
                Binding::Copy
                | Binding::CopySource
                | Binding::Cut
                | Binding::Action(Action::Format(Command::Link))
                    if state.sent =>
                {
                    state.waiting.push_front(Waiting::Binding(binding));
                    shell.request_redraw();
                    return;
                }
                Binding::Action(Action::Format(Command::Link)) if self.on_edit_link.is_some() => {
                    let link = self.content.document().link_to_edit();
                    let ask = self.on_edit_link.as_ref().filter(|_| self.edits());
                    if let Some((f, link)) = ask.zip(link) {
                        state.sent = true;
                        shell.publish(f(link));
                    }
                }
                Binding::Copy | Binding::CopySource | Binding::Cut => {
                    let Some(clip) = self.content.document().clip() else {
                        continue;
                    };
                    let clip = if matches!(binding, Binding::CopySource) {
                        clip.as_source()
                    } else {
                        clip
                    };
                    match &self.on_copy {
                        Some(f) => shell.publish(f(clip)),
                        None => crate::clipboard::write_to(clipboard, clip),
                    }
                    if matches!(binding, Binding::Cut) {
                        self.send(state, shell, Action::Edit(Edit::Delete));
                    }
                }
                Binding::Paste | Binding::PastePlain if self.read_only => {}
                Binding::Paste | Binding::PastePlain => match &self.on_paste {
                    Some(m) if matches!(binding, Binding::Paste) => {
                        state.sent = true;
                        shell.publish(m.clone());
                    }
                    _ => {
                        let formatted = matches!(binding, Binding::Paste);
                        if let Some(paste) = crate::clipboard::read_from(clipboard, formatted) {
                            self.send(state, shell, Action::Edit(paste));
                        }
                    }
                },
                Binding::Action(a) => self.send(state, shell, a),
                Binding::Unfocus => {
                    state.leave();
                    shell.invalidate_layout();
                    shell.request_redraw();
                }
                Binding::Sequence(all) => {
                    for b in all.into_iter().rev() {
                        state.waiting.push_front(Waiting::Binding(b));
                    }
                }
                Binding::Custom(m) => {
                    // What the app does with it may change the document.
                    state.sent = true;
                    shell.publish(m);
                }
            }
        }
    }

    fn on_window(
        &self,
        state: &mut State<Message>,
        event: &window::Event,
        bounds: Rectangle,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) {
        match event {
            window::Event::Unfocused => state.window_focused = false,
            window::Event::Focused => {
                state.window_focused = true;
                state.typed_at = None;
                shell.request_redraw();
            }
            window::Event::RedrawRequested(now) => {
                let had_bubble = state.bubble.is_time(state.now);
                state.now = *now;
                state.typed_at.get_or_insert(*now);
                let of = self.bubble.as_ref().map(|b| b.key);
                if let Some(next) = state.bubble.on_frame(*now, of) {
                    state.wake_at(next, shell);
                }
                if state.bubble.is_time(*now) != had_bubble {
                    // What lies over the window was asked for before this.
                    shell.request_redraw();
                }
                // Said anew each time the window asks what lies over it.
                state.bubble.shown = false;
                if state.active != (state.focused && self.edits()) {
                    // The keyboard was given to the editor, or taken, without an event.
                    shell.invalidate_layout();
                    shell.request_redraw();
                }
                if !state.waiting.is_empty() && !state.sent {
                    self.go_on(state, bounds, clipboard, shell);
                }
                self.pull_on(state, *now, shell);
                self.tell_caret(state, bounds, shell);
            }
            _ => {}
        }
    }

    /// Scrolls while a drag rests above or below the text.
    fn pull_on(&self, state: &mut State<Message>, now: Instant, shell: &mut Shell<'_, Message>) {
        let Some((at, last)) = state.drag else { return };
        let height = self.content.0.borrow().view.height;
        let y = self.inside(at).y;
        let beyond = if y < 0.0 { y } else { (y - height).max(0.0) };
        state.drag = Some((at, Some(now)));
        if beyond != 0.0 {
            let since = now.saturating_duration_since(last.unwrap_or(now));
            let by = pull(beyond, since);
            self.send(state, shell, Action::Scroll(by));
            self.drag_to(state, at, shell);
            shell.request_redraw();
        }
    }

    /// Reports the caret's place to the app and to the input method, and keeps the caret blinking.
    fn tell_caret(
        &self,
        state: &mut State<Message>,
        bounds: Rectangle,
        shell: &mut Shell<'_, Message>,
    ) {
        let shown = state.focused && state.window_focused && !self.read_only;
        if shown {
            let into = (state.blinking().as_millis() % BLINK.as_millis()) as u64;
            state.wake_at(state.now + BLINK - Duration::from_millis(into), shell);
        }
        let place = (state.focused && !self.read_only).then(|| {
            let inner = self.content.0.borrow();
            let c = inner.view.caret(&inner.document);
            CaretPlace {
                x: c.x + self.padding.left,
                top: c.y + self.padding.top,
                bottom: c.y + c.height + self.padding.top,
                area: bounds.size(),
            }
        });
        if let Some(p) = place.filter(|_| shown) {
            let corner = Point::new(p.x, p.top) + (bounds.position() - Point::ORIGIN);
            shell.request_input_method(&InputMethod::Enabled {
                cursor: Rectangle::new(corner, cosmic::iced::Size::new(1.0, p.bottom - p.top)),
                purpose: input_method::Purpose::Normal,
                preedit: state.preedit.as_ref().map(input_method::Preedit::as_ref),
            });
        }
        if state.caret != place {
            state.caret = place;
            if let Some(f) = &self.on_caret {
                shell.publish(f(place));
            }
        }
    }

    fn drag_to(&self, state: &mut State<Message>, at: Point, shell: &mut Shell<'_, Message>) {
        let height = self.content.0.borrow().view.height;
        let mut p = self.inside(at);
        p.y = p.y.clamp(0.0, (height - 1.0).max(0.0));
        self.send(state, shell, Action::Drag(place(p)));
    }

    fn on_mouse(
        &self,
        state: &mut State<Message>,
        event: &mouse::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
        shell: &mut Shell<'_, Message>,
    ) {
        let over = cursor.position_in(bounds);
        match event {
            mouse::Event::ButtonPressed(button) => {
                let Some(at) = over else {
                    if state.focused {
                        state.unfocus();
                        shell.invalidate_layout();
                        shell.request_redraw();
                    }
                    return;
                };
                match button {
                    mouse::Button::Left if self.on_bar(at, bounds) => {
                        let (top, height) = self.bar(bounds).unwrap_or_default();
                        let on = (top..top + height).contains(&at.y);
                        state.bar = Some(if on { at.y - top } else { height / 2.0 });
                        self.pull_bar(state, at.y, bounds, shell);
                    }
                    mouse::Button::Left => {
                        state.link = self.link_under(state, at).map(|l| (at, l));
                        self.press(state, at, shell);
                        state.drag = matches!(
                            state.last_click.map(|c| c.kind()),
                            Some(click::Kind::Single)
                        )
                        .then_some((at, None));
                    }
                    mouse::Button::Right => self.right_click(state, at, shell),
                    _ => return,
                }
                shell.capture_event();
                shell.request_redraw();
            }
            mouse::Event::ButtonReleased(mouse::Button::Left) => {
                if self.let_go(state, shell) {
                    return;
                }
                if let Some((from, link)) = state.link.take()
                    && over.is_some_and(|at| at.distance(from) < STILL)
                    && let Some(f) = &self.on_link
                {
                    shell.publish(f(link));
                }
            }
            mouse::Event::CursorMoved { .. } => {
                // The cursor and not the event: what the editor is in may be scrolled.
                let Some(at) = cursor.land().position() else {
                    return;
                };
                let at = at - (bounds.position() - Point::ORIGIN);
                if state.bar.is_some() {
                    self.pull_bar(state, at.y, bounds, shell);
                } else if let Some((_, last)) = state.drag {
                    state.drag = Some((at, last));
                    self.drag_to(state, at, shell);
                    shell.request_redraw();
                }
            }
            // The pointer cannot leave while a button is held, unless a drag to another program has taken it. The
            // release goes there, so the drag in the text ends here.
            mouse::Event::CursorLeft => {
                self.let_go(state, shell);
                state.link = None;
            }
            // Where all of the text is in view the wheel belongs to what the editor is in.
            mouse::Event::WheelScrolled { delta }
                if over.is_some() && self.bar(bounds).is_some() =>
            {
                self.send(state, shell, Action::Scroll(scrolled_by(delta)));
                shell.capture_event();
            }
            _ => {}
        }
    }

    fn pull_bar(
        &self,
        state: &mut State<Message>,
        y: f32,
        bounds: Rectangle,
        shell: &mut Shell<'_, Message>,
    ) {
        let (Some(grip), Some((top, height))) = (state.bar, self.bar(bounds)) else {
            return;
        };
        let most = self.content.0.borrow().view.most_scroll();
        let by = (y - grip - top) * most / (bounds.height - height).max(1.0);
        self.send(state, shell, Action::Scroll(by));
    }

    /// A press of the left button, or a tap.
    fn press(&self, state: &mut State<Message>, at: Point, shell: &mut Shell<'_, Message>) {
        let click = mouse::Click::new(at, mouse::Button::Left, state.last_click);
        state.last_click = Some(click);
        state.bubble.on_press();
        if !state.focused {
            shell.invalidate_layout();
        }
        state.focus();
        let action = match click.kind() {
            click::Kind::Single => Action::Click {
                at: place(self.inside(at)),
                select: state.modifiers.shift(),
            },
            click::Kind::Double => Action::SelectWord,
            click::Kind::Triple => Action::SelectLine,
        };
        self.send(state, shell, action);
    }

    fn right_click(&self, state: &mut State<Message>, at: Point, shell: &mut Shell<'_, Message>) {
        if !state.focused {
            shell.invalidate_layout();
        }
        state.focus();
        let point = place(self.inside(at));
        let (found, link, selected) = {
            let mut inner = self.content.0.borrow_mut();
            let crate::content::Inner { document, view, .. } = &mut *inner;
            let (found, _) = markdown_text::Shape::at_point(view, document, point);
            let exact = view.text_under(document, self.inside(at));
            let selected = document
                .selection()
                .is_some_and(|(a, b)| (a..=b).contains(&found));
            (found, exact.and_then(|p| document.link_at(p)), selected)
        };
        if !selected {
            self.send(
                state,
                shell,
                Action::Click {
                    at: point,
                    select: false,
                },
            );
            self.send(state, shell, Action::Release);
        }
        if let Some(f) = &self.on_right_click {
            // The app shows a menu of its own here.
            let around = self.content.document().link_around(found);
            state.bubble.closed = around.map(|(at, _)| (found.line, at.start));
            shell.publish(f(RightClick {
                at,
                place: found,
                link,
            }));
        }
    }

    /// A finger scrolls; one that stays where it is taps.
    fn on_touch(
        &self,
        state: &mut State<Message>,
        event: touch::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
        shell: &mut Shell<'_, Message>,
    ) {
        // The cursor is where the finger is, moved as far as what the editor is in is scrolled.
        let finger = |p: Point| cursor.land().position().unwrap_or(p);
        let local = |p: Point| finger(p) - (bounds.position() - Point::ORIGIN);
        match event {
            touch::Event::FingerPressed { id, position } => {
                if !bounds.contains(finger(position)) {
                    if state.focused {
                        state.unfocus();
                        shell.invalidate_layout();
                        shell.request_redraw();
                    }
                } else if state.touch.is_none() {
                    let at = local(position);
                    state.touch = Some(Touch {
                        finger: id,
                        last: at,
                        start: at,
                        scrolls: false,
                    });
                    shell.capture_event();
                }
            }
            touch::Event::FingerMoved { id, position } => {
                let at = local(position);
                let Some(t) = state.touch.as_mut().filter(|t| t.finger == id) else {
                    return;
                };
                t.scrolls |= t.start.distance(at) >= STILL;
                if t.scrolls {
                    let by = t.last.y - at.y;
                    t.last = at;
                    self.send(state, shell, Action::Scroll(by));
                }
                shell.capture_event();
            }
            touch::Event::FingerLifted { id, .. } => {
                let Some(t) = state.touch.take_if(|t| t.finger == id) else {
                    return;
                };
                if !t.scrolls {
                    let link = self.link_under(state, t.start);
                    self.press(state, t.start, shell);
                    self.send(state, shell, Action::Release);
                    if let (Some(f), Some(link)) = (&self.on_link, link) {
                        shell.publish(f(link));
                    }
                    shell.request_redraw();
                }
                shell.capture_event();
            }
            touch::Event::FingerLost { id, .. } => {
                state.touch.take_if(|t| t.finger == id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pull_grows_with_the_distance_and_never_jumps() {
        let pull = |beyond, ms| (pull(beyond, Duration::from_millis(ms)) * 100.0).round();
        assert_eq!(pull(1.0, 10), 60.0);
        assert_eq!(pull(-100.0, 10), -800.0);
        assert_eq!(pull(1000.0, 10), 1600.0);
        assert_eq!(pull(1000.0, 5000), 8000.0);
    }
}
