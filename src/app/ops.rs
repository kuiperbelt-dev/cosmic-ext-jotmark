//! What the window does with the open note and the vault: editing with undo, links, the `[[` popup, selection by key,
//! deleting with undo, and switching the notes folder.

use cosmic_ext_log::{debug, error};
use cosmic_ext_parts::search;
use std::path::PathBuf;
use std::time::Duration;

use cosmic::Application;
use cosmic::app::Task;
use cosmic::iced::core::keyboard::{Key, Modifiers};
use cosmic::iced::widget::text_editor::Action;
use cosmic::widget;
use cosmic::widget::toaster::{Toast, Toasts};
use notes_core::Vault;

use super::dialogs::Keyboard;
use super::last::Gone;
use super::unsaved::Why;
use super::{
    App, Drawer, Message, NARROW_W, Nav, Pane, picture_titles, reveal_soon, start_watcher,
};
use crate::cli::Ask;
use crate::editing;
use crate::fl;
use crate::history::Kind;
use crate::keymap::{self, Does, ListKey};
use crate::popup::{Choice, Popup};
use crate::rich::Link;
use crate::text::TwoPage;

/// About as many rows as the list shows at the window's usual size.
const PAGE: usize = 6;

/// The place in a list of `len` notes that a key leads to from the open one. It stops at both ends.
fn step(key: ListKey, at: Option<usize>, len: usize) -> usize {
    let last = len.saturating_sub(1);
    let by = if matches!(key, ListKey::PageUp | ListKey::PageDown) {
        PAGE
    } else {
        1
    };
    match (key, at) {
        (ListKey::Last, _) => last,
        (ListKey::First, _) | (_, None) => 0,
        (ListKey::Down | ListKey::PageDown, Some(i)) => (i + by).min(last),
        (_, Some(i)) => i.saturating_sub(by),
    }
}

/// The folder chooser, answered through the desktop portal.
pub(super) fn choose_vault() -> Task<Message> {
    cosmic::task::future(async {
        use cosmic::dialog::file_chooser;
        let r = file_chooser::open::Dialog::new()
            .title(fl!("settings-choose"))
            .open_folder()
            .await;
        let path = r.ok().and_then(|resp| resp.url().to_file_path().ok());
        Message::VaultChosen(path)
    })
}

impl App {
    /// Whether the open note shows its Markdown text.
    /// A view of notes that can only be read is on show.
    pub(crate) fn trash_or_conflicts(&self) -> bool {
        matches!(self.nav, Nav::Trash | Nav::Conflicts)
    }

    pub fn source_mode(&self) -> bool {
        self.desk.get().is_some_and(|o| o.text.is_markdown())
    }

    pub fn open_body(&self) -> Option<String> {
        self.desk.get().map(|o| o.text.body())
    }

    pub fn popup(&self) -> Option<&Popup> {
        self.popup.as_ref()
    }

    pub fn can_undo(&self) -> bool {
        self.desk.get().is_some_and(|o| o.text.can_undo())
    }

    pub fn can_redo(&self) -> bool {
        self.desk.get().is_some_and(|o| o.text.can_redo())
    }

    pub fn vault_root(&self) -> &std::path::Path {
        self.vault.root()
    }

    /// Opens a note from the list without moving the keyboard to the editor.
    pub(super) fn select(&mut self, rel: &str) {
        self.save_now();
        self.drop_blank_untitled();
        self.open_note(rel);
    }

    /// A search from elsewhere on the desktop: its note, or all its matches in the list.
    pub(super) fn show_asked(&mut self, ask: Ask) -> cosmic::app::Task<Message> {
        match ask {
            Ask::Note(id) => {
                let notes = self.vault.list(&notes_core::Scope::All);
                let found = notes.iter().find(|n| crate::searching::note_id(n) == id);
                let Some(rel) = found.map(|n| n.rel.clone()) else {
                    return cosmic::app::Task::none();
                };
                let cleared = self.update(Message::Nav(Nav::All));
                let opened = self.update(Message::Select(rel));
                cosmic::app::Task::batch([cleared, opened, reveal_soon()])
            }
            Ask::Search(words) => {
                let cleared = self.update(Message::Nav(Nav::All));
                let asked = self.update(Message::Search(words.join(" ")));
                // A window that is only starting has no box to give the keyboard to yet.
                let drawn = Task::future(async {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    cosmic::Action::App(Message::FocusSearch)
                });
                cosmic::app::Task::batch([cleared, asked, self.open_search(), drawn])
            }
        }
    }

