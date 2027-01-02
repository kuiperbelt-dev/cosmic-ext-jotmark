//! Saving, and what happens to text that cannot be saved: it stays in memory, is tried again, and is kept in the
//! app's state folder for the next start.

use cosmic_ext_log::{debug, error, info};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use cosmic::app::Task;
use cosmic::widget::toaster::Toast;
use notes_core::{Document, SaveOutcome, Vault, markdown};
use serde::{Deserialize, Serialize};

use super::desk::Open;
use super::extras::{Begun, Slow};
use super::folders::{MenuTarget, MoveWhat, Moving};
use super::{App, Message, start_watcher};
use crate::fl;
use crate::text::Look;

/// How often a refused note is tried again.
pub(crate) const RETRY_EVERY: Duration = Duration::from_secs(3);

/// Why something could not be written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Why {
    DiskFull,
    ReadOnly,
    FolderMissing,
    /// The folder is there with no notes in it, as a drive's empty mount point is.
    FolderEmpty,
    Other(String),
}

impl Why {
    pub fn of(e: &io::Error) -> Why {
        use io::ErrorKind as K;
        match e.kind() {
            K::StorageFull | K::QuotaExceeded => Why::DiskFull,
            K::PermissionDenied | K::ReadOnlyFilesystem => Why::ReadOnly,
            K::NotFound | K::NotADirectory => Why::FolderMissing,
            _ => {
                let said = e.to_string();
                let end = said.find(" (os error").unwrap_or(said.len());
                error!("save-failed", "not saved: {:?}", e.kind());
                Why::Other(said[..end].to_string())
            }
        }
    }

    /// The line the window shows.
    pub fn line(&self) -> String {
        let why = match self {
            Why::DiskFull => fl!("why-disk-full"),
            Why::ReadOnly => fl!("why-read-only"),
            Why::FolderMissing => fl!("why-folder-missing"),
            Why::FolderEmpty => fl!("why-folder-empty"),
            Why::Other(_) => return fl!("not-saved-kept"),
        };
        fl!("not-saved", why = why)
    }
}

/// An unsaved note as its file in the state folder holds it.
#[derive(Serialize, Deserialize)]
struct Kept {
    vault: String,
    rel: String,
    /// The note's file text the changes started from.
    base: String,
    text: String,
}

fn kept_dir() -> Option<PathBuf> {
    Some(crate::state_dir()?.join("unsaved"))
}

/// Writes the unsaved text of `o` to the state folder. Returns whether it is there.
fn keep(o: &mut Open, root: &Path) -> bool {
    static MADE: AtomicU64 = AtomicU64::new(0);
    let Some(dir) = kept_dir() else {
        return false;
    };
    let path = o.rescue.clone().unwrap_or_else(|| {
        let n = MADE.fetch_add(1, Ordering::Relaxed);
        let at = chrono::Utc::now().timestamp_micros();
        dir.join(format!("{at}-{}-{n}.json", std::process::id()))
    });
    let kept = Kept {
        vault: root.to_string_lossy().into_owned(),
        rel: o.rel.clone(),
        base: o.on_disk.clone(),
        text: o.rendered(),
    };
    let written = (|| -> io::Result<()> {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::create_dir_all(&dir)?;
        let tmp = path.with_extension("tmp");
        let mut f = std::fs::File::options()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(&serde_json::to_vec(&kept)?)?;
        f.sync_all()?;
        std::fs::rename(&tmp, &path)
    })();
    match written {
        Ok(()) => {
            o.rescue = Some(path);
            true
        }
        Err(_) => {
            error!("draft-failed", "the unsaved text could not be kept");
            let _ = std::fs::remove_file(path.with_extension("tmp"));
            false
        }
    }
}

