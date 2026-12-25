//! The vault: an index of the Markdown files under one folder, and the writes that keep them safe.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use chrono::{DateTime, Local};

use crate::base::{BaseStore, MemoryBase};
use crate::frontmatter::Document;
use crate::markdown::{self, Checklist};

/// What the note list shows about a note. The text is kept for search.
#[derive(Clone, Debug)]
pub struct Note {
    /// Path below the vault with `/` separators, e.g. `Travel/Camping trip.md`.
    pub rel: String,
    /// Folder part of `rel`, empty for the top level.
    pub folder: String,
    pub title: String,
    pub preview: String,
    pub pinned: bool,
    /// Frontmatter tags first, then `#tags` from the text, without duplicates.
    pub tags: Vec<String>,
    pub modified: SystemTime,
    pub checklist: Checklist,
    body: String,
}

impl Note {
    pub fn modified_local(&self) -> DateTime<Local> {
        self.modified.into()
    }
}

/// Which notes a list shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    All,
    /// A folder and the folders below it.
    Folder(String),
    Tag(String),
}

/// A note found by a search, with the text around the first match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub rel: String,
    pub snippet: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveOutcome {
    Saved,
    /// The file changed on disk since it was read. Its text was kept as this note (path below the
    /// vault) and the file now holds the saved text.
    SavedWithConflictCopy(String),
    /// The file changed on disk since it was read, and the merger combined both: the file holds this text.
    Merged(String),
}

/// Combines `(base, ours, theirs)` into one text, or gives up with `None`.
pub type Merger = fn(&str, &str, &str) -> Option<String>;

static WRITES: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Held while a note is compared with the disk and written, so another writer in this process (the
/// sync engine) cannot replace the file in between.
pub fn write_lock() -> std::sync::MutexGuard<'static, ()> {
    WRITES.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Vault {
    pub(crate) root: PathBuf,
    pub(crate) notes: BTreeMap<String, Note>,
    pub(crate) folders: BTreeSet<String>,
    /// Files that are not notes, hidden ones left out.
    pub(crate) others: BTreeSet<String>,
    /// Where Obsidian's settings put new pictures, as of the last scan.
    pub(crate) attachments: String,
    pub(crate) base: Box<dyn BaseStore + Send>,
    merger: Option<Merger>,
}

fn is_hidden_name(name: &str) -> bool {
    name.starts_with('.')
}

pub fn join_rel(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_string()
    } else {
        format!("{folder}/{name}")
    }
}

pub fn folder_of(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(f, _)| f)
}

/// `folder/stem.ext`, or `folder/stem N.ext` with the first N from 2 up for which `taken` is false.
/// `ext` includes its dot and may be empty.
pub fn unique_name(folder: &str, stem: &str, ext: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut n = 1;
    loop {
        let name = if n == 1 {
            format!("{stem}{ext}")
        } else {
            format!("{stem} {n}{ext}")
        };
        let rel = join_rel(folder, &name);
        if !taken(&rel) {
            return rel;
        }
        n += 1;
    }
}

/// The stem and extension (with its dot) of the last part of a path: `a/Plan.md` gives `("Plan", ".md")`.
pub fn split_ext(rel: &str) -> (&str, &str) {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    }
}

/// Where the other side of a clash is kept: `Title (conflict DAY).md` next to `rel`, numbered when taken.
pub fn conflict_rel(rel: &str, day: &str, taken: impl Fn(&str) -> bool) -> String {
    let (stem, ext) = split_ext(rel);
    unique_name(
        folder_of(rel),
        &format!("{stem} (conflict {day})"),
        ext,
        taken,
    )
}

/// A file name for a title: no path separators or characters Windows and Obsidian refuse.
pub fn file_stem_for(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '#' | '^' | '[' | ']' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let trimmed: String = cleaned
        .trim_matches(|c: char| c == '.' || c.is_whitespace())
        .chars()
        .take(100)
        .collect();
    if trimmed.is_empty() {
        "Untitled".to_string()
    } else {
        trimmed
    }
}

