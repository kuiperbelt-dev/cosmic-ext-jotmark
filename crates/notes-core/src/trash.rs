//! The vault's `.trash` folder, which Obsidian also uses: listing it, restoring from it and emptying it.
//!
//! The folder a note came from is kept in `.trash/.origins`, one `name<TAB>folder` line per note, so a restore
//! can put it back. A note whose name was taken in the trash has its own name in a third column. A file Obsidian trashed has no line and goes back to the top level.

use std::fs;
use std::io;
use std::path::Path;
use std::time::SystemTime;

use chrono::{DateTime, Local};

use crate::folders::moved;
use crate::frontmatter::Document;
use crate::markdown;
use crate::rename::rewrite_links;
use crate::vault::{Vault, folder_of, join_rel, split_ext, unique_name};

const ORIGINS: &str = ".origins";

/// A note in the trash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trashed {
    /// File name inside `.trash`.
    pub name: String,
    pub title: String,
    pub preview: String,
    /// The note's text without its frontmatter.
    pub body: String,
    /// The folder it was deleted from.
    pub folder: String,
    /// When it was moved to the trash.
    pub deleted: SystemTime,
}

impl Trashed {
    pub fn deleted_local(&self) -> DateTime<Local> {
        self.deleted.into()
    }
}

/// One line of `.origins`.
struct Origin {
    /// The name in the trash.
    name: String,
    folder: String,
    /// The file name it had, where the trash had to number it; else empty.
    was: String,
}

fn read_origins(dir: &Path) -> Vec<Origin> {
    fs::read_to_string(dir.join(ORIGINS))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(name, rest)| {
            let (folder, was) = rest.split_once('\t').unwrap_or((rest, ""));
            Origin {
                name: name.to_string(),
                folder: folder.to_string(),
                was: was.to_string(),
            }
        })
        .collect()
}

fn write_origins(dir: &Path, list: &[Origin]) -> io::Result<()> {
    if list.is_empty() {
        let _ = fs::remove_file(dir.join(ORIGINS));
        return Ok(());
    }
    let text: String = list
        .iter()
        .map(|o| {
            let tail = if o.was.is_empty() {
                String::new()
            } else {
                format!("\t{}", o.was)
            };
            format!("{}\t{}{tail}\n", o.name, o.folder)
        })
        .collect();
    fs::write(dir.join(ORIGINS), text)
}

/// Moves any file below `root` into `root/.trash` and records the folder it came from. Returns its name
/// in the trash, numbered when the name is taken there.
pub fn trash_file(root: &Path, rel: &str) -> io::Result<String> {
    let dir = root.join(".trash");
    fs::create_dir_all(&dir)?;
    let (stem, ext) = split_ext(rel);
    let name = unique_name("", stem, ext, |n| dir.join(n).exists());
    let from = rel
        .split('/')
        .fold(root.to_path_buf(), |p, part| p.join(part));
    fs::rename(from, dir.join(&name))?;
    let own = format!("{stem}{ext}");
    let was = if own == name { "" } else { &own };
    note_trashed(&dir, &name, folder_of(rel), was);
    Ok(name)
}

