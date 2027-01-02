//! Questions and dialogs: nothing is lost by a key, a second click or closing the window.

use cosmic::Application;
use cosmic::iced::core::keyboard::{Key, Modifiers, key::Named};
use cosmic::iced::keyboard::key::Physical;
use notes_sync::MemoryRemote;

use super::sync_tests::with_account;
use super::tests::{app, put, read};
use super::*;

fn press(app: &mut App, k: Named, captured: bool) {
    let _ = app.update(Message::Key {
        key: Key::Named(k),
        physical: Physical::Unidentified(cosmic::iced::keyboard::key::NativeCode::Unidentified),
        modifiers: Modifiers::empty(),
        captured,
    });
}

/// Two notes in Recently deleted, with the view open.
fn two_in_the_trash(app: &mut App) {
    let _ = app.update(Message::Select("Garden/Plan.md".into()));
    let _ = app.update(Message::Menu(MenuAction::DeleteNote));
    let _ = app.update(Message::Select("Home/Paint colors.md".into()));
    let _ = app.update(Message::Menu(MenuAction::DeleteNote));
    let _ = app.update(Message::Nav(Nav::Trash));
}

#[test]
fn delete_for_good_asks_first_and_escape_keeps_the_note() {
    let (dir, mut app) = app();
    two_in_the_trash(&mut app);
    let _ = app.update(Message::TrashSelect("Plan.md".into()));
    let _ = app.update(Message::TrashPurge);
    assert!(dir.path().join(".trash/Plan.md").exists());
    assert!(app.dialog().is_some());
    press(&mut app, Named::Escape, false);
    assert!(app.dialog().is_none());
    assert_eq!(app.vault.trash_count(), 2);

    let _ = app.update(Message::TrashPurge);
    let _ = app.update(Message::TrashEmpty);
    assert!(!dir.path().join(".trash/Plan.md").exists());
    assert!(dir.path().join(".trash/Paint colors.md").exists());
}

#[test]
fn emptying_deletes_only_the_notes_the_question_counted() {
    let (dir, mut app) = app();
    two_in_the_trash(&mut app);
    let _ = app.update(Message::TrashAskEmpty);
    assert_eq!(app.vault.trash_count(), 2);
    // Arrives while the question is up, as from a sync.
    put(dir.path(), ".trash/Late.md", "late\n", 0);
    let _ = app.update(Message::TrashEmpty);
    assert_eq!(read(&dir, ".trash/Late.md"), "late\n");
    assert_eq!(app.vault.trash_count(), 1);
    assert!(app.dialog().is_none());
}

fn rename_to(app: &mut App, name: &str) {
    let _ = app.update(Message::Menu(MenuAction::Rename));
    let _ = app.update(Message::RenameInput(name.into()));
    let _ = app.update(Message::RenameSubmit);
}

#[test]
fn a_rename_renames_the_note_it_was_asked_for() {
    let (dir, mut app) = app();
    let _ = app.update(Message::Menu(MenuAction::Rename));
    let _ = app.update(Message::RenameInput("Wall".into()));
    // The note goes while the dialog is up and another one opens.
    std::fs::remove_file(dir.path().join("Home/Kitchen.md")).expect("remove");
    let _ = app.update(Message::Fs(vec![dir.path().join("Home/Kitchen.md")]));
    let _ = app.update(Message::RenameSubmit);
    assert!(dir.path().join("Home/Paint colors.md").exists());
    assert!(!dir.path().join("Home/Wall.md").exists());
    assert!(!dir.path().join("Garden/Wall.md").exists());
}

#[test]
fn undoing_a_rename_the_note_has_moved_on_from_changes_no_file() {
    let (dir, mut app) = app();
    put(dir.path(), "Links.md", "[[Kitchen]]\n", 0);
    let _ = app.update(Message::Fs(vec![dir.path().join("Links.md")]));
    let _ = app.update(Message::Select("Home/Kitchen.md".into()));
    rename_to(&mut app, "Cooking");
    let first = app.x.renames.last().expect("first").0;
    std::fs::rename(
        dir.path().join("Home/Cooking.md"),
        dir.path().join("Home/Moved.md"),
    )
    .expect("move");
    let _ = app.update(Message::UndoRename(first));
    assert_eq!(read(&dir, "Links.md"), "[[Cooking]]\n");
}

fn synced() -> (tempfile::TempDir, App, MemoryRemote) {
    let (dir, mut app) = app();
    let remote = MemoryRemote::new();
    with_account(&mut app, &dir, &remote);
    (dir, app, remote)
}

fn db(app: &App, dir: &tempfile::TempDir) -> std::path::PathBuf {
    crate::syncing::Account {
        drive: false,
        url: app.config.sync_url.clone(),
        user: app.config.sync_user.clone(),
        vault: dir.path().to_path_buf(),
    }
    .db_path()
}

#[test]
fn a_removed_account_comes_back_with_undo() {
    let (dir, mut app, _remote) = synced();
    let db = db(&app, &dir);
    let _ = app.update(Message::Menu(MenuAction::Settings));
    assert!(app.x.drawer.is_some());
    let _ = app.update(Message::Sync(SyncMsg::AccountRemove));
    assert!(app.x.drawer.is_none(), "the drawer would hide Undo");
    assert!(app.account().is_none());
    assert!(app.s.status.is_none());
    assert!(db.exists(), "kept while Undo is offered");
    let seq = app.x.removing.as_ref().expect("pending").seq;

    let _ = app.update(Message::Sync(SyncMsg::AccountRemoveUndo));
    assert!(app.account().is_some());
    let _ = app.update(Message::Sync(SyncMsg::AccountRemoveDue(seq)));
    assert!(app.account().is_some(), "an undone removal never happens");
    assert!(db.exists());
    assert!(app.x.forgotten.is_empty());
}

/// Starts a run off the window's thread. It goes on for as long as the returned task is held,
/// and its end is reported by hand.
fn run_in_progress(app: &mut App) -> (Task<Message>, u64) {
    app.s.inline = false;
    let run = app.start_sync();
    (run, app.s.running.expect("running"))
}

fn remove_and_expire(app: &mut App) {
    let _ = app.update(Message::Sync(SyncMsg::AccountRemove));
    let seq = app.x.removing.as_ref().expect("pending").seq;
    let _ = app.update(Message::Sync(SyncMsg::AccountRemoveDue(seq)));
}

fn gone_soon(path: &std::path::Path) -> bool {
    for _ in 0..250 {
        if !path.exists() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    false
}

#[test]
fn connecting_again_waits_until_the_old_state_is_gone() {
    let (dir, mut app, remote) = synced();
    let db = db(&app, &dir);
    let url = app.config.sync_url.clone();
    let (run_task, _) = run_in_progress(&mut app);
    remove_and_expire(&mut app);
    app.s.inline = true;
    app.config.sync_url = url;
    app.config.sync_user = "kit".into();
    app.config.sync_vault = dir.path().to_string_lossy().into_owned();
    let _ = app.sync_with(Box::new(remote.clone()));
    assert!(app.s.engine.is_none(), "the old run still holds the files");
    drop(run_task);
    assert!(gone_soon(&db));
    // The deleting thread may still be between the last file and its end.
    for _ in 0..250 {
        let _ = app.sync_with(Box::new(remote.clone()));
        if app.s.engine.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(app.s.engine.is_some());
    assert!(db.exists());
}