fn is_untitled_stem(stem: &str) -> bool {
    stem == "Untitled"
        || stem
            .strip_prefix("Untitled ")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

impl Vault {
    /// Opens (and makes, if missing) the folder and indexes its notes.
    pub fn open(root: &Path) -> io::Result<Vault> {
        Vault::open_with(root, Box::new(MemoryBase::default()))
    }

    pub fn open_with(root: &Path, base: Box<dyn BaseStore + Send>) -> io::Result<Vault> {
        fs::create_dir_all(root)?;
        let mut v = Vault {
            root: root.to_path_buf(),
            notes: BTreeMap::new(),
            folders: BTreeSet::new(),
            others: BTreeSet::new(),
            attachments: String::new(),
            base,
            merger: None,
        };
        v.rescan();
        Ok(v)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Lets `save` merge an outside edit with the text being saved instead of keeping a conflict copy.
    pub fn set_merger(&mut self, merger: Merger) {
        self.merger = Some(merger);
    }

    pub(crate) fn abs(&self, rel: &str) -> PathBuf {
        rel.split('/')
            .fold(self.root.clone(), |p, part| p.join(part))
    }

    /// The path below the vault of `path`, or `None` if it is outside or hidden.
    pub fn rel_of(&self, path: &Path) -> Option<String> {
        let rel = path.strip_prefix(&self.root).ok()?;
        let parts: Vec<String> = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().to_string())
            .collect();
        if parts.is_empty() || parts.iter().any(|p| is_hidden_name(p)) {
            return None;
        }
        Some(parts.join("/"))
    }

    /// Reads the whole vault again.
    pub fn rescan(&mut self) {
        self.notes.clear();
        self.folders.clear();
        self.others.clear();
        self.attachments = self.attachment_folder("");
        let root = self.root.clone();
        self.walk(&root, "", &mut Vec::new());
    }

    /// Indexes everything below `dir`; `changed` collects the notes that are new or differ.
    fn walk(&mut self, dir: &Path, rel_dir: &str, changed: &mut Vec<String>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if is_hidden_name(&name) {
                continue;
            }
            let Ok(ft) = e.file_type() else { continue };
            let rel = join_rel(rel_dir, &name);
            if ft.is_dir() {
                self.folders.insert(rel.clone());
                self.walk(&e.path(), &rel, changed);
            } else if ft.is_file() && !name.ends_with(".md") {
                self.others.insert(rel);
            } else if ft.is_file() && self.index_file(&rel) {
                changed.push(rel);
            }
        }
    }

    /// Reads `rel` from disk into the index. Returns whether the index changed.
    pub(crate) fn index_file(&mut self, rel: &str) -> bool {
        let path = self.abs(rel);
        let (Ok(text), Ok(meta)) = (fs::read(&path), fs::metadata(&path)) else {
            return self.notes.remove(rel).is_some();
        };
        let text = String::from_utf8_lossy(&text);
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        let note = build_note(rel, &text, modified);
        let changed = self.notes.get(rel).is_none_or(|old| {
            old.body != note.body || old.pinned != note.pinned || old.tags != note.tags
        });
        let moved_time = self
            .notes
            .get(rel)
            .is_none_or(|old| old.modified != modified);
        if changed || moved_time {
            self.notes.insert(rel.to_string(), note);
        }
        changed
    }

    /// Brings the index in line with one path the watcher reported: a note, a folder or a deletion.
    /// Returns the notes whose text, pin or tags changed, or that appeared or vanished.
    pub fn sync_path(&mut self, path: &Path) -> Vec<String> {
        let Some(rel) = self.rel_of(path) else {
            return Vec::new();
        };
        let meta = fs::symlink_metadata(path).ok();
        let mut changed = Vec::new();
        match meta {
            Some(m) if m.is_file() => {
                if !rel.ends_with(".md") {
                    self.others.insert(rel);
                } else if self.index_file(&rel) {
                    changed.push(rel);
                }
            }
            Some(m) if m.is_dir() => {
                // A folder event may be handled before those of the files in it, so what it reads afresh is
                // reported here: the files' own events then find the index up to date.
                for k in self.under(&rel) {
                    if !self.abs(&k).is_file() {
                        self.notes.remove(&k);
                        changed.push(k);
                    }
                }
                self.folders.insert(rel.clone());
                self.others.retain(|f| !crate::folders::is_within(f, &rel));
                self.walk(path, &rel, &mut changed);
            }
            _ => {
                let prefix = format!("{rel}/");
                let gone: Vec<String> = self
                    .notes
                    .keys()
                    .filter(|k| **k == rel || k.starts_with(&prefix))
                    .cloned()
                    .collect();
                for k in gone {
                    self.notes.remove(&k);
                    changed.push(k);
                }
                self.folders
                    .retain(|f| *f != rel && !f.starts_with(&prefix));
                self.others.retain(|f| *f != rel && !f.starts_with(&prefix));
            }
        }
        changed
    }

    fn under(&self, folder: &str) -> BTreeSet<String> {
        let prefix = format!("{folder}/");
        self.notes
            .keys()
            .filter(|k| k.starts_with(&prefix))
            .cloned()
            .collect()
    }

    pub fn note(&self, rel: &str) -> Option<&Note> {
        self.notes.get(rel)
    }

    pub fn len(&self) -> usize {
        self.notes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.notes.is_empty()
    }

    /// Reads a note's file for editing and records its text as the base copy.
    pub fn read(&mut self, rel: &str) -> io::Result<String> {
        let bytes = fs::read(self.abs(rel))?;
        let text = String::from_utf8(bytes)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "the file is not UTF-8"))?;
        self.base.set(rel, &text);
        Ok(text)
    }

    /// Writes a note. The file is replaced whole through a hidden temporary file. If the file on
    /// disk no longer matches the text it was read or last saved with, that text is kept first as
    /// `Title (conflict DATE).md` next to it.
    pub fn save(&mut self, rel: &str, text: &str) -> io::Result<SaveOutcome> {
        let _lock = write_lock();
        let path = self.abs(rel);
        let disk = fs::read(&path).ok().and_then(|b| String::from_utf8(b).ok());
        let mut outcome = SaveOutcome::Saved;
        if let (Some(disk), Some(base)) = (&disk, self.base.get(rel))
            && *disk != base
            && disk != text
        {
            if let Some(merged) = self.merger.and_then(|m| m(&base, text, disk)) {
                write_atomic(&path, &merged)?;
                self.base.set(rel, &merged);
                self.index_file(rel);
                return Ok(SaveOutcome::Merged(merged));
            }
            let copy = self.conflict_name(rel);
            write_atomic(&self.abs(&copy), disk)?;
            self.index_file(&copy);
            outcome = SaveOutcome::SavedWithConflictCopy(copy);
        }
        write_atomic(&path, text)?;
        self.base.set(rel, text);
        self.index_file(rel);
        Ok(outcome)
    }

    fn conflict_name(&self, rel: &str) -> String {
        conflict_rel(rel, &Local::now().format("%Y-%m-%d").to_string(), |r| {
            self.notes.contains_key(r) || self.abs(r).exists()
        })
    }

    pub(crate) fn unique_rel(&self, folder: &str, stem: &str) -> String {
        unique_name(folder, stem, ".md", |r| {
            self.notes.contains_key(r) || self.abs(r).exists()
        })
    }

    /// Makes a new note in `folder` holding `text` and returns its path below the vault.
    pub fn create(&mut self, folder: &str, text: &str) -> io::Result<String> {
        if !folder.is_empty() {
            fs::create_dir_all(self.abs(folder))?;
            self.folders.insert(folder.to_string());
        }
        let rel = self.unique_rel(folder, "Untitled");
        write_atomic(&self.abs(&rel), text)?;
        self.base.set(&rel, text);
        self.index_file(&rel);
        Ok(rel)
    }

    /// A note still named `Untitled` that now has a title gets a file named after it. Returns the
    /// new path, or `None` when nothing was renamed.
    pub fn name_after_title(&mut self, rel: &str) -> io::Result<Option<String>> {
        let Some(note) = self.notes.get(rel) else {
            return Ok(None);
        };
        let stem = rel
            .rsplit('/')
            .next()
            .unwrap_or(rel)
            .trim_end_matches(".md");
        if !is_untitled_stem(stem) {
            return Ok(None);
        }
        let Some(title) = markdown::title(&note.body) else {
            return Ok(None);
        };
        let _lock = write_lock();
        let new = self.unique_rel(folder_of(rel), &file_stem_for(&title));
        rename_new(&self.abs(rel), &self.abs(&new))?;
        self.notes.remove(rel);
        self.base.rename(rel, &new);
        self.index_file(&new);
        Ok(Some(new))
    }

    /// Deletes a note named `Untitled` whose file holds nothing but whitespace. Returns whether it did.
    pub fn remove_if_blank(&mut self, rel: &str) -> bool {
        let stem = rel
            .rsplit('/')
            .next()
            .unwrap_or(rel)
            .trim_end_matches(".md");
        if !is_untitled_stem(stem) {
            return false;
        }
        let _lock = write_lock();
        let blank = fs::read_to_string(self.abs(rel)).is_ok_and(|t| t.trim().is_empty());
        if blank && fs::remove_file(self.abs(rel)).is_ok() {
            self.notes.remove(rel);
            self.base.remove(rel);
            return true;
        }
        false
    }

    /// Moves a note into the vault's `.trash` folder (which Obsidian also uses). Returns its name there,
    /// for `restore`.
    pub fn trash(&mut self, rel: &str) -> io::Result<String> {
        let name = crate::trash::trash_file(&self.root, rel)?;
        self.notes.remove(rel);
        self.base.remove(rel);
        Ok(name)
    }

    /// Puts a trashed note back in `folder` and returns its new path. A name taken meanwhile gets a number.
    pub fn restore(&mut self, trashed: &str, folder: &str) -> io::Result<String> {
        self.restore_as(trashed, folder, trashed)
    }

    /// [`Vault::restore`] under the file name `name`, numbered when taken.
    pub(crate) fn restore_as(
        &mut self,
        trashed: &str,
        folder: &str,
        name: &str,
    ) -> io::Result<String> {
        let from = self.root.join(".trash").join(trashed);
        let stem = name.trim_end_matches(".md");
        if !folder.is_empty() {
            fs::create_dir_all(self.abs(folder))?;
            self.folders.insert(folder.to_string());
        }
        let _lock = write_lock();
        let rel = self.unique_rel(folder, stem);
        rename_new(&from, &self.abs(&rel))?;
        let text = fs::read_to_string(self.abs(&rel)).unwrap_or_default();
        self.base.set(&rel, &text);
        self.index_file(&rel);
        Ok(rel)
    }

    /// Titles and paths of every note, for the `[[` popup: `(title, rel)` with the folder in `rel`.
    pub fn link_candidates(&self) -> Vec<(String, String)> {
        let mut v: Vec<&Note> = self.notes.values().collect();
        v.sort_by(|a, b| b.modified.cmp(&a.modified).then(a.rel.cmp(&b.rel)));
        v.into_iter()
            .map(|n| (n.title.clone(), n.rel.clone()))
            .collect()
    }

    /// The note a link names: by file name or title, case-insensitive; a path below the vault also works.
    /// The nearest match to `from` (same folder first) wins when names repeat.
    pub fn resolve_link(&self, target: &str, from: &str) -> Option<String> {
        let want = target.trim().trim_end_matches(".md").to_lowercase();
        if want.is_empty() {
            return None;
        }
        let from_folder = folder_of(from);
        let mut best: Option<(&Note, bool)> = None;
        for n in self.notes.values() {
            let stem = n.rel.trim_end_matches(".md");
            let name = stem.rsplit('/').next().unwrap_or(stem).to_lowercase();
            let by_path = stem.to_lowercase() == want;
            if by_path || name == want || n.title.to_lowercase() == want {
                let near = n.folder == from_folder;
                if by_path {
                    return Some(n.rel.clone());
                }
                if best.is_none_or(|(_, b)| near && !b) {
                    best = Some((n, near));
                }
            }
        }
        best.map(|(n, _)| n.rel.clone())
    }

    /// Tags with their note counts, most used first, then by name.
    pub fn tags(&self) -> Vec<(String, usize)> {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for n in self.notes.values() {
            for t in &n.tags {
                *counts.entry(t).or_default() += 1;
            }
        }
        let mut v: Vec<(String, usize)> = counts
            .into_iter()
            .map(|(t, c)| (t.to_string(), c))
            .collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v
    }

    /// The notes of a scope: pinned first, then newest first.
    pub fn list(&self, scope: &Scope) -> Vec<&Note> {
        let mut v: Vec<&Note> = self.notes.values().filter(|n| in_scope(n, scope)).collect();
        v.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then(b.modified.cmp(&a.modified))
                .then(a.rel.cmp(&b.rel))
        });
        v
    }

    /// Notes whose title or text contains every word of `query` (case-insensitive), title matches
    /// first, then newest first.
    pub fn search(&self, query: &str) -> Vec<Hit> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        if words.is_empty() {
            return Vec::new();
        }
        let mut found: Vec<(bool, &Note, String)> = Vec::new();
        for n in self.notes.values() {
            let title = n.title.to_lowercase();
            let body = n.body.to_lowercase();
            if !words.iter().all(|w| title.contains(w) || body.contains(w)) {
                continue;
            }
            let in_title = words.iter().all(|w| title.contains(w));
            found.push((in_title, n, snippet(&n.body, &words[0])));
        }
        found.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then(b.1.modified.cmp(&a.1.modified))
                .then(a.1.rel.cmp(&b.1.rel))
        });
        found
            .into_iter()
            .map(|(_, n, snippet)| Hit {
                rel: n.rel.clone(),
                snippet,
            })
            .collect()
    }
}

