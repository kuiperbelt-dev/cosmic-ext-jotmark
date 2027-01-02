//! What must not lose a note with Google Drive as the remote.

mod drivestub;

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

use drivestub::{NotesDrive, Stub};
use notes_sync::drive::Drive;
use notes_sync::engine::Error;
use notes_sync::{Engine, Store, provider};

fn device(dir: &tempfile::TempDir, name: &str, stub: &Stub) -> (PathBuf, Engine<Drive>) {
    let v = dir.path().join(name);
    fs::create_dir_all(&v).unwrap();
    let store = Store::open(&dir.path().join(format!("{name}.db"))).unwrap();
    (v.clone(), Engine::new(&v, store, stub.drive()))
}

fn read(path: PathBuf) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

/// The text of every note in a folder, sorted.
fn notes(v: &PathBuf) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(v)
        .unwrap()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "md"))
        .map(|e| read(e.path()))
        .collect();
    out.sort();
    out
}

#[test]
fn edits_on_both_sides_are_both_kept() {
    let (d, stub) = (tempfile::tempdir().unwrap(), Stub::start());
    let ((va, mut a), (vb, mut b)) = (device(&d, "a", &stub), device(&d, "b", &stub));
    fs::write(va.join("Plan.md"), "Friday\n").unwrap();
    a.sync().unwrap();
    b.sync().unwrap();
    fs::write(va.join("Plan.md"), "Saturday\n").unwrap();
    fs::write(vb.join("Plan.md"), "Sunday\n").unwrap();
    a.sync().unwrap();
    b.sync().unwrap();
    a.sync().unwrap();
    assert_eq!(notes(&va), ["Saturday\n", "Sunday\n"]);
    assert_eq!(notes(&vb), ["Saturday\n", "Sunday\n"]);
}

#[test]
fn a_save_between_the_check_and_the_write_is_kept() {
    let (d, stub) = (tempfile::tempdir().unwrap(), Stub::start());
    let (va, mut a) = device(&d, "a", &stub);
    fs::write(va.join("Plan.md"), "Friday\n").unwrap();
    a.sync().unwrap();
    fs::write(va.join("Plan.md"), "Saturday\n").unwrap();
    stub.state().race = Some(("Plan.md".into(), "Sunday\n".into()));
    a.sync().unwrap();
    a.sync().unwrap();
    assert_eq!(stub.state().race, None);
    assert_eq!(notes(&va), ["Saturday\n", "Sunday\n"]);
}

#[test]
fn a_note_left_out_of_a_listing_is_not_taken_as_deleted() {
    let (d, stub) = (tempfile::tempdir().unwrap(), Stub::start());
    let (va, mut a) = device(&d, "a", &stub);
    fs::write(va.join("Plan.md"), "Friday\n").unwrap();
    fs::write(va.join("Other.md"), "other\n").unwrap();
    a.sync().unwrap();
    // The app starts again, with the ids it had saved.
    let ids = a.remote.ids().clone();
    drop(a);
    let (_, mut a) = device(&d, "a", &stub);
    a.remote.set_ids(ids);
    stub.state().left_out = Some("Plan.md".into());
    stub.touch();
    a.sync().unwrap();
    assert_eq!(stub.state().left_out, None);
    assert_eq!(read(va.join("Plan.md")), "Friday\n");
}

#[test]
fn a_second_computer_finds_the_folder_under_another_name() {
    let (d, stub) = (tempfile::tempdir().unwrap(), Stub::start());
    let ((va, mut a), (vb, mut b)) = (device(&d, "a", &stub), device(&d, "b", &stub));
    fs::write(va.join("Plan.md"), "Friday\n").unwrap();
    let written = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let plan = fs::File::options().write(true).open(va.join("Plan.md"));
    plan.unwrap().set_modified(written).unwrap();
    a.sync().unwrap();
    stub.rename("Jotmark", "My notes");
    b.sync().unwrap();
    assert_eq!(read(vb.join("Plan.md")), "Friday\n");
    let there = fs::metadata(vb.join("Plan.md")).unwrap().modified();
    assert_eq!(there.unwrap(), written);
    assert!(b.sync().unwrap().is_empty());
    assert_eq!(stub.count("Jotmark"), 0);
}

