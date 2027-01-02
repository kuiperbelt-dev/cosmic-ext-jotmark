//! Making, renaming, moving and deleting folders, moving notes into them, the right-click menus that ask for
//! it, and each action's Undo.

use cosmic_ext_log::{debug, error, warning};
use std::borrow::Cow;
use std::sync::{Arc, Mutex, PoisonError};

use cosmic::app::Task;
use cosmic::cosmic_config::CosmicConfigEntry;
use cosmic::iced::Point;
use cosmic::iced::clipboard::mime::{AllowedMimeTypes, AsMimeTypes};
use cosmic::iced::widget::scrollable::RelativeOffset;
use cosmic::widget;
use cosmic::widget::toaster::Toast;
use notes_core::folders::{FolderError, folder_name, is_within, moved};
use notes_core::{DeletedFolder, Rename, folder_of};

use super::extras::Slow;
use super::{App, Message, Nav, Pane, focus_dialog};
use crate::fl;

/// What a right click asked about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuTarget {
    /// A folder, or the notes folder itself when empty.
    Folder(String),
    Note(String),
}

/// What "Move to…" moves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MoveWhat {
    Note(String),
    Folder(String),
}

/// The folder name being typed in the sidebar.
#[derive(Clone, Debug)]
pub struct FolderEdit {
    /// The folder being renamed; `None` for a new one.
    pub renaming: Option<String>,
    /// The folder the name is in, empty for the notes folder.
    pub parent: String,
    pub text: String,
    pub error: Option<String>,
}

/// The "Move to…" dialog.
#[derive(Clone, Debug)]
pub struct Moving {
    pub what: MoveWhat,
    pub query: String,
    pub selected: usize,
}

#[derive(Clone, Debug)]
pub enum FolderMsg {
    /// A new folder in this one.
    New(String),
    Rename(String),
    Input(String),
    Submit,
    Delete(String),
    AskMove(MoveWhat),
    Query(String),
    /// Down, or up.
    Step(bool),
    /// Move to the destination at this place in the list.
    Pick(usize),
    Confirm,
    Cancel,
    UndoMove(u64),
    UndoDelete(u64),
    Menu(MenuTarget),
    CloseMenu,
    /// The note at this path is dragged from its row.
    Dragged(String),
    /// Where the right button went down.
    Pointer(Point),
    DragOver(Option<String>),
    Drop(String, Option<NoteDrag>),
}

/// A note being dragged, by its path below the notes folder.
#[derive(Clone, Debug)]
pub struct NoteDrag(pub String);

pub const NOTE_MIME: &str = "application/x-jotmark-note";

impl AsMimeTypes for NoteDrag {
    fn available(&self) -> Cow<'static, [String]> {
        Cow::Owned(vec![NOTE_MIME.to_string()])
    }

    fn as_bytes(&self, mime_type: &str) -> Option<Cow<'static, [u8]>> {
        (mime_type == NOTE_MIME).then(|| Cow::Owned(self.0.clone().into_bytes()))
    }
}

/// A note on its way out of the list: its path for the window itself, and its text for other programs. The text is
/// put there when the drag begins, see [`App::text_out`].
#[derive(Clone)]
pub struct NoteOut {
    pub rel: String,
    pub text: Arc<Mutex<String>>,
}

const MARKDOWN: &str = "text/markdown";
const PLAIN: [&str; 3] = ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING"];

impl AsMimeTypes for NoteOut {
    // The richest first, and all of them from the start: the text is not there yet when the drag begins.
    fn available(&self) -> Cow<'static, [String]> {
        [NOTE_MIME, MARKDOWN]
            .into_iter()
            .chain(PLAIN)
            .map(str::to_string)
            .collect()
    }

    fn as_bytes(&self, mime_type: &str) -> Option<Cow<'static, [u8]>> {
        let text = || self.text.lock().unwrap_or_else(PoisonError::into_inner);
        let bytes = match mime_type {
            NOTE_MIME => self.rel.clone(),
            m if m == MARKDOWN || PLAIN.contains(&m) => text().clone(),
            _ => return None,
        };
        Some(Cow::Owned(bytes.into_bytes()))
    }
}