fn in_scope(n: &Note, scope: &Scope) -> bool {
    match scope {
        Scope::All => true,
        Scope::Folder(f) => n.folder == *f || n.folder.starts_with(&format!("{f}/")),
        Scope::Tag(t) => n.tags.iter().any(|x| x == t),
    }
}

/// About 80 characters of the body around the first `word`, on one line.
fn snippet(body: &str, word: &str) -> String {
    let lower = body.to_lowercase();
    let Some(at) = lower.find(word) else {
        return markdown::preview(body, "");
    };
    // `to_lowercase` can change byte lengths; fall back when offsets no longer line up.
    if lower.len() != body.len() {
        return markdown::preview(body, "");
    }
    let mut start = at.saturating_sub(30);
    while !body.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = (at + word.len() + 50).min(body.len());
    while !body.is_char_boundary(end) {
        end += 1;
    }
    let text: String = body[start..end]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "{}{}{}",
        if start > 0 { "…" } else { "" },
        text,
        if end < body.len() { "…" } else { "" }
    )
}

fn build_note(rel: &str, text: &str, modified: SystemTime) -> Note {
    let doc = Document::parse(text);
    let body = doc.body_lf();
    let stem = rel
        .rsplit('/')
        .next()
        .unwrap_or(rel)
        .trim_end_matches(".md");
    let title = markdown::title(&body).unwrap_or_else(|| stem.to_string());
    let mut tags = doc.tags();
    for t in markdown::inline_tags(&body) {
        if !tags.contains(&t) {
            tags.push(t);
        }
    }
    Note {
        rel: rel.to_string(),
        folder: folder_of(rel).to_string(),
        preview: markdown::preview(&body, &title),
        title,
        pinned: doc.pinned(),
        tags,
        modified,
        checklist: markdown::checklist(&body),
        body,
    }
}

