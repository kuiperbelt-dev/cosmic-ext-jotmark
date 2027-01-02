//! Sync of a notes vault with a folder on a remote service.
//!
//! - [`merge`]: the three-way line merge against the base.
//! - [`store`]: the per-account SQLite database of bases, the crash journal, conflicts and history.
//! - [`provider`]: what a service must offer; [`webdav`], [`drive`] and [`memory`] implement it.
//! - [`engine`]: one sync run over a vault folder.

#![cfg_attr(not(test), warn(clippy::print_stderr, clippy::print_stdout))]

pub mod drive;
pub mod engine;
pub mod memory;
pub mod merge;
pub mod provider;
pub mod store;

pub use engine::{Engine, Report};
pub use memory::MemoryRemote;
pub use provider::{Cond, Entry, Listing, Provider};
pub use store::{Base, Conflict, ConflictKind, MergeRecord, Store};
pub mod webdav;