    pub(super) fn on_edit(&mut self, action: Action) -> Task<Message> {
        self.keyboard = Keyboard::Note;
        let typed = matches!(
            editing::kind_of(&action),
            Some(Kind::Typing | Kind::Deleting)
        );
        let save = self.change(|t| t.two_mut().is_some_and(|t| t.perform(action)));
        self.refresh_popup(typed);
        save
    }

    pub(super) fn on_enter(&mut self) -> Task<Message> {
        self.popup = None;
        self.change(|t| t.two_mut().map(TwoPage::enter).is_some())
    }

    /// The `[[` list names a place in the line, and the line moves: it closes.
    pub(super) fn indent(&mut self, out: bool) -> Task<Message> {
        self.popup = None;
        self.change(|t| t.two_mut().is_some_and(|t| t.indent(out)))
    }

    /// Shows the source with the caret at the start of `line` and gives it the keyboard.
    pub(super) fn edit_at(&mut self, line: usize) -> Task<Message> {
        let Some(o) = self.desk.get_mut() else {
            return Task::none();
        };
        o.text.write_at(line);
        self.focus_editor()
    }

    /// Starts the Quick Note window for this folder.
    pub(super) fn open_quick_note(&mut self) {
        let child = std::env::current_exe().and_then(|exe| {
            std::process::Command::new(exe)
                .arg("--vault")
                .arg(self.vault.root())
                .arg("quick-note")
                .spawn()
        });
        match child {
            // Waited for, so it does not stay behind as a finished process.
            Ok(mut c) => {
                std::thread::spawn(move || c.wait());
            }
            Err(_) => error!(
                "quick-note-failed",
                "the Quick Note window could not be started"
            ),
        }
    }

    /// Opens the drawer on `page`, or closes it when it already shows that.
    pub(super) fn toggle_drawer(&mut self, page: Drawer) -> Task<Message> {
        let close = self.x.drawer == Some(page);
        self.x.drawer = (!close).then_some(page);
        self.popup = None;
        if close {
            Task::none()
        } else {
            // No control of the drawer is marked, and what is typed does not go to the note behind it. Focusing a
            // name no widget has takes the keyboard from all.
            widget::text_input::focus(widget::Id::unique())
        }
    }

    /// Escape closes the thing in front: a dialog, the drawer, the `[[` list, the tags, the search, then the
    /// narrow window's pane.
    pub(super) fn escape(&mut self, captured: bool) -> Task<Message> {
        use super::ImportState;
        if self.menus.escape(captured) || self.x.menu.take().is_some() {
            return Task::none();
        }
        if std::mem::take(&mut self.x.quit_ask) {
            return Task::none();
        }
        if self.x.rename_input.is_some() {
            self.x.rename_input = None;
        } else if self.x.tags_ask.is_some() {
            self.x.tags_ask = None;
        } else if self.x.picker.is_some() {
            self.x.picker = None;
        } else if self.x.link.is_some() {
            self.x.link = None;
        } else if self.x.purge_ask.is_some() {
            self.x.purge_ask = None;
        } else if self.s.sign_in.is_some() {
            self.s.sign_in = None;
        } else if self.s.ask_open {
            self.s.ask_open = false;
        } else if self.x.moving.is_some() {
            self.x.moving = None;
        } else if !matches!(self.x.import, ImportState::Closed) {
            return self.on_import(super::ImportMsg::Close);
        } else if self.x.drawer.is_some() {
            self.x.drawer = None;
        } else if self.popup.is_some() {
            self.popup = None;
        } else if self.x.tags_open || self.x.colors_open {
            self.x.tags_open = false;
            self.x.colors_open = false;
        } else if self.x.folder_edit.is_some() {
            self.x.folder_edit = None;
        } else if self.cards_view() && self.pane == Pane::Editor {
            // A key that a part of the note took, such as the resizing of a picture, was for that part.
            if !captured {
                return self.close_card();
            }
        } else if !self.query.is_empty() {
            self.query.clear();
            self.refresh_list();
        } else if self.search_form() == search::Form::Line {
            self.search_open = false;
        } else if self.narrow && self.sidebar_open {
            self.sidebar_open = false;
        } else if self.narrow && self.pane == Pane::Editor {
            self.pane = Pane::List;
        }
        Task::none()
    }

