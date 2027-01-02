//! The pretend Google Drive of the `google-drive` crate, with the notes provider on top of it.

#![allow(dead_code)]

use google_signin::Session;
use notes_sync::drive::Drive;

#[path = "../../../../vendor/google-drive/tests/drivestub/mod.rs"]
mod stub;
pub use stub::*;

pub trait NotesDrive {
    /// A provider signed in here, with the folder found by name.
    fn drive(&self) -> Drive;
}

impl NotesDrive for Stub {
    fn drive(&self) -> Drive {
        let (config, urls) = self.google();
        Drive::new(Session::new(config, "refresh"), urls, "Jotmark", None)
    }
}
