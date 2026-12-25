//! Sync against folders that went back in time or were swapped, larger deletions, servers whose
//! revisions or names do not round-trip.

use std::fs;
use std::path::{Path, PathBuf};

use notes_sync::engine::{Deletions, Error, Guard};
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

    fn vault(&self, name: &str) -> PathBuf {
        let v = self.dir.path().join(name);
        fs::create_dir_all(&v).unwrap();
        v
    }

    fn engine<P: Provider>(&self, vault: &Path, db: &str, remote: P) -> Engine<P> {
        Engine::new(
            vault,
            Store::open(&self.dir.path().join(format!("{db}.db"))).unwrap(),
            remote,
        )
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

/// Every file in the folder, with its text, hidden ones left out.
fn notes(vault: &Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut stack = vec![(vault.to_path_buf(), String::new())];
    while let Some((dir, rel)) = stack.pop() {
        for e in fs::read_dir(&dir).unwrap().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let path = if rel.is_empty() {
                name
            } else {
                format!("{rel}/{name}")
            };
            if e.file_type().unwrap().is_dir() {
                stack.push((e.path(), path));
            } else {
                out.push((path, fs::read_to_string(e.path()).unwrap()));
            }
        }
    }
    out.sort();
    out
}

/// The texts of the conflict copies of `stem`.
fn copies(vault: &Path, stem: &str) -> Vec<String> {
    notes(vault)
        .into_iter()
        .filter(|(p, _)| p.starts_with(&format!("{stem} (conflict")))
        .map(|(_, t)| t)
        .collect()
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().flatten() {
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &to.join(e.file_name()));
        } else {
            fs::copy(e.path(), to.join(e.file_name())).unwrap();
        }
    }
}

// H1: the server goes back in time, or another folder takes its place.

#[test]
fn a_server_restored_from_backup_stops_and_then_keeps_both_versions() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let v = d.vault("a");
    write(&v, "Plan.md", "old\n");
    let mut e = d.engine(&v, "a", remote.clone());
    e.sync().unwrap();
    let backup = remote.snapshot();
    write(&v, "Plan.md", "new important text\n");
    write(&v, "Fresh.md", "created after the backup\n");
    e.sync().unwrap();

    remote.restore(&backup);
    assert!(matches!(e.sync(), Err(Error::ServerChanged)));
    assert_eq!(read(&v, "Plan.md").as_deref(), Some("new important text\n"));
    assert_eq!(
        read(&v, "Fresh.md").as_deref(),
        Some("created after the backup\n")
    );
    assert_eq!(remote.read("Plan.md").as_deref(), Some("old\n"));
    // Asking again changes nothing until the user answers.
    assert!(matches!(e.sync(), Err(Error::ServerChanged)));

    e.merge_only().unwrap();
    let r = e.sync().unwrap();
    assert!(r.trashed.is_empty() && r.deleted_remote.is_empty(), "{r:?}");
    assert_eq!(read(&v, "Plan.md").as_deref(), Some("new important text\n"));
    assert_eq!(copies(&v, "Plan"), vec!["old\n"]);
    assert_eq!(
        read(&v, "Fresh.md").as_deref(),
        Some("created after the backup\n")
    );
    assert_eq!(
        remote.read("Plan.md").as_deref(),
        Some("new important text\n")
    );
    assert_eq!(
        remote.read("Fresh.md").as_deref(),
        Some("created after the backup\n")
    );
    assert_eq!(e.sync().unwrap(), notes_sync::Report::default());
}