/// The notes of the notes folder `root` that an earlier run could not save. With `one_page` they keep every byte.
fn kept_for(root: &Path, one_page: bool) -> Vec<Open> {
    let Some(entries) = kept_dir().and_then(|d| std::fs::read_dir(d).ok()) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    // One folder can be written in more than one way, such as with a slash at the end.
    let absolute = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let root = absolute(root);
    paths
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter_map(|path| {
            let kept: Kept = serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
            (absolute(Path::new(&kept.vault)) == root).then(|| {
                let mut o = Open::new(
                    &kept.rel,
                    kept.text,
                    Look {
                        one_page,
                        // The other editor shows what waits as it will be written.
                        markdown: !one_page,
                    },
                );
                o.on_disk = kept.base;
                o.dirty = true;
                o.rescue = Some(path);
                o
            })
        })
        .collect()
}

/// Whether text waits in the state folder for the notes folder `root`.
pub(super) fn has_kept(root: &Path) -> bool {
    !kept_for(root, true).is_empty()
}

/// Takes the waiting text of the notes folder `from` over to `to`, for the notes `to` holds as they were when the
/// changes started. Returns whether any is left for `from`.
pub(super) fn carry_kept(from: &Path, to: &Path) -> bool {
    let mut left = false;
    for mut o in kept_for(from, true) {
        let same = !o.on_disk.is_empty()
            && std::fs::read(to.join(&o.rel)).is_ok_and(|b| b == o.on_disk.as_bytes());
        left |= !(same && keep(&mut o, to));
    }
    left
}

/// Whether the folder at `root` holds the notes of the one that went, whatever number it has now. While text
/// waits, every note it was changed from has to be there as it was. Else one of `listed`, the notes and their
/// bodies, is enough.
pub(super) fn same_notes(root: &Path, listed: &[(String, String)]) -> bool {
    let waiting = kept_for(root, true);
    if !waiting.is_empty() {
        let mut based = waiting.iter().filter(|o| !o.on_disk.is_empty()).peekable();
        return based.peek().is_some()
            && based.all(|o| {
                std::fs::read(root.join(&o.rel)).is_ok_and(|b| b == o.on_disk.as_bytes())
            });
    }
    listed.iter().any(|(rel, body)| {
        !body.trim().is_empty()
            && std::fs::read_to_string(root.join(rel))
                .is_ok_and(|t| Document::parse(&t).body_lf() == *body)
    })
}

/// A note that reached its file.
struct Written {
    /// The old and the new path of a file that got its title for a name.
    named: Option<(String, String)>,
    before: Option<Why>,
    /// It had been held back from an empty folder.
    held: bool,
    /// The name under which a version another program wrote was kept.
    copy: Option<String>,
    merged: bool,
}

/// Writes `o` to its file. A note that is refused stays dirty and is kept in the state folder as well.
/// `left` says that the note is not in the editor any more.
fn write(vault: &mut Vault, o: &mut Open, left: bool) -> Option<Written> {
    if o.held && vault.is_empty() {
        o.refused = Some(Why::FolderEmpty);
        keep(o, vault.root());
        return None;
    }
    let text = o.rendered();
    let outcome = match vault.save_from(&o.rel, &o.on_disk, &text) {
        Ok(outcome) => outcome,
        Err(e) => {
            if o.refused.is_none() {
                error!("save-failed", "saving failed");
            }
            o.refused = Some(Why::of(&e));
            keep(o, vault.root());
            return None;
        }
    };
    o.dirty = false;
    let held = std::mem::take(&mut o.held);
    if let Some(path) = o.rescue.take() {
        let _ = std::fs::remove_file(path);
    }
    let mut written = Written {
        before: o.refused.take(),
        held,
        copy: None,
        merged: false,
        named: None,
    };
    o.on_disk = text;
    match outcome {
        SaveOutcome::Saved => {}
        SaveOutcome::Merged(merged) => {
            debug!(
                "notes",
                "a note changed outside while it was open; both changes were merged"
            );
            o.take_over(merged);
            written.merged = true;
        }
        SaveOutcome::SavedWithConflictCopy(copy) => {
            info!(
                "conflict-copy",
                "a note changed in another program while it was open; the other version was kept"
            );
            written.copy = Some(copy.rsplit('/').next().unwrap_or(&copy).to_string());
        }
    }
    if !o.made || left || markdown::title_is_finished(&o.text.body()) {
        written.named = name(vault, o);
    }
    Some(written)
}

