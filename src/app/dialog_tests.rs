//! Questions and dialogs: nothing is lost by a key, a second click or closing the window.

use cosmic::Application;
use cosmic::iced::core::keyboard::{Key, Modifiers, key::Named};
use cosmic::iced::keyboard::key::Physical;
use notes_sync::MemoryRemote;

use super::sync_tests::{remove_all_notes, sync, with_account};
use super::tests::{app, put, read};
use super::*;
use crate::syncing::{Fail, Outcome, Status};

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
    let _ = app.update(Message::DeleteNote);
    let _ = app.update(Message::Select("Home/Paint colors.md".into()));
    let _ = app.update(Message::DeleteNote);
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

#[test]
fn a_confirm_with_no_question_deletes_nothing() {
    let (_dir, mut app) = app();
    two_in_the_trash(&mut app);
    let _ = app.update(Message::TrashEmpty);
    assert_eq!(app.vault.trash_count(), 2);
    let _ = app.update(Message::TrashAskEmpty);
    let _ = app.update(Message::TrashKeep);
    let _ = app.update(Message::TrashEmpty);
    assert_eq!(app.vault.trash_count(), 2);
}

fn rename_to(app: &mut App, name: &str) {
    let _ = app.update(Message::Menu(MenuAction::Rename));
    let _ = app.update(Message::RenameInput(name.into()));
    let _ = app.update(Message::RenameSubmit);
}

#[test]
fn an_empty_name_renames_nothing_and_says_so() {
    let (dir, mut app) = app();
    for name in ["", "   ", ".md", " ... "] {
        rename_to(&mut app, name);
        assert_eq!(app.open_rel(), Some("Home/Kitchen.md"), "{name:?}");
        assert_eq!(
            app.x.rename_error.as_deref(),
            Some("Type a name."),
            "{name:?}"
        );
        assert!(app.x.rename_input.is_some());
        let _ = app.update(Message::RenameCancel);
    }
    assert!(!dir.path().join("Home/Untitled.md").exists());
}

