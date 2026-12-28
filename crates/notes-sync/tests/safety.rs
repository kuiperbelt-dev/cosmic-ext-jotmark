//! What keeps a sync from deleting notes it should not: the folder's identity, unreadable folders
//! on either side, the deletion guard, and failures that belong to one file.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use notes_sync::engine::{Deletions, Error};
use notes_sync::provider::{self, Cond, Listing, Provider};
use notes_sync::{Engine, MemoryRemote, Store};

struct Dir {
    dir: tempfile::TempDir,
}

impl Dir {
    fn new() -> Dir {
        Dir {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    /// A vault folder below the temp folder, made empty.
    fn vault(&self, name: &str) -> PathBuf {
        let v = self.dir.path().join(name);
        fs::create_dir_all(&v).unwrap();
        v
    }

    fn db(&self, name: &str) -> PathBuf {
        self.dir.path().join(format!("{name}.db"))
    }

    fn engine(&self, vault: &Path, db: &str, remote: &MemoryRemote) -> Engine<MemoryRemote> {
        Engine::new(vault, Store::open(&self.db(db)).unwrap(), remote.clone())
    }
}

fn write(vault: &Path, rel: &str, text: &str) {
    let p = vault.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

fn read(vault: &Path, rel: &str) -> Option<String> {
    fs::read_to_string(vault.join(rel)).ok()
}

fn set_mode(p: &Path, mode: u32) {
    fs::set_permissions(p, fs::Permissions::from_mode(mode)).unwrap();
}

/// Ten notes named `Note 0.md` to `Note 9.md`, synced from a fresh device.
fn ten_notes(d: &Dir, remote: &MemoryRemote) -> (PathBuf, Engine<MemoryRemote>) {
    let v = d.vault("a");
    for i in 0..10 {
        write(&v, &format!("Note {i}.md"), &format!("note {i}\n"));
    }
    let mut e = d.engine(&v, "a", remote);
    assert_eq!(e.sync().unwrap().uploaded.len(), 10);
    (v, e)
}

// C1: a database made with one folder, reused with another.

#[test]
fn a_database_from_another_folder_never_deletes_on_the_server() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let a = d.vault("a");
    write(&a, "One.md", "one\n");
    write(&a, "Two.md", "two\n");
    d.engine(&a, "shared", &remote).sync().unwrap();

    // An empty folder in its place: nothing happens, and the run says why.
    let b = d.vault("b");
    let mut e = d.engine(&b, "shared", &remote);
    assert!(matches!(e.sync(), Err(Error::VaultEmpty)));
    assert_eq!(remote.paths(), vec!["One.md", "Two.md"]);

    // A folder with notes of its own: the run only merges.
    let c = d.vault("c");
    write(&c, "Three.md", "three\n");
    let r = d.engine(&c, "shared", &remote).sync().unwrap();
    assert!(r.deleted_remote.is_empty(), "{r:?}");
    assert!(r.trashed.is_empty(), "{r:?}");
    assert_eq!(remote.paths(), vec!["One.md", "Three.md", "Two.md"]);
    assert_eq!(read(&c, "One.md").as_deref(), Some("one\n"));
}

// C2: a vault folder that is gone or cannot be read.

#[test]
fn a_missing_vault_folder_stops_the_run() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let a = d.vault("a");
    write(&a, "One.md", "one\n");
    let mut e = d.engine(&a, "a", &remote);
    e.sync().unwrap();
    fs::rename(&a, d.dir.path().join("elsewhere")).unwrap();
    assert!(matches!(e.sync(), Err(Error::VaultMissing)));
    assert_eq!(remote.read("One.md").as_deref(), Some("one\n"));
    assert!(!a.exists(), "the run must not make the folder again");
}

#[test]
fn an_unreadable_folder_or_file_is_not_deleted_on_the_server() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let a = d.vault("a");
    write(&a, "Work/Plan.md", "plan\n");
    write(&a, "Top.md", "top\n");
    write(&a, "Other.md", "other\n");
    let mut e = d.engine(&a, "a", &remote);
    e.sync().unwrap();
    set_mode(&a.join("Work"), 0o000);
    set_mode(&a.join("Top.md"), 0o000);
    write(&a, "Other.md", "other, edited\n");
    let r = e.sync();
    set_mode(&a.join("Work"), 0o755);
    set_mode(&a.join("Top.md"), 0o644);
    let r = r.unwrap();
    assert!(r.deleted_remote.is_empty(), "{r:?}");
    let mut failed: Vec<&str> = r.failed.iter().map(|(p, _)| p.as_str()).collect();
    failed.sort();
    assert_eq!(failed, vec!["Top.md", "Work"]);
    // The rest of the vault still syncs.
    assert_eq!(r.uploaded, vec!["Other.md"]);
    assert_eq!(remote.read("Work/Plan.md").as_deref(), Some("plan\n"));
    assert_eq!(remote.read("Top.md").as_deref(), Some("top\n"));
    // Readable again: nothing is left to do.
    assert!(e.sync().unwrap().is_empty());
}