#[test]
fn every_device_asks_once_after_the_server_went_back() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let (a, b) = (d.vault("a"), d.vault("b"));
    write(&a, "Plan.md", "old\n");
    let mut ea = d.engine(&a, "a", remote.clone());
    let mut eb = d.engine(&b, "b", remote.clone());
    ea.sync().unwrap();
    eb.sync().unwrap();
    let backup = remote.snapshot();
    write(&a, "Plan.md", "newer\n");
    ea.sync().unwrap();
    eb.sync().unwrap();
    assert_eq!(read(&b, "Plan.md").as_deref(), Some("newer\n"));

    remote.restore(&backup);
    assert!(matches!(ea.sync(), Err(Error::ServerChanged)));
    ea.merge_only().unwrap();
    ea.sync().unwrap();
    // B was not asked yet; A's answer does not answer for B, and B does not ask A again.
    assert!(matches!(eb.sync(), Err(Error::ServerChanged)));
    eb.merge_only().unwrap();
    eb.sync().unwrap();
    ea.sync().unwrap();
    eb.sync().unwrap();
    assert_eq!(read(&a, "Plan.md").as_deref(), Some("newer\n"));
    assert_eq!(read(&b, "Plan.md").as_deref(), Some("newer\n"));
    assert_eq!(remote.read("Plan.md").as_deref(), Some("newer\n"));
}

#[test]
fn another_folder_at_the_same_address_is_never_written_over() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let v = d.vault("a");
    write(&v, "Plan.md", "garden plan\n");
    write(&v, "Ideas.md", "garden ideas\n");
    let mut e = d.engine(&v, "a", remote.clone());
    e.sync().unwrap();

    // The admin renames folders: another vault, with its own sync history, now answers here.
    let other = MemoryRemote::new();
    let w = d.vault("w");
    write(&w, "Plan.md", "work plan\n");
    d.engine(&w, "w", other.clone()).sync().unwrap();
    remote.restore(&other.snapshot());

    assert!(matches!(e.sync(), Err(Error::ServerChanged)));
    assert_eq!(read(&v, "Plan.md").as_deref(), Some("garden plan\n"));
    assert_eq!(read(&v, "Ideas.md").as_deref(), Some("garden ideas\n"));
    assert_eq!(remote.paths(), vec!["Plan.md"]);
    assert_eq!(remote.read("Plan.md").as_deref(), Some("work plan\n"));
}

#[test]
fn a_server_folder_that_lost_its_marker_asks_too() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let v = d.vault("a");
    write(&v, "Plan.md", "plan\n");
    write(&v, "Ideas.md", "ideas\n");
    let mut e = d.engine(&v, "a", remote.clone());
    e.sync().unwrap();
    let empty = MemoryRemote::new();
    empty.write("Plan.md", b"plan\n");
    remote.restore(&empty.snapshot());
    assert!(matches!(e.sync(), Err(Error::ServerChanged)));
    assert_eq!(read(&v, "Ideas.md").as_deref(), Some("ideas\n"));
}

#[test]
fn a_backup_taken_during_a_run_is_seen_as_older() {
    // The server is backed up after the run's first upload and before its second.
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let v = d.vault("a");
    write(&v, "A.md", "a\n");
    write(&v, "B.md", "b\n");
    let mut e = d.engine(&v, "a", remote.clone());
    e.sync().unwrap();
    write(&v, "A.md", "a2\n");
    write(&v, "B.md", "b2\n");
    let snap = std::sync::Arc::new(std::sync::Mutex::new(None));
    let (r, s) = (remote.clone(), snap.clone());
    let mut reads = 0;
    e.after_read = Some(Box::new(move |_| {
        reads += 1;
        if reads == 2 {
            *s.lock().unwrap() = Some(r.snapshot());
        }
    }));
    e.sync().unwrap();
    e.after_read = None;
    remote.restore(snap.lock().unwrap().as_ref().unwrap());
    assert!(matches!(e.sync(), Err(Error::ServerChanged)));
}

