//! Text that cannot be saved stays.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use super::tests::{app, before_title, read, started, type_text};
use super::*;

/// Makes `dir` refuse new and replaced files, or take them again.
fn lock(dir: &Path, locked: bool) {
    let mode = if locked { 0o555 } else { 0o755 };
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode)).expect("chmod");
}

const PLAN: &str = "Garden/Plan.md";

/// The plan's first line with "Seeds. " typed at its start, and `rest` behind it.
fn seeded(rest: &str) -> String {
    before_title("Seeds. ", "Plan") + rest
}

/// Opens the plan with its folder read-only and types at its start.
fn type_into_a_locked_note(dir: &tempfile::TempDir, app: &mut App) {
    let _ = app.update(Message::Select(PLAN.into()));
    lock(&dir.path().join("Garden"), true);
    let _ = app.update(Message::EditAt(0));
    type_text(app, "Seeds. ");
}

#[test]
fn typed_text_that_cannot_be_saved_is_there_after_looking_at_another_note() {
    let (dir, mut app) = app();
    type_into_a_locked_note(&dir, &mut app);
    let _ = app.update(Message::Select("Home/Kitchen.md".into()));
    assert!(
        app.save_state() == SaveState::Failed,
        "never Saved while it waits"
    );
    let _ = app.update(Message::Select(PLAN.into()));
    assert_eq!(app.open_body().expect("body").trim_end(), seeded(""));
    assert!(app.can_undo(), "with its undo");
    lock(&dir.path().join("Garden"), false);
}

#[test]
fn a_waiting_note_is_saved_by_itself_once_the_folder_takes_it() {
    let (dir, mut app) = app();
    type_into_a_locked_note(&dir, &mut app);
    let _ = app.update(Message::Select("Home/Kitchen.md".into()));
    lock(&dir.path().join("Garden"), false);
    let _ = app.update(Message::Focused);
    assert_eq!(read(&dir, PLAN), seeded("\n"));
    assert!(app.save_state() == SaveState::Saved);
}

#[test]
fn text_still_waiting_at_the_end_comes_back_at_the_next_start() {
    let (dir, mut app) = app();
    type_into_a_locked_note(&dir, &mut app);
    let _ = app.update(Message::Select("Home/Kitchen.md".into()));
    let _ = app.update(Message::Closed);
    drop(app);
    lock(&dir.path().join("Garden"), false);
    let _next = started(dir.path());
    assert_eq!(read(&dir, PLAN), seeded("\n"), "into its own note");
}

/// The note's hidden temporary file cannot be written, while the folder still takes renames.
fn block_writes(dir: &tempfile::TempDir) {
    std::fs::create_dir(dir.path().join("Garden/.Plan.md.tmp")).expect("mkdir");
}

#[test]
fn deleting_a_note_that_cannot_be_saved_keeps_it() {
    let (dir, mut app) = app();
    let _ = app.update(Message::Select(PLAN.into()));
    block_writes(&dir);
    let _ = app.update(Message::EditAt(0));
    type_text(&mut app, "Seeds. ");
    let _ = app.update(Message::DeleteNote);
    assert_eq!(app.open_rel(), Some(PLAN));
    assert_eq!(app.open_body().expect("body").trim_end(), seeded(""));
    assert!(dir.path().join(PLAN).is_file());
}

#[test]
fn a_change_another_program_made_while_the_note_waited_is_kept() {
    let (dir, mut app) = app();
    type_into_a_locked_note(&dir, &mut app);
    let _ = app.update(Message::Select("Home/Kitchen.md".into()));
    lock(&dir.path().join("Garden"), false);
    std::fs::write(dir.path().join(PLAN), "# Plan\n\nWater on Friday.\n").expect("write");
    let _ = app.update(Message::Fs(vec![dir.path().join(PLAN)]));
    let _ = app.update(Message::RetrySave);
    let now = read(&dir, PLAN);
    assert!(now.contains(&seeded("")), "{now}");
    assert!(now.contains("Water on Friday."), "{now}");
}

#[test]
fn closing_asks_only_when_the_text_cannot_be_kept_either() {
    let (dir, mut app) = app();
    type_into_a_locked_note(&dir, &mut app);
    let _ = app.update(Message::CloseAsked);
    assert!(!app.x.quit_ask, "it is kept for the next start");
    // Its file in the state folder cannot be written either.
    let blocked = dir.path().join("blocked.json");
    std::fs::create_dir(&blocked).expect("mkdir");
    app.desk.get_mut().expect("a note").rescue = Some(blocked);
    let _ = app.update(Message::CloseAsked);
    assert!(app.x.quit_ask);
    let _ = app.update(Message::QuitCancel);
    assert!(!app.x.quit_ask);
    assert_eq!(app.open_body().expect("body").trim_end(), seeded(""));
    let _ = app.update(Message::CloseAsked);
    lock(&dir.path().join("Garden"), false);
    let _ = app.update(Message::RetrySave);
    assert!(!app.x.quit_ask, "nothing is left to ask about");
}

