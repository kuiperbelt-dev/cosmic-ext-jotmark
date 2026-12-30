//! File > Import from Google Keep: choose an export, look at what it holds, then import. Reading and writing run off
//! the window's thread.

use cosmic_ext_log::{debug, error};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cosmic::app::Task;
use cosmic::iced::Subscription;
use notes_core::Vault;
use notes_core::keep::{self, Export, Found, Limits, Options, Seen, Summary};

use cosmic::widget::toaster::Toast;

use super::{App, Message, focus_dialog};
use crate::fl;
use crate::leave::Writing;

/// How often the download folder is looked through while the dialog asks for an export.
const LOOK_EVERY: Duration = Duration::from_secs(3);

/// Why an export is not previewed.
#[derive(Clone)]
pub enum Unread {
    /// It is one of several zips.
    Parts,
    Failed(String),
}

/// What an import would do with the archived notes and without them.
#[derive(Clone, Debug, Default)]
pub struct Previews {
    pub with: Summary,
    pub without: Summary,
}

impl Previews {
    pub fn get(&self, archived: bool) -> &Summary {
        if archived { &self.with } else { &self.without }
    }

    /// The archived notes that are not here yet.
    pub fn archived(&self) -> usize {
        self.with.archived
    }
}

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
        previews: Box<Previews>,
        /// Whether archived notes are imported.
        archived: bool,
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
    /// The newest export in the download folder, if there is one.
    Found(Option<Found>),
    /// The chooser's answer; `None` when it was canceled.
    Picked(Option<PathBuf>),
    /// What was read, for the ask with this number.
    Read(u64, Result<(PathBuf, Box<Previews>, Held), Unread>),
    /// The checkbox of the archived notes.
    Archived(bool),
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

fn read_export(root: PathBuf, from: &Path) -> Result<(PathBuf, Box<Previews>, Held), Unread> {
    if keep::in_parts(from) {
        return Err(Unread::Parts);
    }
    let export = keep::read(from, Limits::default())
        .map_err(|_| Unread::Failed(fl!("import-unreadable")))?;
    if export.is_empty() {
        return Err(Unread::Failed(fl!("import-none")));
    }
    let of = |archived| keep::preview(&root, &export, Options { archived });
    let previews = Previews {
        with: of(true),
        without: of(false),
    };
    Ok((root, Box::new(previews), Arc::new(Mutex::new(Some(export)))))
}

fn write_export(root: &Path, held: &Held, options: Options) -> Option<Box<Summary>> {
    let mut export = held.lock().ok()?.take()?;
    let mut vault = Vault::open(root).ok()?;
    Some(Box::new(keep::import(&mut vault, &mut export, options)))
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

/// Looks through `dir` now and then every few seconds, off the window's thread.
// A subscription hands its data by this type.
#[allow(clippy::ptr_arg)]
fn looks(dir: &PathBuf) -> impl futures::Stream<Item = Message> + use<> {
    let first = (dir.clone(), Seen::default(), Duration::ZERO);
    futures::stream::unfold(first, |(dir, mut seen, wait)| async move {
        tokio::time::sleep(wait).await;
        let (found, dir, seen) = tokio::task::spawn_blocking(move || {
            let found = keep::find(&dir, &mut seen);
            (found, dir, seen)
        })
        .await
        .ok()?;
        let message = Message::Import(ImportMsg::Found(found));
        Some((message, (dir, seen, LOOK_EVERY)))
    })
}

impl App {
    /// The download folder is looked through only while the dialog asks for an export.
    pub(super) fn export_looks(&self) -> Subscription<Message> {
        match (&self.x.import, &self.x.downloads) {
            (ImportState::Choose, Some(dir)) => Subscription::run_with(dir.clone(), looks),
            _ => Subscription::none(),
        }
    }

    pub(super) fn open_import(&mut self) -> Task<Message> {
        if !matches!(self.x.import, ImportState::Running) {
            self.x.import = ImportState::Choose;
            self.x.found = None;
            self.x.split_pick = false;
            self.x.downloads = dirs::download_dir();
        }
        focus_dialog()
    }

    fn read_off_thread(&self, ask: u64, from: PathBuf) -> Task<Message> {
        let root = self.vault.root().to_path_buf();
        off_thread(
            move || read_export(root, &from),
            move |r| {
                ImportMsg::Read(
                    ask,
                    r.unwrap_or_else(|| Err(Unread::Failed(fl!("import-unreadable")))),
                )
            },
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
                self.x.split_pick = false;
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
            ImportMsg::Found(found) => {
                if !matches!(self.x.import, ImportState::Choose) {
                    return Task::none();
                }
                let export = |f: &Option<Found>| matches!(f, Some(Found::Export { .. }));
                let appeared = !export(&self.x.found) && export(&found) && !self.x.split_pick;
                self.x.found = found;
                // The keyboard goes to it as it shows up, and stays where it is after that.
                if appeared {
                    debug!("notes", "an export is in the download folder");
                    return focus_dialog();
                }
            }
            ImportMsg::Read(ask, result) => {
                // Closed while reading, and perhaps asked again for another export.
                if !matches!(self.x.import, ImportState::Reading(n) if n == ask) {
                    return Task::none();
                }
                self.x.import = match result {
                    Ok((root, previews, export)) => ImportState::Preview {
                        root,
                        previews,
                        // Nothing is left out unseen.
                        archived: true,
                        export,
                    },
                    Err(Unread::Failed(why)) => ImportState::Failed(why),
                    Err(Unread::Parts) => {
                        self.x.split_pick = true;
                        ImportState::Choose
                    }
                };
                return focus_dialog();
            }
            ImportMsg::Archived(on) => {
                if let ImportState::Preview { archived, .. } = &mut self.x.import {
                    *archived = on;
                }
            }
            ImportMsg::Start => {
                let ImportState::Preview {
                    root,
                    export,
                    previews,
                    archived,
                } = &self.x.import
                else {
                    return Task::none();
                };
                if previews.get(*archived).notes == 0 {
                    return Task::none();
                }
                let options = Options {
                    archived: *archived,
                };
                let (root, export) = (root.clone(), export.clone());
                if root != self.vault.root() {
                    self.x.import = ImportState::Closed;
                    return Task::none();
                }
                self.x.import = ImportState::Running;
                if self.s.inline {
                    let done = write_export(&root, &export, options);
                    return self.on_import(ImportMsg::Finished(done));
                }
                let writing = Writing::new();
                return off_thread(
                    move || {
                        let _writing = writing;
                        write_export(&root, &export, options)
                    },
                    |done| ImportMsg::Finished(done.flatten()),
                );
            }
            ImportMsg::Finished(None) => {
                error!("import-failed", "an import could not run");
                self.x.import = ImportState::Failed(fl!("import-failed"));
                return focus_dialog();
            }
            ImportMsg::Finished(Some(summary)) => {
                debug!(
                    "notes",
                    "import done: {} notes, {} files, {} left out",
                    summary.notes,
                    summary.files,
                    summary.skipped.len()
                );
                // Only the import's own folders: another change waits for the watcher, which reloads the open note.
                for folder in [keep::FOLDER, keep::ARCHIVE_FOLDER] {
                    self.vault.sync_path(&self.vault.root().join(folder));
                }
                self.refresh_list();
                self.select_first_if_none_visible();
                // The window stays only when something was left out.
                let after = if summary.skipped.is_empty() && summary.archived_left == 0 {
                    self.x.import = ImportState::Closed;
                    self.timed_toast(Toast::new(fl!("import-toast", count = summary.notes)))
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
