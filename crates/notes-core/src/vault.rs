//! The vault: an index of the Markdown files under one folder, and the writes that keep them safe.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use chrono::{DateTime, Local};

use crate::NoteColor;
use crate::base::{BaseStore, MemoryBase};
use crate::frontmatter::Document;
use crate::markdown::{Checklist, Page};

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
    pub color: Option<NoteColor>,
    /// Frontmatter tags first, then `#tags` from the text, without duplicates.
    pub tags: Vec<String>,
    pub modified: SystemTime,
    pub checklist: Checklist,
    body: String,
    names: LinkNames,
    /// What search looks through beside the text as written, see `Page::parted_words`. Empty for most notes.
    parted: String,
}

/// What links can call a note, in lower case.
#[derive(Clone, Debug)]
struct LinkNames {
    /// The path below the vault, without `.md`. The file's name is its last part.
    path: String,
    heading: Option<String>,
    /// Not a line with a link to a note, which would be found in place of that note.
    first_line: Option<String>,
}

impl LinkNames {
    /// How well `want` names the note, best first. `None` when it is another note.
    fn answers(&self, want: &str) -> Option<LinkKind> {
        let file = self.path.rsplit('/').next();
        if self.path == want {
            Some(LinkKind::Path)
        } else if file == Some(want) || self.heading.as_deref() == Some(want) {
            Some(LinkKind::Name)
        } else if self.first_line.as_deref() == Some(want) {
            Some(LinkKind::FirstLine)
        } else {
            None
        }
    }
}

/// What a link calls a note, in the order that decides between two notes.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum LinkKind {
    Path,
    /// The file's name or the `# ` heading: neither goes before the other.
    Name,
    /// Only for a link that leads nowhere else.
    FirstLine,
}

/// The longest title that is written into a link. A longer first line is a paragraph.
pub(crate) const LINK_LEN: usize = 100;

