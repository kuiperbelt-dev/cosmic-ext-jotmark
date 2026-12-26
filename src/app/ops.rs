//! What the window does with the open note and the vault: editing with undo, links, the `[[` popup, selection by key,
//! deleting with undo, and switching the notes folder.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use cosmic::app::Task;
use cosmic::iced::core::keyboard::{Key, Modifiers};
use cosmic::iced::widget::text_editor::Action;
use cosmic::widget;
use cosmic::widget::toaster::Toast;
use notes_core::Vault;
use notes_core::links;

use super::{App, Drawer, Message, NARROW_W, Nav, Pane, log, start_watcher};
use crate::editing::{self, enter_in};
use crate::fl;
use crate::history::Kind;
use crate::keymap::{self, Does, ListKey};
use crate::popup::Popup;
use crate::rich::Link;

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
    pub fn source_mode(&self) -> bool {
        self.open.as_ref().is_some_and(|o| o.source)
    }

    pub fn open_body(&self) -> Option<String> {
        self.open.as_ref().map(|o| o.content.text())
    }

    pub fn popup(&self) -> Option<&Popup> {
        self.popup.as_ref()
    }

    pub fn can_undo(&self) -> bool {
        self.open.as_ref().is_some_and(|o| o.history.can_undo())
    }

    pub fn can_redo(&self) -> bool {
        self.open.as_ref().is_some_and(|o| o.history.can_redo())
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

    pub(super) fn on_edit(&mut self, action: Action) -> Task<Message> {
        self.search_focused = false;
        let kind = editing::kind_of(&action);
        let Some(o) = self.open.as_mut() else {
            return Task::none();
        };
        if let Some(k) = kind {
            o.history
                .record(k, Instant::now(), || editing::snap(&o.content));
        }
        o.content.perform(action);
        self.refresh_popup();
        if kind.is_some() {
            if let Some(o) = self.open.as_mut() {
                o.dirty = true;
            }
            return self.schedule_save();
        }
        Task::none()
    }

    pub(super) fn on_enter(&mut self) -> Task<Message> {
        let Some(o) = self.open.as_mut() else {
            return Task::none();
        };
        o.history
            .record(Kind::Other, Instant::now(), || editing::snap(&o.content));
        enter_in(&mut o.content);
        o.dirty = true;
        self.popup = None;
        self.schedule_save()
    }

    /// Shows the source with the caret at the start of `line` and gives it the keyboard.
    pub(super) fn edit_at(&mut self, line: usize) -> Task<Message> {
        let Some(o) = self.open.as_mut() else {
            return Task::none();
        };
        o.source = true;
        editing::goto_line(&mut o.content, line);
        self.search_focused = false;
        widget::text_input::focus(self.editor_id.clone())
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
            Err(_) => log("the Quick Note window could not be started"),
        }
    }

    /// Opens the drawer on `page`, or closes it when it already shows that.
    pub(super) fn toggle_drawer(&mut self, page: Drawer) -> Task<Message> {
        let close = self.core.window.show_context && self.x.drawer == page;
        self.x.drawer = page;
        self.popup = None;
        self.core.set_show_context(!close);
        if close {
            self.focus_editor()
        } else {
            super::focus_dialog()
        }
    }

    /// Escape closes the thing in front: a dialog, the drawer, the `[[` list, the tags, the search, then the
    /// narrow window's pane.
    pub(super) fn escape(&mut self) -> Task<Message> {
        use super::ImportState;
        if self.menus.close() || self.x.menu.take().is_some() {
            return Task::none();
        }
        if self.x.rename_input.is_some() {
            return self.close_rename();
        } else if self.x.purge_ask.is_some() {
            self.x.purge_ask = None;
        } else if self.s.sign_in.is_some() {
            self.s.sign_in = None;
        } else if self.s.ask_open {
            self.s.ask_open = false;
        } else if self.x.moving.is_some() {
            return self.close_move();
        } else if !matches!(self.x.import, ImportState::Closed) {
            return self.on_import(super::ImportMsg::Close);
        } else if self.core.window.show_context {
            self.core.set_show_context(false);
            return self.focus_editor();
        } else if self.popup.is_some() {
            self.popup = None;
        } else if self.x.tags_open {
            self.x.tags_open = false;
            return self.focus_editor();
        } else if self.x.folder_edit.take().is_some() {
            return self.focus_editor();
        } else if !self.query.is_empty() {
            self.query.clear();
            self.refresh_list();
        } else if self.narrow && self.sidebar_open {
            self.sidebar_open = false;
        } else if self.narrow && self.pane == Pane::Editor {
            self.pane = Pane::List;
        }
        Task::none()
    }

    pub(super) fn toggle_markdown(&mut self) {
        let Some(o) = self.open.as_mut() else { return };
        o.source = !o.source;
        self.markdown = o.source;
        self.popup = None;
        self.load_images();
    }

    pub(super) fn undo(&mut self, redo: bool) -> Task<Message> {
        if self.search_focused {
            return Task::none();
        }
        let Some(o) = self.open.as_mut() else {
            return Task::none();
        };
        let current = editing::snap(&o.content);
        let step = if redo {
            o.history.redo(current)
        } else {
            o.history.undo(current)
        };
        let Some(snap) = step else {
            return Task::none();
        };
        o.content = editing::restore(&snap);
        o.dirty = true;
        self.popup = None;
        self.load_images();
        self.schedule_save()
    }

    /// Reads `[[typing` before the caret and opens, updates or closes the popup.
    pub(super) fn refresh_popup(&mut self) {
        let Some(o) = self.open.as_ref().filter(|o| o.source) else {
            self.popup = None;
            return;
        };
        let cur = o.content.cursor();
        let line = o
            .content
            .line(cur.position.line)
            .map(|l| l.text.to_string())
            .unwrap_or_default();
        let found = if cur.selection.is_none() {
            links::open_link_query(&line, cur.position.column)
        } else {
            None
        };
        let Some((start, typed)) = found else {
            self.popup = None;
            return;
        };
        if self
            .popup
            .as_ref()
            .is_some_and(|p| p.start == start && p.query == typed)
        {
            return;
        }
        let notes = self
            .vault
            .link_candidates()
            .into_iter()
            .filter(|(_, rel)| *rel != o.rel)
            .filter_map(|(title, rel)| self.vault.note(&rel).map(|n| (title, n.folder.clone())))
            .collect();
        self.popup = Some(Popup::new(start, typed, notes));
    }

    pub(super) fn accept_popup(&mut self) -> Task<Message> {
        let Some(p) = self.popup.take() else {
            return Task::none();
        };
        let Some(choice) = p.current().cloned() else {
            return Task::none();
        };
        let Some(o) = self.open.as_mut() else {
            return Task::none();
        };
        let cur = o.content.cursor();
        o.history
            .record(Kind::Other, Instant::now(), || editing::snap(&o.content));
        editing::replace_span(
            &mut o.content,
            cur.position.line,
            p.start,
            cur.position.column,
            &format!("[[{}]]", choice.target()),
        );
        o.dirty = true;
        Task::batch([
            self.schedule_save(),
            widget::text_input::focus(self.editor_id.clone()),
        ])
    }

    /// Ctrl+K: starts a link at the caret and opens the popup.
    pub(super) fn insert_link(&mut self) -> Task<Message> {
        let Some(o) = self.open.as_mut() else {
            return Task::none();
        };
        o.source = true;
        o.history
            .record(Kind::Other, Instant::now(), || editing::snap(&o.content));
        o.content.perform(Action::Edit(
            cosmic::iced::widget::text_editor::Edit::Paste(std::sync::Arc::new("[[".to_string())),
        ));
        o.dirty = true;
        self.refresh_popup();
        Task::batch([
            self.schedule_save(),
            widget::text_input::focus(self.editor_id.clone()),
        ])
    }

    pub(super) fn on_link(&mut self, link: Link) -> Task<Message> {
        match link {
            Link::Note(target) => {
                let from = self.open_rel().unwrap_or_default().to_string();
                match self.vault.resolve_link(&target, &from) {
                    Some(rel) => {
                        self.select(&rel);
                        if self.narrow {
                            self.pane = Pane::Editor;
                        }
                    }
                    None => {
                        let name = target.clone();
                        return self
                            .toasts
                            .push(
                                Toast::new(fl!("no-such-note", name = name))
                                    .action(fl!("create-note"), move |_| {
                                        Message::CreateNote(target.clone())
                                    })
                                    .duration(Duration::from_secs(8)),
                            )
                            .map(cosmic::Action::App);
                    }
                }
            }
            Link::Web(url) => {
                if url.starts_with("http://") || url.starts_with("https://") {
                    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
                }
            }
            Link::Tag(tag) => {
                self.save_now();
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

    /// Makes the note a link pointed at and opens it.
    pub(super) fn create_linked(&mut self, name: &str) -> Task<Message> {
        self.save_now();
        self.drop_blank_untitled();
        let folder = self
            .open_rel()
            .and_then(|r| self.vault.note(r))
            .map(|n| n.folder.clone())
            .unwrap_or_default();
        match self.vault.create(&folder, &format!("# {name}\n")) {
            Ok(rel) => {
                let rel = match self.vault.name_after_title(&rel) {
                    Ok(Some(new)) => new,
                    _ => rel,
                };
                self.refresh_list();
                self.open_note(&rel);
                if self.narrow {
                    self.pane = Pane::Editor;
                }
            }
            Err(_) => self.save_failed = true,
        }
        Task::none()
    }

    /// The note list's keys, when no widget used them.
    pub(super) fn on_list_key(&mut self, key: &Key) -> Task<Message> {
        if matches!(self.nav, Nav::Trash | Nav::Conflicts) {
            return Task::none();
        }
        if self.narrow && self.pane == Pane::Editor {
            return Task::none();
        }
        let Some(Does::List(what)) =
            keymap::find(key, Modifiers::empty(), |d| matches!(d, Does::List(_)))
        else {
            return Task::none();
        };
        let notes: Vec<String> = self
            .rows
            .iter()
            .filter_map(|r| match r {
                crate::listing::Row::Note(n) => Some(n.clone()),
                _ => None,
            })
            .collect();
        match what {
            ListKey::Up | ListKey::Down => {
                let at = self
                    .open_rel()
                    .and_then(|r| notes.iter().position(|n| n == r));
                let next = match (what, at) {
                    (ListKey::Down, Some(i)) => i + 1,
                    (ListKey::Down, None) => 0,
                    (_, Some(i)) => i.saturating_sub(1),
                    (_, None) => 0,
                };
                if let Some(rel) = notes
                    .get(next)
                    .filter(|r| Some(r.as_str()) != self.open_rel())
                {
                    let rel = rel.clone();
                    self.select(&rel);
                }
                Task::none()
            }
            ListKey::Open if self.open.is_some() => {
                if self.narrow {
                    self.pane = Pane::Editor;
                    return Task::none();
                }
                self.edit_at(0)
            }
            ListKey::Delete if self.open.is_some() => self.delete_open(),
            _ => Task::none(),
        }
    }

    /// Moves the open note to the trash and offers to bring it back.
    pub(super) fn delete_open(&mut self) -> Task<Message> {
        let Some(o) = self.open.take() else {
            return Task::none();
        };
        let folder = self
            .vault
            .note(&o.rel)
            .map(|n| n.folder.clone())
            .unwrap_or_default();
        let name = match self.vault.trash(&o.rel) {
            Ok(n) => n,
            Err(_) => {
                self.open = Some(o);
                self.save_failed = true;
                return Task::none();
            }
        };
        self.popup = None;
        self.refresh_list();
        self.select_first_if_none_visible();
        if self.narrow {
            self.pane = Pane::List;
        }
        self.toasts
            .push(
                Toast::new(fl!("moved-to-trash"))
                    .action(fl!("trash-undo"), move |_| {
                        Message::UndoTrash(name.clone(), folder.clone())
                    })
                    .duration(Duration::from_secs(8)),
            )
            .map(cosmic::Action::App)
    }

    pub(super) fn untrash(&mut self, name: &str, folder: &str) -> Task<Message> {
        match self.vault.restore(name, folder) {
            Ok(rel) => {
                self.save_now();
                self.query.clear();
                self.refresh_list();
                self.open_note(&rel);
                if self.narrow {
                    self.pane = Pane::Editor;
                }
            }
            Err(_) => {
                log("restoring a deleted note failed");
                self.save_failed = true;
            }
        }
        Task::none()
    }

    pub(super) fn on_resized(&mut self, width: f32) {
        self.width = width;
        let narrow = width < NARROW_W;
        if narrow != self.narrow {
            self.narrow = narrow;
            self.sidebar_open = !narrow;
            self.pane = Pane::List;
        }
    }

    /// Opens another notes folder and remembers the choice.
    pub(super) fn switch_vault(&mut self, path: PathBuf) {
        self.save_now();
        self.drop_blank_untitled();
        self.x.untagged.clear();
        self.x.picks.clear();
        self.x.moves.clear();
        self.x.deleted_folders.clear();
        self.x.folder_edit = None;
        self.x.moving = None;
        self.x.menu = None;
        let vault = match Vault::open(&path) {
            Ok(mut v) => {
                v.set_merger(super::sync_ops::merge_texts);
                v
            }
            Err(_) => {
                log("the chosen notes folder could not be opened");
                let _ = self.toasts.push(Toast::new(fl!("vault-switch-failed")));
                return;
            }
        };
        self.watcher = None;
        self.watcher = start_watcher(vault.root(), &self.fs_tx);
        let count = vault.len();
        self.vault = vault;
        self.open = None;
        self.popup = None;
        self.nav = Nav::All;
        self.query.clear();
        self.refresh_list();
        self.select_first_if_none_visible();
        log(&format!("vault switched, {count} notes"));
        self.sync_vault_changed();
        self.config.vault = path.to_string_lossy().into_owned();
        if let Some(h) = &self.config_handle {
            use cosmic::cosmic_config::CosmicConfigEntry;
            let _ = self.config.write_entry(h);
        }
        let _ = self.toasts.push(
            Toast::new(fl!("vault-switched", count = count)).duration(Duration::from_secs(4)),
        );
    }
}
