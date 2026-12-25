//! Which files a run takes for a rename or a move, on this computer and from the server, and that
//! every note survives the runs around one.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use notes_sync::engine::Error;
use notes_sync::provider::{self, Cond, Listing, Provider};
use notes_sync::{Engine, MemoryRemote, Report, Store};

struct Device<P: Provider = MemoryRemote> {
    _dir: tempfile::TempDir,
    vault: PathBuf,
    e: Engine<P>,
}

fn device_on<P: Provider>(remote: P) -> Device<P> {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    fs::create_dir_all(&vault).unwrap();
    let store = Store::open(&dir.path().join("sync.db")).unwrap();
    let e = Engine::new(&vault, store, remote);
    Device {
        _dir: dir,
        vault,
        e,
    }
}

fn device(remote: &MemoryRemote) -> Device {
    device_on(remote.clone())
}

impl<P: Provider> Device<P> {
    fn write(&self, rel: &str, text: &str) {
        let p = self.vault.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn mv(&self, from: &str, to: &str) {
        let to = self.vault.join(to);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::rename(self.vault.join(from), to).unwrap();
    }

    fn rm(&self, rel: &str) {
        fs::remove_file(self.vault.join(rel)).unwrap();
    }

    fn read(&self, rel: &str) -> Option<String> {
        fs::read_to_string(self.vault.join(rel)).ok()
    }

    fn sync(&mut self) -> Report {
        self.e.sync().expect("sync")
    }

    /// Notes by path, hidden files and folders left out.
    fn notes(&self) -> BTreeMap<String, String> {
        fn walk(dir: &Path, rel: &str, out: &mut BTreeMap<String, String>) {
            for e in fs::read_dir(dir).unwrap().flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    continue;
                }
                let r = if rel.is_empty() {
                    name
                } else {
                    format!("{rel}/{name}")
                };
                if e.path().is_dir() {
                    walk(&e.path(), &r, out);
                } else {
                    out.insert(r, fs::read_to_string(e.path()).unwrap());
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(&self.vault, "", &mut out);
        out
    }
}

fn on_server(remote: &MemoryRemote) -> BTreeMap<String, String> {
    remote
        .paths()
        .into_iter()
        .map(|p| {
            let text = remote.read(&p).unwrap();
            (p, text)
        })
        .collect()
}

fn text(i: usize) -> String {
    format!("# Day {i}\n\nfirst\n\nlast\n")
}

/// Two devices in step, each with `n` notes in `Trip` and one beside it.
fn pair(remote: &MemoryRemote, n: usize) -> (Device, Device) {
    let mut a = device(remote);
    for i in 0..n {
        a.write(&format!("Trip/Day {i}.md"), &text(i));
    }
    a.write("Keep.md", "kept\n");
    a.sync();
    let mut b = device(remote);
    b.sync();
    assert_eq!(b.notes(), a.notes());
    (a, b)
}

/// The notes of [`pair`] under another folder name.
fn under(folder: &str, n: usize) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = (0..n)
        .map(|i| (format!("{folder}/Day {i}.md"), text(i)))
        .collect();
    out.insert("Keep.md".into(), "kept\n".into());
    out
}

#[test]
fn two_new_files_like_one_missing_note_are_not_taken_for_a_move() {
    let remote = MemoryRemote::new();
    let (mut a, mut b) = pair(&remote, 1);
    a.mv("Trip/Day 0.md", "One/Day 0.md");
    a.write("Two/Day 0.md", &text(0));
    a.sync();
    assert_eq!(on_server(&remote), a.notes());
    assert_eq!(b.sync().renamed, vec![]);
    assert_eq!(b.notes(), a.notes());
}

/// `Work` and `Home`, each with a file of the same name holding `same`, and with `siblings` a file
/// of its own too; two devices in step.
fn twins(remote: &MemoryRemote, name: &str, same: &str, siblings: bool) -> (Device, Device) {
    let mut a = device(remote);
    for dir in ["Work", "Home"] {
        a.write(&format!("{dir}/{name}"), same);
        if siblings {
            a.write(
                &format!("{dir}/{dir} plan.md"),
                &format!("the {dir} plan\n"),
            );
        }
    }
    a.write("Keep.md", "kept\n");
    a.sync();
    let mut b = device(remote);
    b.sync();
    (a, b)
}

/// The three kinds of file that say nothing about which of two folders they came from.
const TWINS: [(&str, &str); 3] = [
    ("Index.md", "# Index\n\nsee the plan\n"),
    ("Index.md", ""),
    ("shot.png", "not really a picture"),
];

const EDIT: &str = "written into one of the two\n";

/// Where `EDIT` is, and that nothing else was lost.
fn edited_in(notes: &BTreeMap<String, String>) -> Vec<String> {
    notes
        .iter()
        .filter(|(_, t)| *t == EDIT)
        .map(|(p, _)| p.clone())
        .collect()
}

fn rename_both(d: &Device) {
    d.mv("Work", "Job");
    d.mv("Home", "House");
}

/// The server's copy was edited, the folders renamed here.
fn edited_on_the_server(edited: &str, name: &str, same: &str, siblings: bool) -> (Device, Report) {
    let remote = MemoryRemote::new();
    let (mut a, _b) = twins(&remote, name, same, siblings);
    remote.write(&format!("{edited}/{name}"), EDIT.as_bytes());
    rename_both(&a);
    let r = a.sync();
    a.sync();
    assert_eq!(on_server(&remote), a.notes(), "{edited} {name}");
    (a, r)
}

/// The folders renamed on the other computer, the file edited here.
fn edited_on_the_second(edited: &str, name: &str, same: &str, siblings: bool) -> Device {
    let remote = MemoryRemote::new();
    let (mut a, mut b) = twins(&remote, name, same, siblings);
    b.write(&format!("{edited}/{name}"), EDIT);
    rename_both(&a);
    a.sync();
    b.sync();
    b.sync();
    assert_eq!(on_server(&remote), b.notes(), "{edited} {name}");
    b
}

#[test]
fn an_edit_never_follows_a_guess_between_two_equal_files() {
    for (name, same) in TWINS {
        for edited in ["Work", "Home"] {
            // Nothing tells the two apart: the edit stays under its old name, listed where it was
            // edited on the other side.
            let (a, r) = edited_on_the_server(edited, name, same, false);
            let kept = format!("{edited}/{name}");
            assert_eq!(edited_in(&a.notes()), vec![kept.clone()], "{edited} {name}");
            assert_eq!(r.conflicts, vec![kept.clone()], "{edited} {name}");

            let b = edited_on_the_second(edited, name, same, false);
            assert_eq!(edited_in(&b.notes()), vec![kept], "{edited} {name}");
        }
    }
}

#[test]
fn the_folders_other_files_settle_which_of_two_equal_files_is_which() {
    for (name, same) in TWINS {
        for (edited, now) in [("Work", "Job"), ("Home", "House")] {
            let moved = format!("{now}/{name}");
            let (a, r) = edited_on_the_server(edited, name, same, true);
            assert_eq!(
                edited_in(&a.notes()),
                vec![moved.clone()],
                "{edited} {name}"
            );
            assert_eq!(r.conflicts, Vec::<String>::new(), "{edited} {name}");
            assert_eq!(a.notes().len(), 5, "{edited} {name}");

            let b = edited_on_the_second(edited, name, same, true);
            assert_eq!(edited_in(&b.notes()), vec![moved], "{edited} {name}");
            assert_eq!(b.notes().len(), 5, "{edited} {name}");
        }
    }
}

#[test]
fn an_unchanged_local_rename_pairs_equal_files_as_it_always_did() {
    let remote = MemoryRemote::new();
    let (mut a, _b) = twins(&remote, "Index.md", "same\n", false);
    rename_both(&a);
    assert_eq!(a.sync().renamed.len(), 2);
    assert_eq!(on_server(&remote), a.notes());
}

#[test]
fn a_move_stopped_anywhere_with_an_edit_waiting_keeps_the_edit() {
    for n in 0.. {
        let remote = MemoryRemote::new();
        let (mut a, mut b) = pair(&remote, 8);
        b.write("Trip/Day 7.md", EDIT);
        a.mv("Trip", "Journey");
        a.sync();
        let stopped = stopped_at(&mut b, n);
        b.sync();
        b.sync();
        // In its new place, or with the other version beside it in a conflict copy.
        assert!(
            !edited_in(&b.notes()).is_empty(),
            "stop {n}: {:?}",
            b.notes()
        );
        assert_eq!(on_server(&remote), b.notes(), "stop {n}");
        if edited_in(&b.notes()) != ["Journey/Day 7.md"] {
            assert!(!b.e.store.conflicts().unwrap().is_empty(), "stop {n}");
        }
        if !stopped {
            break;
        }
    }
}

#[test]
fn fifty_notes_deleted_and_fifty_others_new_still_asks() {
    let remote = MemoryRemote::new();
    let (mut a, mut b) = pair(&remote, 50);
    for i in 0..50 {
        a.rm(&format!("Trip/Day {i}.md"));
        a.write(&format!("Journey/Day {i}.md"), &format!("another {i}\n"));
    }
    let Err(Error::Deletions(d)) = a.e.sync() else {
        panic!("deletions on the server must ask");
    };
    assert_eq!(d.remote.len(), 50);
    a.e.allow_deletions(d);
    a.sync();
    let Err(Error::Deletions(d)) = b.e.sync() else {
        panic!("deletions here must ask");
    };
    assert_eq!(d.local.len(), 50);
    assert_eq!(b.notes(), under("Trip", 50));
}

/// The server, where another device saves a note just before it is first moved.
struct SavedMeanwhile {
    server: MemoryRemote,
    text: Option<&'static str>,
}

impl Provider for SavedMeanwhile {
    fn list(&mut self, token: Option<&str>) -> provider::Result<Option<Listing>> {
        self.server.list(token)
    }
    fn get(&mut self, path: &str) -> provider::Result<(Vec<u8>, String)> {
        self.server.get(path)
    }
    fn put(&mut self, path: &str, data: &[u8], cond: &Cond) -> provider::Result<String> {
        self.server.put(path, data, cond)
    }
    fn delete(&mut self, path: &str, cond: &Cond) -> provider::Result<()> {
        self.server.delete(path, cond)
    }
    fn rename(&mut self, from: &str, to: &str, etag: &str) -> provider::Result<String> {
        if let Some(t) = self.text.take() {
            self.server.write(from, t.as_bytes());
        }
        self.server.rename(from, to, etag)
    }
}

#[test]
fn a_note_saved_on_the_server_while_it_is_moved_is_kept_once() {
    let remote = MemoryRemote::new();
    let mut a = device_on(SavedMeanwhile {
        server: remote.clone(),
        text: None,
    });
    a.write("Trip/Day 0.md", &text(0));
    a.write("Keep.md", "kept\n");
    a.sync();
    a.mv("Trip/Day 0.md", "Journey/Day 0.md");
    a.e.remote.text = Some("saved meanwhile\n");
    a.sync();
    a.sync();
    assert_eq!(on_server(&remote), a.notes());
    assert_eq!(
        a.read("Journey/Day 0.md").as_deref(),
        Some("saved meanwhile\n")
    );
    assert_eq!(a.read("Trip/Day 0.md"), None);
}

#[test]
fn a_note_edited_here_and_moved_there_is_moved_with_its_edit() {
    let remote = MemoryRemote::new();
    let (mut a, mut b) = pair(&remote, 8);
    b.write("Trip/Day 7.md", "edited on the second computer\n");
    a.mv("Trip", "Journey");
    a.sync();
    b.sync();
    b.sync();
    let mut want = under("Journey", 8);
    want.insert(
        "Journey/Day 7.md".into(),
        "edited on the second computer\n".into(),
    );
    assert_eq!(b.notes(), want);
    assert_eq!(on_server(&remote), want);
}

#[test]
fn a_move_from_the_server_never_writes_over_a_file() {
    let remote = MemoryRemote::new();
    let (mut a, mut b) = pair(&remote, 1);
    b.write("Journey/Day 0.md", "already here\n");
    a.mv("Trip", "Journey");
    a.sync();
    b.sync();
    b.sync();
    let all: Vec<String> = b.notes().into_values().collect();
    assert!(all.contains(&text(0)), "{all:?}");
    assert!(all.iter().any(|t| t == "already here\n"), "{all:?}");
    assert_eq!(on_server(&remote), b.notes());
}

/// Syncs `d` with a stop before the write after `n`; `false` once the run is not stopped.
fn stopped_at(d: &mut Device, n: usize) -> bool {
    d.e.stop_after = Some(n);
    let r = d.e.sync();
    d.e.stop_after = None;
    match r {
        Err(Error::Stopped) => true,
        r => {
            r.expect("sync");
            false
        }
    }
}

#[test]
fn a_folder_rename_stopped_anywhere_ends_right() {
    for n in 0.. {
        let remote = MemoryRemote::new();
        let (mut a, mut b) = pair(&remote, 8);
        a.mv("Trip", "Journey");
        let stopped = stopped_at(&mut a, n);
        a.sync();
        a.sync();
        assert_eq!(on_server(&remote), under("Journey", 8), "stop {n}");
        assert_eq!(a.notes(), under("Journey", 8), "stop {n}");
        b.sync();
        assert_eq!(b.notes(), under("Journey", 8), "stop {n}");
        if !stopped {
            break;
        }
    }
}

#[test]
fn a_folder_move_stopped_anywhere_on_the_other_computer_ends_right() {
    for n in 0.. {
        let remote = MemoryRemote::new();
        let (mut a, mut b) = pair(&remote, 8);
        a.mv("Trip", "Journey");
        a.sync();
        let stopped = stopped_at(&mut b, n);
        b.sync();
        b.sync();
        assert_eq!(b.notes(), under("Journey", 8), "stop {n}");
        assert_eq!(on_server(&remote), under("Journey", 8), "stop {n}");
        if !stopped {
            break;
        }
    }
}

#[test]
fn renames_of_case_unicode_form_and_nesting_leave_every_note_once() {
    for (from, to) in [
        ("Trip", "trip"),
        ("Trip", "Home/Trip"),
        ("Caf\u{e9}", "Cafe\u{301}"),
    ] {
        let remote = MemoryRemote::new();
        let (mut a, mut b) = pair(&remote, 8);
        if from != "Trip" {
            a.mv("Trip", from);
            a.sync();
            b.sync();
        }
        a.mv(from, to);
        a.sync();
        a.sync();
        b.sync();
        b.sync();
        for d in [&a, &b] {
            let mut texts: Vec<String> = d.notes().into_values().collect();
            let mut want: Vec<String> = under("Trip", 8).into_values().collect();
            texts.sort();
            want.sort();
            assert_eq!(texts, want, "{from} to {to}");
        }
        assert_eq!(on_server(&remote).len(), 9, "{from} to {to}");
    }
}

#[test]
fn both_computers_renaming_the_same_folder_leaves_every_note_once() {
    for theirs in ["Journey", "Voyage"] {
        let remote = MemoryRemote::new();
        let (mut a, mut b) = pair(&remote, 50);
        a.mv("Trip", "Journey");
        b.mv("Trip", theirs);
        a.sync();
        b.sync();
        a.sync();
        // The name that reached the server first stands.
        assert_eq!(on_server(&remote), under("Journey", 50), "{theirs}");
        assert_eq!(a.notes(), under("Journey", 50), "{theirs}");
        assert_eq!(b.notes(), under("Journey", 50), "{theirs}");
    }
}