// The server's side of C2/C3: a folder the listing could not read.

#[test]
fn a_folder_the_server_could_not_list_is_not_trashed_here() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let a = d.vault("a");
    write(&a, "Work/Plan.md", "plan\n");
    write(&a, "Top.md", "top\n");
    let mut e = d.engine(&a, "a", &remote);
    e.sync().unwrap();
    remote.set_unreadable("Work", true);
    let r = e.sync().unwrap();
    assert!(r.trashed.is_empty(), "{r:?}");
    assert_eq!(
        r.failed,
        vec![("Work".to_string(), "could not be read".to_string())]
    );
    assert_eq!(read(&a, "Work/Plan.md").as_deref(), Some("plan\n"));
    remote.set_unreadable("Work", false);
    assert!(e.sync().unwrap().is_empty());
}

// The deletion guard.

#[test]
fn many_deletions_here_wait_for_a_yes() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let (v, mut e) = ten_notes(&d, &remote);
    for i in 0..6 {
        fs::remove_file(v.join(format!("Note {i}.md"))).unwrap();
    }
    write(&v, "New.md", "new\n");
    let asked = match e.sync() {
        Err(Error::Deletions(asked)) => asked,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        asked,
        Deletions {
            remote: (0..6).map(|i| format!("Note {i}.md")).collect(),
            local: vec![],
        }
    );
    // Nothing happened, not even the upload.
    assert_eq!(remote.paths().len(), 10);
    assert!(!remote.paths().contains(&"New.md".to_string()));
    // Asked again, the same; a yes lets exactly these through.
    assert!(matches!(e.sync(), Err(Error::Deletions(_))));
    e.allow_deletions(asked);
    let r = e.sync().unwrap();
    assert_eq!(r.deleted_remote.len(), 6);
    assert_eq!(remote.paths().len(), 5);

    // Past 25 a run asks, however small a share of the folder that is.
    let remote = MemoryRemote::new();
    let v = d.vault("large");
    for i in 0..200 {
        write(&v, &format!("Note {i}.md"), &format!("note {i}\n"));
    }
    let mut e = d.engine(&v, "large", &remote);
    e.sync().unwrap();
    for i in 0..26 {
        fs::remove_file(v.join(format!("Note {i}.md"))).unwrap();
    }
    assert!(matches!(e.sync(), Err(Error::Deletions(a)) if a.remote.len() == 26));
}

#[test]
fn many_deletions_there_wait_for_a_yes_and_can_be_kept() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let (v, mut e) = ten_notes(&d, &remote);
    for i in 0..6 {
        remote.remove(&format!("Note {i}.md"));
    }
    let asked = match e.sync() {
        Err(Error::Deletions(asked)) => asked,
        other => panic!("{other:?}"),
    };
    assert_eq!(asked.local.len(), 6);
    assert!(asked.remote.is_empty());
    assert_eq!(read(&v, "Note 0.md").as_deref(), Some("note 0\n"));
    // Keep them: they go back up.
    e.keep_files(&asked).unwrap();
    let r = e.sync().unwrap();
    assert_eq!(r.uploaded.len(), 6, "{r:?}");
    assert_eq!(remote.paths().len(), 10);
    assert!(fs::read_dir(v.join(".trash")).is_err());
}

#[test]
fn a_yes_covers_only_the_deletions_it_was_given() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let (v, mut e) = ten_notes(&d, &remote);
    for i in 0..6 {
        fs::remove_file(v.join(format!("Note {i}.md"))).unwrap();
    }
    let Err(Error::Deletions(asked)) = e.sync() else {
        panic!("no question")
    };
    fs::remove_file(v.join("Note 6.md")).unwrap();
    e.allow_deletions(asked);
    match e.sync() {
        Err(Error::Deletions(again)) => assert_eq!(again.remote.len(), 7),
        other => panic!("{other:?}"),
    }
    assert_eq!(remote.paths().len(), 10);
}