    pub(super) fn toggle_markdown(&mut self) {
        let Some(o) = self.desk.get_mut() else { return };
        self.markdown = !o.text.is_markdown();
        o.text.show_markdown(self.markdown);
        self.popup = None;
        self.load_images();
    }

    pub(super) fn undo(&mut self, redo: bool) -> Task<Message> {
        if self.keyboard == Keyboard::Search {
            return Task::none();
        }
        if !redo && self.cancel_paste() {
            return Task::none();
        }
        if !redo && let Some(task) = self.undo_last() {
            return task;
        }
        let mut done = false;
        let save = self.change(|t| {
            done = t.undo(redo);
            done
        });
        if done {
            self.popup = None;
            self.load_images();
        }
        save
    }

    /// Reads `[[typing` before the caret and updates or closes the popup. It opens only for someone who has just
    /// `asked` for it, by typing or with the command: a caret that comes along opens nothing.
    pub(super) fn refresh_popup(&mut self, asked: bool) {
        let open = self.desk.get();
        let Some((o, (start, typed))) = open.and_then(|o| Some((o, o.text.open_link()?))) else {
            self.popup = None;
            return;
        };
        let at = (o.text.caret().0, start);
        let same = self.popup.as_ref().filter(|p| (p.line, p.start) == at);
        if same.is_some_and(|p| p.query == typed) {
            return;
        }
        if same.is_none() && !asked {
            self.popup = None;
            return;
        }
        let notes = self
            .vault
            .link_candidates()
            .into_iter()
            .filter(|(_, rel)| *rel != o.rel)
            .collect();
        self.popup = Some(Popup::new(at, &typed, notes));
    }

    pub(super) fn accept_popup(&mut self) -> Task<Message> {
        let Some(p) = self.popup.take() else {
            return Task::none();
        };
        let Some(choice) = p.current().cloned() else {
            return Task::none();
        };
        let from = self.open_rel().unwrap_or_default();
        let target = match &choice {
            Choice::Note { title, rel, .. } => {
                self.vault.link_to(rel, from).unwrap_or(title.clone())
            }
            Choice::New(name) => name.clone(),
        };
        let save = self.change(|t| {
            t.finish_link(p.start, &target);
            true
        });
        Task::batch([save, self.focus_editor()])
    }

    /// Ctrl+K: starts a link at the caret and opens the popup.
    pub(super) fn insert_link(&mut self) -> Task<Message> {
        let save = self.change(|t| {
            t.start_link();
            true
        });
        self.refresh_popup(true);
        Task::batch([save, self.focus_editor()])
    }

    pub(super) fn on_link(&mut self, link: Link) -> Task<Message> {
        match link {
            Link::Note(target) => {
                let from = self.open_rel().unwrap_or_default().to_string();
                match self.vault.resolve_link(&target, &from) {
                    Some(rel) => {
                        self.select(&rel);
                        self.show_editor();
                    }
                    None => {
                        let name = target.clone();
                        return self.timed_toast(
                            Toast::new(fl!("no-such-note", name = name))
                                .action(fl!("create-note"), move |_| {
                                    Message::CreateNote(target.clone())
                                })
                                .duration(Duration::from_secs(8)),
                        );
                    }
                }
            }
            Link::Web(url) => {
                if let Some(address) = crate::address::to_open(&url, self.config.new_editor) {
                    self.hand_on(address);
                }
            }
            Link::Tag(tag) => {
                self.save_now();
                self.name_left();
                self.query.clear();
                self.nav = Nav::Tag(tag);
                self.refresh_list();
                if self.narrow {
                    self.pane = Pane::List;
                }
            }
        }
        Task::none()
    }

    /// Has the desktop open an address.
    #[cfg(not(test))]
    pub(super) fn hand_on(&mut self, address: String) {
        let _ = std::process::Command::new("xdg-open").arg(address).spawn();
    }

    #[cfg(test)]
    pub(super) fn hand_on(&mut self, address: String) {
        self.x.handed_on.push(address);
    }

