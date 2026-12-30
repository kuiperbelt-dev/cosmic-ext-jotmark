//! Markdown text being edited, without a screen: the text and its lines, what each line and piece of it is, the caret
//! and selection, moves, edits and undo.
//!
//! The text is always the plain Markdown, byte for byte. [`Document`] holds it, [`Action`]s change it, and [`Shown`]
//! is what a line looks like while its Markdown is hidden. Anything that depends on how the text is drawn, such as
//! moving up a row, is asked of a [`Shape`].

mod action;
mod agree;
mod blocks;
mod by_hand;
mod cell;
mod clip;
mod command;
mod difference;
mod document;
mod drawn;
mod enter;
mod formatted;
mod history;
#[cfg(feature = "html")]
mod html;
mod inline;
mod joined;
mod limit;
mod lines;
mod links;
mod list;
mod moves;
mod new_lines;
mod notes;
mod numbers;
mod others;
mod paste;
mod pieces;
mod read;
mod rewrite;
mod runs;
mod seen;
mod shape;
mod shown;
mod table;
mod typed;

pub use action::{Action, Edit, Motion, Point};
pub use clip::Clip;
pub use command::{Command, Formats};
pub use document::Document;
#[cfg(feature = "html")]
pub use html::{FromHtml, from_html};
pub use lines::{Ending, Line, Pos};
pub use links::{EditKind, EditLink};
pub use paste::Formatted;
pub use pieces::{Link, Piece, PieceKind, pieces};
pub use read::{Align, Item, LineKind, Syntax, alignments, cells};
pub use shape::{Plain, Shape, row_of};
pub use shown::{InTable, LinkMarks, Reveal, Shown, Style, show, show_part};