#[test]
fn a_device_that_synced_during_another_run_still_sees_the_restore() {
    // B syncs while A's run is between its two uploads, then the server goes back to before A's
    // run. B must not take the older server for current.
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let (a, b) = (d.vault("a"), d.vault("b"));
    write(&a, "A.md", "a\n");
    write(&a, "B.md", "b\n");
    let mut ea = d.engine(&a, "a", remote.clone());
    ea.sync().unwrap();
    let eb = std::sync::Arc::new(std::sync::Mutex::new(d.engine(&b, "b", remote.clone())));
    eb.lock().unwrap().sync().unwrap();
    let backup = remote.snapshot();
    write(&a, "A.md", "a2\n");
    write(&a, "B.md", "b2\n");
    let mut reads = 0;
    let during = eb.clone();
    ea.after_read = Some(Box::new(move |_| {
        reads += 1;
        if reads == 2 {
            during.lock().unwrap().sync().unwrap();
        }
    }));
    ea.sync().unwrap();
    assert_eq!(read(&b, "A.md").as_deref(), Some("a2\n"));
    remote.restore(&backup);
    assert!(matches!(
        eb.lock().unwrap().sync(),
        Err(Error::ServerChanged)
    ));
    assert_eq!(read(&b, "A.md").as_deref(), Some("a2\n"));
}

/// Passes everything to `inner`; the first listing runs `before_list` first.
struct ListHook {
    inner: MemoryRemote,
    before_list: Option<Box<dyn FnOnce()>>,
}

impl Provider for ListHook {
    fn list(&mut self, t: Option<&str>) -> provider::Result<Option<Listing>> {
        if let Some(f) = self.before_list.take() {
            f();
        }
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
        self.inner.rename(f, t, e)
    }
}

#[test]
fn a_device_that_listed_after_another_run_records_that_run() {
    // B reads the server marker, then A's whole run lands, then B lists and downloads A's text.
    // A later restore to before A's run must read as older to B.
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let (a, b) = (d.vault("a"), d.vault("b"));
    write(&a, "Plan.md", "plan\n");
    let ea = std::sync::Arc::new(std::sync::Mutex::new(d.engine(&a, "a", remote.clone())));
    ea.lock().unwrap().sync().unwrap();
    let mut eb = d.engine(
        &b,
        "b",
        ListHook {
            inner: remote.clone(),
            before_list: None,
        },
    );
    eb.sync().unwrap();
    let backup = remote.snapshot();
    write(&a, "Plan.md", "plan, edited on A\n");
    let other = ea.clone();
    eb.remote.before_list = Some(Box::new(move || {
        other.lock().unwrap().sync().unwrap();
    }));
    eb.sync().unwrap();
    assert_eq!(read(&b, "Plan.md").as_deref(), Some("plan, edited on A\n"));
    remote.restore(&backup);
    assert!(matches!(eb.sync(), Err(Error::ServerChanged)));
    assert_eq!(read(&b, "Plan.md").as_deref(), Some("plan, edited on A\n"));
}

// H2: this computer's folder goes back in time.

#[test]
fn a_vault_restored_from_backup_stops_and_then_keeps_the_newer_server_text() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let v = d.vault("a");
    write(&v, "Plan.md", "v1\n");
    let mut e = d.engine(&v, "a", remote.clone());
    e.sync().unwrap();
    let backup = d.dir.path().join("backup");
    copy_dir(&v, &backup);
    remote.write("Plan.md", b"v2 from phone\n");
    e.sync().unwrap();
    assert_eq!(read(&v, "Plan.md").as_deref(), Some("v2 from phone\n"));

    fs::remove_dir_all(&v).unwrap();
    copy_dir(&backup, &v);
    assert!(matches!(e.sync(), Err(Error::VaultRestored)));
    assert_eq!(remote.read("Plan.md").as_deref(), Some("v2 from phone\n"));
    assert_eq!(read(&v, "Plan.md").as_deref(), Some("v1\n"));

    e.merge_only().unwrap();
    let r = e.sync().unwrap();
    assert!(r.trashed.is_empty() && r.deleted_remote.is_empty(), "{r:?}");
    assert_eq!(read(&v, "Plan.md").as_deref(), Some("v2 from phone\n"));
    assert_eq!(copies(&v, "Plan"), vec!["v1\n"]);
    assert_eq!(remote.read("Plan.md").as_deref(), Some("v2 from phone\n"));
    assert_eq!(remote.paths().len(), 2, "{:?}", remote.paths());
    assert_eq!(e.sync().unwrap(), notes_sync::Report::default());
}

