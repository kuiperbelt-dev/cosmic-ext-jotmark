//! The Recently deleted view: the vault's `.trash` listed, with restore, delete for good and empty.

use std::time::{Duration, SystemTime};

use cosmic::app::Task;
use cosmic::widget::toaster::Toast;

use super::{App, Message, Nav, Pane, focus_dialog, log};
use crate::fl;

impl App {
    pub(super) fn refresh_trash(&mut self) {
        self.x.trash = self.vault.trashed();
        self.x.trash_count = self.x.trash.len();
        let keep = self
            .x
            .trash_sel
            .as_ref()
            .filter(|n| self.x.trash.iter().any(|t| t.name == **n))
            .cloned();
        self.x.trash_sel = keep.or_else(|| self.x.trash.first().map(|t| t.name.clone()));
        self.load_trash_images();
    }

    pub(super) fn show_trash(&mut self) -> Task<Message> {
        if self.narrow {
            self.sidebar_open = false;
            self.pane = Pane::List;
        }
        self.save_now();
        self.drop_blank_untitled();
        self.open = None;
        self.popup = None;
        self.query.clear();
        self.nav = Nav::Trash;
        self.x.purge_ask = None;
        self.x.trash_sel = None;
        self.refresh_trash();
        Task::none()
    }

    /// The trashed note the pane shows.
    pub fn trash_selected(&self) -> Option<&notes_core::Trashed> {
        let n = self.x.trash_sel.as_ref()?;
        self.x.trash.iter().find(|t| t.name == *n)
    }

    pub(super) fn trash_restore(&mut self) -> Task<Message> {
        let Some(name) = self.x.trash_sel.clone() else {
            return Task::none();
        };
        match self.vault.restore_trashed(&name) {
            Ok(rel) => {
                log("note restored from the trash");
                self.nav = Nav::All;
                self.query.clear();
                self.refresh_list();
                self.open_note(&rel);
                if self.narrow {
                    self.pane = Pane::Editor;
                }
                self.toasts
                    .push(Toast::new(fl!("restored")).duration(Duration::from_secs(4)))
                    .map(cosmic::Action::App)
            }
            Err(_) => {
                log("restoring a deleted note failed");
                self.save_failed = true;
                Task::none()
            }
        }
    }

    /// Asks before notes are deleted for good: the selected one, or all of them.
    pub(super) fn ask_purge(&mut self, all: bool) -> Task<Message> {
        let selected = self.x.trash_sel.clone();
        let asked: Vec<(String, SystemTime)> = self
            .x
            .trash
            .iter()
            .filter(|t| all || Some(&t.name) == selected.as_ref())
            .map(|t| (t.name.clone(), t.deleted))
            .collect();
        if asked.is_empty() {
            return Task::none();
        }
        self.x.purge_ask = Some(asked);
        focus_dialog()
    }

    /// Deletes the notes the question counted. One that arrived since, under a new name or an old
    /// one, stays.
    pub(super) fn trash_purge(&mut self) -> Task<Message> {
        let Some(asked) = self.x.purge_ask.take() else {
            return Task::none();
        };
        let now = self.vault.trashed();
        let mut failed = 0;
        let mut gone = 0;
        for t in now {
            if !asked.iter().any(|(n, at)| *n == t.name && *at == t.deleted) {
                continue;
            }
            match self.vault.purge(&t.name) {
                Ok(()) => gone += 1,
                Err(_) => failed += 1,
            }
        }
        log(&format!(
            "{gone} notes deleted for good, {failed} could not be"
        ));
        self.x.trash_sel = None;
        self.refresh_trash();
        if failed > 0 {
            return self
                .toasts
                .push(Toast::new(fl!("delete-failed", count = failed)))
                .map(cosmic::Action::App);
        }
        Task::none()
    }
}
