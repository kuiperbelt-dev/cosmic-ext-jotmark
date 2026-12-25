//! A note written without opening the vault: Quick Note's one write.

use std::fs;
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local};

use crate::markdown;
use crate::vault::{file_stem_for, rename_new, unique_name, write_lock, write_temp};

/// The folder Quick Note saves into until the user renames or moves it.
pub const FOLDER: &str = "Quick Notes";

/// The longest file name taken from a note's first line.
const NAME_CHARS: usize = 50;

/// Saves `text` as a new note in `folder`, named after its first line, and returns its path below the vault.
/// Text that is only whitespace writes nothing and returns `None`. No file that is there is ever replaced, also
/// not one another program made a moment ago, so this is safe while the vault is open elsewhere.
pub fn save(
    root: &Path,
    folder: &str,
    text: &str,
    now: DateTime<Local>,
) -> io::Result<Option<String>> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    let mut body = text.to_string();
    if !body.ends_with('\n') {
        body.push('\n');
    }
    let stem = stem_for(&body, now);
    fs::create_dir_all(root.join(folder))?;
    let _lock = write_lock();
    // Each window is a process of its own, and several can close at once.
    let own = format!("quick-note-{}", std::process::id());
    let tmp = write_temp(&root.join(folder).join(own), body.as_bytes())?;
    loop {
        let rel = unique_name(folder, &stem, ".md", |r| {
            root.join(r).symlink_metadata().is_ok()
        });
        match rename_new(&tmp, &root.join(&rel)) {
            Ok(()) => return Ok(Some(rel)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                return Err(e);
            }
        }
    }
}

fn stem_for(body: &str, now: DateTime<Local>) -> String {
    let first = markdown::title(body).unwrap_or_else(|| markdown::preview(body, ""));
    let short: String = first.chars().take(NAME_CHARS).collect();
    if short.trim().is_empty() {
        return format!("Quick note {}", now.format("%Y-%m-%d %H.%M"));
    }
    file_stem_for(&short)
}

/// The text of an open Quick Note, kept outside the notes folder until it is saved. The file is locked while its
/// window runs, so [`recover`] can tell a draft that was left behind from one that is being written.
pub struct Draft {
    file: fs::File,
    path: PathBuf,
    root: String,
}

fn root_line(root: &Path) -> String {
    // Links are not followed: a folder on a drive that is away has the same name when it is back.
    let full = std::path::absolute(root).unwrap_or_else(|_| root.to_path_buf());
    full.to_string_lossy().replace('\n', " ")
}