impl AllowedMimeTypes for NoteDrag {
    fn allowed() -> Cow<'static, [String]> {
        Cow::Owned(vec![NOTE_MIME.to_string()])
    }
}

impl TryFrom<(Vec<u8>, String)> for NoteDrag {
    type Error = ();

    fn try_from((data, mime): (Vec<u8>, String)) -> Result<Self, ()> {
        if mime != NOTE_MIME {
            return Err(());
        }
        String::from_utf8(data).map(NoteDrag).map_err(|_| ())
    }
}

impl App {
    /// Puts the note's text where the drag that has begun finds it: what the editor holds for a note that is open
    /// or not saved, else what the folder has. An empty note gives its title.
    fn text_out(&mut self, rel: &str) {
        let mut open = self.desk.unsaved().chain(self.desk.get());
        let text = match open.find(|o| o.rel == rel) {
            Some(o) => o.text.body(),
            None => self.vault().note(rel).map_or("", |n| n.body()).to_string(),
        };
        let text = match self.vault().note(rel) {
            Some(note) if text.trim().is_empty() => note.title.clone(),
            _ => text,
        };
        *self
            .x
            .text_out
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = text;
    }
}

fn error_line(e: &FolderError) -> Option<String> {
    match e {
        FolderError::Empty => Some(fl!("rename-empty")),
        FolderError::Taken => Some(fl!("folder-taken")),
        FolderError::Inside | FolderError::Io(_) => None,
    }
}

impl App {
    /// The folder the list shows, empty for any other list.
    pub(crate) fn chosen_folder(&self) -> String {
        match &self.nav {
            Nav::Folder(f) if self.query.is_empty() => f.clone(),
            _ => String::new(),
        }
    }

    /// Where the thing "Move to…" is about can go, narrowed by what is typed. Empty is the notes folder.
    pub(crate) fn destinations(&self) -> Vec<String> {
        let Some(m) = &self.x.moving else {
            return Vec::new();
        };
        let words: Vec<String> = m.query.split_whitespace().map(str::to_lowercase).collect();
        let main = fl!("all-notes");
        std::iter::once(String::new())
            .chain(self.vault.folder_tree().into_iter().map(|r| r.rel))
            .filter(|to| match &m.what {
                MoveWhat::Note(rel) => folder_of(rel) != to,
                MoveWhat::Folder(f) => folder_of(f) != to && !is_within(to, f),
            })
            .filter(|to| {
                let shown = if to.is_empty() { &main } else { to }.to_lowercase();
                words.iter().all(|w| shown.contains(w))
            })
            .collect()
    }

    pub(super) fn on_folder(&mut self, message: FolderMsg) -> Task<Message> {
        match message {
            FolderMsg::New(parent) => return self.name_folder(None, parent),
            FolderMsg::Rename(rel) => {
                let parent = folder_of(&rel).to_string();
                return self.name_folder(Some(rel), parent);
            }
            FolderMsg::Input(text) => {
                if let Some(e) = self.x.folder_edit.as_mut() {
                    e.text = text;
                    e.error = None;
                }
            }
            FolderMsg::Submit => return self.folder_submit(),
            FolderMsg::Delete(rel) => return self.delete_folder(&rel),
            FolderMsg::AskMove(what) => return self.ask_move(what),
            FolderMsg::Query(q) => {
                if let Some(m) = self.x.moving.as_mut() {
                    m.query = q;
                    m.selected = 0;
                }
            }
            FolderMsg::Step(down) => return self.step_destination(down),
            FolderMsg::Pick(i) => {
                if let Some(m) = self.x.moving.as_mut() {
                    m.selected = i;
                }
                return self.confirm_move();
            }
            FolderMsg::Confirm => return self.confirm_move(),
            FolderMsg::Cancel => self.x.moving = None,
            FolderMsg::UndoMove(n) => return self.undo_move(n),
            FolderMsg::UndoDelete(n) => return self.undo_delete_folder(n),
            FolderMsg::Menu(target) => {
                if let MenuTarget::Note(rel) = &target {
                    self.select(rel);
                }
                self.x.menu = Some((target, self.x.pointer));
            }
            FolderMsg::CloseMenu => self.x.menu = None,
            FolderMsg::Pointer(at) => self.x.pointer = at,
            FolderMsg::Dragged(rel) => {
                self.text_out(&rel);
                self.begin(Slow::Drag, &rel);
                self.drag_began(&rel);
            }
            FolderMsg::DragOver(over) => self.x.drag_over = over,
            FolderMsg::Drop(into, note) => {
                self.x.drag_over = None;
                self.drag_ended();
                if let Some(NoteDrag(rel)) = note {
                    let rel = self.end(Slow::Drag, &rel);
                    return self.move_to(MoveWhat::Note(rel), &into);
                }
            }
        }
        Task::none()
    }

