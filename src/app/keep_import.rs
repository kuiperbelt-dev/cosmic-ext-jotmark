//! File > Import from Google Keep: choose an export, look at what it holds, then import. Reading and writing run off
//! the window's thread.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cosmic::app::Task;
use notes_core::Vault;
use notes_core::keep::{self, Export, Limits, Summary};

use cosmic::widget::toaster::Toast;

use super::{App, Message, focus_dialog, log};
use crate::fl;
use crate::leave::Writing;

/// The export between the preview and the import; taken once.
pub type Held = Arc<Mutex<Option<Export>>>;

#[derive(Clone, Default)]
pub enum ImportState {
    #[default]
    Closed,
    /// Asking for a zip file or a folder.
    Choose,
    /// Reading the export of the ask with this number.
    Reading(u64),
    /// What an import into the folder `root` would do.
    Preview {
        root: PathBuf,
        summary: Box<Summary>,
        export: Held,
    },
    Running,
    Done(Box<Summary>),
    Failed(String),
}

#[derive(Clone)]
pub enum ImportMsg {
    PickZip,
    PickFolder,
    /// The chooser's answer; `None` when it was canceled.
    Picked(Option<PathBuf>),
    /// What was read, for the ask with this number.
    Read(u64, Result<(PathBuf, Box<Summary>, Held), String>),
    Start,
    /// `None` when the import could not run.
    Finished(Option<Box<Summary>>),
    Close,
}

impl std::fmt::Debug for ImportMsg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ImportMsg")
    }
}

fn read_export(root: PathBuf, from: &Path) -> Result<(PathBuf, Box<Summary>, Held), String> {
    let export = keep::read(from, Limits::default()).map_err(|_| fl!("import-unreadable"))?;
    if export.is_empty() {
        return Err(fl!("import-none"));
    }
    let summary = keep::preview(&root, &export);
    Ok((root, Box::new(summary), Arc::new(Mutex::new(Some(export)))))
}

fn write_export(root: &Path, held: &Held) -> Option<Box<Summary>> {
    let mut export = held.lock().ok()?.take()?;
    let mut vault = Vault::open(root).ok()?;
    Some(Box::new(keep::import(&mut vault, &mut export)))
}

/// Runs `work` on a thread and hands its result back as a message; `None` when the work broke off.
fn off_thread<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    then: impl FnOnce(Option<T>) -> ImportMsg + Send + 'static,
) -> Task<Message> {
    Task::future(async move {
        let done = tokio::task::spawn_blocking(work).await.ok();
        cosmic::Action::App(Message::Import(then(done)))
    })
}

fn choose(zip: bool) -> Task<Message> {
    Task::future(async move {
        use cosmic::dialog::file_chooser::{FileFilter, open};
        let picked = if zip {
            open::Dialog::new()
                .title(fl!("import-choose-zip"))
                .filter(FileFilter::new("Zip").glob("*.zip"))
                .open_file()
                .await
        } else {
            open::Dialog::new()
                .title(fl!("import-choose-folder"))
                .open_folder()
                .await
        };
        let path = picked.ok().and_then(|r| r.url().to_file_path().ok());
        cosmic::Action::App(Message::Import(ImportMsg::Picked(path)))
    })
}

impl App {
    pub(super) fn open_import(&mut self) -> Task<Message> {
        if !matches!(self.x.import, ImportState::Running) {
            self.x.import = ImportState::Choose;
        }
        focus_dialog()
    }

    fn read_off_thread(&self, ask: u64, from: PathBuf) -> Task<Message> {
        let root = self.vault.root().to_path_buf();
        off_thread(
            move || read_export(root, &from),
            move |r| ImportMsg::Read(ask, r.unwrap_or_else(|| Err(fl!("import-unreadable")))),
        )
    }

    pub(super) fn on_import(&mut self, message: ImportMsg) -> Task<Message> {
        match message {
            ImportMsg::PickZip => return choose(true),
            ImportMsg::PickFolder => return choose(false),
            ImportMsg::Picked(Some(from)) => {
                if !matches!(self.x.import, ImportState::Choose) {
                    return Task::none();
                }
                self.x.import_asks += 1;
                let ask = self.x.import_asks;
                self.x.import = ImportState::Reading(ask);
                self.save_now();
                if !self.s.inline {
                    let read = self.read_off_thread(ask, from);
                    return Task::batch([read, focus_dialog()]);
                }
                let root = self.vault.root().to_path_buf();
                return self.on_import(ImportMsg::Read(ask, read_export(root, &from)));
            }
            ImportMsg::Picked(None) => {}
            ImportMsg::Read(ask, result) => {
                // Closed while reading, and perhaps asked again for another export.
                if !matches!(self.x.import, ImportState::Reading(n) if n == ask) {
                    return Task::none();
                }
                self.x.import = match result {
                    Ok((root, summary, export)) => ImportState::Preview {
                        root,
                        summary,
                        export,
                    },
                    Err(why) => ImportState::Failed(why),
                };
                return focus_dialog();
            }
            ImportMsg::Start => {
                let ImportState::Preview { root, export, .. } = &self.x.import else {
                    return Task::none();
                };
                let (root, export) = (root.clone(), export.clone());
                if root != self.vault.root() {
                    self.x.import = ImportState::Closed;
                    return Task::none();
                }
                self.x.import = ImportState::Running;
                if self.s.inline {
                    let done = write_export(&root, &export);
                    return self.on_import(ImportMsg::Finished(done));
                }
                let writing = Writing::new();
                return off_thread(
                    move || {
                        let _writing = writing;
                        write_export(&root, &export)
                    },
                    |done| ImportMsg::Finished(done.flatten()),
                );
            }
            ImportMsg::Finished(None) => {
                log("an import could not run");
                self.x.import = ImportState::Failed(fl!("import-failed"));
                return focus_dialog();
            }
            ImportMsg::Finished(Some(summary)) => {
                log(&format!(
                    "import done: {} notes, {} files, {} left out",
                    summary.notes,
                    summary.files,
                    summary.skipped.len()
                ));
                // Only the import's own folders: another change waits for the watcher, which reloads the open note.
                for folder in [keep::FOLDER, keep::ARCHIVE_FOLDER] {
                    self.vault.sync_path(&self.vault.root().join(folder));
                }
                self.refresh_list();
                self.select_first_if_none_visible();
                // The window stays only when something was left out.
                let after = if summary.skipped.is_empty() {
                    self.x.import = ImportState::Closed;
                    self.toasts
                        .push(Toast::new(fl!("import-toast", count = summary.notes)))
                        .map(cosmic::Action::App)
                } else {
                    self.x.import = ImportState::Done(summary);
                    focus_dialog()
                };
                return Task::batch([after, self.schedule_sync()]);
            }
            ImportMsg::Close => {
                // An import that is writing goes on; its report still shows.
                if !matches!(self.x.import, ImportState::Running) {
                    self.x.import = ImportState::Closed;
                }
            }
        }
        Task::none()
    }
}