#[test]
fn a_vault_restored_to_before_an_upload_asks_too() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let v = d.vault("a");
    write(&v, "Plan.md", "v1\n");
    let mut e = d.engine(&v, "a", remote.clone());
    e.sync().unwrap();
    let backup = d.dir.path().join("backup");
    copy_dir(&v, &backup);
    write(&v, "Plan.md", "v2 typed here\n");
    write(&v, "New.md", "new\n");
    assert_eq!(e.sync().unwrap().uploaded.len(), 2);

    fs::remove_dir_all(&v).unwrap();
    copy_dir(&backup, &v);
    assert!(matches!(e.sync(), Err(Error::VaultRestored)));
    assert_eq!(remote.read("Plan.md").as_deref(), Some("v2 typed here\n"));
    assert_eq!(remote.read("New.md").as_deref(), Some("new\n"));
}

#[test]
fn a_database_older_than_its_folder_only_merges() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let v = d.vault("a");
    write(&v, "Plan.md", "v1\n");
    write(&v, "Gone.md", "gone\n");
    let db = d.dir.path().join("a.db");
    {
        let mut e = d.engine(&v, "a", remote.clone());
        e.sync().unwrap();
    }
    fs::copy(&db, d.dir.path().join("old.db")).unwrap();
    {
        let mut e = d.engine(&v, "a", remote.clone());
        write(&v, "Plan.md", "v2\n");
        e.sync().unwrap();
    }
    // The database is put back from a backup; the folder is current.
    fs::copy(d.dir.path().join("old.db"), &db).unwrap();
    let _ = fs::remove_file(d.dir.path().join("a.db-wal"));
    remote.remove("Gone.md");
    let mut e = d.engine(&v, "a", remote.clone());
    let r = e.sync().unwrap();
    assert!(r.trashed.is_empty() && r.deleted_remote.is_empty(), "{r:?}");
    assert_eq!(read(&v, "Gone.md").as_deref(), Some("gone\n"));
    assert_eq!(read(&v, "Plan.md").as_deref(), Some("v2\n"));
}

// Deletions that the share alone lets through.

