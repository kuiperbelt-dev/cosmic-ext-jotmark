//! Folders: listing, making, renaming, moving and deleting them, and moving notes between them.
//!
//! A move keeps what points at the moved files working: a `[[link]]` or a picture reference that would now lead
//! somewhere else is rewritten.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::Path;

use crate::rename::{LinkEdit, Rename, rewrite_links};
use crate::trash;
use crate::vault::{
    Vault, file_stem_for, folder_of, join_rel, split_ext, unique_name, write_atomic,
};

/// A folder as the sidebar lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderRow {
    pub rel: String,
    pub name: String,
    /// 0 for a folder in the vault itself.
    pub depth: usize,
    /// Notes in it and in the folders below it.
    pub count: usize,
}

/// Why a folder could not be made, renamed or moved.
#[derive(Debug)]
pub enum FolderError {
    /// Nothing is left of the typed name once it is made into a file name.
    Empty,
    /// Something with that name is there.
    Taken,
    /// A folder cannot go into itself.
    Inside,
    Io(io::Error),
}

impl From<io::Error> for FolderError {
    fn from(e: io::Error) -> Self {
        FolderError::Io(e)
    }
}

/// What deleting a folder did, enough to take it back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeletedFolder {
    pub rel: String,
    /// Each note's name in the trash and the path it had.
    pub notes: Vec<(String, String)>,
    /// The name in the trash of what was left of the folder: pictures, other files and empty folders.
    pub rest: String,
}

/// The folder name for what was typed, cleaned the way a note's file name is.
pub fn folder_name(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let name = file_stem_for(typed);
    (!typed.is_empty() && (name != "Untitled" || typed == "Untitled")).then_some(name)
}

/// Whether `path` is the folder `dir` or below it.
pub fn is_within(path: &str, dir: &str) -> bool {
    path == dir || path.strip_prefix(dir).is_some_and(|r| r.starts_with('/'))
}

/// `path` after the file or folder `from` became `to`.
pub fn moved(path: &str, from: &str, to: &str) -> String {
    match path.strip_prefix(from) {
        Some("") => to.to_string(),
        Some(rest) if rest.starts_with('/') => format!("{to}{rest}"),
        _ => path.to_string(),
    }
}

impl Vault {
    /// Every folder below the vault, each followed by the folders in it, by name. A folder holding only other
    /// files, such as pictures, is left out, and so is the empty attachment folder.
    pub fn folder_tree(&self) -> Vec<FolderRow> {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for n in self.notes.values() {
            let mut f = n.folder.as_str();
            while !f.is_empty() {
                *counts.entry(f).or_default() += 1;
                f = folder_of(f);
            }
        }
        let mut listed: BTreeSet<&str> = BTreeSet::new();
        for f in &self.folders {
            let empty = !self.others.iter().any(|o| is_within(o, f))
                && (self.attachments.is_empty() || !is_within(f, &self.attachments));
            if counts.contains_key(f.as_str()) || empty {
                let mut f = f.as_str();
                while !f.is_empty() && listed.insert(f) {
                    f = folder_of(f);
                }
            }
        }
        let mut listed: Vec<&str> = listed.into_iter().collect();
        listed.sort_by_cached_key(|f| {
            f.split('/')
                .map(|p| (p.to_lowercase(), p.to_string()))
                .collect::<Vec<_>>()
        });
        listed
            .into_iter()
            .map(|f| FolderRow {
                rel: f.to_string(),
                name: f.rsplit('/').next().unwrap_or(f).to_string(),
                depth: f.matches('/').count(),
                count: counts.get(f).copied().unwrap_or(0),
            })
            .collect()
    }

