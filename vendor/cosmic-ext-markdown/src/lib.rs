//! A Markdown editor for libcosmic. The text stays drawn while it is typed in and no sign of the Markdown is on
//! show, as in a word processor; or, as an option, only those of the piece that the caret touches.
//!
//! An app keeps a [`Content`], shows it with an [`Editor`], and hands each [`Action`] that the editor sends to
//! [`Content::perform`], as with iced's `text_editor`. The text and all that can be done to it is a [`Document`] of the
//! `markdown-text` crate, which is exported here as [`text`]. `docs/USING.md` has a complete example.

mod binding;
mod bubble;
mod cells;
pub mod clipboard;
mod content;
mod draw;
mod editor;
mod events;
mod look;
mod parts;
mod shaped;
mod view;

pub use binding::Binding;
pub use content::{CaretPlace, Content, Place};
pub use cosmic::iced::widget::text_editor::{KeyPress, Status};
pub use editor::{Editor, Embedded, RightClick};
pub use markdown_text as text;
pub use markdown_text::{
    Action, Clip, Command, Document, Edit, EditKind, EditLink, Formats, Formatted, Line, LineKind,
    Link, Motion, Pos, Syntax,
};
pub use view::Gaps;
