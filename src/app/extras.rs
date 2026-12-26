//! State of the renaming dialog, the tag strip, pictures and the Recently deleted view.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Weak;
use std::time::SystemTime;

use cosmic::iced::Point;
use cosmic::widget;
use cosmic::widget::image::Handle;
use notes_core::{DeletedFolder, Rename, Trashed};

use super::folders::{FolderEdit, MenuTarget, Moving};
use super::sync_ops::Removal;
use super::{Drawer, ImportState};
use crate::keys;
use crate::syncing::Picked;

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

/// The developer's name, as the metainfo file gives it.
const AUTHOR: &str = "Preston Brown";

fn about() -> widget::about::About {
    widget::about::About::default()
        .name(crate::DISPLAY_NAME)
        .icon(widget::icon::from_name(crate::APP_ID))
        .version(env!("CARGO_PKG_VERSION"))
        .author(AUTHOR)
        .comments(crate::fl!("about-comments"))
        .license(env!("CARGO_PKG_LICENSE"))
        .license_url("https://spdx.org/licenses/GPL-3.0-or-later.html")
        .links([
            (crate::fl!("repository"), REPOSITORY.to_string()),
            (crate::fl!("support"), format!("{REPOSITORY}/issues")),
        ])
}

/// What removing one tag changed, for its Undo.
pub struct Untagged {
    pub rel: String,
    pub tag: String,
    /// Its place in the list.
    pub at: usize,
    /// The frontmatter before and after.
    pub before: Option<Vec<String>>,
    pub after: Option<Vec<String>>,
}

pub struct Extras {
    pub drawer: Drawer,
    pub about: widget::about::About,
    pub import: ImportState,
    /// How many exports were asked for, to tell their answers apart.
    pub import_asks: u64,
    /// Where COSMIC's shortcuts are; `None` when they cannot be found.
    pub keys: Option<keys::Setup>,
    /// What the Quick Note key does now.
    pub key_state: Option<keys::State>,
    /// The text in the rename dialog while it is open.
    pub rename_input: Option<String>,
    /// The note the dialog renames.
    pub rename_of: String,
    /// Why the typed name was not taken.
    pub rename_error: Option<String>,
    /// The renames that can still be undone, each under the number its toast carries.
    pub renames: Vec<(u64, Rename)>,
    pub rename_seq: u64,
    /// The removed tags and line choices that can still be undone, numbered like the renames.
    pub untagged: Vec<(u64, Untagged)>,
    pub picks: Vec<(u64, Picked)>,
    pub undo_seq: u64,
    pub rename_id: widget::Id,
    pub tags_open: bool,
    pub tag_input: String,
    pub tag_id: widget::Id,
    /// Decoded pictures by path, shrunk to fit the note column.
    pub img_cache: HashMap<PathBuf, Handle>,
    /// The open note's pictures by the name or path the note uses.
    pub images: HashMap<String, Handle>,
    pub trash: Vec<Trashed>,
    pub trash_sel: Option<String>,
    pub trash_count: usize,
    /// "Delete for good?" is up, for these notes: name in the trash and time of deletion.
    pub purge_ask: Option<Vec<(String, SystemTime)>>,
    /// An account whose removal can still be undone.
    pub removing: Option<Removal>,
    /// Number of the last sync run started.
    pub runs: u64,
    /// State files being deleted once the work on them ends.
    pub clearing: Vec<(PathBuf, Weak<()>)>,
    pub remove_seq: u64,
    /// Ids of the accounts whose password was forgotten.
    pub forgotten: Vec<String>,
    /// Number of the last sign-in dialog opened.
    pub sign_ins: u64,
    /// The new passwords saved, in place of the keyring.
    #[cfg(test)]
    pub stored: Vec<(String, String)>,
    pub sign_in_field: widget::Id,
    /// Where the editor's caret was last reported.
    pub caret: Option<crate::caret::Caret>,
    pub drawer_first: widget::Id,
    /// When a link in the rich view was last clicked: the click also reaches the block under it.
    pub link_clicked: Option<std::time::Instant>,
    /// The folder name being typed.
    pub folder_edit: Option<FolderEdit>,
    pub folder_id: widget::Id,
    /// The "Move to…" dialog.
    pub moving: Option<Moving>,
    pub move_id: widget::Id,
    pub move_list_id: widget::Id,
    /// The right-click menu that is open, and where in the window's content.
    pub menu: Option<(MenuTarget, Point)>,
    pub pointer: Point,
    /// The folder a dragged note is over.
    pub drag_over: Option<String>,
    /// The moves that can still be undone, numbered like the renames; true for a folder.
    pub moves: Vec<(u64, Rename, bool)>,
    pub deleted_folders: Vec<(u64, DeletedFolder)>,
}

impl Default for Extras {
    fn default() -> Self {
        Extras {
            drawer: Drawer::default(),
            about: about(),
            import: ImportState::Closed,
            import_asks: 0,
            keys: None,
            key_state: None,
            rename_input: None,
            rename_of: String::new(),
            rename_error: None,
            renames: Vec::new(),
            rename_seq: 0,
            untagged: Vec::new(),
            picks: Vec::new(),
            undo_seq: 0,
            rename_id: widget::Id::new("notes-rename"),
            tags_open: false,
            tag_input: String::new(),
            tag_id: widget::Id::new("notes-tag-input"),
            img_cache: HashMap::new(),
            images: HashMap::new(),
            trash: Vec::new(),
            trash_sel: None,
            trash_count: 0,
            purge_ask: None,
            removing: None,
            runs: 0,
            clearing: Vec::new(),
            remove_seq: 0,
            forgotten: Vec::new(),
            sign_ins: 0,
            #[cfg(test)]
            stored: Vec::new(),
            sign_in_field: widget::Id::new("notes-sign-in"),
            caret: None,
            drawer_first: widget::Id::new("notes-drawer-first"),
            link_clicked: None,
            folder_edit: None,
            folder_id: widget::Id::new("notes-folder-name"),
            moving: None,
            move_id: widget::Id::new("notes-move-search"),
            move_list_id: widget::Id::new("notes-move-list"),
            menu: None,
            pointer: Point::ORIGIN,
            drag_over: None,
            moves: Vec::new(),
            deleted_folders: Vec::new(),
        }
    }
}