#[test]
fn an_empty_listing_where_files_were_asks_first() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let a = d.vault("a");
    write(&a, "One.md", "one\n");
    write(&a, "Two.md", "two\n");
    let mut e = d.engine(&a, "a", &remote);
    e.sync().unwrap();
    remote.remove("One.md");
    remote.remove("Two.md");
    match e.sync() {
        Err(Error::Deletions(asked)) => assert_eq!(asked.local, vec!["One.md", "Two.md"]),
        other => panic!("{other:?}"),
    }
    assert_eq!(read(&a, "One.md").as_deref(), Some("one\n"));
}

/// Deletes `old` in `v` and writes `new` with `text`, as the app does when it names a note.
fn name(v: &Path, old: &str, new: &str, text: &str) {
    fs::remove_file(v.join(old)).unwrap();
    write(v, new, text);
}

fn untitled(i: usize) -> String {
    match i {
        1 => "Untitled.md".to_string(),
        i => format!("Untitled {i}.md"),
    }
}

/// 40 notes with names and `n` that have none, in the folder `folder`, on the server and on two computers.
fn with_untitled(
    d: &Dir,
    remote: &MemoryRemote,
    n: usize,
    folder: &str,
) -> [(PathBuf, Engine<MemoryRemote>); 2] {
    let (a, b) = (d.vault("a"), d.vault("b"));
    for i in 0..40 {
        write(&a, &format!("Note {i}.md"), &format!("note {i}\n"));
    }
    for i in 1..=n {
        write(&a, &format!("{folder}{}", untitled(i)), &list(i));
    }
    let mut ea = d.engine(&a, "a", remote);
    let mut eb = d.engine(&b, "b", remote);
    ea.sync().unwrap();
    eb.sync().unwrap();
    [(a, ea), (b, eb)]
}

fn list(i: usize) -> String {
    format!("- list number {i}.\n- real words\n")
}

/// How many deletions on the server, and here, the run asks about.
fn asked(e: &mut Engine<MemoryRemote>) -> (usize, usize) {
    match e.sync() {
        Err(Error::Deletions(d)) => (d.remote.len(), d.local.len()),
        r => panic!("{r:?}"),
    }
}

#[test]
fn untitled_notes_that_are_gone_ask_whatever_else_is_new() {
    // As many other notes came into the folder.
    let (d, remote) = (Dir::new(), MemoryRemote::new());
    let [(a, mut ea), _] = with_untitled(&d, &remote, 30, "");
    for i in 1..=30 {
        name(&a, &untitled(i), &format!("Import {i}.md"), "unrelated\n");
    }
    assert_eq!(asked(&mut ea), (30, 0));
    assert_eq!(remote.paths().len(), 70);

    // The same on the server.
    let (d, remote) = (Dir::new(), MemoryRemote::new());
    let [_, (b, mut eb)] = with_untitled(&d, &remote, 30, "");
    for i in 1..=30 {
        remote.remove(&untitled(i));
        remote.write(&format!("Import {i}.md"), b"unrelated\n");
    }
    assert_eq!(asked(&mut eb), (0, 30));
    assert_eq!(read(&b, "Untitled 30.md"), Some(list(30)));

    // Another folder in the place of one.
    let (d, remote) = (Dir::new(), MemoryRemote::new());
    let [(a, mut ea), _] = with_untitled(&d, &remote, 20, "In/");
    fs::remove_dir_all(a.join("In")).unwrap();
    for i in 0..20 {
        write(&a, &format!("In/Other {i}.md"), &format!("other {i}\n"));
    }
    assert_eq!(asked(&mut ea), (20, 0));

    // Beside notes with names.
    let (d, remote) = (Dir::new(), MemoryRemote::new());
    let [(a, mut ea), _] = with_untitled(&d, &remote, 6, "");
    for i in 1..=6 {
        name(&a, &untitled(i), &format!("New {i}.md"), "new\n");
        fs::remove_file(a.join(format!("Note {i}.md"))).unwrap();
    }
    assert_eq!(asked(&mut ea), (12, 0));
}

// H2: one file the server refuses.

/// A remote that passes everything through to `inner`, except writes to `path`.
struct Refuse {
    inner: MemoryRemote,
    path: String,
    err: provider::Error,
}

