//! Where the keyboard goes when a dialog or the drawer comes up or goes.

use std::sync::LazyLock;
use std::time::Duration;

use cosmic::Element;
use cosmic::app::Task;
use cosmic::iced::Rectangle;
use cosmic::iced::advanced::widget::operation::{Focusable, Outcome, focusable};
use cosmic::iced::advanced::widget::{Operation, operate};
use cosmic::widget::{self, button};
use cosmic_ext_parts::named::alone;

use super::{App, Message};
use crate::caret::Caret;

/// Where the person works with the keyboard. It stays so while a button is pressed, a menu or a dialog is up, or
/// another window is used, and that is where the keyboard goes back to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Keyboard {
    /// The list of notes. No widget has the keyboard then: the window gives the keys to the list.
    #[default]
    List,
    /// The text of the open note.
    Note,
    Search,
}

/// Whether a message is a button or an entry of a menu that does something and leaves the person where they were.
/// What writes in the text at the caret, or opens a field, has the keyboard go there.
pub(super) fn leaves_the_keyboard(message: &Message) -> bool {
    use super::MenuAction as M;
    matches!(
        message,
        Message::Pin
            | Message::Color(crate::colors::ColorMsg::Set(_))
            | Message::ToggleMarkdown
            | Message::ToggleSidebar
            | Message::ToastUndo(..)
            // Its cross. One whose time is up sends `ToastExpired`.
            | Message::CloseToast(_)
            | Message::Menu(
                M::Undo
                    | M::Redo
                    | M::Pin
                    | M::ToggleMarkdown
                    | M::ToggleSidebar
                    | M::Cut
                    | M::Copy
                    | M::CopyMarkdown
                    | M::Paste
                    | M::SelectAll
                    | M::QuickNote
            )
    )
}

/// Whether a person did this and it can close a dialog, the drawer or a field. What comes by itself, such as the end of
/// a sync, an import or a toast, is not in the list: the person may be typing somewhere else by then.
pub(super) fn closes_something(message: &Message) -> bool {
    use super::{FolderMsg as F, ImportMsg, PageMsg, SyncMsg as S};
    match message {
        Message::FromMenu(m) => closes_something(m),
        Message::Key { .. }
        | Message::Menu(_)
        | Message::Nav(_)
        | Message::Select(_)
        | Message::ToggleTags
        | Message::Color(
            crate::colors::ColorMsg::Strip
            | crate::colors::ColorMsg::Set(_)
            | crate::colors::ColorMsg::Add
            | crate::colors::ColorMsg::Cancel,
        )
        | Message::CloseSettings
        | Message::QuitCancel
        | Message::RetryAsked
        | Message::RenameSubmit
        | Message::RenameCancel
        | Message::TagsDone
        | Message::TrashEmpty
        | Message::TrashKeep
        | Message::Import(ImportMsg::Close)
        | Message::Page(PageMsg::LinkSave | PageMsg::LinkCancel) => true,
        Message::Folder(m) => {
            matches!(
                m,
                F::Submit | F::Pick(_) | F::Confirm | F::Cancel | F::Delete(_)
            )
        }
        Message::Sync(m) => matches!(
            m,
            S::AskLater
                | S::DeletionsKeep
                | S::DeletionsAllow
                | S::MergeOnly
                | S::DownloadAll
                | S::SignInCancel
                | S::AccountRemove
        ),
        _ => false,
    }
}

/// Gives `to` the keyboard, or takes it from every widget when nothing has that name. The widget `but` keeps it: one
/// that was clicked has it before the app hears of that.
struct GiveBack {
    to: widget::Id,
    but: widget::Id,
    kept: bool,
}