    /// Puts a field for a folder's name into the sidebar.
    fn name_folder(&mut self, renaming: Option<String>, parent: String) -> Task<Message> {
        self.popup = None;
        self.sidebar_open = true;
        let text = renaming
            .as_deref()
            .map(|r| r.rsplit('/').next().unwrap_or(r).to_string())
            .unwrap_or_default();
        self.x.folder_edit = Some(FolderEdit {
            renaming,
            parent,
            text,
            error: None,
        });
        Task::batch([
            widget::text_input::focus(self.x.folder_id.clone()),
            widget::text_input::select_all(self.x.folder_id.clone()),
        ])
    }

    fn folder_submit(&mut self) -> Task<Message> {
        let Some(edit) = self.x.folder_edit.clone() else {
            return Task::none();
        };
        self.save_now();
        match &edit.renaming {
            None => match self.vault.create_folder(&edit.parent, &edit.text) {
                Ok(rel) => {
                    self.x.folder_edit = None;
                    debug!("notes", "a folder was made");
                    self.query.clear();
                    self.nav = Nav::Folder(rel);
                    self.refresh_list();
                    self.select_first_if_none_visible();
                    Task::none()
                }
                Err(e) => self.folder_refused(e),
            },
            Some(rel) => {
                // The same name again is no change, whatever its case rules say.
                if folder_name(&edit.text).as_deref() == rel.rsplit('/').next() {
                    self.x.folder_edit = None;
                    return Task::none();
                }
                match self.vault.rename_folder(rel, &edit.text) {
                    Ok(done) => {
                        self.x.folder_edit = None;
                        let said = fl!("folder-renamed");
                        self.after_move(done, true, said)
                    }
                    Err(e) => self.folder_refused(e),
                }
            }
        }
    }

    fn folder_refused(&mut self, e: FolderError) -> Task<Message> {
        match error_line(&e) {
            Some(line) => {
                if let Some(edit) = self.x.folder_edit.as_mut() {
                    edit.error = Some(line);
                }
                widget::text_input::focus(self.x.folder_id.clone())
            }
            None => {
                error!("folder-failed", "a folder could not be changed");
                self.x.folder_edit = None;
                self.toast_failed(fl!("folder-failed"))
            }
        }
    }

    fn toast_failed(&mut self, said: String) -> Task<Message> {
        self.timed_toast(Toast::new(said))
    }

    fn ask_move(&mut self, mut what: MoveWhat) -> Task<Message> {
        self.save_to_move(&mut what, false);
        self.popup = None;
        self.x.drawer = None;
        self.x.moving = Some(Moving {
            what,
            query: String::new(),
            selected: 0,
        });
        focus_dialog()
    }

    /// Saves before a move, and with `left` names the file of a new note. Either can give the note that moves its name.
    fn save_to_move(&mut self, what: &mut MoveWhat, left: bool) {
        if let MoveWhat::Note(rel) = what {
            self.begin(Slow::Move, rel);
        }
        self.save_now();
        if left {
            self.name_left();
        }
        if let MoveWhat::Note(rel) = what {
            *rel = self.end(Slow::Move, rel);
        }
    }

