//! The sync engine against an in-memory remote: two devices, each with its own vault and database.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use notes_sync::engine::Error;
use notes_sync::{ConflictKind, Engine, MemoryRemote, Store};

struct Device {
    _dir: tempfile::TempDir,
    vault: PathBuf,
    db: PathBuf,
    engine: Engine<MemoryRemote>,
}

impl Device {
    fn new(remote: &MemoryRemote) -> Device {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("vault");
        fs::create_dir_all(&vault).unwrap();
        let db = dir.path().join("sync.db");
        let engine = Engine::new(&vault, Store::open(&db).unwrap(), remote.clone());
        Device {
            _dir: dir,
            vault,
            db,
            engine,
        }
    }

    /// Opens the engine again from its database, as after a restart.
    fn restart(&mut self) {
        let remote = self.engine.remote.clone();
        self.engine = Engine::new(&self.vault, Store::open(&self.db).unwrap(), remote);
    }

    fn write(&self, rel: &str, text: &str) {
        let p = self.vault.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn read(&self, rel: &str) -> Option<String> {
        fs::read_to_string(self.vault.join(rel)).ok()
    }

    fn remove(&self, rel: &str) {
        fs::remove_file(self.vault.join(rel)).unwrap();
    }

    fn sync(&mut self) -> notes_sync::Report {
        self.engine.sync().unwrap()
    }

    /// Every file below the vault outside dot folders, with its text.
    fn files(&self) -> BTreeMap<String, String> {
        files_below(&self.vault, "")
    }

    fn trash(&self) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(self.vault.join(".trash"))
            .map(|d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|n| !n.starts_with('.'))
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    }
}

fn files_below(dir: &Path, rel: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for e in fs::read_dir(dir).unwrap().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let r = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        if e.file_type().unwrap().is_dir() {
            out.extend(files_below(&e.path(), &r));
        } else {
            out.insert(
                r,
                String::from_utf8_lossy(&fs::read(e.path()).unwrap()).into_owned(),
            );
        }
    }
    out
}

fn remote_files(r: &MemoryRemote) -> BTreeMap<String, String> {
    r.paths()
        .into_iter()
        .map(|p| (p.clone(), r.read(&p).unwrap()))
        .collect()
}

const PLAN: &str = "# Garden plan\n\nNorth bed: tomatoes\nSouth bed: squash\nEast bed: herbs\n\n- [ ] Compost\n- [ ] Trellis\n";

/// Two devices that both hold `Garden/Plan.md` as `PLAN`, synced.
fn pair() -> (MemoryRemote, Device, Device) {
    let remote = MemoryRemote::new();
    let mut a = Device::new(&remote);
    let mut b = Device::new(&remote);
    a.write("Garden/Plan.md", PLAN);
    a.sync();
    b.sync();
    assert_eq!(b.read("Garden/Plan.md").as_deref(), Some(PLAN));
    (remote, a, b)
}

#[test]
fn new_files_go_both_ways_and_dot_files_stay_home() {
    let remote = MemoryRemote::new();
    let mut a = Device::new(&remote);
    a.write("Home/List.md", "milk\n");
    a.write("attachments/pic.png", "\u{1}PNG");
    a.write(".obsidian/app.json", "{}");
    a.write("Home/.List.md.tmp", "half");
    remote.write("Work/Agenda.md", b"standup\n");
    let rep = a.sync();
    assert_eq!(rep.uploaded, vec!["Home/List.md", "attachments/pic.png"]);
    assert_eq!(rep.downloaded, vec!["Work/Agenda.md"]);
    assert_eq!(
        remote.paths(),
        vec!["Home/List.md", "Work/Agenda.md", "attachments/pic.png"]
    );
    assert_eq!(a.read("Work/Agenda.md").as_deref(), Some("standup\n"));
    // A second run has nothing to do.
    assert!(a.sync().is_empty());
}

#[test]
fn an_edit_on_one_device_reaches_the_other() {
    let (_r, mut a, mut b) = pair();
    let edited = PLAN.replace("tomatoes", "tomatoes, basil");
    a.write("Garden/Plan.md", &edited);
    assert_eq!(a.sync().uploaded, vec!["Garden/Plan.md"]);
    assert_eq!(b.sync().downloaded, vec!["Garden/Plan.md"]);
    assert_eq!(b.read("Garden/Plan.md").unwrap(), edited);
}