#[test]
fn a_subfolder_emptied_here_asks_before_deleting_on_the_server() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let v = d.vault("a");
    for i in 0..80 {
        write(&v, &format!("Note {i}.md"), &format!("n{i}\n"));
    }
    for i in 0..20 {
        write(&v, &format!("Work/W {i:02}.md"), &format!("w{i}\n"));
    }
    let mut e = d.engine(&v, "a", remote.clone());
    e.sync().unwrap();
    fs::remove_dir_all(v.join("Work")).unwrap();
    match e.sync() {
        Err(Error::Deletions(d)) => {
            assert_eq!(d.remote.len(), 20);
            assert_eq!(d.remote[0], "Work/W 00.md");
            assert!(d.local.is_empty());
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(remote.paths().len(), 100);
}

#[test]
fn a_subfolder_emptied_on_the_server_asks_before_trashing_here() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let v = d.vault("a");
    for i in 0..30 {
        write(&v, &format!("Note {i}.md"), &format!("n{i}\n"));
    }
    write(&v, "Trips/Coast.md", "coast\n");
    write(&v, "Trips/Hills.md", "hills\n");
    let mut e = d.engine(&v, "a", remote.clone());
    e.sync().unwrap();
    remote.remove("Trips/Coast.md");
    remote.remove("Trips/Hills.md");
    match e.sync() {
        Err(Error::Deletions(d)) => {
            assert_eq!(d.local, vec!["Trips/Coast.md", "Trips/Hills.md"]);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(read(&v, "Trips/Hills.md").as_deref(), Some("hills\n"));
}

#[test]
fn a_fifth_of_a_large_vault_gone_on_the_server_asks() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let v = d.vault("a");
    for i in 0..1000 {
        write(&v, &format!("N{i:04}.md"), &format!("n{i}\n"));
    }
    let mut e = d.engine(&v, "a", remote.clone());
    e.sync().unwrap();
    for i in 0..200 {
        remote.remove(&format!("N{i:04}.md"));
    }
    match e.sync() {
        Err(Error::Deletions(d)) => assert_eq!(d.local.len(), 200),
        other => panic!("{other:?}"),
    }
    assert_eq!(notes(&v).len(), 1000);
}

#[test]
fn the_guard_asks_past_twenty_five_whatever_the_total() {
    let g = Guard::default();
    assert!(!g.asks(25, 1000, false));
    assert!(g.asks(26, 1000, false));
    assert!(g.asks(26, 100_000, false));
    // The share still asks below the ceiling.
    assert!(g.asks(7, 30, false));
    assert!(!g.asks(5, 5, false));
}

#[test]
fn deletions_on_the_server_go_to_a_hidden_trash_there() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let v = d.vault("a");
    write(&v, "Keep.md", "keep\n");
    write(&v, "Work/Old plan.md", "the old plan\n");
    let mut e = d.engine(&v, "a", remote.clone());
    e.sync().unwrap();
    fs::remove_file(v.join("Work/Old plan.md")).unwrap();
    let r = e.sync().unwrap();
    assert_eq!(r.deleted_remote, vec!["Work/Old plan.md"]);
    assert_eq!(remote.paths(), vec!["Keep.md"]);
    let kept: Vec<String> = remote
        .all_paths()
        .into_iter()
        .filter(|p| p.starts_with(".notes-trash/") && p.ends_with("/Work/Old plan.md"))
        .collect();
    assert_eq!(kept.len(), 1, "{:?}", remote.all_paths());
    assert_eq!(remote.read(&kept[0]).as_deref(), Some("the old plan\n"));
}

#[test]
fn the_server_trash_drops_folders_older_than_thirty_days() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    remote.write(".notes-trash/2000-01-01 120000 abcdef/Old.md", b"old\n");
    remote.write(
        &format!(".notes-trash/{today} 120000 abcdef/Recent.md"),
        b"recent\n",
    );
    let v = d.vault("a");
    write(&v, "Keep.md", "keep\n");
    d.engine(&v, "a", remote.clone()).sync().unwrap();
    let trash: Vec<String> = remote
        .all_paths()
        .into_iter()
        .filter(|p| p.starts_with(".notes-trash/"))
        .collect();
    assert_eq!(
        trash,
        vec![format!(".notes-trash/{today} 120000 abcdef/Recent.md")]
    );
}

#[test]
fn a_run_without_deletions_never_asks() {
    // Six of thirty-one is under a fifth, so it goes through; the synced files are then 25, of which
    // the six in the count would be more than a fifth. A run that deletes nothing has nothing to ask.
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let v = d.vault("a");
    for i in 0..31 {
        write(&v, &format!("N{i:02}.md"), &format!("n{i}\n"));
    }
    let mut e = d.engine(&v, "a", remote.clone());
    e.sync().unwrap();
    for i in 0..6 {
        fs::remove_file(v.join(format!("N{i:02}.md"))).unwrap();
    }
    assert_eq!(e.sync().unwrap().deleted_remote.len(), 6);
    write(&v, "N10.md", "n10 edited\n");
    assert_eq!(e.sync().unwrap().uploaded, vec!["N10.md"]);
}

// Notes with the same text.

