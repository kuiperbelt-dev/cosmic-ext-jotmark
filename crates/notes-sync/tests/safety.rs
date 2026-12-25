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

#[test]
fn an_empty_folder_syncs_from_the_server_once_the_user_says_so() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let a = d.vault("a");
    write(&a, "One.md", "one\n");
    d.engine(&a, "shared", &remote).sync().unwrap();
    let b = d.vault("b");
    let mut e = d.engine(&b, "shared", &remote);
    assert!(matches!(e.sync(), Err(Error::VaultEmpty)));
    e.reset_pairing().unwrap();
    assert_eq!(e.sync().unwrap().downloaded, vec!["One.md"]);
    assert_eq!(remote.paths(), vec!["One.md"]);
}

#[test]
fn the_same_folder_keeps_its_pairing_across_restarts() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let a = d.vault("a");
    write(&a, "One.md", "one\n");
    write(&a, "Two.md", "two\n");
    d.engine(&a, "a", &remote).sync().unwrap();
    fs::remove_file(a.join("One.md")).unwrap();
    // A new engine on the same database and folder trusts what it knows: the delete goes up.
    let r = d.engine(&a, "a", &remote).sync().unwrap();
    assert_eq!(r.deleted_remote, vec!["One.md"]);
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

// C3b: a name with a tab in it, read back from the kept listing.

#[test]
fn a_tab_in_a_name_survives_the_kept_listing() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    remote.write("Tab\there.md", b"t\n");
    let a = d.vault("a");
    let mut e = d.engine(&a, "a", &remote);
    assert_eq!(e.sync().unwrap().downloaded, vec!["Tab\there.md"]);
    // The next run is told nothing changed and works from the kept listing.
    let r = e.sync().unwrap();
    assert!(r.trashed.is_empty(), "{r:?}");
    assert_eq!(read(&a, "Tab\there.md").as_deref(), Some("t\n"));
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

#[test]
fn a_few_deletions_go_through_without_asking() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let (v, mut e) = ten_notes(&d, &remote);
    for i in 0..5 {
        fs::remove_file(v.join(format!("Note {i}.md"))).unwrap();
    }
    assert_eq!(e.sync().unwrap().deleted_remote.len(), 5);
}

#[test]
fn renaming_many_files_is_not_a_deletion() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let (v, mut e) = ten_notes(&d, &remote);
    for i in 0..6 {
        fs::rename(
            v.join(format!("Note {i}.md")),
            v.join(format!("Renamed {i}.md")),
        )
        .unwrap();
    }
    assert_eq!(e.sync().unwrap().renamed.len(), 6);
    assert_eq!(remote.paths().len(), 10);
}

#[test]
fn the_guard_asks_past_five_files_and_a_fifth() {
    let g = notes_sync::engine::Guard::default();
    // Five or fewer never ask, whatever the share.
    assert!(!g.asks(5, 5, false));
    // Six of thirty is a fifth exactly: no question. Seven of thirty is more.
    assert!(!g.asks(6, 30, false));
    assert!(g.asks(7, 30, false));
    assert!(g.asks(6, 10, false));
    // A side left empty asks from two files up.
    assert!(!g.asks(1, 1, true));
    assert!(g.asks(2, 2, true));
    assert!(!g.asks(0, 0, true));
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

#[test]
fn being_offline_still_stops_the_run() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let a = d.vault("a");
    write(&a, "A.md", "a\n");
    let mut e = d.engine(&a, "a", &remote);
    e.sync().unwrap();
    write(&a, "A.md", "a2\n");
    remote.fail_call(1);
    assert!(matches!(
        e.sync(),
        Err(Error::Remote(provider::Error::Offline(_)))
    ));
}

// Another device's write right after a move.

/// Moves through `inner`, then writes `after` to the new name as another device would.
struct WriteAfterMove {
    inner: MemoryRemote,
    after: Option<Vec<u8>>,
}