#[test]
fn edits_to_different_lines_merge_on_both_devices() {
    let (remote, mut a, mut b) = pair();
    a.write(
        "Garden/Plan.md",
        &PLAN.replace("tomatoes", "tomatoes, basil"),
    );
    b.write(
        "Garden/Plan.md",
        &PLAN.replace("- [ ] Trellis", "- [x] Trellis"),
    );
    a.sync();
    let rep = b.sync();
    assert_eq!(rep.merged, vec!["Garden/Plan.md"]);
    let both = "# Garden plan\n\nNorth bed: tomatoes, basil\nSouth bed: squash\nEast bed: herbs\n\n- [ ] Compost\n- [x] Trellis\n";
    assert_eq!(b.read("Garden/Plan.md").unwrap(), both);
    assert_eq!(remote.read("Garden/Plan.md").unwrap(), both);
    a.sync();
    assert_eq!(a.read("Garden/Plan.md").unwrap(), both);
    // Both inputs are kept.
    let rec = b
        .engine
        .store
        .last_merge("Garden/Plan.md")
        .unwrap()
        .unwrap();
    assert_eq!(rec.local, PLAN.replace("- [ ] Trellis", "- [x] Trellis"));
    assert_eq!(rec.remote, PLAN.replace("tomatoes", "tomatoes, basil"));
    assert!(b.engine.store.conflicts().unwrap().is_empty());
}

#[test]
fn a_clash_keeps_both_versions_on_both_devices() {
    let (remote, mut a, mut b) = pair();
    let mine = PLAN.replace("squash", "squash and beans");
    let theirs = PLAN.replace("squash", "zucchini only");
    a.write("Garden/Plan.md", &theirs);
    b.write("Garden/Plan.md", &mine);
    a.sync();
    let rep = b.sync();
    assert_eq!(rep.conflicts, vec!["Garden/Plan.md"]);
    let copy = b.engine.store.conflicts().unwrap()[0].copy.clone().unwrap();
    assert!(copy.starts_with("Garden/Plan (conflict 20"), "{copy}");
    // This computer's text stays in the note; the other is in the copy, on both sides.
    assert_eq!(b.read("Garden/Plan.md").unwrap(), mine);
    assert_eq!(b.read(&copy).unwrap(), theirs);
    assert_eq!(remote.read("Garden/Plan.md").unwrap(), mine);
    assert_eq!(remote.read(&copy).unwrap(), theirs);
    a.sync();
    assert_eq!(a.files(), b.files());
    let c = &b.engine.store.conflicts().unwrap()[0];
    assert_eq!(c.kind, ConflictKind::Edited);
    assert_eq!(
        (c.base.as_str(), c.local.as_str(), c.remote.as_str()),
        (PLAN, mine.as_str(), theirs.as_str())
    );
    // Nothing left to do on either side.
    assert!(a.sync().is_empty());
    assert!(b.sync().is_empty());
}

#[test]
fn edited_here_and_deleted_there_comes_back_and_is_flagged() {
    let (remote, mut a, mut b) = pair();
    a.remove("Garden/Plan.md");
    a.sync();
    assert!(remote.read("Garden/Plan.md").is_none());
    let edited = PLAN.replace("herbs", "mint");
    b.write("Garden/Plan.md", &edited);
    let rep = b.sync();
    assert_eq!(rep.conflicts, vec!["Garden/Plan.md"]);
    assert_eq!(remote.read("Garden/Plan.md").unwrap(), edited);
    assert_eq!(
        b.engine.store.conflicts().unwrap()[0].kind,
        ConflictKind::DeletedRemotely
    );
    a.sync();
    assert_eq!(a.read("Garden/Plan.md").unwrap(), edited);
}

#[test]
fn deleted_here_and_edited_there_comes_back_and_is_flagged() {
    let (_r, mut a, mut b) = pair();
    let edited = PLAN.replace("herbs", "mint");
    a.write("Garden/Plan.md", &edited);
    a.sync();
    b.remove("Garden/Plan.md");
    let rep = b.sync();
    assert_eq!(rep.conflicts, vec!["Garden/Plan.md"]);
    assert_eq!(b.read("Garden/Plan.md").unwrap(), edited);
    assert_eq!(
        b.engine.store.conflicts().unwrap()[0].kind,
        ConflictKind::DeletedLocally
    );
}

