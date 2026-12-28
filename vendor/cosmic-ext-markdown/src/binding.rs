//! What keys do.

use cosmic::iced::keyboard::{Key, key::Named};
use cosmic::iced::widget::text_editor::{self, KeyPress};
use markdown_text::{Action, Command, Edit, Motion};

/// What a key press does in an [`Editor`](crate::Editor).
#[derive(Clone, Debug, PartialEq)]
pub enum Binding<Message> {
    /// Sent to the app for its document.
    Action(Action),
    Copy,
    /// Copies the Markdown as it is written, as plain text.
    CopySource,
    Cut,
    Paste,
    /// Pastes the words alone.
    PastePlain,
    /// Gives the keyboard up.
    Unfocus,
    /// One after the other.
    Sequence(Vec<Self>),
    /// A message of the app's own.
    Custom(Message),
}

fn motion(m: text_editor::Motion) -> Motion {
    use text_editor::Motion as M;
    match m {
        M::Left => Motion::Left,
        M::Right => Motion::Right,
        M::Up => Motion::Up,
        M::Down => Motion::Down,
        M::WordLeft => Motion::WordLeft,
        M::WordRight => Motion::WordRight,
        M::Home => Motion::Home,
        M::End => Motion::End,
        M::PageUp => Motion::PageUp,
        M::PageDown => Motion::PageDown,
        M::DocumentStart => Motion::DocumentStart,
        M::DocumentEnd => Motion::DocumentEnd,
    }
}

impl<Message> Binding<Message> {
    /// The default: the keys of iced's `text_editor`, Ctrl+Z, Ctrl+Shift+Z and Ctrl+Y, Ctrl+Shift+V to
    /// paste as plain text, and Tab and Shift+Tab to move list items in and out. The other commands have no keys of their
    /// own: an app gives them some with [`Action::Format`]. That with [`Command::Link`] does not go to the document but to
    /// [`on_edit_link`](crate::Editor::on_edit_link).
    pub fn from_key_press(mut press: KeyPress) -> Option<Self> {
        use text_editor::Binding as B;
        if !matches!(press.status, text_editor::Status::Focused { .. }) {
            return None;
        }
        let mods = press.modifiers;
        let text = press.text.clone().unwrap_or_default();
        if mods.command() && !mods.alt() {
            match press.key.to_latin(press.physical_key) {
                Some('z') if mods.shift() => return Some(Self::Action(Action::Redo)),
                Some('z') => return Some(Self::Action(Action::Undo)),
                Some('y') => return Some(Self::Action(Action::Redo)),
                Some('v') if mods.shift() => return Some(Self::PastePlain),
                _ => {}
            }
        }
        if mods.control() || mods.alt() || mods.logo() {
            // Such a key is a shortcut of the app's or the desktop's, never text. AltGr is none of the three.
            if press.key == Key::Named(Named::Enter) {
                return None;
            }
            press.text = None;
        } else if press.key == Key::Named(Named::Tab) {
            let way = if mods.shift() {
                Command::Outdent
            } else {
                Command::Indent
            };
            return Some(Self::Action(Action::Format(way)));
        }
        let edit = |e| Self::Action(Action::Edit(e));
        Some(match B::<()>::from_key_press(press)? {
            B::Unfocus => Self::Unfocus,
            B::Copy => Self::Copy,
            B::Cut => Self::Cut,
            B::Paste => Self::Paste,
            B::Move(m) => Self::Action(Action::Move(motion(m))),
            B::Select(m) => Self::Action(Action::Select(motion(m))),
            B::SelectWord => Self::Action(Action::SelectWord),
            B::SelectLine => Self::Action(Action::SelectLine),
            B::SelectAll => Self::Action(Action::SelectAll),
            // A key can give more than one character, as some letters of Arabic do.
            B::Insert(c) if text.chars().nth(1).is_none() => edit(Edit::Insert(c)),
            B::Insert(_) => {
                let typed = text.chars().filter(|c| !c.is_control());
                Self::Sequence(typed.map(|c| edit(Edit::Insert(c))).collect())
            }
            B::Enter => edit(Edit::Enter),
            B::Backspace => edit(Edit::Backspace),
            B::Delete => edit(Edit::Delete),
            B::Sequence(_) | B::Custom(()) => return None,
        })
    }
}
