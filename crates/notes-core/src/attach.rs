//! Images and other attached files: where the vault keeps them, saving a new one, and finding the one a note names.
//!
//! The folder follows Obsidian's `attachmentFolderPath` in `.obsidian/app.json`, which is read and never written:
//! a name is a folder below the vault, `/` is the vault itself, `./sub` is below the note's own folder. Without
//! the setting the folder is `attachments`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::Local;

use crate::vault::{Vault, folder_of, join_rel};

const DEFAULT_FOLDER: &str = "attachments";

/// A file saved into the vault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    /// The file name, which is what the note's `![[name]]` holds.
    pub name: String,
    /// Path below the vault.
    pub rel: String,
}

/// The string after `"key":` in a JSON text, with simple escapes undone. Enough for one known flat key.
fn json_string(text: &str, key: &str) -> Option<String> {
    let at = text.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = text[at..].trim_start().strip_prefix(':')?.trim_start();
    let mut chars = rest.strip_prefix('"')?.chars();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => out.push(chars.next()?),
            c => out.push(c),
        }
    }
    None
}

fn is_safe(rel: &str) -> bool {
    !rel.split('/')
        .any(|p| p == ".." || p.starts_with('.') && !p.is_empty() && p != ".")
}

/// An extension that is safe in a file name: letters and digits, at most 5, lowercase.
pub fn clean_ext(ext: &str) -> String {
    let e: String = ext
        .trim_start_matches('.')
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(5)
        .collect::<String>()
        .to_ascii_lowercase();
    if e.is_empty() { "png".to_string() } else { e }
}

impl Vault {
    /// The folder below the vault that new attachments of `note_rel` go to; empty for the vault itself.
    pub fn attachment_folder(&self, note_rel: &str) -> String {
        let setting = fs::read_to_string(self.root.join(".obsidian/app.json"))
            .ok()
            .and_then(|t| json_string(&t, "attachmentFolderPath"));
        let Some(s) = setting else {
            return DEFAULT_FOLDER.to_string();
        };
        let s = s.trim();
        let folder = if s.is_empty() || s == "/" {
            String::new()
        } else if let Some(sub) = s.strip_prefix("./") {
            join_rel(folder_of(note_rel), sub.trim_matches('/'))
        } else {
            s.trim_matches('/').to_string()
        };
        if is_safe(&folder) {
            folder
        } else {
            DEFAULT_FOLDER.to_string()
        }
    }

    /// Saves `bytes` as a new file named `Pasted image DATE.ext` in the attachment folder of `note_rel`.
    pub fn add_attachment(
        &mut self,
        note_rel: &str,
        bytes: &[u8],
        ext: &str,
    ) -> io::Result<Attachment> {
        let stem = format!("Pasted image {}", Local::now().format("%Y%m%d%H%M%S"));
        self.add_attachment_named(note_rel, &stem, bytes, ext)
    }

    /// Saves `bytes` as `stem.ext`; a name taken already gets a number.
    pub fn add_attachment_named(
        &mut self,
        note_rel: &str,
        stem: &str,
        bytes: &[u8],
        ext: &str,
    ) -> io::Result<Attachment> {
        self.require_root()?;
        let folder = self.attachment_folder(note_rel);
        if !folder.is_empty() {
            fs::create_dir_all(self.abs(&folder))?;
        }
        let ext = clean_ext(ext);
        let stem = crate::vault::file_stem_for(stem);
        let mut n = 0;
        loop {
            let name = format!("{}.{ext}", crate::vault::numbered(&stem, n));
            let rel = join_rel(&folder, &name);
            let path = self.abs(&rel);
            if !path.exists() {
                // Written whole and flushed under a hidden name, then put in place without replacing
                // a file that appeared meanwhile.
                let tmp = crate::vault::write_temp(&path, bytes)?;
                match crate::vault::rename_new(&tmp, &path) {
                    Ok(()) => return Ok(Attachment { name, rel }),
                    Err(e) => {
                        let _ = fs::remove_file(&tmp);
                        if e.kind() != std::io::ErrorKind::AlreadyExists {
                            return Err(e);
                        }
                    }
                }
            }
            n += 1;
        }
    }

    /// The file a note's `![[target]]` or `![](target)` names: a path below the vault or the note's folder, or a
    /// bare name found in the attachment folder, next to the note, or anywhere in the vault.
    pub fn find_attachment(&self, note_rel: &str, target: &str) -> Option<PathBuf> {
        self.attachment_search(note_rel, target)?.find()
    }