impl Provider for Refuse {
    fn list(&mut self, t: Option<&str>) -> provider::Result<Option<Listing>> {
        self.inner.list(t)
    }
    fn get(&mut self, p: &str) -> provider::Result<(Vec<u8>, String)> {
        self.inner.get(p)
    }
    fn put(&mut self, p: &str, d: &[u8], c: &Cond) -> provider::Result<String> {
        if p == self.path {
            return Err(self.err.clone());
        }
        self.inner.put(p, d, c)
    }
    fn delete(&mut self, p: &str, c: &Cond) -> provider::Result<()> {
        self.inner.delete(p, c)
    }
    fn rename(&mut self, f: &str, t: &str, e: &str) -> provider::Result<String> {
        self.inner.rename(f, t, e)
    }
}

#[test]
fn one_refused_file_does_not_stop_the_others() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let a = d.vault("a");
    fs::write(a.join("Big video.mp4"), [0u8; 10]).unwrap();
    write(&a, "Zebra.md", "z\n");
    let mut e = Engine::new(
        &a,
        Store::open(&d.db("a")).unwrap(),
        Refuse {
            inner: remote.clone(),
            path: "Big video.mp4".into(),
            err: provider::Error::Other("PUT 507".into()),
        },
    );
    let r = e.sync().unwrap();
    assert_eq!(r.uploaded, vec!["Zebra.md"]);
    assert_eq!(
        r.failed,
        vec![(
            "Big video.mp4".to_string(),
            "server error: PUT 507".to_string()
        )]
    );
    assert_eq!(remote.read("Zebra.md").as_deref(), Some("z\n"));
    assert_eq!(e.pending().unwrap(), vec!["Big video.mp4"]);
}

// A save that lands while a note uploads.

#[test]
fn a_save_during_an_upload_goes_up_too() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let a = d.vault("a");
    write(&a, "Plan.md", "text 1\n");
    let mut e = d.engine(&a, "a", &remote);
    e.after_read = Some(Box::new(|p: &Path| {
        // An atomic save, as the app makes: a new file renamed over the note.
        let tmp = p.with_file_name(".Plan.md.tmp");
        fs::write(&tmp, "text 2\n").unwrap();
        fs::rename(&tmp, p).unwrap();
    }));
    // The run's next pass sees the newer text and sends it too.
    e.sync().unwrap();
    e.after_read = None;
    assert_eq!(remote.read("Plan.md").as_deref(), Some("text 2\n"));
    assert!(e.pending().unwrap().is_empty());
}

// A change that keeps the size and the modification time.

#[test]
fn a_change_with_the_same_size_and_time_is_still_seen() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let a = d.vault("a");
    write(&a, "Plan.md", "aaaa\n");
    let mut e = d.engine(&a, "a", &remote);
    e.sync().unwrap();
    let mtime = fs::metadata(a.join("Plan.md")).unwrap().modified().unwrap();
    // What `cp -p` or a backup restore does: other bytes, same size, same modification time.
    fs::write(a.join("Plan.md"), "bbbb\n").unwrap();
    fs::File::options()
        .write(true)
        .open(a.join("Plan.md"))
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    assert_eq!(e.sync().unwrap().uploaded, vec!["Plan.md"]);
    assert_eq!(remote.read("Plan.md").as_deref(), Some("bbbb\n"));
}

// Two runs on one database.

#[test]
fn a_second_run_on_the_same_database_waits() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let a = d.vault("a");
    write(&a, "Plan.md", "one\n");
    let mut e = d.engine(&a, "a", &remote);
    let other = Store::open(&d.db("a")).unwrap();
    let held = other.run_lock().unwrap();
    assert!(held.is_some());
    assert!(matches!(e.sync(), Err(Error::Busy)));
    assert!(remote.paths().is_empty());
    drop(held);
    assert_eq!(e.sync().unwrap().uploaded, vec!["Plan.md"]);
}

// Settling a conflict over a note that changed meanwhile.

#[test]
fn settling_a_conflict_over_a_changed_note_is_refused() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let a = d.vault("a");
    write(&a, "Plan.md", "seen\n");
    let mut e = d.engine(&a, "a", &remote);
    e.sync().unwrap();
    let seen = notes_sync::engine::hash(b"seen\n");
    write(&a, "Plan.md", "edited elsewhere\n");
    assert!(matches!(
        e.resolve("Plan.md", Some("picked\n"), true, &seen),
        Err(Error::Edited)
    ));
    assert_eq!(read(&a, "Plan.md").as_deref(), Some("edited elsewhere\n"));
    let now = notes_sync::engine::hash(b"edited elsewhere\n");
    e.resolve("Plan.md", Some("picked\n"), true, &now).unwrap();
    assert_eq!(read(&a, "Plan.md").as_deref(), Some("picked\n"));
}