/// Names the file of an `Untitled` note after its title. Returns the old and the new path.
fn name(vault: &mut Vault, o: &mut Open) -> Option<(String, String)> {
    let new = vault.name_after_title(&o.rel, o.made).ok()??;
    o.made = false;
    Some((std::mem::replace(&mut o.rel, new.clone()), new))
}

impl App {
    /// Writes the note in the editor if it changed.
    pub(super) fn save_now(&mut self) {
        let Some(o) = self.desk.get_mut().filter(|o| o.dirty) else {
            return;
        };
        match write(&mut self.vault, o, false) {
            Some(w) => {
                if w.merged {
                    self.popup = None;
                }
                self.saved(vec![w]);
            }
            // The list shows which note waits.
            None => self.refresh_list(),
        }
    }

    /// Saves the open note after a change to its pin, color or tags alone. The note keeps its date, and so its place
    /// among the newest. Sync goes by the file's change time, which moves all the same.
    pub(super) fn save_marks(&mut self) {
        let root = self.vault.root().to_path_buf();
        let Some(o) = self.desk.get_mut() else { return };
        // Text that was not saved yet is a change of its own.
        let typed = std::mem::replace(&mut o.dirty, true);
        let date = std::fs::metadata(root.join(&o.rel)).and_then(|m| m.modified());
        self.save_now();
        let (false, Ok(date), Some(o)) = (typed, date, self.desk.get()) else {
            return;
        };
        if !o.dirty {
            let rel = o.rel.clone();
            self.put_date_back(&rel, date);
            self.refresh_list();
        }
    }

    /// The open note is left: one that was made in this run gets its name now, its first line finished or not.
    /// Returns the old and the new path of a file that was named.
    pub(super) fn name_left(&mut self) -> Option<(String, String)> {
        // Another folder in its place may have a note of the same name.
        if !self.vault.is_there() {
            return None;
        }
        let o = self.desk.get_mut().filter(|o| o.made && !o.dirty)?;
        let (old, new) = name(&mut self.vault, o)?;
        self.follow_name(&old, &new);
        self.refresh_list();
        Some((old, new))
    }

    /// Keeps what is remembered of a note with it when its file was named: also the dialog that is up, the menu, and
    /// what can still be undone.
    fn follow_name(&mut self, old: &str, new: &str) {
        self.desk.moved(old, new);
        let x = &mut self.x;
        let mut held: Vec<&mut String> = x.untagged.iter_mut().map(|(_, u)| &mut u.rel).collect();
        held.push(&mut x.rename_of);
        held.extend(x.begun.iter_mut().map(|b| &mut b.now));
        if let Some(Moving {
            what: MoveWhat::Note(rel),
            ..
        }) = &mut x.moving
        {
            held.push(rel);
        }
        if let Some((MenuTarget::Note(rel), _)) = &mut x.menu {
            held.push(rel);
        }
        let moves = x.moves.iter_mut().map(|(_, r, _)| r);
        for r in x.renames.iter_mut().map(|(_, r)| r).chain(moves) {
            held.push(&mut r.new);
            held.extend(r.edits.iter_mut().map(|e| &mut e.rel));
        }
        for rel in held.into_iter().filter(|rel| *rel == old) {
            *rel = new.to_string();
        }
    }

    /// Something slow begins with the note at `rel`.
    pub(super) fn begin(&mut self, what: Slow, rel: &str) {
        self.x.begun.retain(|b| b.what != what);
        self.x.begun.push(Begun {
            what,
            at: rel.to_string(),
            now: rel.to_string(),
        });
    }

    /// It ends with the note that was at `rel`: where that note is now. Its file can have been named since, and another
    /// note can have the old name.
    pub(super) fn end(&mut self, what: Slow, rel: &str) -> String {
        let begun = self.x.begun.iter().position(|b| b.what == what);
        begun
            .map(|i| self.x.begun.remove(i))
            .filter(|b| b.at == rel)
            .map_or_else(|| rel.to_string(), |b| b.now)
    }

