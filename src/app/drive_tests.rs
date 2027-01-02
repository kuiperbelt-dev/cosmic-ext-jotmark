//! Google Drive in the window, against the pretend Drive on this computer.

use super::sync_tests::sync;
use super::tests::{app, put, read};
use super::*;
use crate::syncing::{Secret, Status};

#[path = "../../crates/notes-sync/tests/drivestub/mod.rs"]
mod drivestub;
use drivestub::Stub;

/// Writes of a first run before it stops: two notes are up, not all.
const STOP: usize = 4;

const NOTES: [&str; 3] = ["Garden/Plan.md", "Home/Kitchen.md", "Home/Paint colors.md"];

fn send(app: &mut App, m: SyncMsg) {
    let _ = app.update(Message::Sync(m));
}

/// Connect, and the browser's answer.
fn sign_in(app: &mut App) {
    send(app, SyncMsg::DriveConnect);
    let n = app.x.sign_ins;
    send(app, SyncMsg::DriveSignedIn(n, Ok(Secret("refresh".into()))));
}

/// The window is closed and opened again: the token comes out of the keyring.
fn reopen(app: &mut App) {
    app.s.engine = None;
    send(app, SyncMsg::PasswordLoaded(Some("refresh".into())));
}

fn connected(stub: &Stub) -> (tempfile::TempDir, App) {
    let (dir, mut app) = app();
    app.s.inline = true;
    // The saved settings are shared, and may hold the account of a test that runs beside this one.
    (app.config.sync_drive, app.config.sync_vault) = (false, String::new());
    app.x.google = Some(stub.google());
    sign_in(&mut app);
    assert!(matches!(app.s.status, Some(Status::Synced(_))));
    (dir, app)
}

fn all_kept(dir: &tempfile::TempDir, stub: &Stub) {
    for n in NOTES {
        assert!(dir.path().join(n).exists(), "{n} is here");
        let name = n.rsplit('/').next().unwrap_or(n);
        assert_eq!(stub.count(name), 1, "{n} is on Drive");
    }
}

#[test]
fn a_connected_drive_syncs_and_knows_its_files_after_a_restart() {
    let stub = Stub::start();
    let (dir, mut app) = connected(&stub);
    assert_eq!(app.x.stored, [("google-drive".into(), "refresh".into())]);
    all_kept(&dir, &stub);
    put(dir.path(), "New.md", "# New\n", 0);
    sync(&mut app);
    assert_eq!(stub.read("New.md"), ["# New\n"]);

    // A listing that lacks a note: only the saved id can ask for it.
    stub.state().left_out = Some("Kitchen.md".into());
    stub.touch();
    reopen(&mut app);
    assert_eq!(stub.state().left_out, None);
    assert!(dir.path().join("Home/Kitchen.md").exists());

    // The app ends in the middle of a first run, then starts again with the same gap.
    send(&mut app, SyncMsg::AccountRemove);
    let n = app.x.remove_seq;
    send(&mut app, SyncMsg::AccountRemoveDue(n));
    let second = Stub::start();
    app.x.google = Some(second.google());
    app.x.stop_after = Some(STOP);
    sign_in(&mut app);
    assert_eq!(second.count("Plan.md"), 1);
    assert_eq!(second.count("Paint colors.md"), 0);
    second.state().left_out = Some("Plan.md".into());
    second.touch();
    reopen(&mut app);
    assert_eq!(second.state().left_out, None);
    assert!(dir.path().join("Garden/Plan.md").exists());
}

#[test]
fn a_lost_sign_in_keeps_everything_and_a_new_one_goes_on() {
    let stub = Stub::start();
    let (dir, mut app) = connected(&stub);
    let db = app.account().expect("account").db_path();
    stub.state().revoked = true;
    reopen(&mut app);
    assert_eq!(app.s.status, Some(Status::SignIn));
    all_kept(&dir, &stub);
    put(dir.path(), "New.md", "# New\n", 0);
    let kitchen = read(&dir, "Home/Kitchen.md");

    stub.state().revoked = false;
    sign_in(&mut app);
    assert!(matches!(app.s.status, Some(Status::Synced(_))));
    assert_eq!(app.account().expect("account").db_path(), db);
    assert!(app.s.conflicts.is_empty() && app.s.ask.is_none());
    assert_eq!(stub.read("New.md"), ["# New\n"]);
    assert_eq!(read(&dir, "Home/Kitchen.md"), kitchen);
    all_kept(&dir, &stub);
}

#[test]
fn removing_the_drive_account_deletes_no_note() {
    let stub = Stub::start();
    let (dir, mut app) = connected(&stub);
    let db = app.account().expect("account").db_path();
    send(&mut app, SyncMsg::AccountRemove);
    let n = app.x.remove_seq;
    send(&mut app, SyncMsg::AccountRemoveDue(n));
    assert!(app.account().is_none() && !app.config.sync_drive);
    assert_eq!(app.x.forgotten, ["google-drive"]);
    assert!(!db.exists(), "the folder's id and the file ids go with it");
    all_kept(&dir, &stub);
}
