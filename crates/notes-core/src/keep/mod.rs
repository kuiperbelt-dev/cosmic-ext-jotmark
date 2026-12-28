//! Import of a Google Keep export from Google Takeout.
//!
//! [`read`] looks through the export without writing anything; [`preview`] says what an import would do; [`import`]
//! writes it. Every imported note carries a `keep:` line in its frontmatter, so importing the same notes again, from
//! the same export or a newer one, adds only the new ones. A note that is there is never written over.

mod find;
mod format;
mod note;
mod source;

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io;
use std::path::Path;

pub use find::{Found, Seen, find, in_parts};

use crate::frontmatter::Document;
use crate::vault::{Vault, join_rel, rename_new, unique_name, write_lock, write_temp};
use note::KeepNote;
use source::Source;

/// Where imported notes go, and where the archived ones go.
pub const FOLDER: &str = "Keep";
pub const ARCHIVE_FOLDER: &str = "Keep archive";

/// What of an export is imported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Archived notes come too.
    pub archived: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { archived: true }
    }
}

/// How much of an export is read.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Files in the export.
    pub entries: usize,
    /// Bytes of one note's JSON file.
    pub note: u64,
    /// Bytes of the JSON files of all notes together. They are held in memory between the preview and the import.
    pub notes: u64,
    /// Bytes of one picture or recording.
    pub attachment: u64,
    /// Bytes of all pictures and recordings together.
    pub total: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            entries: 100_000,
            note: 4 << 20,
            notes: 128 << 20,
            attachment: 100 << 20,
            total: 4 << 30,
        }
    }
}

/// Why a file of the export was left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// A path that leaves the export, or a link.
    Unsafe,
    TooLarge,
    /// Damaged, encrypted or refused by the system.
    Unreadable,
    /// In the Keep folder, but not a note.
    NotANote,
    /// Named by a note and not in the export.
    Missing,
    /// The note could not be written.
    NotWritten,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    /// The name inside the export, shortened.
    pub name: String,
    pub why: Why,
}

impl Skipped {
    fn new(name: &str, why: Why) -> Skipped {
        let clean: String = name
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(120)
            .collect();
        Skipped { name: clean, why }
    }
}

/// An export that has been looked through.
pub struct Export {
    source: Source,
    notes: Vec<KeepNote>,
    skipped: Vec<Skipped>,
    limits: Limits,
}

/// What an import would do, or did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Notes to add, or added.
    pub notes: usize,
    pub pinned: usize,
    pub archived: usize,
    /// Archived notes that would be new and are left out by [`Options::archived`].
    pub archived_left: usize,
    /// Pictures and recordings of those notes.
    pub files: usize,
    /// Notes left out because an earlier import brought them.
    pub present: usize,
    /// Notes in Keep's trash, which are not imported.
    pub trashed: usize,
    /// Notes among those added whose color is not carried over.
    pub colored: usize,
    /// Notes among those added that were shared; the sharing is not carried over.
    pub shared: usize,
    pub skipped: Vec<Skipped>,
}

/// Looks through a Takeout `.zip` or an unpacked folder.
pub fn read(path: &Path, limits: Limits) -> io::Result<Export> {
    let mut skipped = Vec::new();
    let mut source = Source::open(path, &limits, &mut skipped)?;
    let mut notes = Vec::new();
    let (mut kept, mut looked) = (0u64, 0u64);
    for name in source.names() {
        if !name.ends_with(".json") {
            continue;
        }
        let dir = name.rsplit_once('/').map_or("", |(d, _)| d);
        let in_keep = dir.rsplit('/').next() == Some("Keep");
        // Other JSON files are only looked at, so they count against the larger limit.
        let max = limits.note.min(limits.total.saturating_sub(looked));
        let read = source.read(&name, max);
        looked += read.as_ref().map_or(max, |b| b.len() as u64);
        match read {
            Ok(bytes) => match KeepNote::parse(&bytes, dir) {
                Some(_) if kept + bytes.len() as u64 > limits.notes => {
                    skipped.push(Skipped::new(&name, Why::TooLarge));
                }
                Some(n) => {
                    kept += bytes.len() as u64;
                    notes.push(n);
                }
                // Other products of the same export have their own JSON files.
                None if in_keep => skipped.push(Skipped::new(&name, Why::NotANote)),
                None => {}
            },
            Err(why) if in_keep || dir.is_empty() => skipped.push(Skipped::new(&name, why)),
            Err(_) => {}
        }
    }
    Ok(Export {
        source,
        notes,
        skipped,
        limits,
    })
}