    /// Writes every note that holds unsaved text.
    pub(super) fn save_all(&mut self) {
        let open = self.open_rel().map(str::to_string);
        let vault = &mut self.vault;
        let done: Vec<Written> = self
            .desk
            .all_mut()
            .filter(|o| o.dirty)
            .filter_map(|o| {
                let left = open.as_ref() != Some(&o.rel);
                write(vault, o, left)
            })
            .collect();
        self.desk.release();
        if done.iter().any(|w| w.merged) {
            self.popup = None;
        }
        self.saved(done);
    }

    fn saved(&mut self, done: Vec<Written>) {
        for (old, new) in done.iter().filter_map(|w| w.named.as_ref()) {
            self.follow_name(old, new);
        }
        // A folder that was away is another folder to the watcher and the index.
        if done.iter().any(|w| w.before == Some(Why::FolderMissing)) {
            self.watcher = None;
            self.watcher = start_watcher(self.vault.root(), &self.fs_tx);
            self.vault.rescan();
        }
        if done.iter().any(|w| w.held) {
            self.take_quick_notes();
        }
        for name in done.into_iter().filter_map(|w| w.copy) {
            let _ = self.toasts.push(
                Toast::new(fl!("changed-outside", name = name)).duration(Duration::from_secs(8)),
            );
        }
        self.refresh_list();
    }

    /// Tries the refused notes again, and syncs once none is left.
    pub(super) fn retry_unsaved(&mut self) -> Task<Message> {
        if self.desk.unsaved().next().is_none() || self.look_for_folder() {
            return Task::none();
        }
        self.save_all();
        if self.desk.unsaved().next().is_none() {
            // The question about unsaved text has nothing left to ask.
            self.x.quit_ask = false;
            return self.schedule_sync();
        }
        Task::none()
    }

    /// Try again, pressed: the person wants the text written into the folder as it is, empty or not.
    pub(super) fn retry_asked(&mut self) -> Task<Message> {
        let mut released = false;
        for o in self.desk.all_mut() {
            released |= std::mem::take(&mut o.held);
        }
        let task = self.retry_unsaved();
        if released && self.desk.unsaved().next().is_none() {
            self.take_quick_notes();
        }
        task
    }

    /// Saves the quick notes that waited as long as held text did.
    fn take_quick_notes(&mut self) {
        if crate::quick::recover(self.vault.root()) {
            self.vault.rescan();
            self.refresh_list();
        }
    }

    /// Saves what it can and keeps the rest for the next start. Returns whether no text would be lost by ending.
    pub(super) fn keep_unsaved(&mut self) -> bool {
        self.save_all();
        let root = self.vault.root().to_path_buf();
        let mut all = true;
        for o in self.desk.all_mut().filter(|o| o.dirty) {
            // Every note is tried, whatever became of the one before.
            all &= keep(o, &root);
        }
        all
    }

    /// Takes up the notes an earlier run could not save.
    pub(super) fn take_in_kept(&mut self) {
        for mut o in kept_for(self.vault.root(), self.config.new_editor) {
            // A drive's empty mount point looks like a folder whose notes are all gone.
            o.held = self.vault.is_empty();
            self.desk.keep_waiting(o);
        }
        self.save_all();
    }

    /// Why text is waiting, while any is.
    pub(crate) fn not_saved_line(&self) -> Option<String> {
        self.desk.unsaved().next()?;
        let why = self.desk.unsaved().find_map(|o| o.refused.clone());
        Some(why.unwrap_or_else(|| Why::Other(fl!("why-unknown"))).line())
    }

    /// Whether the note `rel` holds text its file does not.
    pub(crate) fn is_unsaved(&self, rel: &str) -> bool {
        self.desk.unsaved().any(|o| o.rel == rel)
    }

    /// The text of every note that waits, for the clipboard.
    pub(super) fn unsaved_text(&self) -> String {
        let texts: Vec<String> = self.desk.unsaved().map(|o| o.text.body()).collect();
        texts.join("\n\n")
    }

    /// Says that something the person asked for could not be written.
    pub(super) fn say_refused(&mut self, why: &Why) -> Task<Message> {
        self.timed_toast(Toast::new(why.line()))
    }
}