#[test]
fn a_delete_there_moves_the_file_to_recently_deleted_here() {
    let (remote, mut a, mut b) = pair();
    a.remove("Garden/Plan.md");
    assert_eq!(a.sync().deleted_remote, vec!["Garden/Plan.md"]);
    assert!(remote.paths().is_empty());
    assert_eq!(b.sync().trashed, vec!["Garden/Plan.md"]);
    assert_eq!(b.read("Garden/Plan.md"), None);
    assert_eq!(b.trash(), vec!["Plan.md"]);
}

#[test]
fn a_rename_here_is_a_move_there() {
    let (remote, mut a, mut b) = pair();
    fs::rename(
        a.vault.join("Garden/Plan.md"),
        a.vault.join("Garden/Beds.md"),
    )
    .unwrap();
    let rep = a.sync();
    assert_eq!(
        rep.renamed,
        vec![("Garden/Plan.md".to_string(), "Garden/Beds.md".to_string())]
    );
    assert!(rep.uploaded.is_empty());
    assert_eq!(remote.paths(), vec!["Garden/Beds.md"]);
    b.sync();
    assert_eq!(b.files().keys().collect::<Vec<_>>(), vec!["Garden/Beds.md"]);
}

#[test]
fn both_renamed_to_different_names_keeps_both() {
    let (remote, mut a, mut b) = pair();
    fs::rename(
        a.vault.join("Garden/Plan.md"),
        a.vault.join("Garden/Beds.md"),
    )
    .unwrap();
    fs::rename(
        b.vault.join("Garden/Plan.md"),
        b.vault.join("Garden/Spring.md"),
    )
    .unwrap();
    a.sync();
    b.sync();
    a.sync();
    let want: BTreeMap<String, String> = [
        ("Garden/Beds.md".to_string(), PLAN.to_string()),
        ("Garden/Spring.md".to_string(), PLAN.to_string()),
    ]
    .into();
    assert_eq!(a.files(), want);
    assert_eq!(b.files(), want);
    assert_eq!(remote_files(&remote), want);
}

#[test]
fn a_move_there_and_an_edit_here_keeps_both() {
    // WebDAV has no file ids: the move looks like a delete and a new file.
    let (remote, mut a, mut b) = pair();
    fs::rename(
        a.vault.join("Garden/Plan.md"),
        a.vault.join("Garden/Beds.md"),
    )
    .unwrap();
    a.sync();
    let edited = PLAN.replace("herbs", "mint");
    b.write("Garden/Plan.md", &edited);
    b.sync();
    assert_eq!(b.read("Garden/Beds.md").unwrap(), PLAN);
    assert_eq!(b.read("Garden/Plan.md").unwrap(), edited);
    assert_eq!(remote.read("Garden/Plan.md").unwrap(), edited);
}

#[test]
fn binary_files_changed_on_both_sides_keep_both() {
    let remote = MemoryRemote::new();
    let (mut a, mut b) = (Device::new(&remote), Device::new(&remote));
    a.write("attachments/map.png", "v1");
    a.sync();
    b.sync();
    a.write("attachments/map.png", "va");
    b.write("attachments/map.png", "vb");
    a.sync();
    assert_eq!(b.sync().conflicts, vec!["attachments/map.png"]);
    let names: Vec<String> = remote.paths();
    assert_eq!(names.len(), 2);
    assert!(
        names[0].starts_with("attachments/map (conflict 20") && names[0].ends_with(".png"),
        "{names:?}"
    );
    assert_eq!(remote.read("attachments/map.png").unwrap(), "vb");
    assert_eq!(remote.read(&names[0]).unwrap(), "va");
}

#[test]
fn notes_that_are_not_text_or_too_large_keep_both() {
    let (remote, mut a, mut b) = pair();
    let big = format!("{}\n{}", PLAN, "x".repeat(1_000_001));
    a.write("Garden/Plan.md", &big.replace("tomatoes", "peppers"));
    b.write("Garden/Plan.md", &big.replace("squash", "beans"));
    a.sync();
    assert_eq!(b.sync().conflicts, vec!["Garden/Plan.md"]);
    assert_eq!(remote.paths().len(), 2);

    let (remote, mut a, mut b) = pair();
    fs::write(a.vault.join("Garden/Plan.md"), b"North \xff bed\n").unwrap();
    b.write("Garden/Plan.md", "South bed\n");
    a.sync();
    assert_eq!(b.sync().conflicts, vec!["Garden/Plan.md"]);
    assert_eq!(remote.paths().len(), 2);
}