    fn step_destination(&mut self, down: bool) -> Task<Message> {
        let n = self.destinations().len();
        let Some(m) = self.x.moving.as_mut().filter(|_| n > 0) else {
            return Task::none();
        };
        m.selected = if down {
            (m.selected + 1) % n
        } else {
            (m.selected + n - 1) % n
        };
        // An offset in proportion to the place in the list always has that row in view.
        let y = m.selected as f32 / (n.max(2) - 1) as f32;
        cosmic::iced::widget::operation::snap_to(
            self.x.move_list_id.clone(),
            RelativeOffset { x: 0.0, y },
        )
    }

    fn confirm_move(&mut self) -> Task<Message> {
        let to = self.destinations();
        let Some(m) = self.x.moving.as_ref() else {
            return Task::none();
        };
        let Some(into) = to.get(m.selected).cloned() else {
            return Task::none();
        };
        let what = m.what.clone();
        self.x.moving = None;
        self.move_to(what, &into)
    }

    fn move_to(&mut self, mut what: MoveWhat, into: &str) -> Task<Message> {
        // Undo finds the note under the name it is moved with.
        self.save_to_move(&mut what, true);
        match what {
            MoveWhat::Note(rel) => {
                if self.vault.note(&rel).is_none() {
                    warning!("move-failed", "a note to move is gone");
                    return self.toast_failed(fl!("move-failed"));
                }
                if folder_of(&rel) == into {
                    return Task::none();
                }
                match self.vault.move_note(&rel, into) {
                    Ok(done) => {
                        let said = fl!("note-moved");
                        self.after_move(done, false, said)
                    }
                    Err(_) => {
                        error!("move-failed", "moving a note failed");
                        self.toast_failed(fl!("move-failed"))
                    }
                }
            }
            MoveWhat::Folder(rel) => {
                if folder_of(&rel) == into {
                    return Task::none();
                }
                match self.vault.move_folder(&rel, into) {
                    Ok(done) => {
                        let said = fl!("folder-moved");
                        self.after_move(done, true, said)
                    }
                    Err(FolderError::Inside) => Task::none(),
                    Err(FolderError::Taken) => self.toast_failed(fl!("folder-taken")),
                    Err(_) => {
                        error!("move-failed", "moving a folder failed");
                        self.toast_failed(fl!("move-failed"))
                    }
                }
            }
        }
    }

    /// Brings the list, the open note and the settings in line with a file or folder that moved.
    fn follow(&mut self, done: &Rename, folder: bool) {
        let (from, to) = (&done.old, &done.new);
        let place = self.place_of_open();
        if let Nav::Folder(f) = &self.nav
            && folder
        {
            self.nav = Nav::Folder(moved(f, from, to));
        }
        self.desk.moved(from, to);
        // A note whose own links were rewritten is read again.
        if let Some(rel) = self.open_rel().map(str::to_string)
            && done.edits.iter().any(|e| moved(&e.rel, from, to) == rel)
        {
            self.open_note(&rel);
        }
        if folder {
            let quick = self.config.quick_folder(self.vault.root());
            if is_within(quick, from) {
                let new = moved(quick, from, to);
                self.set_quick_folder(new);
            }
        }
        self.load_images();
        self.refresh_list();
        self.select_near(place);
    }

    fn set_quick_folder(&mut self, folder: String) {
        let root = self.vault.root().to_string_lossy().into_owned();
        self.config.quick_folders.insert(root, folder);
        if let Some(h) = &self.config_handle {
            let _ = self.config.write_entry(h);
        }
    }