#[test]
fn two_files_of_one_name_both_arrive() {
    let (d, stub) = (tempfile::tempdir().unwrap(), Stub::start());
    let (va, mut a) = device(&d, "a", &stub);
    fs::write(va.join("Plan.md"), "first\n").unwrap();
    a.sync().unwrap();
    stub.add_twin("Plan.md", "second\n");
    a.sync().unwrap();
    assert_eq!(read(va.join("Plan.md")), "first\n");
    assert_eq!(read(va.join("Plan (1).md")), "second\n");
    assert_eq!(stub.read("Plan.md"), ["first\n"]);
    assert_eq!(stub.read("Plan (1).md"), ["second\n"]);
}

#[test]
fn a_note_trashed_on_drive_goes_to_the_local_trash() {
    let (d, stub) = (tempfile::tempdir().unwrap(), Stub::start());
    let (va, mut a) = device(&d, "a", &stub);
    fs::write(va.join("Plan.md"), "Friday\n").unwrap();
    fs::write(va.join("Other.md"), "other\n").unwrap();
    a.sync().unwrap();
    stub.trash("Plan.md");
    a.sync().unwrap();
    assert!(!va.join("Plan.md").exists());
    assert_eq!(read(va.join(".trash/Plan.md")), "Friday\n");
}

#[test]
fn many_notes_gone_from_drive_wait_for_a_yes() {
    let (d, stub) = (tempfile::tempdir().unwrap(), Stub::start());
    let (va, mut a) = device(&d, "a", &stub);
    for i in 0..10 {
        fs::write(va.join(format!("Note {i}.md")), format!("note {i}\n")).unwrap();
    }
    a.sync().unwrap();
    for i in 0..8 {
        stub.trash(&format!("Note {i}.md"));
    }
    assert!(matches!(a.sync(), Err(Error::Deletions(_))));
    assert_eq!(notes(&va).len(), 10);
}

#[test]
fn an_upload_that_stops_halfway_changes_nothing() {
    let (d, stub) = (tempfile::tempdir().unwrap(), Stub::start());
    let (va, mut a) = device(&d, "a", &stub);
    fs::write(va.join("Plan.md"), "Friday\n").unwrap();
    a.sync().unwrap();
    fs::write(va.join("Plan.md"), "Saturday and Sunday\n").unwrap();
    stub.state().cut_upload = true;
    assert!(matches!(
        a.sync(),
        Err(Error::Remote(provider::Error::Offline(_)))
    ));
    assert_eq!(stub.read("Plan.md"), ["Friday\n"]);
    a.sync().unwrap();
    assert_eq!(stub.read("Plan.md"), ["Saturday and Sunday\n"]);
    assert_eq!(notes(&va), ["Saturday and Sunday\n"]);
}

#[test]
fn a_listing_of_several_pages_is_read_whole() {
    let (d, stub) = (tempfile::tempdir().unwrap(), Stub::start());
    let ((va, mut a), (vb, mut b)) = (device(&d, "a", &stub), device(&d, "b", &stub));
    for i in 0..7 {
        fs::write(va.join(format!("Note {i}.md")), format!("note {i}\n")).unwrap();
    }
    a.sync().unwrap();
    stub.state().page_size = 3;
    b.sync().unwrap();
    assert_eq!(notes(&vb).len(), 7);
    a.sync().unwrap();
    assert_eq!(notes(&va).len(), 7);
}

#[test]
fn an_expired_access_token_is_renewed() {
    let (d, stub) = (tempfile::tempdir().unwrap(), Stub::start());
    let (va, mut a) = device(&d, "a", &stub);
    stub.state().refused_tokens = 1;
    fs::write(va.join("Plan.md"), "Friday\n").unwrap();
    a.sync().unwrap();
    assert_eq!(stub.read("Plan.md"), ["Friday\n"]);
    assert_eq!(stub.state().tokens, 2);
}