    /// The search of [`Self::find_attachment`], for a thread that does not have the vault. `None` for a name that
    /// leads nowhere.
    pub fn attachment_search(&self, note_rel: &str, target: &str) -> Option<Search> {
        let target = target.trim().trim_start_matches("./");
        if target.is_empty() || !is_safe(target) || target.starts_with('/') {
            return None;
        }
        let note_folder = folder_of(note_rel);
        let mut tries = vec![join_rel(note_folder, target), target.to_string()];
        if !target.contains('/') {
            tries.insert(0, join_rel(&self.attachment_folder(note_rel), target));
        }
        Some(Search {
            tries: tries.iter().map(|rel| self.abs(rel)).collect(),
            anywhere: (!target.contains('/')).then(|| (self.root.clone(), target.to_string())),
        })
    }
}

/// Where a picture may be.
pub struct Search {
    tries: Vec<PathBuf>,
    /// A bare name is also looked for in every folder below this one.
    anywhere: Option<(PathBuf, String)>,
}

impl Search {
    pub fn find(self) -> Option<PathBuf> {
        if let Some(p) = self.tries.into_iter().find(|p| p.is_file()) {
            return Some(p);
        }
        let (root, name) = self.anywhere?;
        find_named(&root, &name)
    }
}

fn find_named(dir: &Path, name: &str) -> Option<PathBuf> {
    for e in fs::read_dir(dir).ok()?.flatten() {
        let fname = e.file_name().to_string_lossy().into_owned();
        if fname.starts_with('.') {
            continue;
        }
        let ft = e.file_type().ok()?;
        if ft.is_file() && fname == name {
            return Some(e.path());
        }
        if ft.is_dir()
            && let Some(p) = find_named(&e.path(), name)
        {
            return Some(p);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault(app_json: Option<&str>) -> (tempfile::TempDir, Vault) {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("Home")).unwrap();
        fs::write(d.path().join("Home/Kitchen.md"), "# Kitchen\n").unwrap();
        if let Some(j) = app_json {
            fs::create_dir_all(d.path().join(".obsidian")).unwrap();
            fs::write(d.path().join(".obsidian/app.json"), j).unwrap();
        }
        let v = Vault::open(d.path()).unwrap();
        (d, v)
    }

    #[test]
    fn an_attachment_is_written_where_the_setting_says_and_never_overwritten() {
        let (d, mut v) = vault(Some(r#"{"attachmentFolderPath": "pics"}"#));
        let a = v
            .add_attachment_named("Home/Kitchen.md", "Pasted image 1", b"AAA", "PNG")
            .unwrap();
        assert_eq!(a.name, "Pasted image 1.png");
        assert_eq!(a.rel, "pics/Pasted image 1.png");
        let b = v
            .add_attachment_named("Home/Kitchen.md", "Pasted image 1", b"BBB", ".png")
            .unwrap();
        assert_eq!(b.name, "Pasted image 1 (1).png");
        assert_eq!(
            fs::read(d.path().join("pics/Pasted image 1.png")).unwrap(),
            b"AAA"
        );
        assert_eq!(
            fs::read(d.path().join("pics/Pasted image 1 (1).png")).unwrap(),
            b"BBB"
        );
    }

    #[test]
    fn the_obsidian_folder_is_not_written() {
        let (d, mut v) = vault(Some(r#"{"attachmentFolderPath": "pics"}"#));
        v.add_attachment("Home/Kitchen.md", b"x", "png").unwrap();
        let entries: Vec<_> = fs::read_dir(d.path().join(".obsidian"))
            .unwrap()
            .flatten()
            .collect();
        assert_eq!(entries.len(), 1);
    }

    #[test]
    fn a_target_cannot_leave_the_vault_or_reach_hidden_folders() {
        let (d, v) = vault(Some("{}"));
        fs::write(d.path().join(".obsidian/secret.png"), b"s").unwrap_or(());
        assert_eq!(v.find_attachment("Home/Kitchen.md", "../x.png"), None);
        assert_eq!(
            v.find_attachment("Home/Kitchen.md", ".obsidian/app.json"),
            None
        );
        assert_eq!(v.find_attachment("Home/Kitchen.md", "/etc/passwd"), None);
    }
}