#[test]
fn deleting_many_notes_with_the_same_text_still_asks() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let v = d.vault("a");
    for i in 0..10 {
        write(&v, &format!("Daily {i}.md"), "# Daily\n\n- [ ] \n");
    }
    let mut e = d.engine(&v, "a", remote.clone());
    e.sync().unwrap();
    for i in 0..10 {
        fs::remove_file(v.join(format!("Daily {i}.md"))).unwrap();
    }
    write(&v, "Template.md", "# Daily\n\n- [ ] \n");
    match e.sync() {
        Err(Error::Deletions(d)) => assert_eq!(
            d.remote,
            vec![
                "Daily 1.md",
                "Daily 2.md",
                "Daily 3.md",
                "Daily 4.md",
                "Daily 5.md",
                "Daily 6.md",
                "Daily 7.md",
                "Daily 8.md",
                "Daily 9.md"
            ]
        ),
        other => panic!("{other:?}"),
    }
    // Nothing happened before the question, the rename included.
    assert_eq!(remote.paths().len(), 10);
    assert_eq!(remote.paths()[0], "Daily 0.md");
}

// Deletions spread over several runs.

#[test]
fn deletions_spread_over_runs_add_up() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let v = d.vault("a");
    for i in 0..30 {
        write(&v, &format!("N{i:02}.md"), &format!("n{i}\n"));
    }
    let mut e = d.engine(&v, "a", remote.clone());
    e.sync().unwrap();
    let gone = |e: &mut Engine<MemoryRemote>, from: usize| {
        for i in from..from + 5 {
            fs::remove_file(v.join(format!("N{i:02}.md"))).unwrap();
        }
        e.sync()
    };
    assert_eq!(gone(&mut e, 0).unwrap().deleted_remote.len(), 5);
    let asked = match gone(&mut e, 5) {
        Err(Error::Deletions(d)) => d,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        asked,
        Deletions {
            remote: vec![
                "N05.md".into(),
                "N06.md".into(),
                "N07.md".into(),
                "N08.md".into(),
                "N09.md".into()
            ],
            local: vec![],
        }
    );
    assert_eq!(remote.paths().len(), 25);
    // A yes starts the count again.
    e.allow_deletions(asked);
    assert_eq!(e.sync().unwrap().deleted_remote.len(), 5);
    assert_eq!(gone(&mut e, 10).unwrap().deleted_remote.len(), 5);
}

// A server whose revision never holds still.

/// Every listing and read reports a new revision, and every conditional write fails.
struct Churn {
    inner: MemoryRemote,
    n: u64,
}

impl Provider for Churn {
    fn list(&mut self, t: Option<&str>) -> provider::Result<Option<Listing>> {
        self.n += 1;
        let n = self.n;
        Ok(self.inner.list(t)?.map(|mut l| {
            for e in l.files.values_mut() {
                e.etag = format!("{}-{n}", e.etag);
            }
            l.token = None;
            l
        }))
    }
    fn get(&mut self, p: &str) -> provider::Result<(Vec<u8>, String)> {
        self.n += 1;
        let (d, e) = self.inner.get(p)?;
        Ok((d, format!("{e}-{}", self.n)))
    }
    fn put(&mut self, p: &str, d: &[u8], c: &Cond) -> provider::Result<String> {
        let c = match c {
            Cond::Match(e) => Cond::Match(format!("{e}-never")),
            c => c.clone(),
        };
        self.n += 1;
        Ok(format!("{}-{}", self.inner.put(p, d, &c)?, self.n))
    }
    fn delete(&mut self, p: &str, c: &Cond) -> provider::Result<()> {
        let c = match c {
            Cond::Match(e) => Cond::Match(format!("{e}-never")),
            c => c.clone(),
        };
        self.inner.delete(p, &c)
    }
    fn rename(&mut self, f: &str, t: &str, e: &str) -> provider::Result<String> {
        self.inner.rename(f, t, &format!("{e}-never"))
    }
}

#[test]
fn a_server_whose_revisions_never_hold_reports_the_files() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let v = d.vault("a");
    write(&v, "A.md", "a\n");
    write(&v, "B.md", "b\n");
    let mut e = d.engine(
        &v,
        "a",
        Churn {
            inner: remote.clone(),
            n: 0,
        },
    );
    e.sync().unwrap();
    write(&v, "A.md", "a edited\n");
    fs::remove_file(v.join("B.md")).unwrap();
    let r = e.sync().unwrap();
    let failed: Vec<&str> = r.failed.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(failed, vec!["A.md", "B.md"], "{r:?}");
    assert!(!v.join("B.md").exists());
}