#[test]
fn another_notes_folder_does_not_lose_what_waits_in_this_one() {
    let (dir, mut app) = app();
    type_into_a_locked_note(&dir, &mut app);
    let other = tempfile::tempdir().expect("tempdir");
    let _ = app.update(Message::VaultChosen(Some(other.path().to_path_buf())));
    assert!(app.save_state() == SaveState::Saved, "nothing waits here");
    lock(&dir.path().join("Garden"), false);
    let _ = app.update(Message::VaultChosen(Some(dir.path().to_path_buf())));
    assert_eq!(read(&dir, PLAN), seeded("\n"));
}

#[test]
fn a_version_that_is_not_utf8_is_kept_beside_the_note() {
    let (dir, mut app) = app();
    let _ = app.update(Message::Select("Garden/Plan.md".into()));
    let _ = app.update(Message::EditAt(0));
    type_text(&mut app, "Seeds. ");
    let latin1 = b"# Plan\nCaf\xe9 at ten\n";
    std::fs::write(dir.path().join("Garden/Plan.md"), latin1).unwrap();
    app.save_now();
    let kept = std::fs::read_dir(dir.path().join("Garden"))
        .unwrap()
        .flatten()
        .filter(|e| std::fs::read(e.path()).unwrap() == latin1)
        .count();
    assert_eq!(kept, 1);
    assert_eq!(read(&dir, "Garden/Plan.md"), seeded("\n"));
}

/// Opens the plan, takes the folder away, puts an empty one in its place as a mount point is left, and types.
fn folder_swapped() -> (tempfile::TempDir, std::path::PathBuf, App) {
    let (dir, mut app) = app();
    let _ = app.update(Message::Select(PLAN.into()));
    let _ = app.update(Message::EditAt(0));
    let away = dir.path().with_extension("away");
    std::fs::rename(dir.path(), &away).unwrap();
    std::fs::create_dir(dir.path()).unwrap();
    type_text(&mut app, "Seeds. ");
    (dir, away, app)
}

fn bring_the_folder_back(dir: &Path, away: &Path) {
    std::fs::remove_dir_all(dir).unwrap();
    std::fs::rename(away, dir).unwrap();
}

fn files_in(dir: &Path) -> usize {
    std::fs::read_dir(dir).unwrap().count()
}

#[test]
fn text_is_not_written_into_another_folder_under_the_same_name() {
    let (dir, away, mut app) = folder_swapped();
    app.save_now();
    assert!(app.save_state() == SaveState::Failed);
    assert_eq!(files_in(dir.path()), 0);
    let _ = app.update(Message::RetrySave);
    assert!(app.folder_missing());
    let _ = app.update(Message::LookForFolder);
    assert!(
        app.folder_missing(),
        "the other folder is not taken unasked"
    );
    assert_eq!(files_in(dir.path()), 0);
    bring_the_folder_back(dir.path(), &away);
    let _ = app.update(Message::LookForFolder);
    assert!(!app.folder_missing());
    assert_eq!(read(&dir, PLAN), seeded("\n"));
}

/// Everything the state folder holds for the notes folder `dir`.
fn kept_text(dir: &Path) -> String {
    let kept = crate::state_dir().unwrap().join("unsaved");
    std::fs::read_dir(kept)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| std::fs::read_to_string(e.path()).unwrap_or_default())
        .filter(|t| t.contains(&*dir.to_string_lossy()))
        .collect()
}

/// The plan has typed text waiting, and the app has started again on the empty folder left in place of its own.
fn held_in_an_empty_folder() -> (tempfile::TempDir, std::path::PathBuf, App) {
    let (dir, away, mut app) = folder_swapped();
    let _ = app.update(Message::CloseAsked);
    drop(app);
    let app = started(dir.path());
    (dir, away, app)
}

#[test]
fn text_typed_into_a_held_note_survives_a_crash() {
    let (dir, away, mut app) = held_in_an_empty_folder();
    let _ = app.update(Message::Select(PLAN.into()));
    let _ = app.update(Message::EditAt(0));
    type_text(&mut app, "A whole page more. ");
    app.save_now();
    assert!(kept_text(dir.path()).contains("A whole page more."));
    std::fs::remove_dir_all(away).unwrap();
}

/// The folder is copied back to its path, so it has other numbers than before, as after a new mount.
fn mounted_again(dir: &Path, away: &Path) {
    let _ = std::fs::remove_dir_all(dir);
    let copied = std::process::Command::new("cp")
        .arg("-a")
        .arg(away)
        .arg(dir)
        .status()
        .expect("cp");
    assert!(copied.success());
    std::fs::remove_dir_all(away).unwrap();
}

#[test]
fn a_drive_mounted_again_gets_the_waiting_text_without_being_asked() {
    let (dir, mut app) = app();
    let _ = app.update(Message::Select(PLAN.into()));
    let _ = app.update(Message::EditAt(0));
    let away = dir.path().with_extension("away");
    std::fs::rename(dir.path(), &away).unwrap();
    type_text(&mut app, "Seeds. ");
    app.save_now();
    mounted_again(dir.path(), &away);
    let _ = app.update(Message::RetrySave);
    assert!(app.text_kept(), "the page can say so");
    let _ = app.update(Message::LookForFolder);
    assert!(!app.folder_missing());
    assert_eq!(read(&dir, PLAN), seeded("\n"));
}