impl Provider for WriteAfterMove {
    fn list(&mut self, t: Option<&str>) -> provider::Result<Option<Listing>> {
        self.inner.list(t)
    }
    fn get(&mut self, p: &str) -> provider::Result<(Vec<u8>, String)> {
        self.inner.get(p)
    }
    fn put(&mut self, p: &str, d: &[u8], c: &Cond) -> provider::Result<String> {
        self.inner.put(p, d, c)
    }
    fn delete(&mut self, p: &str, c: &Cond) -> provider::Result<()> {
        self.inner.delete(p, c)
    }
    fn rename(&mut self, f: &str, t: &str, e: &str) -> provider::Result<String> {
        self.inner.rename(f, t, e)?;
        if let Some(data) = self.after.take() {
            self.inner.write(t, &data);
        }
        // The revision a server reads after the move, which is the other device's.
        Ok(self.inner.get(t)?.1)
    }
}

#[test]
fn a_write_right_after_a_move_is_downloaded_not_taken_for_ours() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let a = d.vault("a");
    write(&a, "Plan.md", "mine\n");
    d.engine(&a, "a", &remote).sync().unwrap();
    fs::rename(a.join("Plan.md"), a.join("Beds.md")).unwrap();
    let mut e = Engine::new(
        &a,
        Store::open(&d.db("a")).unwrap(),
        WriteAfterMove {
            inner: remote.clone(),
            after: Some(b"other device edit\n".to_vec()),
        },
    );
    e.sync().unwrap();
    e.sync().unwrap();
    assert_eq!(read(&a, "Beds.md").as_deref(), Some("other device edit\n"));
    assert!(e.pending().unwrap().is_empty());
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

// A server whose folder revision does not follow changes deep below it.

#[test]
fn a_stale_folder_token_is_checked_with_a_full_listing_now_and_then() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    remote.freeze_token(Some("same"));
    let a = d.vault("a");
    write(&a, "Plan.md", "one\n");
    let mut e = d.engine(&a, "a", &remote);
    e.sync().unwrap();
    remote.write("Plan.md", b"two\n");
    // Within the interval the token is trusted.
    assert!(e.sync().unwrap().is_empty());
    // Past it, a full listing finds the change.
    e.store.set_meta("full_at", Some("0")).unwrap();
    assert_eq!(e.sync().unwrap().downloaded, vec!["Plan.md"]);
    assert_eq!(read(&a, "Plan.md").as_deref(), Some("two\n"));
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

/// Imports a Google Keep export of 300 notes, all with the same two titles, into `vault`.
fn import_keep(d: &Dir, vault: &Path) -> usize {
    let export = d.dir.path().join("export");
    for i in 1..=300 {
        let note = format!(
            r#"{{"title":"Plan {}","textContent":"text {i}","isPinned":false,"createdTimestampUsec":{i},"userEditedTimestampUsec":{i}}}"#,
            i % 2
        );
        write(&export, &format!("Keep/{i}.json"), &note);
    }
    let mut v = notes_core::Vault::open(vault).unwrap();
    let mut e = notes_core::keep::read(&export, notes_core::keep::Limits::default()).unwrap();
    notes_core::keep::import(&mut v, &mut e).notes
}

#[test]
fn a_big_import_syncs_without_a_question_and_deleting_it_asks() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let (a, mut ea) = ten_notes(&d, &remote);
    let b = d.vault("b");
    let mut eb = d.engine(&b, "b", &remote);
    eb.sync().unwrap();

    // The same export imported on both computers before either syncs.
    assert_eq!(import_keep(&d, &a), 300);
    assert_eq!(import_keep(&d, &b), 300);
    assert_eq!(ea.sync().unwrap().uploaded.len(), 300);
    let r = eb.sync().unwrap();
    assert_eq!((r.uploaded.len(), r.downloaded.len()), (0, 0));
    assert_eq!((r.conflicts.len(), r.merged.len()), (0, 0));
    assert_eq!(remote.paths().len(), 310);

    fs::remove_dir_all(a.join("Keep")).unwrap();
    assert!(matches!(ea.sync(), Err(Error::Deletions(x)) if x.remote.len() == 300));
    assert_eq!(remote.paths().len(), 310);
}