#[test]
fn offline_changes_wait_and_go_up_later() {
    let (remote, mut a, mut b) = pair();
    remote.set_offline(true);
    a.write("Garden/Plan.md", &PLAN.replace("herbs", "mint"));
    a.write("Garden/New.md", "seeds\n");
    match a.engine.sync() {
        Err(Error::Remote(notes_sync::provider::Error::Offline(_))) => {}
        other => panic!("{other:?}"),
    }
    assert_eq!(
        a.engine.pending().unwrap(),
        vec!["Garden/New.md", "Garden/Plan.md"]
    );
    // The queue survives a restart: it is the difference between the files and the database.
    a.restart();
    assert_eq!(a.engine.pending().unwrap().len(), 2);
    remote.set_offline(false);
    a.sync();
    assert!(a.engine.pending().unwrap().is_empty());
    b.sync();
    assert_eq!(b.read("Garden/New.md").as_deref(), Some("seeds\n"));
}

#[test]
fn a_dropped_connection_mid_run_loses_nothing() {
    for n in 0..8 {
        let (remote, mut a, mut b) = pair();
        a.write("Garden/Plan.md", &PLAN.replace("tomatoes", "peppers"));
        a.write("Garden/One.md", "one\n");
        b.write("Garden/Plan.md", &PLAN.replace("herbs", "mint"));
        b.write("Garden/Two.md", "two\n");
        a.sync();
        remote.fail_call(n);
        let _ = b.engine.sync();
        remote.clear_failure();
        b.sync();
        a.sync();
        let both = PLAN.replace("tomatoes", "peppers").replace("herbs", "mint");
        assert_eq!(a.read("Garden/Plan.md").unwrap(), both, "drop at call {n}");
        assert_eq!(a.files(), b.files(), "drop at call {n}");
        assert_eq!(a.files().len(), 3, "drop at call {n}");
    }
}

#[test]
fn undo_puts_back_this_computers_version_and_keeps_the_other_as_a_conflict() {
    let (remote, mut a, mut b) = pair();
    let theirs = PLAN.replace("tomatoes", "tomatoes, basil");
    let mine = PLAN.replace("- [ ] Trellis", "- [x] Trellis");
    a.write("Garden/Plan.md", &theirs);
    b.write("Garden/Plan.md", &mine);
    a.sync();
    b.sync();
    let copy = b.engine.undo_merge("Garden/Plan.md").unwrap().unwrap();
    assert_eq!(b.read("Garden/Plan.md").unwrap(), mine);
    assert_eq!(b.read(&copy).unwrap(), theirs);
    assert_eq!(
        b.engine.store.conflicts().unwrap()[0].copy.as_deref(),
        Some(copy.as_str())
    );
    b.sync();
    assert_eq!(remote.read("Garden/Plan.md").unwrap(), mine);
    assert_eq!(remote.read(&copy).unwrap(), theirs);
    // A second undo finds the note no longer holds the merge.
    assert_eq!(b.engine.undo_merge("Garden/Plan.md").unwrap(), None);
}

#[test]
fn resolving_a_conflict_writes_the_choice_and_removes_the_copy_everywhere() {
    let (remote, mut a, mut b) = pair();
    a.write("Garden/Plan.md", &PLAN.replace("squash", "zucchini"));
    b.write("Garden/Plan.md", &PLAN.replace("squash", "beans"));
    a.sync();
    b.sync();
    let copy = b.engine.store.conflicts().unwrap()[0].copy.clone().unwrap();
    let settled = PLAN.replace("squash", "zucchini and beans");
    let seen = notes_sync::engine::hash(PLAN.replace("squash", "beans").as_bytes());
    b.engine
        .resolve("Garden/Plan.md", Some(&settled), false, &seen)
        .unwrap();
    assert!(b.engine.store.conflicts().unwrap().is_empty());
    b.sync();
    a.sync();
    assert_eq!(remote.paths(), vec!["Garden/Plan.md"]);
    assert_eq!(a.read("Garden/Plan.md").unwrap(), settled);
    assert_eq!(a.read(&copy), None);
}

