//! Jotmark's answers to searches from elsewhere on the desktop, from the notes folder, in a process without a window.
//! It only reads: no note, no sync record and no setting is written.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use cosmic_ext_log::{info, warning};
use notes_core::watch::Watcher;
use notes_core::{Note, Vault};
use notes_sync::store::conflict_copies;
use search_provider::{LIMIT, Meta, Source};

use crate::settings::Config;

pub const BUS_NAME: &str = "dev.kuiperbelt.Jotmark.SearchProvider";
pub const OBJECT_PATH: &str = "/dev/kuiperbelt/Jotmark/SearchProvider";
/// The process ends after this long without a question.
const IDLE: Duration = Duration::from_secs(180);

/// The id of a note in results. The title is part of it, so that a new note under the name of one that is gone
/// (`Untitled`) is not taken for it.
pub fn note_id(note: &Note) -> String {
    search_provider::result_id(&[&note.rel, &note.title])
}

/// The notes folder, whether first lines are titles, and the folder's sync record if it is synced, as the settings
/// have them now.
type Now = (PathBuf, bool, Option<PathBuf>);
type Settings = Box<dyn Fn() -> Now + Send>;

struct Opened {
    vault: Vault,
    /// `None` where the folder cannot be watched: it is read again for every question.
    changes: Option<(Watcher, Receiver<PathBuf>)>,
}

pub struct Notes {
    settings: Settings,
    opened: Option<Opened>,
    /// The line shown under each result of the last search.
    lines: HashMap<String, String>,
}

impl Notes {
    pub fn new(settings: impl Fn() -> Now + Send + 'static) -> Notes {
        Notes {
            settings: Box::new(settings),
            opened: None,
            lines: HashMap::new(),
        }
    }

    /// The index, in line with the folder as it is now. `None` while there is no notes folder.
    fn vault(&mut self) -> Option<&Vault> {
        let (root, first_line, _) = (self.settings)();
        let stale = self
            .opened
            .as_ref()
            .is_none_or(|o| o.vault.root() != root || !o.vault.is_there());
        if stale {
            self.opened = open(&root);
        }
        let opened = self.opened.as_mut()?;
        opened.vault.set_first_line_titles(first_line);
        match &opened.changes {
            Some((_, rx)) => {
                for path in rx.try_iter() {
                    opened.vault.sync_path(&path);
                }
            }
            None if !stale => opened.vault.rescan(),
            None => {}
        }
        Some(&opened.vault)
    }

    fn id_to_note<'a>(vault: &'a Vault, ids: &[String]) -> HashMap<String, &'a Note> {
        vault
            .list(&notes_core::Scope::All)
            .into_iter()
            .map(|n| (note_id(n), n))
            .filter(|(id, _)| ids.contains(id))
            .collect()
    }
}

fn open(root: &std::path::Path) -> Option<Opened> {
    // Watched before it is read, so that a change made in between is not missed.
    let changes = Watcher::start(root).ok();
    let started = Instant::now();
    let mut vault = Vault::open_existing(root).ok()?;
    vault.set_picture_titles(crate::app::picture_titles());
    info!(
        "search-read",
        "{} notes read in {} ms",
        vault.len(),
        started.elapsed().as_millis()
    );
    Some(Opened { vault, changes })
}

impl Source for Notes {
    fn search(&mut self, terms: &[String]) -> Vec<String> {
        let started = Instant::now();
        let mut lines = HashMap::new();
        let mut ids = Vec::new();
        // The other version of a clash that is not settled is compared in the app, and is no result until then.
        let (_, _, record) = (self.settings)();
        let copies = record.map_or_else(Vec::new, |r| conflict_copies(&r));
        if let Some(vault) = self.vault() {
            let mut hits = vault.search(&terms.join(" "));
            hits.retain(|h| !copies.contains(&h.rel));
            for hit in hits.into_iter().take(LIMIT) {
                let Some(note) = vault.note(&hit.rel) else {
                    continue;
                };
                let id = note_id(note);
                lines.insert(id.clone(), hit.snippet);
                ids.push(id);
            }
        }
        self.lines = lines;
        info!(
            "search",
            "{} results in {} ms",
            ids.len(),
            started.elapsed().as_millis()
        );
        ids
    }