    /// The path for a folder `typed` in `parent`, or why it cannot be had. `own` is the folder being renamed,
    /// whose name does not count as taken.
    fn free_folder(&self, parent: &str, typed: &str, own: &str) -> Result<String, FolderError> {
        let name = folder_name(typed).ok_or(FolderError::Empty)?;
        let rel = join_rel(parent, &name);
        // Names that differ only in case are one name on many servers and disks.
        let lower = name.to_lowercase();
        let taken = fs::read_dir(self.abs(parent))?.flatten().any(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.to_lowercase() == lower && join_rel(parent, &n) != own
        });
        if taken || (rel == self.attachments && rel != own) {
            return Err(FolderError::Taken);
        }
        Ok(rel)
    }

    /// Makes a folder in `parent` (empty for the vault itself) and returns its path.
    pub fn create_folder(&mut self, parent: &str, typed: &str) -> Result<String, FolderError> {
        let rel = self.free_folder(parent, typed, "")?;
        fs::create_dir(self.abs(&rel))?;
        self.folders.insert(rel.clone());
        Ok(rel)
    }

    pub fn rename_folder(&mut self, rel: &str, typed: &str) -> Result<Rename, FolderError> {
        let new = self.free_folder(folder_of(rel), typed, rel)?;
        Ok(self.relocate(rel, &new)?)
    }

    /// Puts the folder `rel` into `into` (empty for the vault itself).
    pub fn move_folder(&mut self, rel: &str, into: &str) -> Result<Rename, FolderError> {
        if is_within(into, rel) {
            return Err(FolderError::Inside);
        }
        if folder_of(rel) == into {
            return Ok(self.relocate(rel, rel)?);
        }
        let name = rel.rsplit('/').next().unwrap_or(rel);
        let new = self.free_folder(into, name, "")?;
        Ok(self.relocate(rel, &new)?)
    }

    /// Puts a note into `into`. A name taken there gets a number.
    pub fn move_note(&mut self, rel: &str, into: &str) -> io::Result<Rename> {
        if folder_of(rel) == into {
            return self.relocate(rel, rel);
        }
        if !into.is_empty() {
            fs::create_dir_all(self.abs(into))?;
        }
        let (stem, _) = split_ext(rel);
        let new = self.unique_rel(into, stem);
        self.relocate(rel, &new)
    }

    /// What a `[[target]]` or picture path written in the note `from` leads to: a note or another file.
    fn leads_to(&self, target: &str, from: &str) -> Option<String> {
        let file = || self.rel_of(&self.find_attachment(from, target)?);
        self.resolve_name(target, from)
            .or_else(file)
            .or_else(|| self.resolve_link(target, from))
    }

    /// Moves the file or folder `from` to the free path `to`, with everything the vault knows about it.
    pub(crate) fn shift(&mut self, from: &str, to: &str) -> io::Result<()> {
        let (source, target) = (self.abs(from), self.abs(to));
        if source.is_dir() {
            if target.symlink_metadata().is_ok() {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            fs::rename(&source, &target)?;
        } else {
            crate::vault::rename_new(&source, &target)?;
        }
        let notes: Vec<String> = self
            .notes
            .keys()
            .filter(|n| is_within(n, from))
            .cloned()
            .collect();
        for n in &notes {
            self.base.rename(n, &moved(n, from, to));
        }
        trash::follow_move(&self.root, from, to);
        crate::order::update(&self.root, |o| o.rename(from, to));
        self.rescan();
        Ok(())
    }

    /// Moves `from` to `to` and rewrites what would lead somewhere else afterwards.
    fn relocate(&mut self, from: &str, to: &str) -> io::Result<Rename> {
        let mut done = Rename {
            old: from.to_string(),
            new: to.to_string(),
            edits: Vec::new(),
        };
        if from == to {
            return Ok(done);
        }
        // Held to the last rewrite, so sync cannot write a note in between.
        let _lock = crate::vault::write_lock();
        let mut before: Vec<(String, String, BTreeMap<String, String>)> = Vec::new();
        for n in self.notes.keys() {
            let Ok(text) = fs::read_to_string(self.abs(n)) else {
                continue;
            };
            let mut targets = BTreeMap::new();
            rewrite_links(&text, |t| {
                if let Some(found) = self.leads_to(t, n) {
                    targets.insert(t.to_string(), found);
                }
                None
            });
            if !targets.is_empty() {
                before.push((n.clone(), text, targets));
            }
        }
        self.shift(from, to)?;
        for (n, text, targets) in before {
            let at = moved(&n, from, to);
            let after = rewrite_links(&text, |t| {
                let want = moved(targets.get(t)?, from, to);
                if self.leads_to(t, &at).as_ref() == Some(&want) {
                    return None;
                }
                let Some(full) = want.strip_suffix(".md") else {
                    return Some(want);
                };
                let name = full.rsplit('/').next().unwrap_or(full);
                let short =
                    !t.contains('/') && self.resolve_link(name, &at).as_ref() == Some(&want);
                Some(if short { name } else { full }.to_string())
            });
            if let Some(after) = after {
                done.edits.push(LinkEdit {
                    rel: at,
                    before: text,
                    after,
                });
            }
        }
        // The move is made: a link that cannot be rewritten stays as it was, and the move is still reported.
        done.edits.retain(|e| {
            let written = write_atomic(&self.abs(&e.rel), &e.after).is_ok();
            if written {
                self.base.set(&e.rel, &e.after);
                self.index_file(&e.rel);
            }
            written
        });
        Ok(done)
    }

    /// Moves every note of a folder to the trash, and the rest of the folder with them.
    pub fn delete_folder(&mut self, rel: &str) -> io::Result<DeletedFolder> {
        let _lock = crate::vault::write_lock();
        if rel.is_empty() || !self.abs(rel).is_dir() {
            return Err(io::ErrorKind::NotFound.into());
        }
        let trash_dir = self.root.join(".trash");
        fs::create_dir_all(&trash_dir)?;
        let mut notes = Vec::new();
        for n in self.notes.keys().filter(|n| is_within(n, rel)) {
            notes.push((trash::trash_file(&self.root, n)?, n.clone()));
        }
        for (_, n) in &notes {
            self.base.remove(n);
        }
        let name = rel.rsplit('/').next().unwrap_or(rel);
        let rest = unique_name("", name, "", |n| {
            trash_dir.join(n).symlink_metadata().is_ok()
        });
        fs::rename(self.abs(rel), trash_dir.join(&rest))?;
        trash::note_folder(&self.root, &rest, rel);
        self.rescan();
        Ok(DeletedFolder {
            rel: rel.to_string(),
            notes,
            rest,
        })
    }

    /// Puts a deleted folder back with every file. Where something took a path meanwhile, what comes back is
    /// numbered.
    pub fn undo_delete_folder(&mut self, gone: &DeletedFolder) -> io::Result<()> {
        let kept = self.root.join(".trash").join(&gone.rest);
        put_back(&kept, &self.abs(&gone.rel))?;
        trash::forget(&self.root, &gone.rest);
        for (name, rel) in &gone.notes {
            match trash::untrash_file(&self.root, name, rel) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    self.restore(name, folder_of(rel), rel.rsplit('/').next().unwrap_or(rel))?;
                    trash::forget(&self.root, name);
                }
                Err(e) => return Err(e),
            }
        }
        self.rescan();
        Ok(())
    }
}

/// Moves the folder `from` to `to`, joining the two where `to` is there already.
fn put_back(from: &Path, to: &Path) -> io::Result<()> {
    if to.symlink_metadata().is_err() {
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        return fs::rename(from, to);
    }
    for e in fs::read_dir(from)? {
        let e = e?;
        let target = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            put_back(&e.path(), &target)?;
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        let (stem, ext) = split_ext(&name);
        let free = unique_name("", stem, ext, |n| to.join(n).symlink_metadata().is_ok());
        fs::rename(e.path(), to.join(free))?;
    }
    fs::remove_dir(from)
}

#[cfg(test)]
#[path = "folders_tests.rs"]
mod tests;