    /// After a move: the window follows, a toast offers Undo and sync is due.
    fn after_move(&mut self, done: Rename, folder: bool, said: String) -> Task<Message> {
        if done.old == done.new {
            return Task::none();
        }
        let links = done.edits.len();
        debug!("notes", "moved, {links} notes rewritten");
        self.follow(&done, folder);
        self.x.undo_seq += 1;
        let n = self.x.undo_seq;
        self.x.moves.push((n, done, folder));
        let undo = Message::Folder(FolderMsg::UndoMove(n));
        Task::batch([self.offer_last(said, undo), self.schedule_sync()])
    }

    fn undo_move(&mut self, n: u64) -> Task<Message> {
        // Saving can name the file, which the move then follows.
        self.save_now();
        let Some(i) = self.x.moves.iter().position(|(seq, ..)| *seq == n) else {
            return Task::none();
        };
        let (_, done, folder) = self.x.moves.remove(i);
        match self.vault.undo_rename(&done) {
            Ok(skipped) => {
                debug!("notes", "move undone, {skipped} notes left as they were");
                let back = Rename {
                    old: done.new.clone(),
                    new: done.old.clone(),
                    edits: done.edits,
                };
                self.follow(&back, folder);
                // A note that came back is shown again.
                if !folder {
                    if !self
                        .rows
                        .contains(&crate::listing::Row::Note(done.old.clone()))
                    {
                        self.nav = Nav::All;
                        self.query.clear();
                        self.refresh_list();
                    }
                    self.open_note(&done.old);
                }
                self.schedule_sync()
            }
            Err(_) => {
                error!("move-failed", "undoing a move failed");
                self.toast_failed(fl!("move-undo-failed"))
            }
        }
    }

    fn delete_folder(&mut self, rel: &str) -> Task<Message> {
        self.save_all();
        self.name_left();
        self.drop_blank_untitled();
        self.x.folder_edit = None;
        // A note that waits could not be written into a folder that is gone on purpose.
        if self.desk.unsaved().any(|o| is_within(&o.rel, rel))
            && let Some(line) = self.not_saved_line()
        {
            return self.toast_failed(line);
        }
        let gone: DeletedFolder = match self.vault.delete_folder(rel) {
            Ok(g) => g,
            Err(_) => {
                error!("folder-failed", "deleting a folder failed");
                // What did move stays in Recently deleted.
                self.vault.rescan();
                self.refresh_list();
                return self.toast_failed(fl!("folder-failed"));
            }
        };
        debug!("notes", "a folder with {} notes deleted", gone.notes.len());
        self.popup = None;
        if self.open_rel().is_some_and(|r| is_within(r, rel)) {
            self.desk.take();
            self.pane = Pane::List;
        }
        if matches!(&self.nav, Nav::Folder(f) if is_within(f, rel)) {
            let parent = folder_of(rel);
            self.nav = if parent.is_empty() {
                Nav::All
            } else {
                Nav::Folder(parent.to_string())
            };
        }
        self.refresh_list();
        self.select_first_if_none_visible();
        self.x.undo_seq += 1;
        let n = self.x.undo_seq;
        self.x.deleted_folders.push((n, gone));
        let undo = Message::Folder(FolderMsg::UndoDelete(n));
        let toast = self.offer_last(fl!("folder-deleted"), undo);
        Task::batch([toast, self.schedule_sync()])
    }

    fn undo_delete_folder(&mut self, n: u64) -> Task<Message> {
        let Some(i) = self.x.deleted_folders.iter().position(|(seq, _)| *seq == n) else {
            return Task::none();
        };
        let (_, gone) = self.x.deleted_folders.remove(i);
        self.save_now();
        match self.vault.undo_delete_folder(&gone) {
            Ok(()) => {
                debug!("notes", "a deleted folder was put back");
                self.query.clear();
                self.nav = Nav::Folder(gone.rel);
                self.refresh_list();
                self.select_first_if_none_visible();
                self.schedule_sync()
            }
            Err(_) => {
                error!("restore-failed", "putting a deleted folder back failed");
                self.vault.rescan();
                self.refresh_list();
                self.toast_failed(fl!("folder-undo-failed"))
            }
        }
    }
}
