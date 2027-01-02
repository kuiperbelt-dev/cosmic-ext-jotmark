//! State of the renaming dialog, the tag strip, pictures and the Recently deleted view.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Weak;
use std::time::SystemTime;

use cosmic::iced::Point;
use cosmic::widget;
use cosmic::widget::image::Handle;
use notes_core::{DeletedFolder, Rename, Trashed};

use super::card_offer::CardOffer;
use super::folders::{FolderEdit, MenuTarget, Moving};
use super::last::LastAction;
use super::sync_ops::Removal;
use super::{CardPictures, Drawer, ImportState};
use crate::keys;
use crate::syncing::Picked;

/// What can outlast the naming of a note's file, and names the note by its path when it ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slow {
    Drag,
    /// The file chooser for a picture.
    Picture,
    /// A move, which saves the note first.
    Move,
}

/// A note that something slow was begun with: its path then, and its path now.
#[derive(Clone, Debug)]
pub struct Begun {
    pub what: Slow,
    pub at: String,
    pub now: String,
}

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
            (
                crate::fl!("feedback"),
                cosmic_ext_parts::feedback::feedback_link("jotmark", env!("CARGO_PKG_VERSION")),
            ),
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
    pub drawer: Option<Drawer>,
    /// "Some text could not be saved" is up.
    pub quit_ask: bool,
    pub about: widget::about::About,
    pub import: ImportState,
    /// How many exports were asked for, to tell their answers apart.
    pub import_asks: u64,
    /// The download folder, and the newest export in it while the import dialog asks for one.
    pub downloads: Option<std::path::PathBuf>,
    pub found: Option<notes_core::keep::Found>,
    /// The zip picked in that dialog was one of several.
    pub split_pick: bool,
    /// Where COSMIC's shortcuts are; `None` when they cannot be found.
    pub keys: Option<keys::Setup>,
    /// What the Quick Note key does now.
    pub key_state: Option<keys::State>,
    /// The text in the rename dialog while it is open.
    pub rename_input: Option<String>,
    /// The note the dialog renames.
    pub rename_of: String,
    /// The short messages that were shown.
    #[cfg(test)]
    pub said: Vec<String>,
    /// Number of the last paste asked for.
    pub paste_seq: u64,
    /// The last paste that was taken back before it came.
    pub paste_off: Option<u64>,
    /// The notes that something slow was begun with.
    pub begun: Vec<Begun>,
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
    /// The dialog for the marked note's tags: the tags in use when it opened, so that none moves or goes while one
    /// clicks.
    pub tags_ask: Option<Vec<String>>,
    /// The colors under the toolbar are on show.
    pub colors_open: bool,
    /// The dialog for a color of one's own.
    pub picker: Option<widget::color_picker::ColorPickerModel>,
    pub tag_input: String,
    pub tag_id: widget::Id,
    /// Decoded pictures by path, shrunk to fit the note column.
    pub img_cache: HashMap<PathBuf, Handle>,
    /// Other apps' things: what each link shows.
    pub cards: crate::cards::Cards,
    /// The note being dragged to another place, and where it would land.
    pub sort: crate::sorting::Sort,
    /// The text of the note being dragged, for the program it is dropped on.
    pub text_out: std::sync::Arc<std::sync::Mutex<String>>,
    /// -1 or 1 while the dragged note is held at an edge of the page, which then scrolls.
    pub sort_edge: i8,
    /// The links of the open note that are followed.
    pub wanted: Vec<scrap_core::Link>,
    /// Number of the last cache write asked for.
    pub cache_gen: u64,
    /// The open note's pictures by the name or path the note uses.
    pub images: HashMap<String, Handle>,
    /// The small pictures of the cards.
    pub card_pictures: CardPictures,
    /// The pictures the open note names, as last looked up.
    pub pictures: Vec<String>,
    /// The link that is being made or edited.
    pub link: Option<super::LinkForm>,
    pub link_text_id: widget::Id,
    pub link_address_id: widget::Id,
    pub trash: Vec<Trashed>,
    /// The note shown in the Recently deleted view, for the new editor.
    pub trash_text: Option<crate::text::OnePage>,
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
    /// The addresses the desktop was asked to open.
    #[cfg(test)]
    pub handed_on: Vec<String>,
    /// The pretend Google of a test.
    #[cfg(test)]
    pub google: Option<crate::syncing::Google>,
    /// The next engine's runs stop before the write after this many, as if the app had ended.
    #[cfg(test)]
    pub stop_after: Option<usize>,
    pub sign_in_field: widget::Id,
    /// Where the editor's caret was last reported.
    pub caret: Option<crate::caret::Caret>,
    /// When a link in the rich view was last clicked: the click also reaches the block under it.
    pub link_clicked: Option<std::time::Instant>,
    /// When a card's progress bar was last let go.
    pub bar_let_go: Option<std::time::Instant>,
    /// Counts clicks on pictures: only the last one, and not one that became a double click, goes on to edit.
    pub picture_clicks: u32,
    /// The note whose pictures are in `images`.
    pub images_of: String,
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
    /// The last delete or move, while Ctrl+Z is for it.
    pub last: Option<LastAction>,
    /// The toast that offers a card of what was just pasted.
    pub card_offer: Option<CardOffer>,
    /// When the Delete button over a note was last pressed.
    pub delete_clicked: Option<std::time::Instant>,
    /// While the notes folder is missing because another one took its place: the folder that was open.
    pub folder_before: Option<notes_core::vault::FolderId>,
    /// While the notes folder is missing: the notes that were listed, each with its body.
    pub notes_before: Vec<(String, String)>,
    /// While the notes folder is missing: typed text waits for it.
    pub text_kept: bool,
    /// Counts the notes folders opened, for the timers of their toasts.
    pub toasts_of: u32,
}