impl Note {
    /// The text below the front matter.
    pub fn body(&self) -> &str {
        &self.body
    }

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

/// Which folder on which disk a path leads to: its device and inode.
pub type FolderId = (u64, u64);

pub struct Vault {
    pub(crate) root: PathBuf,
    /// The folder that was opened. A drive's empty mount point, or a folder made anew, is another one.
    id: Option<FolderId>,
    pub(crate) notes: BTreeMap<String, Note>,
    revision: u64,
    pub(crate) folders: BTreeSet<String>,
    /// Files that are not notes, hidden ones left out.
    pub(crate) others: BTreeSet<String>,
    /// Where Obsidian's settings put new pictures, as of the last scan.
    pub(crate) attachments: String,
    pub(crate) base: Box<dyn BaseStore + Send>,
    merger: Option<Merger>,
    /// Whether a first line of plain text is the title, also without a `#`.
    pub(crate) first_line_titles: bool,
    /// What a note is called that has only a picture, or only several, and no name.
    picture_titles: [String; 2],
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

/// The name of a note's file, without its folder and ending.
fn stem_of(rel: &str) -> &str {
    rel.rsplit('/')
        .next()
        .unwrap_or(rel)
        .trim_end_matches(".md")
}

pub fn folder_of(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(f, _)| f)
}

/// `folder/stem.ext`, or `folder/stem (N).ext` with the first N from 2 up for which `taken` is false.
/// `ext` includes its dot and may be empty.
pub fn unique_name(folder: &str, stem: &str, ext: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut n = 1;
    loop {
        let name = format!("{}{ext}", numbered(stem, n));
        let rel = join_rel(folder, &name);
        if !taken(&rel) {
            return rel;
        }
        n += 1;
    }
}

/// The stem of the `n`th file with one name: `Plan`, `Plan (2)`, `Plan (3)`, as COSMIC Files writes it.
pub(crate) fn numbered(stem: &str, n: usize) -> String {
    if n == 1 {
        stem.to_string()
    } else {
        format!("{stem} ({n})")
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

/// Whether the note at `rel` has the name that the app gives a new note until it has a title.
pub fn is_untitled(rel: &str) -> bool {
    is_untitled_stem(stem_of(rel))
}

/// Whether a file's name says nothing of its note: `Untitled`, or a web address with `-` for its signs.
fn is_nameless_stem(stem: &str) -> bool {
    let address = stem.starts_with("https---") || stem.starts_with("http---");
    is_untitled_stem(stem) || address && !stem.contains(' ')
}

/// `Untitled`, `Untitled (2)`, and `Untitled 2`, which notes folders hold as well.
fn is_untitled_stem(stem: &str) -> bool {
    let Some(rest) = stem.strip_prefix("Untitled") else {
        return false;
    };
    let number = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    rest.is_empty()
        || rest.strip_prefix(' ').is_some_and(|n| {
            number(n)
                || n.strip_prefix('(')
                    .and_then(|n| n.strip_suffix(')'))
                    .is_some_and(number)
        })
}

impl Vault {
    /// Opens (and makes, if missing) the folder and indexes its notes.
    pub fn open(root: &Path) -> io::Result<Vault> {
        Vault::open_with(root, Box::new(MemoryBase::default()))
    }

    pub fn open_with(root: &Path, base: Box<dyn BaseStore + Send>) -> io::Result<Vault> {
        fs::create_dir_all(root)?;
        let mut v = Vault::absent_with(root, base);
        v.id = Vault::id_of(root);
        v.rescan();
        Ok(v)
    }

    /// Opens a folder that has to be there: it is never made.
    pub fn open_existing(root: &Path) -> io::Result<Vault> {
        if !fs::metadata(root)?.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        Vault::open(root)
    }

    /// A vault with no notes, standing for a folder that is not there.
    pub fn absent(root: &Path) -> Vault {
        Vault::absent_with(root, Box::new(MemoryBase::default()))
    }

    fn absent_with(root: &Path, base: Box<dyn BaseStore + Send>) -> Vault {
        Vault {
            root: root.to_path_buf(),
            id: None,
            notes: BTreeMap::new(),
            revision: 0,
            folders: BTreeSet::new(),
            others: BTreeSet::new(),
            attachments: String::new(),
            base,
            merger: None,
            first_line_titles: false,
            picture_titles: ["Picture".into(), "Pictures".into()],
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Lets `save` merge an outside edit with the text being saved instead of keeping a conflict copy.
    pub fn set_merger(&mut self, merger: Merger) {
        self.merger = Some(merger);
    }

    /// Whether a note is listed under its first line of plain text, also without a `#`. Where a link leads is the
    /// same either way.
    pub fn set_first_line_titles(&mut self, on: bool) {
        if self.first_line_titles == on {
            return;
        }
        self.first_line_titles = on;
        self.title_again();
    }

    /// The words that stand in for the title of a note with one picture, and with several, and nothing else.
    pub fn set_picture_titles(&mut self, words: [String; 2]) {
        if self.picture_titles != words {
            self.picture_titles = words;
            self.title_again();
        }
    }

    fn title_again(&mut self) {
        let titles: Vec<_> = self
            .notes
            .values()
            .map(|n| (n.rel.clone(), self.titled(&n.rel, &Page::read(&n.body))))
            .collect();
        let notes = self.notes_mut();
        for (rel, (title, preview)) in titles {
            if let Some(n) = notes.get_mut(&rel) {
                (n.title, n.preview) = (title, preview);
            }
        }
    }

    fn build_note(&self, rel: &str, text: &str, modified: SystemTime) -> Note {
        let doc = Document::parse(text);
        let body = doc.body_lf();
        let page = Page::read(&body);
        let (title, preview) = self.titled(rel, &page);
        let mut tags = doc.tags();
        for t in page.inline_tags() {
            if !tags.contains(&t) {
                tags.push(t);
            }
        }
        Note {
            rel: rel.to_string(),
            folder: folder_of(rel).to_string(),
            preview,
            names: LinkNames {
                path: rel.trim_end_matches(".md").to_lowercase(),
                heading: page.title().map(|t| t.to_lowercase()),
                first_line: page
                    .first_line()
                    .filter(|_| !body.lines().next().unwrap_or_default().contains("[["))
                    .map(|t| t.to_lowercase()),
            },
            title,
            pinned: doc.pinned(),
            color: doc.color(),
            tags,
            modified,
            checklist: page.checklist(),
            parted: page.parted_words(),
            body,
        }
    }

    /// What the lists show of a note: its title and its preview.
    pub(crate) fn titled(&self, rel: &str, page: &Page) -> (String, String) {
        let stem = stem_of(rel);
        let own = page.listed_as(stem, self.first_line_titles);
        let named = own != stem || !is_nameless_stem(stem);
        let title = Some(own.clone())
            .filter(|_| named)
            .or_else(|| page.named_by_pictures(&self.picture_titles))
            .unwrap_or(own);
        let preview = page.preview(&title);
        (title, preview)
    }

    /// Every change to the index goes through here.
    fn notes_mut(&mut self) -> &mut BTreeMap<String, Note> {
        self.revision += 1;
        &mut self.notes
    }

    /// Another number after every change to what the index holds.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The folder at `path`, if one is there.
    pub fn id_of(path: &Path) -> Option<FolderId> {
        use std::os::unix::fs::MetadataExt;
        let meta = fs::metadata(path).ok().filter(|m| m.is_dir())?;
        Some((meta.dev(), meta.ino()))
    }

    pub fn folder_id(&self) -> Option<FolderId> {
        self.id
    }

    /// Whether the folder that was opened is still at its path.
    pub fn is_there(&self) -> bool {
        let now = Vault::id_of(&self.root);
        now.is_some() && (self.id.is_none() || self.id == now)
    }

    /// Nothing is written while the vault's folder is gone: making a folder for a note would make the vault anew.
    pub(crate) fn require_root(&self) -> io::Result<()> {
        if self.is_there() {
            Ok(())
        } else {
            Err(io::ErrorKind::NotFound.into())
        }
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
        self.notes_mut().clear();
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
            return self.notes_mut().remove(rel).is_some();
        };
        let text = String::from_utf8_lossy(&text);
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        let note = self.build_note(rel, &text, modified);
        let changed = self.notes.get(rel).is_none_or(|old| {
            old.body != note.body
                || old.pinned != note.pinned
                || old.color != note.color
                || old.tags != note.tags
        });
        let moved_time = self
            .notes
            .get(rel)
            .is_none_or(|old| old.modified != modified);
        if changed || moved_time {
            self.notes_mut().insert(rel.to_string(), note);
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
                        self.notes_mut().remove(&k);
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
                    self.notes_mut().remove(&k);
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
        // Only a file that is not there may be written without a look at what it holds.
        let (disk, foreign) = match fs::read(&path) {
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(disk) => (Some(disk), None),
                Err(e) => (None, Some(e.into_bytes())),
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => (None, None),
            Err(e) => return Err(e),
        };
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
            outcome = self.keep_copy(rel, disk.as_bytes())?;
        }
        // A version that is not UTF-8 cannot be merged: it is kept byte for byte.
        if let Some(bytes) = foreign {
            outcome = self.keep_copy(rel, &bytes)?;
        }
        write_atomic(&path, text)?;
        self.base.set(rel, text);
        self.index_file(rel);
        Ok(outcome)
    }

    /// Keeps another writer's version of `rel` as a conflict copy next to it.
    fn keep_copy(&mut self, rel: &str, bytes: &[u8]) -> io::Result<SaveOutcome> {
        // A save that is tried again meets the same version: the copy made for it serves.
        if let Some(copy) = self.copy_holding(rel, bytes) {
            return Ok(SaveOutcome::SavedWithConflictCopy(copy));
        }
        let copy = self.conflict_name(rel);
        let path = self.abs(&copy);
        let tmp = write_temp(&path, bytes)?;
        fs::rename(&tmp, &path).inspect_err(|_| {
            let _ = fs::remove_file(&tmp);
        })?;
        self.index_file(&copy);
        Ok(SaveOutcome::SavedWithConflictCopy(copy))
    }

    /// A conflict copy of `rel` that holds exactly `bytes`.
    fn copy_holding(&self, rel: &str, bytes: &[u8]) -> Option<String> {
        let (stem, ext) = split_ext(rel.rsplit('/').next().unwrap_or(rel));
        let start = format!("{stem} (conflict ");
        fs::read_dir(self.abs(rel).parent()?)
            .ok()?
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|name| name.starts_with(&start) && name.ends_with(ext))
            .find(|name| {
                fs::read(self.abs(&join_rel(folder_of(rel), name))).is_ok_and(|b| b == bytes)
            })
            .map(|name| join_rel(folder_of(rel), &name))
    }

    /// [`Vault::save`] for text whose changes started from `base`, which may have been read long ago. The note's
    /// folder is made again when it is gone and the vault is there.
    pub fn save_from(&mut self, rel: &str, base: &str, text: &str) -> io::Result<SaveOutcome> {
        self.base.set(rel, base);
        self.require_root()?;
        if let Some(dir) = self.abs(rel).parent() {
            fs::create_dir_all(dir)?;
        }
        self.save(rel, text)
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
        self.require_root()?;
        if !folder.is_empty() {
            fs::create_dir_all(self.abs(folder))?;
            self.folders.insert(folder.to_string());
        }
        let rel = self.unique_rel(folder, "Untitled");
        write_atomic(&self.abs(&rel), text)?;
        self.base.set(&rel, text);
        // A new note goes on top, also where a note of its name had another place.
        crate::order::update(&self.root, |o| o.put_on_top(&rel));
        self.index_file(&rel);
        Ok(rel)
    }

    /// A note still named `Untitled` that now has a title gets a file named after it. Returns the
    /// new path, or `None` when nothing was renamed. With `first_line`, for a note that was made just now, a first
    /// line of plain text is a title too.
    pub fn name_after_title(&mut self, rel: &str, first_line: bool) -> io::Result<Option<String>> {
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
        let page = Page::read(&note.body);
        let words = first_line.then(|| page.first_words()).flatten();
        let Some(title) = words.or_else(|| page.title()) else {
            return Ok(None);
        };
        let _lock = write_lock();
        let new = self.unique_rel(folder_of(rel), &file_stem_for(&title));
        rename_new(&self.abs(rel), &self.abs(&new))?;
        self.notes_mut().remove(rel);
        self.base.rename(rel, &new);
        crate::order::update(&self.root, |o| o.rename(rel, &new));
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
            self.notes_mut().remove(rel);
            self.base.remove(rel);
            return true;
        }
        false
    }

    /// The note or folder that was `from` is `to` now: it keeps its place in the person's order.
    pub fn keep_place(&self, from: &str, to: &str) {
        let _lock = write_lock();
        crate::order::update(&self.root, |o| o.rename(from, to));
    }

    /// Moves a note into the vault's `.trash` folder (which Obsidian also uses). Returns its name there,
    /// for `restore`.
    pub fn trash(&mut self, rel: &str) -> io::Result<String> {
        let name = crate::trash::trash_file(&self.root, rel)?;
        self.notes_mut().remove(rel);
        self.base.remove(rel);
        Ok(name)
    }

    /// Puts a trashed note back in `folder` under the file name `name`, its own, and returns its new path. A name
    /// taken meanwhile gets a number.
    pub fn restore(&mut self, trashed: &str, folder: &str, name: &str) -> io::Result<String> {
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

    /// The titles that the list shows and the paths of every note, for the `[[` popup: `(title, rel)`.
    pub fn link_candidates(&self) -> Vec<(String, String)> {
        let mut v: Vec<&Note> = self.notes.values().collect();
        v.sort_by(|a, b| b.modified.cmp(&a.modified).then(a.rel.cmp(&b.rel)));
        v.into_iter()
            .map(|n| (n.title.clone(), n.rel.clone()))
            .collect()
    }

    /// What to write between `[[` and `]]` in the note `from` to get to `rel`: the title that the list shows, or the
    /// file's name or path when the title is no name for a link or leads to another note.
    pub fn link_to(&self, rel: &str, from: &str) -> Option<String> {
        let n = self.notes.get(rel)?;
        let path = rel.trim_end_matches(".md");
        let title = n.title.as_str();
        let writable =
            !title.contains(['#', '|', '[', ']', '/']) && title.chars().count() <= LINK_LEN;
        let leads = |t: &&str| self.resolve_link(t, from).as_deref() == Some(rel);
        let names = [writable.then_some(title), Some(stem_of(rel))];
        let name = names.into_iter().flatten().find(leads);
        Some(name.unwrap_or(path).to_string())
    }

    /// The note a link names, in any case: by its path below the vault, else by file name or `# ` heading, else by a
    /// first line of plain text. Of several with the same name one in the folder of `from` wins, then the first by path.
    pub fn resolve_link(&self, target: &str, from: &str) -> Option<String> {
        self.best_link(target, from).map(|(_, rel)| rel)
    }

    /// The same without the last resort, a first line.
    pub(crate) fn resolve_name(&self, target: &str, from: &str) -> Option<String> {
        self.best_link(target, from)
            .filter(|(kind, _)| *kind != LinkKind::FirstLine)
            .map(|(_, rel)| rel)
    }

    fn best_link(&self, target: &str, from: &str) -> Option<(LinkKind, String)> {
        let want = target.trim().trim_end_matches(".md").to_lowercase();
        if want.is_empty() {
            return None;
        }
        let from_folder = folder_of(from);
        let mut best: Option<((LinkKind, bool), &Note)> = None;
        for n in self.notes.values() {
            let Some(kind) = n.names.answers(&want) else {
                continue;
            };
            // A path is one note's, wherever the link is.
            let rank = (kind, kind != LinkKind::Path && n.folder != from_folder);
            if best.is_none_or(|(b, _)| rank < b) {
                best = Some((rank, n));
            }
        }
        best.map(|((kind, _), n)| (kind, n.rel.clone()))
    }

    /// The name that a person changes when they rename the note: its first line of plain text where that is what the
    /// list shows, else the file's name.
    pub fn name_to_edit(&self, rel: &str) -> Option<String> {
        let n = self.notes.get(rel)?;
        let first = self.first_line_titles && Page::read(&n.body).first_line().is_some();
        Some(if first { &n.title } else { stem_of(rel) }.to_string())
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
            let parted = n.parted.to_lowercase();
            let has = |w: &String| title.contains(w) || body.contains(w) || parted.contains(w);
            if !words.iter().all(has) {
                continue;
            }
            let in_title = words.iter().all(|w| title.contains(w));
            found.push((
                in_title,
                n,
                snippet(&n.body, &n.title, &words[0], body.find(&words[0])),
            ));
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

const SNIPPET: usize = 80;

/// About 80 characters of the text from the first `word` on, without Markdown's signs and without the title, on one
/// line. A word that is only in the title, or only in a sign such as a link's address, leaves the usual preview.
///
/// `near` is about where in the text the word stands. What lies well behind it is only read when it is needed.
fn snippet(body: &str, title: &str, word: &str, near: Option<usize>) -> String {
    // No line before an empty one is read differently for what comes after it.
    let end = near
        .map(|n| n + 4 * SNIPPET)
        .filter(|n| body.is_char_boundary(*n))
        .and_then(|n| Some(n + body[n..].find("\n\n")?));
    let short = end.and_then(|e| words_from(&Page::read(&body[..e]), title, word));
    // With the sign for what was left out before it, a text could look full that is not.
    let full = |s: &String| s.trim_start_matches('…').len() > SNIPPET;
    if let Some(short) = short.filter(full) {
        return short;
    }
    let page = Page::read(body);
    words_from(&page, title, word).unwrap_or_else(|| page.preview(title))
}

/// The text of a page from the first `word` on, cut to `SNIPPET`. `None` when the word is not in it.
fn words_from(page: &Page, title: &str, word: &str) -> Option<String> {
    let mut out = String::new();
    let mut cut = false;
    let mut title_seen = false;
    for mut text in page.plain_lines() {
        if !title_seen && text == title {
            title_seen = true;
            continue;
        }
        if out.is_empty() {
            let Some(at) = start_of(&text, word) else {
                cut |= !text.is_empty();
                continue;
            };
            cut |= at > 0;
            text.drain(..at);
        }
        for part in text.split_whitespace() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(part);
        }
        if out.len() >= SNIPPET {
            break;
        }
    }
    if out.is_empty() {
        return None;
    }
    if out.len() > SNIPPET {
        let mut end = SNIPPET;
        while !out.is_char_boundary(end) {
            end -= 1;
        }
        out.truncate(end);
        out.push('…');
    }
    if cut {
        out.insert(0, '…');
    }
    Some(out)
}

/// Where the word of `text` begins in which `word` (in small letters) first stands.
fn start_of(text: &str, word: &str) -> Option<usize> {
    let lower = text.to_lowercase();
    let at = lower.find(word)?;
    // `to_lowercase` can change byte lengths; the whole line is shown when offsets no longer line up.
    if lower.len() != text.len() || !text.is_char_boundary(at) {
        return Some(0);
    }
    Some(
        text[..at]
            .char_indices()
            .rfind(|(_, c)| !c.is_alphanumeric())
            .map_or(0, |(i, c)| i + c.len_utf8()),
    )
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
    fn a_file_that_cannot_be_read_is_not_written_over() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("Plan.md");
        fs::write(&p, "mine\n").unwrap();
        let mut v = Vault::open(d.path()).unwrap();
        fs::write(&p, "from another program\n").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o000)).unwrap();
        let saved = v.save_from("Plan.md", "mine\n", "mine, more\n");
        fs::set_permissions(&p, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(saved.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(fs::read_to_string(&p).unwrap(), "from another program\n");
    }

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
    fn create_picks_unique_untitled_names() {
        let (d, mut v) = sample();
        assert_eq!(v.create("", "").unwrap(), "Untitled.md");
        assert_eq!(v.create("", "").unwrap(), "Untitled (2).md");
        assert_eq!(
            v.create("New folder/Sub", "x").unwrap(),
            "New folder/Sub/Untitled.md"
        );
        assert!(d.path().join("New folder/Sub/Untitled.md").exists());
    }

    #[test]
    fn rename_target_that_exists_gets_a_number() {
        let (_d, mut v) = sample();
        let rel = v.create("", "# Kitchen renovation\n").unwrap();
        assert_eq!(
            v.name_after_title(&rel, false).unwrap().as_deref(),
            Some("Kitchen renovation.md")
        );
        let rel = v.create("", "# Kitchen renovation\n").unwrap();
        assert_eq!(
            v.name_after_title(&rel, false).unwrap().as_deref(),
            Some("Kitchen renovation (2).md")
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