    /// Makes the note a link pointed at and opens it.
    pub(super) fn create_linked(&mut self, name: &str) -> Task<Message> {
        self.save_now();
        self.name_left();
        self.drop_blank_untitled();
        let folder = self
            .open_rel()
            .and_then(|r| self.vault.note(r))
            .map(|n| n.folder.clone())
            .unwrap_or_default();
        match self.vault.create(&folder, &format!("# {name}\n")) {
            Ok(rel) => {
                let rel = match self.vault.name_after_title(&rel, false) {
                    Ok(Some(new)) => new,
                    _ => rel,
                };
                self.refresh_list();
                self.open_note(&rel);
                self.show_editor();
            }
            Err(e) => return self.say_refused(&Why::of(&e)),
        }
        Task::none()
    }

    /// The note list's keys, when no widget used them.
    pub(super) fn on_list_key(&mut self, key: &Key, mods: Modifiers) -> Task<Message> {
        if matches!(self.nav, Nav::Trash | Nav::Conflicts) || self.writes_in_page() {
            return Task::none();
        }
        if self.paged() && self.pane == Pane::Editor {
            return Task::none();
        }
        use cosmic::iced::core::keyboard::key::Named;
        let what = match keymap::find(key, mods, |d| matches!(d, Does::List(_))) {
            Some(Does::List(what)) => what,
            // Cards stand side by side too.
            _ if !mods.is_empty() => return Task::none(),
            _ if self.cards_view() && *key == Key::Named(Named::ArrowLeft) => ListKey::Up,
            _ if self.cards_view() && *key == Key::Named(Named::ArrowRight) => ListKey::Down,
            _ => return Task::none(),
        };
        let notes = self.listed();
        match what {
            ListKey::MoveUp => self.move_selected(false),
            ListKey::MoveDown => self.move_selected(true),
            ListKey::Up
            | ListKey::Down
            | ListKey::First
            | ListKey::Last
            | ListKey::PageUp
            | ListKey::PageDown => {
                let next = step(what, self.place_of_open(), notes.len());
                if let Some(rel) = notes
                    .get(next)
                    .filter(|r| Some(r.as_str()) != self.open_rel())
                {
                    let rel = rel.clone();
                    self.select(&rel);
                }
                self.keyboard = Keyboard::List;
                Task::none()
            }
            ListKey::Open if self.desk.get().is_some() => {
                if self.paged() {
                    self.pane = Pane::Editor;
                    // A large card is written in at once.
                    if self.narrow || !self.has_page() {
                        return Task::none();
                    }
                }
                if self.has_page() {
                    // Its caret is where it was left.
                    return self.focus_editor();
                }
                self.edit_at(0)
            }
            ListKey::Delete if self.desk.get().is_some() => self.delete_open(),
            _ => Task::none(),
        }
    }

    /// Moves the open note to the trash and offers to bring it back.
    pub(super) fn delete_open(&mut self) -> Task<Message> {
        self.save_now();
        self.name_left();
        // Text that is not in the file would not be in the trash either. The window says why it is not.
        let Some(o) = self.desk.get().filter(|o| !o.dirty) else {
            return Task::none();
        };
        let note = self.vault.note(&o.rel);
        let folder = note.map(|n| n.folder.clone()).unwrap_or_default();
        let modified = note.map(|n| n.modified);
        let place = self.place_of_open();
        let own = o.rel.rsplit('/').next().unwrap_or(&o.rel).to_string();
        let name = match self.vault.trash(&o.rel) {
            Ok(n) => n,
            Err(e) => return self.say_refused(&Why::of(&e)),
        };
        self.desk.take();
        self.popup = None;
        self.refresh_list();
        self.select_near(place);
        if self.paged() {
            self.pane = Pane::List;
        }
        self.offer_restore(Gone {
            name,
            own,
            folder,
            vault: self.vault.root().to_path_buf(),
            modified,
        })
    }