impl Export {
    /// Whether the export holds no Keep note at all.
    pub fn is_empty(&self) -> bool {
        self.notes.is_empty()
    }

    /// The notes to add, with the identity each is filed under.
    fn pending(
        &self,
        root: &Path,
        options: Options,
        summary: &mut Summary,
    ) -> Vec<(usize, String)> {
        let present = imported_identities(root);
        let mut in_folder: HashMap<(&str, String), usize> = HashMap::new();
        let mut newest: HashMap<String, usize> = HashMap::new();
        for (i, n) in self.notes.iter().enumerate() {
            let id = n.identity();
            *in_folder.entry((&n.dir, id.clone())).or_default() += 1;
            let at = newest.entry(id).or_insert(i);
            if n.edited > self.notes[*at].edited {
                *at = i;
            }
        }
        let shared: BTreeSet<String> = in_folder
            .into_iter()
            .filter(|(_, count)| *count > 1)
            .map(|((_, id), _)| id)
            .collect();
        let mut seen = BTreeSet::new();
        let mut left = BTreeSet::new();
        let mut out = Vec::new();
        summary.skipped = self.skipped.clone();
        for (i, n) in self.notes.iter().enumerate() {
            let mut id = n.identity();
            // A folder can hold several exports. The same note in two of them is taken once, as last edited.
            if !shared.contains(&id) && newest[&id] != i {
                continue;
            }
            if n.trashed {
                summary.trashed += 1;
                continue;
            }
            // Notes of one export created at the same moment are told apart by what they hold.
            if shared.contains(&id) {
                id = format!("{id}-{}", n.content_hash());
            }
            if present.contains(&id) || seen.contains(&id) {
                summary.present += 1;
                continue;
            }
            // A note that is left out does not stand for a twin of it that is not archived.
            if n.archived && !options.archived {
                match left.insert(id) {
                    true => summary.archived_left += 1,
                    false => summary.present += 1,
                }
                continue;
            }
            seen.insert(id.clone());
            out.push((i, id));
        }
        out
    }

    fn count(summary: &mut Summary, n: &KeepNote) {
        summary.notes += 1;
        summary.pinned += usize::from(n.pinned);
        summary.archived += usize::from(n.archived);
        summary.colored += usize::from(n.colored);
        summary.shared += usize::from(n.shared);
    }
}

/// What [`import`] would do to the notes folder at `root`.
pub fn preview(root: &Path, export: &Export, options: Options) -> Summary {
    let mut s = Summary::default();
    for (i, _) in export.pending(root, options, &mut s) {
        let n = &export.notes[i];
        Export::count(&mut s, n);
        for a in &n.attachments {
            match attachment_name(&export.source, &n.dir, a) {
                Ok(_) => s.files += 1,
                Err(why) => s.skipped.push(Skipped::new(a, why)),
            }
        }
    }
    s
}