/// Changes of every kind on both devices, then device B syncs, stopped after `stop` writes (or not
/// at all), restarted, and synced to the end. Returns every file of both devices and the remote.
fn crash_run(stop: Option<usize>) -> (bool, [BTreeMap<String, String>; 3], Vec<String>) {
    let remote = MemoryRemote::new();
    let (mut a, mut b) = (Device::new(&remote), Device::new(&remote));
    a.write("Garden/Plan.md", PLAN);
    a.write("Garden/Clash.md", "one\ntwo\nthree\n");
    a.write("Home/Gone there.md", "old\n");
    a.write("Home/Gone here.md", "old\n");
    a.write("Home/Moved.md", "moving\n");
    a.write("Home/Edited there.md", "v1\n");
    a.write("attachments/pic.png", "p1");
    a.sync();
    b.sync();
    a.write("Garden/Plan.md", &PLAN.replace("tomatoes", "peppers"));
    a.write("Garden/Clash.md", "one\nTWO there\nthree\n");
    a.remove("Home/Gone there.md");
    a.write("Home/Edited there.md", "v2\n");
    a.write("Home/New there.md", "fresh\n");
    a.write("attachments/pic.png", "pa");
    a.sync();
    b.write(
        "Garden/Plan.md",
        &PLAN.replace("- [ ] Compost", "- [x] Compost"),
    );
    b.write("Garden/Clash.md", "one\nTWO here\nthree\n");
    b.remove("Home/Gone here.md");
    fs::rename(
        b.vault.join("Home/Moved.md"),
        b.vault.join("Home/Moved to.md"),
    )
    .unwrap();
    b.write("Home/New here.md", "mine\n");
    b.write("attachments/pic.png", "pb");
    b.engine.stop_after = stop;
    let stopped = matches!(b.engine.sync(), Err(Error::Stopped));
    b.restart();
    b.sync();
    a.sync();
    b.sync();
    (
        stopped,
        [a.files(), b.files(), remote_files(&remote)],
        b.trash(),
    )
}

#[test]
fn a_run_stopped_after_any_write_recovers_without_loss_or_duplicates() {
    let (stopped, want, want_trash) = crash_run(None);
    assert!(!stopped);
    assert_eq!(want[0], want[1]);
    assert_eq!(want[1], want[2]);
    // The finished state, written out by hand.
    let plan = PLAN
        .replace("tomatoes", "peppers")
        .replace("- [ ] Compost", "- [x] Compost");
    let names: Vec<&str> = want[0].keys().map(String::as_str).collect();
    assert_eq!(names.len(), 9, "{names:?}");
    assert_eq!(want[0]["Garden/Plan.md"], plan);
    assert_eq!(want[0]["Garden/Clash.md"], "one\nTWO here\nthree\n");
    let clash_copy = names
        .iter()
        .find(|n| n.starts_with("Garden/Clash (conflict "))
        .unwrap();
    assert_eq!(want[0][*clash_copy], "one\nTWO there\nthree\n");
    assert_eq!(want[0]["Home/Edited there.md"], "v2\n");
    assert_eq!(want[0]["Home/Moved to.md"], "moving\n");
    assert_eq!(want[0]["Home/New here.md"], "mine\n");
    assert_eq!(want[0]["Home/New there.md"], "fresh\n");
    assert_eq!(want[0]["attachments/pic.png"], "pb");
    let pic_copy = names
        .iter()
        .find(|n| n.starts_with("attachments/pic (conflict "))
        .unwrap();
    assert_eq!(want[0][*pic_copy], "pa");
    assert_eq!(want_trash, vec!["Gone there.md"]);
    let mut stops = 0;
    for n in 0.. {
        let (stopped, got, trash) = crash_run(Some(n));
        if !stopped {
            break;
        }
        stops += 1;
        assert_eq!(got, want, "stopped after {n} writes");
        assert_eq!(trash, want_trash, "stopped after {n} writes");
    }
    assert!(stops > 20, "only {stops} stopping points");
}

#[test]
fn two_forms_of_one_name_are_not_called_a_difference_in_case() {
    let (remote, a, _) = pair();
    let mut a = a;
    let (composed, decomposed) = ("Caf\u{e9}.md", "Cafe\u{301}.md");
    a.write(composed, "composed\n");
    a.write(decomposed, "decomposed\n");
    a.sync();
    // As a server that stores one form keeps it.
    remote.remove(decomposed);
    let r = a.sync();
    assert_eq!(r.failed.len(), 2, "{r:?}");
    for (_, why) in &r.failed {
        assert_eq!(
            why,
            "another note has the same name written another way, and the server keeps one"
        );
    }
}