    fn metas(&mut self, ids: &[String]) -> Vec<Meta> {
        let lines = std::mem::take(&mut self.lines);
        let metas = self.vault().map(|vault| {
            let found = Notes::id_to_note(vault, ids);
            ids.iter()
                .filter_map(|id| {
                    let note = found.get(id)?;
                    Some(Meta {
                        id: id.clone(),
                        name: note.title.clone(),
                        description: lines.get(id).unwrap_or(&note.preview).clone(),
                        path: vault.root().join(&note.rel).to_str().map(str::to_string),
                    })
                })
                .collect()
        });
        self.lines = lines;
        metas.unwrap_or_default()
    }

    fn activate(&mut self, id: &str) {
        start_window(&["open-note", id]);
    }

    fn launch(&mut self, terms: &[String]) {
        let mut args = vec!["search"];
        args.extend(terms.iter().map(String::as_str));
        start_window(&args);
    }
}

/// A second start of the app: it hands the words to the window that is open, or opens one.
fn start_window(args: &[&str]) {
    let started = std::env::current_exe()
        .and_then(|exe| search_provider::start_app(exe.as_os_str(), args, crate::DISPLAY_NAME));
    if started.is_err() {
        warning!("window-not-started", "The window could not be started");
    }
}

/// Answers until it has been idle for a while. Returns the exit code.
pub fn run() -> i32 {
    crate::fl::init();
    crate::carried::read_from_where_they_are();
    let source = Notes::new(|| {
        let config = Config::load();
        let folder = config.vault_path();
        let account = config.account().filter(|a| a.vault == folder);
        (folder, config.new_editor, account.map(|a| a.db_path()))
    });
    let served = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(zbus::Error::from)
        .and_then(|rt| rt.block_on(search_provider::serve(BUS_NAME, OBJECT_PATH, source, IDLE)));
    match served {
        Ok(()) => 0,
        Err(_) => {
            warning!(
                "search-not-served",
                "Searches cannot be answered on the bus"
            );
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn put(root: &Path, rel: &str, text: &str) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn notes(root: &Path) -> Notes {
        crate::app::tests::isolate();
        let root = root.to_path_buf();
        Notes::new(move || (root.clone(), true, None))
    }

    /// Every file and folder below `root`, hidden ones too, with its bytes and time.
    fn all(root: &Path) -> Vec<(PathBuf, Vec<u8>, std::time::SystemTime)> {
        let mut out = Vec::new();
        let mut folders = vec![root.to_path_buf()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                let meta = std::fs::metadata(&path).unwrap();
                if meta.is_dir() {
                    folders.push(path.clone());
                }
                let bytes = std::fs::read(&path).unwrap_or_default();
                out.push((path, bytes, meta.modified().unwrap()));
            }
        }
        out.sort();
        out
    }

    #[test]
    fn a_search_writes_nothing_into_the_notes_folder() {
        let dir = tempfile::tempdir().unwrap();
        put(dir.path(), "Untitled.md", "teapot\n");
        put(dir.path(), "Travel/Camping.md", "# Camping\n\nteapot\n");
        put(dir.path(), ".trash/Old.md", "teapot\n");
        let before = all(dir.path());
        let mut source = notes(dir.path());
        let ids = source.search(&["teapot".to_string()]);
        assert_eq!(ids.len(), 2);
        assert_eq!(source.metas(&ids).len(), 2);
        assert_eq!(all(dir.path()), before);
    }

    #[test]
    fn the_id_of_a_note_that_is_gone_opens_no_other_note() {
        let dir = tempfile::tempdir().unwrap();
        put(dir.path(), "Untitled.md", "teapot\n");
        let mut source = notes(dir.path());
        let ids = source.search(&["teapot".to_string()]);
        std::fs::remove_file(dir.path().join("Untitled.md")).unwrap();
        // Another note takes the name, as the app's next new note does.
        put(dir.path(), "Untitled.md", "kettle\n");
        let mut later = notes(dir.path());
        assert_eq!(later.metas(&ids), []);
        std::fs::rename(dir.path().join("Untitled.md"), dir.path().join("Tea.md")).unwrap();
        assert_eq!(later.metas(&ids), []);
    }
}