impl Default for Extras {
    fn default() -> Self {
        Extras {
            sort: Default::default(),
            text_out: Default::default(),
            sort_edge: 0,
            drawer: None,
            quit_ask: false,
            about: about(),
            import: ImportState::Closed,
            import_asks: 0,
            downloads: None,
            found: None,
            split_pick: false,
            keys: None,
            key_state: None,
            rename_input: None,
            #[cfg(test)]
            said: Vec::new(),
            paste_seq: 0,
            paste_off: None,
            begun: Vec::new(),
            rename_of: String::new(),
            rename_error: None,
            renames: Vec::new(),
            rename_seq: 0,
            untagged: Vec::new(),
            picks: Vec::new(),
            undo_seq: 0,
            rename_id: widget::Id::new("notes-rename"),
            tags_open: false,
            tags_ask: None,
            colors_open: false,
            picker: None,
            tag_input: String::new(),
            tag_id: widget::Id::new("notes-tag-input"),
            img_cache: HashMap::new(),
            cards: crate::cards::load(),
            wanted: Vec::new(),
            cache_gen: 0,
            images: HashMap::new(),
            card_pictures: CardPictures::default(),
            pictures: Vec::new(),
            link: None,
            link_text_id: widget::Id::new("notes-link-text"),
            link_address_id: widget::Id::new("notes-link-address"),
            trash: Vec::new(),
            trash_text: None,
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
            #[cfg(test)]
            google: None,
            #[cfg(test)]
            stop_after: None,
            #[cfg(test)]
            handed_on: Vec::new(),
            sign_in_field: widget::Id::new("notes-sign-in"),
            caret: None,
            link_clicked: None,
            bar_let_go: None,
            picture_clicks: 0,
            images_of: String::new(),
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
            last: None,
            card_offer: None,
            delete_clicked: None,
            folder_before: None,
            notes_before: Vec::new(),
            text_kept: false,
            toasts_of: 0,
        }
    }
}
