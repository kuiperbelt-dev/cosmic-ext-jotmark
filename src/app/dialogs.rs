//! Where the keyboard goes when a dialog or the drawer comes up or goes.

use std::sync::LazyLock;
use std::time::Duration;

use cosmic::Element;
use cosmic::app::Task;
use cosmic::widget::{self, button};

use super::{App, Message};
use crate::caret::Caret;
use crate::named::alone;

/// The control of the dialog that is up which the keyboard starts on: its main button, or Cancel where the
/// main one deletes for good.
pub(crate) static DIALOG_FOCUS: LazyLock<widget::Id> =
    LazyLock::new(|| widget::Id::new("notes-dialog-focus"));

/// `b` as the button of a dialog which the keyboard starts on. The buttons beside it differ from step to step.
pub(crate) fn starts_on<'a>(b: button::TextButton<'a, Message>) -> Element<'a, Message> {
    alone(b.id(DIALOG_FOCUS.clone()))
}

/// Asks for the focus once the dialog or drawer has been drawn.
pub(super) fn focus_dialog() -> Task<Message> {
    Task::future(async {
        tokio::time::sleep(Duration::from_millis(60)).await;
        cosmic::Action::App(Message::FocusDialog)
    })
}

impl App {
    pub(super) fn focus_dialog_control(&mut self) -> Task<Message> {
        use cosmic::Application;
        if self.x.moving.is_some() && self.s.ask.is_none() {
            // Its search field: typing narrows the list, and Enter moves.
            widget::text_input::focus(self.x.move_id.clone())
        } else if self.s.sign_in.is_some() {
            widget::text_input::focus(self.x.sign_in_field.clone())
        } else if self.dialog().is_some() {
            widget::button::focus(DIALOG_FOCUS.clone())
        } else if self.core.window.show_context {
            widget::button::focus(self.x.drawer_first.clone())
        } else {
            Task::none()
        }
    }

    pub(super) fn focus_editor(&mut self) -> Task<Message> {
        if self.source_mode() {
            widget::text_input::focus(self.editor_id.clone())
        } else {
            Task::none()
        }
    }

    /// The `[[` list belongs to the caret: it closes when the text loses the keyboard.
    pub(super) fn on_caret(&mut self, at: Option<Caret>) {
        self.x.caret = at;
        if at.is_none() {
            self.popup = None;
        }
    }
}