#[test]
fn one_escape_closes_the_rename_dialog_and_one_closes_the_tags() {
    let (_dir, mut app) = app();
    let _ = app.update(Message::ToggleTags);
    let _ = app.update(Message::Menu(MenuAction::Rename));
    // The name field used the key press.
    press(&mut app, Named::Escape, true);
    assert!(app.x.rename_input.is_none());
    assert!(app.x.tags_open, "one thing at a time");
    press(&mut app, Named::Escape, true);
    assert!(!app.x.tags_open);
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
fn each_rename_toast_undoes_its_own_rename() {
    let (dir, mut app) = app();
    rename_to(&mut app, "Cooking");
    let first = app.x.renames.last().expect("first").0;
    let _ = app.update(Message::Select("Garden/Plan.md".into()));
    rename_to(&mut app, "Beds");
    let _ = app.update(Message::UndoRename(first));
    assert!(dir.path().join("Home/Kitchen.md").exists());
    assert!(dir.path().join("Garden/Beds.md").exists());
    assert_eq!(app.x.renames.len(), 1);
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
    assert!(app.core.window.show_context);
    let _ = app.update(Message::Sync(SyncMsg::AccountRemove));
    assert!(!app.core.window.show_context, "the drawer would hide Undo");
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

#[test]
fn a_removed_account_is_gone_when_the_toast_is() {
    let (dir, mut app, _remote) = synced();
    let db = db(&app, &dir);
    let _ = app.update(Message::Sync(SyncMsg::AccountRemove));
    let seq = app.x.removing.as_ref().expect("pending").seq;
    assert!(
        !app.config.sync_url.is_empty(),
        "a crash now keeps the account"
    );
    let _ = app.update(Message::Sync(SyncMsg::AccountRemoveDue(seq)));
    assert!(app.config.sync_url.is_empty());
    assert!(!db.exists());
    assert_eq!(app.x.forgotten.len(), 1);
}

#[test]
fn closing_the_window_finishes_a_removal() {
    let (dir, mut app, _remote) = synced();
    let db = db(&app, &dir);
    let _ = app.update(Message::Sync(SyncMsg::AccountRemove));
    let _ = app.update(Message::Closed);
    assert!(app.config.sync_url.is_empty());
    assert!(!db.exists());
    assert_eq!(app.x.forgotten.len(), 1);
}

/// Starts a run off the window's thread. It goes on for as long as the returned task is held,
/// and its end is reported by hand.
fn run_in_progress(app: &mut App) -> (Task<Message>, u64) {
    app.s.inline = false;
    let run = app.start_sync();
    (run, app.s.running.expect("running"))
}

fn finished(app: &mut App, run: u64, fail: Option<Fail>) {
    let out = Outcome {
        fail,
        time: 7,
        ..Outcome::default()
    };
    let _ = app.update(Message::Sync(SyncMsg::Done(run, Box::new(out))));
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
fn undo_during_a_run_keeps_one_engine_and_one_run() {
    let (_dir, mut app, _remote) = synced();
    let engine = app.s.engine.clone().expect("engine");
    let (run_task, run) = run_in_progress(&mut app);
    let _ = app.update(Message::Sync(SyncMsg::AccountRemove));
    let _ = app.update(Message::Sync(SyncMsg::AccountRemoveUndo));
    let now = app.s.engine.as_ref().expect("engine");
    assert!(std::sync::Arc::ptr_eq(now, &engine));
    assert_eq!(app.s.running, Some(run));
    // This test, the window and the one run.
    assert_eq!(std::sync::Arc::strong_count(&engine), 3);

    drop(run_task);
    app.s.inline = true;
    finished(&mut app, run, None);
    assert!(app.s.running.is_none());
    assert!(matches!(app.s.status, Some(Status::Synced(_))));
}

#[test]
fn a_run_that_ends_while_removal_can_be_undone_is_shown_on_undo() {
    let (_dir, mut app, _remote) = synced();
    let (run_task, run) = run_in_progress(&mut app);
    let _ = app.update(Message::Sync(SyncMsg::AccountRemove));
    drop(run_task);
    finished(&mut app, run, Some(Fail::VaultEmpty));
    assert!(app.s.status.is_none(), "nothing shows without an account");
    assert!(app.dialog().is_none());
    let _ = app.update(Message::Sync(SyncMsg::AccountRemoveUndo));
    assert!(app.dialog().is_some(), "its question is asked");
    assert_ne!(app.s.running, Some(run), "that run is over");
}

#[test]
fn a_run_that_ends_after_removal_changes_nothing_visible() {
    let (dir, mut app, remote) = synced();
    let (run_task, run) = run_in_progress(&mut app);
    remove_and_expire(&mut app);
    finished(&mut app, run, Some(Fail::VaultEmpty));
    assert!(app.s.status.is_none());
    assert!(app.dialog().is_none());

    // Nor does it count for an account connected since.
    app.s.inline = true;
    app.config.sync_url = "https://other.example.test/dav/notes".into();
    app.config.sync_user = "kit".into();
    app.config.sync_vault = dir.path().to_string_lossy().into_owned();
    let _ = app.sync_with(Box::new(remote.clone()));
    let status = app.s.status.clone();
    finished(&mut app, run, Some(Fail::VaultEmpty));
    assert_eq!(app.s.status, status);
    assert!(app.dialog().is_none());
    drop(run_task);
}

#[test]
fn state_files_of_a_removal_during_a_run_are_gone_at_the_end() {
    let (dir, mut app, _remote) = synced();
    let db = db(&app, &dir);
    let (run_task, _) = run_in_progress(&mut app);
    remove_and_expire(&mut app);
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(db.exists(), "the run is still writing");
    drop(run_task);
    assert!(gone_soon(&db));
}

#[test]
fn closing_the_window_waits_for_the_run_and_then_removes_its_state() {
    let (dir, mut app, _remote) = synced();
    let db = db(&app, &dir);
    let (run_task, _) = run_in_progress(&mut app);
    let _ = app.update(Message::Sync(SyncMsg::AccountRemove));
    let run = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(200));
        drop(run_task);
    });
    let _ = app.update(Message::Closed);
    assert!(!db.exists());
    run.join().expect("the run ends");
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

#[test]
fn not_now_can_be_opened_again_without_a_run_or_a_change() {
    let (dir, mut app, remote) = synced();
    remove_all_notes(&dir);
    sync(&mut app);
    assert_eq!(app.s.status, Some(Status::Paused));
    let _ = app.update(Message::Sync(SyncMsg::AskLater));
    assert!(app.dialog().is_none());
    let before = remote.paths();
    let _ = app.update(Message::Sync(SyncMsg::AskShow));
    assert!(app.dialog().is_some());
    assert_eq!(remote.paths(), before);
    assert!(!before.is_empty());
    press(&mut app, Named::Escape, false);
    assert!(app.dialog().is_none());
    assert!(app.s.ask.is_some() || app.s.stop.is_some(), "still asked");
    assert_eq!(remote.paths(), before);
}

#[test]
fn asking_to_see_a_question_when_there_is_none_shows_nothing() {
    let (_dir, mut app, _remote) = synced();
    let _ = app.update(Message::Sync(SyncMsg::AskShow));
    assert!(app.dialog().is_none());
}
