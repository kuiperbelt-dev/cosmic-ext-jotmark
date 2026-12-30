//! A folder of Markdown files as a notes vault: reading, writing, searching and watching.
//!
//! No threads except the watcher's, and no user interface. Files are the only storage: a note's
//! pinned flag and tags live in its frontmatter, and everything else in the frontmatter is kept
//! byte for byte.

#![cfg_attr(not(test), warn(clippy::print_stderr, clippy::print_stdout))]

pub mod attach;
pub mod base;
pub mod blocks;
pub mod color;
pub mod drawn_table;
pub mod folders;
pub mod frontmatter;
pub mod group;
pub mod keep;
pub mod links;
pub mod markdown;
pub mod order;
pub mod quick;
pub mod reading;
pub mod rename;
pub mod trash;
pub mod vault;
pub mod watch;

pub use attach::Attachment;
pub use base::{BaseStore, MemoryBase};
pub use blocks::{Align, Block};
pub use color::NoteColor;
pub use folders::{DeletedFolder, FolderError, FolderRow};
pub use frontmatter::Document;
pub use group::{Group, group_of};
pub use markdown::{Checklist, Span, SpanKind};
pub use order::Order;
pub use reading::{Inline, Link, Style};
pub use rename::{LinkEdit, Rename};
pub use trash::Trashed;
pub use vault::{
    Hit, Merger, Note, SaveOutcome, Scope, Vault, conflict_rel, file_stem_for, folder_of,
    is_untitled, join_rel as vault_join, split_ext, unique_name, write_lock,
};