// Names in another Unicode form.

/// A server that stores names in NFC, as Nextcloud does.
struct Nfc {
    inner: MemoryRemote,
}

fn nfc(p: &str) -> String {
    p.replace("e\u{301}", "\u{e9}")
}

impl Provider for Nfc {
    fn list(&mut self, t: Option<&str>) -> provider::Result<Option<Listing>> {
        self.inner.list(t)
    }
    fn get(&mut self, p: &str) -> provider::Result<(Vec<u8>, String)> {
        self.inner.get(&nfc(p))
    }
    fn put(&mut self, p: &str, d: &[u8], c: &Cond) -> provider::Result<String> {
        self.inner.put(&nfc(p), d, c)
    }
    fn delete(&mut self, p: &str, c: &Cond) -> provider::Result<()> {
        self.inner.delete(&nfc(p), c)
    }
    fn rename(&mut self, f: &str, t: &str, e: &str) -> provider::Result<String> {
        self.inner.rename(&nfc(f), &nfc(t), e)
    }
}

#[test]
fn a_decomposed_name_on_a_server_that_composes_it_keeps_syncing() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let v = d.vault("a");
    let decomposed = "Cafe\u{301}.md";
    write(&v, decomposed, "menu\n");
    let mut e = d.engine(
        &v,
        "a",
        Nfc {
            inner: remote.clone(),
        },
    );
    e.sync().unwrap();
    write(&v, decomposed, "menu edited\n");
    let r = e.sync().unwrap();
    assert!(r.failed.is_empty() && r.conflicts.is_empty(), "{r:?}");
    e.sync().unwrap();
    assert_eq!(remote.paths(), vec!["Caf\u{e9}.md"]);
    assert_eq!(
        remote.read("Caf\u{e9}.md").as_deref(),
        Some("menu edited\n")
    );
    assert_eq!(
        notes(&v),
        vec![(decomposed.to_string(), "menu edited\n".to_string())]
    );
}

// Names that differ only in case, on a server that cannot tell them apart.

struct NoCase {
    inner: MemoryRemote,
}

impl Provider for NoCase {
    fn list(&mut self, t: Option<&str>) -> provider::Result<Option<Listing>> {
        self.inner.list(t)
    }
    fn get(&mut self, p: &str) -> provider::Result<(Vec<u8>, String)> {
        self.inner.get(&p.to_lowercase())
    }
    fn put(&mut self, p: &str, d: &[u8], c: &Cond) -> provider::Result<String> {
        self.inner.put(&p.to_lowercase(), d, c)
    }
    fn delete(&mut self, p: &str, c: &Cond) -> provider::Result<()> {
        self.inner.delete(&p.to_lowercase(), c)
    }
    fn rename(&mut self, f: &str, t: &str, e: &str) -> provider::Result<String> {
        self.inner.rename(&f.to_lowercase(), &t.to_lowercase(), e)
    }
}

#[test]
fn names_that_differ_only_in_case_are_reported_not_trashed() {
    let d = Dir::new();
    let remote = MemoryRemote::new();
    let v = d.vault("a");
    write(&v, "Ideas.md", "upper\n");
    write(&v, "ideas.md", "lower\n");
    let mut e = d.engine(
        &v,
        "a",
        NoCase {
            inner: remote.clone(),
        },
    );
    let mut last = None;
    for _ in 0..3 {
        last = Some(e.sync().unwrap());
    }
    let r = last.unwrap();
    assert!(r.trashed.is_empty(), "{r:?}");
    let failed: Vec<&str> = r.failed.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(failed, vec!["Ideas.md", "ideas.md"]);
    assert_eq!(
        notes(&v),
        vec![
            ("Ideas.md".to_string(), "upper\n".to_string()),
            ("ideas.md".to_string(), "lower\n".to_string())
        ]
    );
}