impl Operation<cosmic::Action<Message>> for GiveBack {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<cosmic::Action<Message>>)) {
        operate(self);
    }

    fn focusable(
        &mut self,
        id: Option<&widget::Id>,
        _bounds: Rectangle,
        state: &mut dyn Focusable,
    ) {
        self.kept |= id == Some(&self.but) && state.is_focused();
    }

    fn finish(&self) -> Outcome<cosmic::Action<Message>> {
        if self.kept {
            Outcome::None
        } else {
            Outcome::Chain(Box::new(focusable::focus(self.to.clone())))
        }
    }
}

/// The control of the dialog that is up which the keyboard starts on: its main button, or Cancel where the
/// main one deletes for good.
pub(crate) static DIALOG_FOCUS: LazyLock<widget::Id> =
    LazyLock::new(|| widget::Id::new("notes-dialog-focus"));

/// `b` as the button of a dialog which the keyboard starts on. The buttons beside it differ from step to step.
pub(crate) fn starts_on<'a, M: Clone + 'static>(b: button::TextButton<'a, M>) -> Element<'a, M> {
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
        if let Some(form) = &self.x.link {
            // The words are there: what is wanted is where they lead.
            let id = if form.address.is_empty() && !form.label.is_empty() {
                &self.x.link_address_id
            } else {
                &self.x.link_text_id
            };
            widget::text_input::focus(id.clone())
        } else if self.x.moving.is_some() && self.s.ask.is_none() {
            // Its search field: typing narrows the list, and Enter moves.
            widget::text_input::focus(self.x.move_id.clone())
        } else if self.x.tags_ask.is_some() {
            widget::text_input::focus(self.x.tag_id.clone())
        } else if self.s.sign_in.is_some() {
            widget::text_input::focus(self.x.sign_in_field.clone())
        } else if self.dialog().is_some() {
            widget::button::focus(DIALOG_FOCUS.clone())
        } else {
            Task::none()
        }
    }

    /// Gives the text of the note the keyboard, where keys can go into it as it is shown.
    pub(super) fn focus_editor(&mut self) -> Task<Message> {
        if self.desk.get().is_some_and(|o| o.text.takes_keys()) {
            self.keyboard = Keyboard::Note;
            widget::text_input::focus(self.editor_id.clone())
        } else {
            Task::none()
        }
    }

    /// Takes the keyboard from every widget, so that the keys are for the list.
    pub(super) fn focus_list(&mut self) -> Task<Message> {
        self.keyboard = Keyboard::List;
        // No widget has this name.
        widget::text_input::focus(widget::Id::unique())
    }

    /// Gives the keyboard back to where the person works, after something that they did. While a dialog, the drawer or
    /// a field is open it stays where it is, and so it does in the search box.
    pub(super) fn give_back(&mut self) -> Task<Message> {
        if self.something_is_open() {
            return Task::none();
        }
        let to = match self.keyboard {
            // No widget has this name.
            Keyboard::List => widget::Id::unique(),
            Keyboard::Note if self.desk.get().is_some_and(|o| o.text.takes_keys()) => {
                self.editor_id.clone()
            }
            Keyboard::Note => return Task::none(),
            Keyboard::Search => self.search_id.clone(),
        };
        operate(GiveBack {
            to,
            but: self.search_id.clone(),
            kept: false,
        })
    }

    /// Whether a part of the window is there that takes the keyboard: a dialog, the drawer, the tags or the field for a
    /// folder's name.
    pub(super) fn something_is_open(&self) -> bool {
        use cosmic::Application;
        self.x.drawer.is_some()
            || self.x.tags_open
            || self.x.colors_open
            || self.x.folder_edit.is_some()
            || self.dialog().is_some()
    }

    /// Whether the person works in the text of the note.
    pub(crate) fn works_in_note(&self) -> bool {
        self.keyboard == Keyboard::Note
    }

    /// The `[[` list belongs to the caret: it closes when the text loses the keyboard.
    pub(super) fn on_caret(&mut self, at: Option<Caret>) {
        self.x.caret = at;
        if at.is_none() {
            self.popup = None;
        } else {
            self.keyboard = Keyboard::Note;
        }
    }
}