    pub(super) fn untrash(&mut self, notes: &[Gone]) -> Task<Message> {
        self.save_now();
        let mut back = None;
        let mut failed = None;
        // The first deleted comes back last, and is the one shown.
        for gone in notes.iter().rev() {
            if gone.vault != self.vault.root() {
                continue;
            }
            match self.vault.restore(&gone.name, &gone.folder, &gone.own) {
                Ok(rel) => {
                    if let Some(at) = gone.modified {
                        self.put_date_back(&rel, at);
                    }
                    back = Some(rel);
                }
                Err(e) => {
                    error!("restore-failed", "restoring a deleted note failed");
                    failed = Some(Why::of(&e));
                }
            }
        }
        if let Some(rel) = back {
            self.query.clear();
            self.refresh_list();
            self.open_note(&rel);
            // Among cards it is back in its place; a list shows it.
            if !self.cards_view() {
                self.show_editor();
            }
        }
        match failed {
            Some(why) => self.say_refused(&why),
            None => Task::none(),
        }
    }

    /// Gives the file of a note its date `at` again, after something that is no change to its text.
    pub(super) fn put_date_back(&mut self, rel: &str, at: std::time::SystemTime) {
        let path = self.vault.root().join(rel);
        let set = std::fs::File::options()
            .write(true)
            .open(&path)
            .and_then(|f| f.set_modified(at));
        if set.is_ok() {
            self.vault.sync_path(&path);
        }
    }

    pub(super) fn on_resized(&mut self, width: f32) {
        self.width = width;
        let narrow = width < NARROW_W;
        if narrow != self.narrow {
            self.narrow = narrow;
            self.sidebar_open = !narrow;
            // Among cards the open note stays open, large or as a page.
            if !self.cards_view() {
                self.pane = Pane::List;
            }
        }
    }

    /// Opens another notes folder and remembers the choice.
    pub(super) fn switch_vault(&mut self, path: PathBuf) {
        let left = self.vault.root().to_path_buf();
        let gone = self.missing || !self.vault.is_there();
        // Notes that wait belong to this folder: they are kept, and taken up when it is opened again.
        if !self.keep_unsaved() {
            if let Some(line) = self.not_saved_line() {
                let _ = self.toasts.push(Toast::new(line));
            }
            return;
        }
        // A folder chosen in place of one that is gone may be the same notes at another path.
        let stayed =
            gone && path != left && path.is_dir() && super::unsaved::carry_kept(&left, &path);
        if !self.open_folder_at(&path) {
            let _ = self.toasts.push(Toast::new(fl!("vault-switch-failed")));
            return;
        }
        let count = self.vault.len();
        debug!("notes", "vault switched, {count} notes");
        self.config.vault = path.to_string_lossy().into_owned();
        super::write_config(&self.config, self.config_handle.as_ref());
        let _ = self.toasts.push(
            Toast::new(fl!("vault-switched", count = count)).duration(Duration::from_secs(4)),
        );
        if stayed {
            let folder = left.display().to_string();
            let said = fl!("unsaved-waits", folder = folder);
            let _ = self.toasts.push(Toast::new(said));
        }
    }

    /// Puts the folder `path` in the window. Returns `false`, changing nothing, when it is not there.
    pub(super) fn open_folder_at(&mut self, path: &std::path::Path) -> bool {
        let vault = match Vault::open_existing(path) {
            Ok(mut v) => {
                v.set_merger(super::sync_ops::merge_texts);
                v.set_first_line_titles(self.config.new_editor);
                v.set_picture_titles(picture_titles());
                v
            }
            Err(_) => return false,
        };
        self.name_left();
        self.drop_blank_untitled();
        self.x.untagged.clear();
        self.x.picks.clear();
        self.x.moves.clear();
        self.x.last = None;
        // Everything a message still offers to undo was done in the folder that goes.
        self.x.renames.clear();
        self.toasts = Toasts::new(Message::CloseToast);
        self.x.toasts_of += 1;
        self.x.deleted_folders.clear();
        self.x.folder_edit = None;
        self.x.moving = None;
        self.x.menu = None;
        self.watcher = None;
        self.x.card_pictures.clear();
        self.pane = Pane::List;
        self.watcher = start_watcher(vault.root(), &self.fs_tx);
        self.vault = vault;
        self.missing = false;
        self.desk.clear();
        self.popup = None;
        self.nav = Nav::All;
        self.query.clear();
        self.take_in_kept();
        self.refresh_list();
        self.select_first_if_none_visible();
        self.sync_vault_changed();
        true
    }
}