/// Writes through a hidden temporary file in the same folder, then renames it over the target.
pub(crate) fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    let tmp = write_temp(path, text.as_bytes())?;
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// Writes `data` to a hidden file next to `path` and flushes it to disk, so a crash after a later
/// rename never leaves an empty file. Returns the hidden file.
pub(crate) fn write_temp(path: &Path, data: &[u8]) -> io::Result<PathBuf> {
    use std::io::Write;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let tmp = path.with_file_name(format!(".{name}.tmp"));
    let mut f = fs::File::create(&tmp)?;
    f.write_all(data)
        .and_then(|()| f.sync_all())
        .inspect_err(|_| {
            let _ = fs::remove_file(&tmp);
        })?;
    Ok(tmp)
}

/// Moves `from` to `to` only while nothing is at `to`: a file there, written by sync or another
/// app, is an `AlreadyExists` error and stays as it is.
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    match fs::hard_link(from, to) {
        Ok(()) => fs::remove_file(from),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(e),
        // A filesystem without hard links: check, then move. Callers hold the write lock, so the
        // sync engine cannot write in between.
        Err(_) => {
            if to.symlink_metadata().is_ok() {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            fs::rename(from, to)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_move_never_replaces_a_file_that_is_there() {
        let d = tempfile::tempdir().unwrap();
        let (from, to) = (d.path().join("Untitled.md"), d.path().join("Plan.md"));
        fs::write(&from, "# Plan\nmine\n").unwrap();
        // A note sync wrote under the new name a moment ago.
        fs::write(&to, "from the other device\n").unwrap();
        let err = rename_new(&from, &to).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(&to).unwrap(), "from the other device\n");
        assert_eq!(fs::read_to_string(&from).unwrap(), "# Plan\nmine\n");
        fs::remove_file(&to).unwrap();
        rename_new(&from, &to).unwrap();
        assert!(!from.exists());
        assert_eq!(fs::read_to_string(&to).unwrap(), "# Plan\nmine\n");
    }

    fn put(dir: &Path, rel: &str, text: &str) {
        let p = dir.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn set_mtime(dir: &Path, rel: &str, secs_ago: u64) {
        let f = fs::File::options().write(true).open(dir.join(rel)).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(secs_ago))
            .unwrap();
    }

    fn sample() -> (tempfile::TempDir, Vault) {
        let d = tempfile::tempdir().unwrap();
        put(
            d.path(),
            "Kitchen.md",
            "---\npinned: true\ncustom: 1\n---\n# Kitchen renovation\nNew cabinets. #home\n",
        );
        put(
            d.path(),
            "Travel/Camping trip.md",
            "# Camping trip\nLakeside site #trip\n- [x] tent\n- [ ] stove\n",
        );
        put(d.path(), "Travel/Passport.md", "Photos done\n");
        put(d.path(), "Garden/Plan.md", "# Garden plan\nbeds #home\n");
        put(d.path(), ".obsidian/app.json", "{}");
        put(d.path(), ".trash/old.md", "# old\n");
        put(d.path(), "Travel/image.png", "not a note");
        set_mtime(d.path(), "Kitchen.md", 500);
        set_mtime(d.path(), "Travel/Camping trip.md", 100);
        set_mtime(d.path(), "Travel/Passport.md", 300);
        set_mtime(d.path(), "Garden/Plan.md", 200);
        let v = Vault::open(d.path()).unwrap();
        (d, v)
    }

    #[test]
    fn a_folder_event_reports_the_notes_below_it_that_changed() {
        let (d, mut v) = sample();
        // A folder copied back over itself: one note's text changed, one note is gone, one is new.
        put(d.path(), "Travel/Passport.md", "Photos to do\n");
        fs::remove_file(d.path().join("Travel/Camping trip.md")).unwrap();
        put(d.path(), "Travel/Visa.md", "new\n");
        let mut changed = v.sync_path(&d.path().join("Travel"));
        changed.sort();
        assert_eq!(
            changed,
            vec![
                "Travel/Camping trip.md",
                "Travel/Passport.md",
                "Travel/Visa.md"
            ]
        );
        assert!(v.note("Travel/Camping trip.md").is_none());
        // The files' own events, which arrive with the folder's, find nothing left to report.
        assert!(v.sync_path(&d.path().join("Travel/Passport.md")).is_empty());
    }

    #[test]
    fn indexes_markdown_files_and_skips_hidden_folders_and_other_files() {
        let (_d, v) = sample();
        let mut rels: Vec<&str> = v.list(&Scope::All).iter().map(|n| n.rel.as_str()).collect();
        rels.sort();
        assert_eq!(
            rels,
            vec![
                "Garden/Plan.md",
                "Kitchen.md",
                "Travel/Camping trip.md",
                "Travel/Passport.md"
            ]
        );
    }

    #[test]
    fn note_fields_come_from_the_file() {
        let (_d, v) = sample();
        let k = v.note("Kitchen.md").unwrap();
        assert_eq!(
            (k.title.as_str(), k.preview.as_str(), k.pinned),
            ("Kitchen renovation", "New cabinets. #home", true)
        );
        assert_eq!(k.tags, vec!["home"]);
        let c = v.note("Travel/Camping trip.md").unwrap();
        assert_eq!(c.checklist, Checklist { done: 1, total: 2 });
        assert_eq!(c.folder, "Travel");
        let p = v.note("Travel/Passport.md").unwrap();
        assert_eq!(p.title, "Passport");
        assert_eq!(p.preview, "Photos done");
    }

    #[test]
    fn list_puts_pinned_first_then_newest() {
        let (_d, v) = sample();
        let order: Vec<&str> = v.list(&Scope::All).iter().map(|n| n.rel.as_str()).collect();
        assert_eq!(
            order,
            vec![
                "Kitchen.md",
                "Travel/Camping trip.md",
                "Garden/Plan.md",
                "Travel/Passport.md"
            ]
        );
        let travel: Vec<&str> = v
            .list(&Scope::Folder("Travel".into()))
            .iter()
            .map(|n| n.rel.as_str())
            .collect();
        assert_eq!(travel, vec!["Travel/Camping trip.md", "Travel/Passport.md"]);
        let home: Vec<&str> = v
            .list(&Scope::Tag("home".into()))
            .iter()
            .map(|n| n.rel.as_str())
            .collect();
        assert_eq!(home, vec!["Kitchen.md", "Garden/Plan.md"]);
    }

    #[test]
    fn folders_and_tags_are_counted() {
        let (_d, v) = sample();
        let folders: Vec<(String, usize)> = v
            .folder_tree()
            .into_iter()
            .map(|r| (r.rel, r.count))
            .collect();
        assert_eq!(
            folders,
            vec![("Garden".to_string(), 1), ("Travel".to_string(), 2)]
        );
        assert_eq!(
            v.tags(),
            vec![("home".to_string(), 2), ("trip".to_string(), 1)]
        );
    }

    #[test]
    fn search_matches_all_words_in_title_or_text_and_ranks_titles_first() {
        let (_d, v) = sample();
        let hits = v.search("garden");
        assert_eq!(
            hits.iter().map(|h| h.rel.as_str()).collect::<Vec<_>>(),
            vec!["Garden/Plan.md"]
        );
        let hits = v.search("LAKESIDE stove");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].rel, "Travel/Camping trip.md");
        assert!(hits[0].snippet.contains("Lakeside"), "{}", hits[0].snippet);
        assert!(v.search("lakeside zebra").is_empty());
        assert!(v.search("   ").is_empty());
        // Every word must match, each in the title or the text.
        let hits = v.search("cabinets home");
        assert_eq!(hits.len(), 1);
    }

    #[test]
    fn search_snippet_survives_multibyte_text() {
        let d = tempfile::tempdir().unwrap();
        put(
            d.path(),
            "a.md",
            &format!("{} needle {}", "é".repeat(40), "ü".repeat(60)),
        );
        let v = Vault::open(d.path()).unwrap();
        let hits = v.search("needle");
        assert!(hits[0].snippet.contains("needle"));
    }

    #[test]
    fn save_writes_the_file_and_updates_the_index() {
        let (d, mut v) = sample();
        let text = v.read("Travel/Passport.md").unwrap();
        assert_eq!(text, "Photos done\n");
        assert_eq!(
            v.save("Travel/Passport.md", "# Passport renewal\nsigned\n")
                .unwrap(),
            SaveOutcome::Saved
        );
        assert_eq!(
            fs::read_to_string(d.path().join("Travel/Passport.md")).unwrap(),
            "# Passport renewal\nsigned\n"
        );
        assert_eq!(
            v.note("Travel/Passport.md").unwrap().title,
            "Passport renewal"
        );
        assert!(!d.path().join("Travel/.Passport.md.tmp").exists());
    }

    #[test]
    fn saving_over_an_outside_edit_keeps_the_outside_text_as_a_conflict_copy() {
        let (d, mut v) = sample();
        v.read("Travel/Passport.md").unwrap();
        fs::write(d.path().join("Travel/Passport.md"), "edited elsewhere\n").unwrap();
        let out = v.save("Travel/Passport.md", "edited here\n").unwrap();
        let SaveOutcome::SavedWithConflictCopy(copy) = out else {
            panic!("no conflict copy")
        };
        assert!(copy.starts_with("Travel/Passport (conflict 20"), "{copy}");
        assert_eq!(
            fs::read_to_string(d.path().join(&copy)).unwrap(),
            "edited elsewhere\n"
        );
        assert_eq!(
            fs::read_to_string(d.path().join("Travel/Passport.md")).unwrap(),
            "edited here\n"
        );
        assert!(v.note(&copy).is_some());
        // The base moved on: a second save is not a conflict.
        assert_eq!(
            v.save("Travel/Passport.md", "edited here again\n").unwrap(),
            SaveOutcome::Saved
        );
    }

    #[test]
    fn a_merger_combines_an_outside_edit_with_ours() {
        fn joined(base: &str, ours: &str, theirs: &str) -> Option<String> {
            (base == "start\n").then(|| format!("{ours}{theirs}"))
        }
        let (d, mut v) = sample();
        v.set_merger(joined);
        fs::write(d.path().join("Travel/Passport.md"), "start\n").unwrap();
        v.read("Travel/Passport.md").unwrap();
        fs::write(d.path().join("Travel/Passport.md"), "theirs\n").unwrap();
        assert_eq!(
            v.save("Travel/Passport.md", "ours\n").unwrap(),
            SaveOutcome::Merged("ours\ntheirs\n".into())
        );
        assert_eq!(
            fs::read_to_string(d.path().join("Travel/Passport.md")).unwrap(),
            "ours\ntheirs\n"
        );
        // A merger that gives up leaves the conflict copy.
        fs::write(d.path().join("Travel/Passport.md"), "again\n").unwrap();
        assert!(matches!(
            v.save("Travel/Passport.md", "mine\n").unwrap(),
            SaveOutcome::SavedWithConflictCopy(_)
        ));
    }

    #[test]
    fn an_outside_edit_that_equals_our_text_is_no_conflict() {
        let (d, mut v) = sample();
        v.read("Travel/Passport.md").unwrap();
        fs::write(d.path().join("Travel/Passport.md"), "same\n").unwrap();
        assert_eq!(
            v.save("Travel/Passport.md", "same\n").unwrap(),
            SaveOutcome::Saved
        );
    }

    #[test]
    fn create_picks_unique_untitled_names() {
        let (d, mut v) = sample();
        assert_eq!(v.create("", "").unwrap(), "Untitled.md");
        assert_eq!(v.create("", "").unwrap(), "Untitled 2.md");
        assert_eq!(
            v.create("New folder/Sub", "x").unwrap(),
            "New folder/Sub/Untitled.md"
        );
        assert!(d.path().join("New folder/Sub/Untitled.md").exists());
    }

    #[test]
    fn an_untitled_note_is_renamed_after_its_title_once() {
        let (d, mut v) = sample();
        let rel = v.create("Travel", "").unwrap();
        assert_eq!(v.name_after_title(&rel).unwrap(), None, "no title yet");
        v.save(&rel, "# Rail: pass/2027?\nx\n").unwrap();
        let new = v.name_after_title(&rel).unwrap().unwrap();
        assert_eq!(new, "Travel/Rail- pass-2027-.md");
        assert!(!d.path().join(&rel).exists());
        assert!(d.path().join(&new).exists());
        assert!(v.note(&rel).is_none());
        assert_eq!(v.note(&new).unwrap().title, "Rail: pass/2027?");
        // A note that was named by someone is never renamed.
        v.save(&new, "# Something else\n").unwrap();
        assert_eq!(v.name_after_title(&new).unwrap(), None);
    }

    #[test]
    fn rename_target_that_exists_gets_a_number() {
        let (_d, mut v) = sample();
        let rel = v.create("", "# Kitchen renovation\n").unwrap();
        assert_eq!(
            v.name_after_title(&rel).unwrap().as_deref(),
            Some("Kitchen renovation.md")
        );
        let rel = v.create("", "# Kitchen renovation\n").unwrap();
        assert_eq!(
            v.name_after_title(&rel).unwrap().as_deref(),
            Some("Kitchen renovation 2.md")
        );
    }

    #[test]
    fn only_a_blank_untitled_note_is_removed() {
        let (d, mut v) = sample();
        let rel = v.create("", "\n  \n").unwrap();
        assert!(v.remove_if_blank(&rel));
        assert!(!d.path().join(&rel).exists());
        assert!(v.note(&rel).is_none());
        let rel = v.create("", "text\n").unwrap();
        assert!(!v.remove_if_blank(&rel));
        assert!(!v.remove_if_blank("Kitchen.md"));
        put(d.path(), "Untitled 7.md", "");
        v.sync_path(&d.path().join("Untitled 7.md"));
        assert!(v.remove_if_blank("Untitled 7.md"));
    }

    #[test]
    fn a_trashed_note_comes_back_where_it_was() {
        let (dir, mut v) = sample();
        let rel = v.list(&Scope::All)[0].rel.clone();
        let folder = v.note(&rel).unwrap().folder.clone();
        let text = std::fs::read_to_string(dir.path().join(&rel)).unwrap();
        let name = v.trash(&rel).unwrap();
        assert!(v.note(&rel).is_none());
        let back = v.restore(&name, &folder).unwrap();
        assert_eq!(back, rel);
        assert_eq!(
            std::fs::read_to_string(dir.path().join(&back)).unwrap(),
            text
        );
        assert!(v.note(&back).is_some());
    }

    #[test]
    fn links_resolve_by_title_or_file_name_and_prefer_the_same_folder() {
        let dir = tempfile::tempdir().unwrap();
        put(
            dir.path(),
            "Home/Paint colors.md",
            "# Paint colors
",
        );
        put(
            dir.path(),
            "Garden/Plan.md",
            "# Plan
",
        );
        put(
            dir.path(),
            "Home/Plan.md",
            "# Plan
",
        );
        put(
            dir.path(),
            "Notes.md",
            "# Big title
",
        );
        let v = Vault::open(dir.path()).unwrap();
        assert_eq!(
            v.resolve_link("paint COLORS", "Notes.md").as_deref(),
            Some("Home/Paint colors.md")
        );
        assert_eq!(
            v.resolve_link("Plan", "Home/x.md").as_deref(),
            Some("Home/Plan.md")
        );
        assert_eq!(
            v.resolve_link("Plan", "Garden/x.md").as_deref(),
            Some("Garden/Plan.md")
        );
        assert_eq!(
            v.resolve_link("Big title", "Home/x.md").as_deref(),
            Some("Notes.md")
        );
        assert_eq!(
            v.resolve_link("Garden/Plan", "Home/x.md").as_deref(),
            Some("Garden/Plan.md")
        );
        assert_eq!(v.resolve_link("Missing", "Notes.md"), None);
    }

    #[test]
    fn trash_moves_the_file_out_of_the_index() {
        let (d, mut v) = sample();
        v.trash("Travel/Passport.md").unwrap();
        assert!(v.note("Travel/Passport.md").is_none());
        assert!(d.path().join(".trash/Passport.md").exists());
    }

    #[test]
    fn sync_path_reports_outside_changes_once() {
        let (d, mut v) = sample();
        let p = d.path().join("Travel/Passport.md");
        // Our own save is already indexed: the watcher event for it reports nothing.
        v.read("Travel/Passport.md").unwrap();
        v.save("Travel/Passport.md", "mine\n").unwrap();
        assert!(v.sync_path(&p).is_empty());
        fs::write(&p, "theirs\n").unwrap();
        assert_eq!(v.sync_path(&p), vec!["Travel/Passport.md"]);
        assert_eq!(v.note("Travel/Passport.md").unwrap().preview, "theirs");
        assert!(v.sync_path(&p).is_empty());
        // New file, new folder, deletion.
        put(d.path(), "Fresh/New.md", "# New\n");
        assert_eq!(v.sync_path(&d.path().join("Fresh")), vec!["Fresh/New.md"]);
        assert!(
            v.folder_tree()
                .iter()
                .any(|r| r.rel == "Fresh" && r.count == 1)
        );
        fs::remove_file(&p).unwrap();
        assert_eq!(v.sync_path(&p), vec!["Travel/Passport.md"]);
        fs::remove_dir_all(d.path().join("Fresh")).unwrap();
        assert_eq!(v.sync_path(&d.path().join("Fresh")), vec!["Fresh/New.md"]);
        assert!(!v.folder_tree().iter().any(|r| r.rel == "Fresh"));
        assert!(v.sync_path(&d.path().join(".obsidian/app.json")).is_empty());
    }

    #[test]
    fn a_pin_change_in_a_file_is_a_change() {
        let (d, mut v) = sample();
        let p = d.path().join("Travel/Passport.md");
        fs::write(&p, "---\npinned: true\n---\nPhotos done\n").unwrap();
        assert_eq!(v.sync_path(&p), vec!["Travel/Passport.md"]);
        assert!(v.note("Travel/Passport.md").unwrap().pinned);
    }

    #[test]
    fn file_names_for_titles() {
        assert_eq!(file_stem_for("a/b:c"), "a-b-c");
        assert_eq!(file_stem_for("  ...  "), "Untitled");
        assert_eq!(file_stem_for("Q1 planning"), "Q1 planning");
        assert_eq!(file_stem_for(&"x".repeat(300)).len(), 100);
    }

    #[test]
    fn rel_of_refuses_hidden_and_outside_paths() {
        let (d, v) = sample();
        assert_eq!(
            v.rel_of(&d.path().join("Travel/Passport.md")).as_deref(),
            Some("Travel/Passport.md")
        );
        assert_eq!(v.rel_of(&d.path().join(".trash/old.md")), None);
        assert_eq!(v.rel_of(Path::new("/elsewhere/x.md")), None);
        assert_eq!(v.rel_of(d.path()), None);
    }
}