/// Moves the trashed file `name` back to `rel`, which must be free.
pub fn untrash_file(root: &Path, name: &str, rel: &str) -> io::Result<()> {
    let dir = root.join(".trash");
    let to = rel
        .split('/')
        .fold(root.to_path_buf(), |p, part| p.join(part));
    if to.exists() {
        return Err(io::Error::from(io::ErrorKind::AlreadyExists));
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::rename(dir.join(name), to)?;
    let mut list = read_origins(&dir);
    list.retain(|o| o.name != name);
    let _ = write_origins(&dir, &list);
    Ok(())
}

/// Remembers where a trashed file came from and stamps it with the time of the deletion.
fn note_trashed(dir: &Path, name: &str, folder: &str, was: &str) {
    let mut list = read_origins(dir);
    list.retain(|o| o.name != name);
    list.push(Origin {
        name: name.to_string(),
        folder: folder.to_string(),
        was: was.to_string(),
    });
    let _ = write_origins(dir, &list);
    if let Ok(f) = fs::File::options().write(true).open(dir.join(name)) {
        let _ = f.set_modified(SystemTime::now());
    }
}

/// Notes already in the trash that came from `from` restore to `to`.
pub(crate) fn follow_move(root: &Path, from: &str, to: &str) {
    let dir = root.join(".trash");
    let mut list = read_origins(&dir);
    let mut changed = false;
    for o in &mut list {
        let new = moved(&o.folder, from, to);
        changed |= new != o.folder;
        o.folder = new;
    }
    if changed {
        let _ = write_origins(&dir, &list);
    }
}

/// Records `name` in the trash as what was left of the folder `rel`.
pub(crate) fn note_folder(root: &Path, name: &str, rel: &str) {
    note_trashed(&root.join(".trash"), name, rel, "");
}

/// The leftovers of deleted folders: name in the trash and the folder's path.
fn leftovers(dir: &Path) -> Vec<(String, String)> {
    let mut list = read_origins(dir);
    list.retain(|o| dir.join(&o.name).is_dir());
    list.into_iter().map(|o| (o.name, o.folder)).collect()
}

pub(crate) fn forget(root: &Path, name: &str) {
    let dir = root.join(".trash");
    let mut list = read_origins(&dir);
    list.retain(|o| o.name != name);
    let _ = write_origins(&dir, &list);
}

impl Vault {
    /// Moves back the pictures a restored note shows that went to the trash with its folder.
    fn restore_pictures(&mut self, rel: &str) {
        let dir = self.root.join(".trash");
        let leftovers = leftovers(&dir);
        if leftovers.is_empty() {
            return;
        }
        let Ok(text) = fs::read_to_string(self.abs(rel)) else {
            return;
        };
        let mut targets = Vec::new();
        rewrite_links(&text, |target| {
            targets.push(target.to_string());
            None
        });
        for target in targets {
            if target.split('/').any(|p| p == ".." || p.starts_with('.'))
                || self.find_attachment(rel, &target).is_some()
            {
                continue;
            }
            let tries = [
                join_rel(&self.attachment_folder(rel), &target),
                join_rel(folder_of(rel), &target),
                target.clone(),
            ];
            let found = tries.iter().find_map(|at| {
                leftovers.iter().find_map(|(name, from)| {
                    let below = at.strip_prefix(from.as_str())?.strip_prefix('/')?;
                    let kept = dir.join(name).join(below);
                    kept.is_file().then(|| (kept, at.clone()))
                })
            });
            if let Some((kept, at)) = found {
                let to = self.abs(&at);
                if to.parent().is_some_and(|p| fs::create_dir_all(p).is_ok())
                    && crate::vault::rename_new(&kept, &to).is_ok()
                {
                    self.others.insert(at);
                }
            }
        }
    }

    /// How many notes are in the trash, without reading them.
    pub fn trash_count(&self) -> usize {
        fs::read_dir(self.root.join(".trash")).map_or(0, |d| {
            d.flatten()
                .filter(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    n.ends_with(".md") && !n.starts_with('.') && !e.path().is_dir()
                })
                .count()
        })
    }

    /// The trashed notes, newest deletion first.
    pub fn trashed(&self) -> Vec<Trashed> {
        let dir = self.root.join(".trash");
        let origins = read_origins(&dir);
        let Ok(entries) = fs::read_dir(&dir) else {
            return Vec::new();
        };
        let mut out: Vec<Trashed> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                if !name.ends_with(".md") || name.starts_with('.') || !e.file_type().ok()?.is_file()
                {
                    return None;
                }
                let text = String::from_utf8_lossy(&fs::read(e.path()).ok()?).into_owned();
                let body = Document::parse(&text).body_lf();
                let stem = name.trim_end_matches(".md");
                let title = markdown::title(&body).unwrap_or_else(|| stem.to_string());
                Some(Trashed {
                    preview: markdown::preview(&body, &title),
                    folder: origins
                        .iter()
                        .find(|o| o.name == name)
                        .map(|o| o.folder.clone())
                        .unwrap_or_default(),
                    deleted: e.metadata().ok()?.modified().ok()?,
                    name,
                    title,
                    body,
                })
            })
            .collect();
        out.sort_by(|a, b| b.deleted.cmp(&a.deleted).then(a.name.cmp(&b.name)));
        out
    }

    /// Puts a trashed note back in the folder it came from and returns its path.
    pub fn restore_trashed(&mut self, name: &str) -> io::Result<String> {
        let dir = self.root.join(".trash");
        let mut list = read_origins(&dir);
        let origin = list.iter().find(|o| o.name == name);
        let folder = origin.map(|o| o.folder.clone()).unwrap_or_default();
        let was = origin.map(|o| o.was.clone()).filter(|w| !w.is_empty());
        let rel = self.restore_as(name, &folder, was.as_deref().unwrap_or(name))?;
        list.retain(|o| o.name != name);
        let _ = write_origins(&dir, &list);
        self.restore_pictures(&rel);
        Ok(rel)
    }

    /// Deletes one trashed note for good.
    pub fn purge(&mut self, name: &str) -> io::Result<()> {
        let dir = self.root.join(".trash");
        fs::remove_file(dir.join(name))?;
        let mut list = read_origins(&dir);
        list.retain(|o| o.name != name);
        // With no note left to restore, what deleted folders left behind goes too.
        if self.trash_count() == 0 {
            for (rest, _) in leftovers(&dir) {
                fs::remove_dir_all(dir.join(&rest))?;
                list.retain(|o| o.name != rest);
            }
        }
        write_origins(&dir, &list)
    }

    /// Deletes every trashed note for good and returns how many there were.
    pub fn empty_trash(&mut self) -> io::Result<usize> {
        let names: Vec<String> = self.trashed().into_iter().map(|t| t.name).collect();
        for n in &names {
            self.purge(n)?;
        }
        Ok(names.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn vault() -> (tempfile::TempDir, Vault) {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("Home")).unwrap();
        fs::write(
            d.path().join("Home/Boiler.md"),
            "# Boiler call\nTuesday morning\n",
        )
        .unwrap();
        fs::write(
            d.path().join("Idea.md"),
            "---\npinned: true\n---\nNo heading here\n",
        )
        .unwrap();
        let v = Vault::open(d.path()).unwrap();
        (d, v)
    }

    #[test]
    fn a_trashed_note_is_listed_with_its_folder_and_restored_there() {
        let (d, mut v) = vault();
        let name = v.trash("Home/Boiler.md").unwrap();
        let t = v.trashed();
        assert_eq!(t.len(), 1);
        assert_eq!(v.trash_count(), 1);
        assert_eq!(
            (
                t[0].title.as_str(),
                t[0].folder.as_str(),
                t[0].body.as_str()
            ),
            ("Boiler call", "Home", "# Boiler call\nTuesday morning\n")
        );
        assert_eq!(v.restore_trashed(&name).unwrap(), "Home/Boiler.md");
        assert!(d.path().join("Home/Boiler.md").exists());
        assert!(v.trashed().is_empty());
        assert!(!d.path().join(".trash/.origins").exists());
    }

    #[test]
    fn the_deletion_time_is_when_it_was_trashed_not_when_it_was_written() {
        let (d, mut v) = vault();
        let f = fs::File::options()
            .write(true)
            .open(d.path().join("Idea.md"))
            .unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(40 * 86400))
            .unwrap();
        drop(f);
        v.trash("Idea.md").unwrap();
        let age = SystemTime::now()
            .duration_since(v.trashed()[0].deleted)
            .unwrap();
        assert!(age < Duration::from_secs(60), "{age:?}");
    }

    #[test]
    fn newest_deletion_first_and_a_file_from_elsewhere_goes_to_the_top() {
        let (d, mut v) = vault();
        fs::create_dir_all(d.path().join(".trash")).unwrap();
        fs::write(d.path().join(".trash/Old.md"), "old\n").unwrap();
        let f = fs::File::options()
            .write(true)
            .open(d.path().join(".trash/Old.md"))
            .unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(3600))
            .unwrap();
        drop(f);
        v.trash("Idea.md").unwrap();
        let names: Vec<String> = v.trashed().into_iter().map(|t| t.name).collect();
        assert_eq!(names, vec!["Idea.md", "Old.md"]);
        assert_eq!(v.restore_trashed("Old.md").unwrap(), "Old.md");
    }

    #[test]
    fn empty_removes_every_note_and_counts_them() {
        let (d, mut v) = vault();
        v.trash("Idea.md").unwrap();
        v.trash("Home/Boiler.md").unwrap();
        assert_eq!(v.empty_trash().unwrap(), 2);
        assert!(v.trashed().is_empty());
        assert!(!d.path().join(".trash/Idea.md").exists());
        assert!(!d.path().join(".trash/.origins").exists());
    }

    #[test]
    fn purging_one_keeps_the_others() {
        let (_d, mut v) = vault();
        let a = v.trash("Idea.md").unwrap();
        v.trash("Home/Boiler.md").unwrap();
        v.purge(&a).unwrap();
        let t = v.trashed();
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].name, "Boiler.md");
    }
}