impl Draft {
    /// An empty draft in `dir` of a note meant for the notes folder `root`.
    pub fn new(dir: &Path, root: &Path) -> io::Result<Draft> {
        use std::os::unix::fs::OpenOptionsExt;
        fs::create_dir_all(dir)?;
        let made = chrono::Utc::now().timestamp_micros();
        let path = dir.join(format!("{made}-{}.draft", std::process::id()));
        let file = fs::File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)?;
        file.try_lock()?;
        Ok(Draft {
            file,
            path,
            root: root_line(root),
        })
    }

    pub fn write(&mut self, text: &str) -> io::Result<()> {
        let all = format!("{}\n{text}", self.root);
        self.file.rewind()?;
        self.file.write_all(all.as_bytes())?;
        self.file.set_len(all.len() as u64)?;
        self.file.sync_data()
    }

    /// The note was saved: the draft goes.
    pub fn discard(self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn is_for_another(draft: &str, root: &Path) -> bool {
    let (meant_for, text) = draft.split_once('\n').unwrap_or((draft, ""));
    !text.trim().is_empty() && meant_for != root_line(root)
}

/// Saves the drafts in `dir` that a window meant for `root` left behind, and returns how many became notes. Drafts of
/// open windows and of other notes folders stay, and so does one that cannot be saved.
pub fn recover(dir: &Path, root: &Path, folder: &str, now: DateTime<Local>) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut saved = 0;
    for path in entries.flatten().map(|e| e.path()) {
        if path.extension().is_none_or(|e| e != "draft") {
            continue;
        }
        // A draft for another folder is left without taking its lock, which would hide it from the
        // window that is looking for it.
        if fs::read(&path).is_ok_and(|all| is_for_another(&String::from_utf8_lossy(&all), root)) {
            continue;
        }
        let Ok(mut file) = fs::File::options().read(true).write(true).open(&path) else {
            continue;
        };
        let mut all = Vec::new();
        if file.try_lock().is_err() || file.read_to_end(&mut all).is_err() {
            continue;
        }
        let all = String::from_utf8_lossy(&all);
        if is_for_another(&all, root) {
            continue;
        }
        let text = all.split_once('\n').map_or("", |(_, t)| t);
        if let Ok(note) = save(root, folder, text, now) {
            saved += usize::from(note.is_some());
            let _ = fs::remove_file(&path);
        }
    }
    saved
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn a_draft_left_behind_becomes_a_note_once_and_an_open_one_is_left_alone() {
        let d = tempfile::tempdir().unwrap();
        let (dir, root) = (d.path().join("drafts"), d.path().join("vault"));
        fs::create_dir(&root).unwrap();
        let mut left = Draft::new(&dir, &root).unwrap();
        left.write("Call the framer about the big one").unwrap();
        left.write("Call the framer").unwrap();
        assert_eq!(recover(&dir, &root, FOLDER, now()), 0, "its window is open");
        drop(left);
        assert_eq!(recover(&dir, &root, FOLDER, now()), 1);
        assert_eq!(recover(&dir, &root, FOLDER, now()), 0);
        assert_eq!(
            fs::read_to_string(root.join("Quick Notes/Call the framer.md")).unwrap(),
            "Call the framer\n"
        );
    }

    #[test]
    fn a_draft_waits_for_the_folder_it_was_meant_for() {
        let d = tempfile::tempdir().unwrap();
        let (dir, root) = (d.path().join("drafts"), d.path().join("drive"));
        let mut left = Draft::new(&dir, &root).unwrap();
        left.write("Later").unwrap();
        drop(left);
        let other = d.path().join("vault");
        assert_eq!(recover(&dir, &other, FOLDER, now()), 0);
        fs::write(&root, "").unwrap();
        assert_eq!(
            recover(&dir, &root, FOLDER, now()),
            0,
            "it cannot be saved yet"
        );
        fs::remove_file(&root).unwrap();
        assert_eq!(recover(&dir, &root, FOLDER, now()), 1);
        assert!(!other.exists());
    }

    fn now() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 3, 4, 17, 5, 0).unwrap()
    }

    #[test]
    fn an_empty_note_leaves_no_file_and_no_folder() {
        let d = tempfile::tempdir().unwrap();
        for text in ["", "  \n\n\t"] {
            assert_eq!(save(d.path(), FOLDER, text, now()).unwrap(), None);
        }
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 0);
    }

    #[test]
    fn the_first_line_names_the_file() {
        let d = tempfile::tempdir().unwrap();
        let rel = save(d.path(), FOLDER, "- [ ] buy **oat** milk\nand bread", now())
            .unwrap()
            .unwrap();
        assert_eq!(rel, "Quick Notes/buy oat milk.md");
        assert_eq!(
            fs::read_to_string(d.path().join(&rel)).unwrap(),
            "- [ ] buy **oat** milk\nand bread\n"
        );
    }

    #[test]
    fn a_name_that_is_taken_is_numbered_and_the_old_note_stays() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), FOLDER, "Call the vet\n", now()).unwrap();
        let second = save(d.path(), FOLDER, "Call the vet\nTuesday\n", now())
            .unwrap()
            .unwrap();
        assert_eq!(second, "Quick Notes/Call the vet 2.md");
        assert_eq!(
            fs::read_to_string(d.path().join("Quick Notes/Call the vet.md")).unwrap(),
            "Call the vet\n"
        );
        // Nothing hidden is left behind.
        assert_eq!(fs::read_dir(d.path().join(FOLDER)).unwrap().count(), 2);
    }

    #[test]
    fn a_first_line_with_no_words_gives_a_dated_name() {
        let d = tempfile::tempdir().unwrap();
        let rel = save(d.path(), FOLDER, "```\nls -l\n```\n", now())
            .unwrap()
            .unwrap();
        assert_eq!(rel, "Quick Notes/Quick note 2026-03-04 17.05.md");
    }

    #[test]
    fn a_quick_note_goes_into_the_folder_asked_for() {
        let d = tempfile::tempdir().unwrap();
        let rel = save(d.path(), "Inbox/Jot", "buy oat milk\n", now())
            .unwrap()
            .unwrap();
        assert_eq!(rel, "Inbox/Jot/buy oat milk.md");
        assert!(d.path().join("Inbox/Jot/buy oat milk.md").is_file());
    }
}