/// Adds the export's new notes to the vault. A note or picture that fails is listed and the rest go on. A note whose
/// picture the notes folder refuses is not added either, so a later import brings both.
pub fn import(vault: &mut Vault, export: &mut Export, options: Options) -> Summary {
    let mut s = Summary::default();
    let pending = export.pending(vault.root(), options, &mut s);
    let limits = export.limits;
    let mut total = 0u64;
    for (i, id) in pending {
        let n = &export.notes[i];
        let folder = if n.archived { ARCHIVE_FOLDER } else { FOLDER };
        let stem = n.file_stem();
        let rel = join_rel(folder, &format!("{stem}.md"));
        let mut embeds = Vec::new();
        let mut added = Vec::new();
        let mut refused = false;
        for a in &n.attachments {
            let max = limits.attachment.min(limits.total.saturating_sub(total));
            let read = attachment_name(&export.source, &n.dir, a)
                .and_then(|name| export.source.read(&name, max));
            let saved = read.and_then(|bytes| {
                total += bytes.len() as u64;
                let (stem, ext) = a.rsplit_once('.').unwrap_or((a, "bin"));
                vault
                    .add_attachment_named(&rel, stem, &bytes, ext)
                    .map_err(|_| Why::NotWritten)
            });
            match saved {
                Ok(at) => {
                    embeds.push(embed(&at.name, &at.rel));
                    added.push(at.rel);
                }
                Err(Why::NotWritten) => {
                    refused = true;
                    break;
                }
                Err(why) => s.skipped.push(Skipped::new(a, why)),
            }
        }
        let n = &export.notes[i];
        if !refused && write_note(vault, folder, &stem, &n.markdown(&id, &embeds), n.edited).is_ok()
        {
            Export::count(&mut s, n);
            s.files += added.len();
            continue;
        }
        for rel in added {
            let _ = fs::remove_file(vault.abs(&rel));
        }
        s.skipped.push(Skipped::new(&stem, Why::NotWritten));
    }
    s
}

fn embed(name: &str, rel: &str) -> String {
    let ext = name.rsplit('.').next().unwrap_or_default();
    if ["png", "jpg", "jpeg", "gif", "webp", "bmp"].contains(&ext) {
        format!("![[{name}]]")
    } else {
        format!("Attached file: `{rel}`")
    }
}

/// The export's name for an attachment of a note in `dir`. Only a plain file name next to the note is accepted.
/// Takeout sometimes names a `.jpeg` file `.jpg`, or the other way around.
fn attachment_name(source: &Source, dir: &str, file: &str) -> Result<String, Why> {
    if file.contains(['/', '\\', '\0']) || file.starts_with('.') {
        return Err(Why::Unsafe);
    }
    let at = |f: &str| join_rel(dir, f);
    let other = file
        .strip_suffix(".jpg")
        .map(|s| format!("{s}.jpeg"))
        .or_else(|| file.strip_suffix(".jpeg").map(|s| format!("{s}.jpg")));
    [Some(file.to_string()), other]
        .into_iter()
        .flatten()
        .map(|f| at(&f))
        .find(|n| source.has(n))
        .ok_or(Why::Missing)
}

fn write_note(
    vault: &mut Vault,
    folder: &str,
    stem: &str,
    text: &str,
    edited: i64,
) -> io::Result<()> {
    vault.require_root()?;
    fs::create_dir_all(vault.abs(folder))?;
    let _lock = write_lock();
    let tmp = write_temp(
        &vault.abs(&join_rel(folder, "keep-import")),
        text.as_bytes(),
    )?;
    // The list groups notes by the time they were last edited.
    if let Some(t) = note::time(edited) {
        let _ = fs::File::options()
            .write(true)
            .open(&tmp)
            .and_then(|f| f.set_modified(t.into()));
    }
    let rel = unique_name(folder, stem, ".md", |r| {
        vault.abs(r).symlink_metadata().is_ok()
    });
    let moved = rename_new(&tmp, &vault.abs(&rel));
    if moved.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    moved
}

/// The `keep:` lines of every note in the vault, Recently deleted included: a note the user deleted does not come
/// back with the next import.
fn imported_identities(root: &Path) -> BTreeSet<String> {
    fn walk(dir: &Path, out: &mut BTreeSet<String>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() && (!name.starts_with('.') || name == ".trash") {
                walk(&e.path(), out);
            } else if t.is_file() && name.ends_with(".md") {
                let Ok(text) = fs::read_to_string(e.path()) else {
                    continue;
                };
                let doc = Document::parse(&text);
                for line in doc.front_lines() {
                    if let Some(id) = line.strip_prefix("keep:") {
                        out.insert(id.trim().to_string());
                    }
                }
            }
        }
    }
    let mut out = BTreeSet::new();
    walk(root, &mut out);
    out
}

#[cfg(test)]
mod tests;
