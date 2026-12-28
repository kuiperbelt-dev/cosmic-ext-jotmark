//! What the person at the editor does, as values that the widget sends to the app and the app gives to the document.

use std::sync::Arc;

use crate::command::Command;
use crate::paste::Formatted;

/// A place in the editor, from the left and top of its visible part.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    WordLeft,
    WordRight,
    /// To the start of the row, then in front of its Markdown.
    Home,
    End,
    PageUp,
    PageDown,
    DocumentStart,
    DocumentEnd,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// A typed character. A run of them is one undo step.
    Insert(char),
    /// Text that goes in as it is.
    Paste(Arc<String>),
    /// Text of another program, which becomes Markdown.
    PasteFormatted(Arc<Formatted>),
    /// Goes on with a list, or ends it on an empty item.
    Enter,
    /// The selection, or the character before the caret.
    Backspace,
    /// The selection, or the character after the caret.
    Delete,
    /// Checks or unchecks the box of the line with this [`id`](crate::Line::id), wherever it is by now; nothing when
    /// the line is gone or was changed. Caret and selection stay.
    ToggleCheck { id: u64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Move(Motion),
    /// Moves the caret and keeps the other end of the selection.
    Select(Motion),
    SelectWord,
    SelectLine,
    SelectAll,
    ClearSelection,
    Edit(Edit),
    /// Puts a mark on the selection, or takes it off.
    Format(Command),
    /// Shows the link at the caret as text, with its address, until the caret leaves it.
    ShowAddress,
    Undo,
    Redo,
    /// The pointer goes down. `select` keeps the other end of the selection.
    Click {
        at: Point,
        select: bool,
    },
    /// The pointer moves while it is down.
    Drag(Point),
    /// The pointer comes up.
    Release,
    /// Down by this many pixels.
    Scroll(f32),
}

impl Action {
    /// Whether it may change the text.
    pub fn is_edit(&self) -> bool {
        matches!(
            self,
            Action::Edit(_) | Action::Format(_) | Action::Undo | Action::Redo
        )
    }
}
