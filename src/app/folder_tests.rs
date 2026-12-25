//! Folders from the window: what each action does to the files, the list, the open note and sync.

use cosmic::Application;
use cosmic::iced::core::keyboard::{Key, Modifiers, key::Named};
use cosmic::iced::keyboard::key::Physical;
use notes_sync::MemoryRemote;

use super::sync_tests::{sync, with_account};
use super::tests::{app, put, read, type_text};
use super::*;

fn folder(app: &mut App, m: FolderMsg) {
    let _ = app.update(Message::Folder(m));
}

fn press(app: &mut App, k: Named) {
    let _ = app.update(Message::Key {
        key: Key::Named(k),
        physical: Physical::Unidentified(cosmic::iced::keyboard::key::NativeCode::Unidentified),
        modifiers: Modifiers::empty(),
        captured: true,
    });
}

fn name_it(app: &mut App, name: &str) {
    folder(app, FolderMsg::Input(name.into()));
    folder(app, FolderMsg::Submit);
}

fn exists(dir: &tempfile::TempDir, rel: &str) -> bool {
    dir.path().join(rel).exists()
}

#[test]
fn a_new_folder_is_made_in_the_chosen_one_and_becomes_the_chosen_one() {
    let (dir, mut app) = app();
    let _ = app.update(Message::Nav(Nav::Folder("Home".into())));
    let _ = app.update(Message::Menu(MenuAction::NewFolder));
    name_it(&mut app, "Attic");
    assert!(dir.path().join("Home/Attic").is_dir());
    assert_eq!(app.nav, Nav::Folder("Home/Attic".into()));
    assert!(app.x.folder_edit.is_none());
}

#[test]
fn a_taken_name_stays_in_the_field_and_escape_drops_it() {
    let (dir, mut app) = app();
    folder(&mut app, FolderMsg::New(String::new()));
    name_it(&mut app, "home");
    let edit = app.x.folder_edit.as_ref().expect("still typing");
    assert_eq!(
        edit.error.as_deref(),
        Some("A folder with that name exists")
    );
    press(&mut app, Named::Escape);
    assert!(app.x.folder_edit.is_none());
    assert_eq!(app.vault.folder_tree().len(), 2);
    assert!(!exists(&dir, "home"));
}

#[test]
fn renaming_a_folder_keeps_the_open_note_its_typing_the_list_and_quick_note() {
    let (dir, mut app) = app();
    put(dir.path(), "Quick Notes/q.md", "q\n", 40);
    app.vault.rescan();
    let _ = app.update(Message::Nav(Nav::Folder("Home".into())));
    let _ = app.update(Message::Select("Home/Paint colors.md".into()));
    let _ = app.update(Message::ToggleMarkdown);
    type_text(&mut app, "new ");
    folder(&mut app, FolderMsg::Rename("Home".into()));
    name_it(&mut app, "House");
    assert_eq!(app.open_rel(), Some("House/Paint colors.md"));
    assert_eq!(app.nav, Nav::Folder("House".into()));
    assert!(read(&dir, "House/Paint colors.md").contains("new "));
    assert!(app.open_pinned() || read(&dir, "House/Kitchen.md").contains("pinned: true"));
    assert!(!exists(&dir, "Home"));
    assert_eq!(app.config.quick_folder(dir.path()), "Quick Notes");

    folder(&mut app, FolderMsg::Rename("Quick Notes".into()));
    name_it(&mut app, "Inbox");
    assert_eq!(app.config.quick_folder(dir.path()), "Inbox");
    // Typing goes on in the same note after the rename.
    type_text(&mut app, "more ");
    app.save_now();
    assert!(read(&dir, "House/Paint colors.md").contains("new more "));
}

#[test]
fn delete_folder_takes_everything_at_once_and_undo_brings_it_back() {
    let (dir, mut app) = app();
    put(dir.path(), "Home/pic.png", "p", 0);
    app.vault.rescan();
    let _ = app.update(Message::Nav(Nav::Folder("Home".into())));
    let _ = app.update(Message::Menu(MenuAction::DeleteFolder));
    assert!(app.dialog().is_none(), "no question");
    assert!(!exists(&dir, "Home"));
    assert_eq!(app.nav, Nav::All);
    assert_eq!(app.open_rel(), Some("Garden/Plan.md"));
    assert_eq!(app.x.trash_count, 2);
    let n = app.x.deleted_folders.last().expect("undo offered").0;
    folder(&mut app, FolderMsg::UndoDelete(n));
    assert_eq!(read(&dir, "Home/pic.png"), "p");
    assert!(read(&dir, "Home/Kitchen.md").starts_with("---\npinned: true"));
    assert_eq!(app.nav, Nav::Folder("Home".into()));
    assert_eq!(app.vault.trash_count(), 0);
}

#[test]
fn move_to_lists_other_folders_narrows_by_typing_and_moves_with_arrows_and_enter() {
    let (dir, mut app) = app();
    put(dir.path(), "Garden/Beds/b.md", "b\n", 40);
    app.vault.rescan();
    let _ = app.update(Message::Select("Home/Paint colors.md".into()));
    let _ = app.update(Message::Menu(MenuAction::MoveNote));
    assert!(app.dialog().is_some());
    assert_eq!(app.destinations(), vec!["", "Garden", "Garden/Beds"]);
    folder(&mut app, FolderMsg::Query("gard".into()));
    assert_eq!(app.destinations(), vec!["Garden", "Garden/Beds"]);
    press(&mut app, Named::ArrowDown);
    press(&mut app, Named::ArrowDown);
    press(&mut app, Named::ArrowUp);
    folder(&mut app, FolderMsg::Confirm);
    assert!(app.dialog().is_none());
    assert!(exists(&dir, "Garden/Beds/Paint colors.md"));
    assert!(!exists(&dir, "Home/Paint colors.md"));
    let n = app.x.moves.last().expect("undo offered").0;
    folder(&mut app, FolderMsg::UndoMove(n));
    assert!(exists(&dir, "Home/Paint colors.md"));
    assert_eq!(app.open_rel(), Some("Home/Paint colors.md"));
}

#[test]
fn a_folder_is_not_offered_itself_and_escape_closes_the_list() {
    let (dir, mut app) = app();
    put(dir.path(), "Home/Attic/a.md", "a\n", 40);
    app.vault.rescan();
    folder(
        &mut app,
        FolderMsg::AskMove(MoveWhat::Folder("Home".into())),
    );
    assert_eq!(app.destinations(), vec!["Garden"]);
    press(&mut app, Named::Escape);
    assert!(app.dialog().is_none());
    assert!(exists(&dir, "Home/Attic/a.md"));
}

#[test]
fn a_dropped_note_moves_and_one_of_the_same_name_is_kept() {
    let (dir, mut app) = app();
    put(dir.path(), "Garden/Kitchen.md", "other\n", 40);
    app.vault.rescan();
    folder(
        &mut app,
        FolderMsg::Drop("Garden".into(), Some(NoteDrag("Home/Kitchen.md".into()))),
    );
    assert_eq!(read(&dir, "Garden/Kitchen.md"), "other\n");
    assert!(read(&dir, "Garden/Kitchen 2.md").contains("# Kitchen"));
    assert!(!exists(&dir, "Home/Kitchen.md"));
}

#[test]
fn a_right_click_chooses_the_note_and_escape_closes_only_its_menu() {
    let (_dir, mut app) = app();
    let _ = app.update(Message::Search("plan".into()));
    folder(
        &mut app,
        FolderMsg::Menu(MenuTarget::Note("Garden/Plan.md".into())),
    );
    assert_eq!(app.open_rel(), Some("Garden/Plan.md"));
    press(&mut app, Named::Escape);
    assert!(app.x.menu.is_none());
    assert_eq!(app.query, "plan", "the search behind the menu stays");
}

/// Fifty notes in `Trip`, synced to a fresh server.
fn fifty() -> (tempfile::TempDir, App, MemoryRemote) {
    let (dir, mut app) = app();
    for i in 0..50 {
        put(
            dir.path(),
            &format!("Trip/Day {i}.md"),
            &format!("# Day {i}\n\nfirst\n\nlast\n"),
            40,
        );
    }
    app.vault.rescan();
    app.refresh_list();
    let remote = MemoryRemote::new();
    with_account(&mut app, &dir, &remote);
    assert_eq!(remote.paths().len(), 53);
    (dir, app, remote)
}

/// Every synced note, the same here and on the server.
fn both_sides(dir: &tempfile::TempDir, remote: &MemoryRemote) -> Vec<String> {
    for p in remote.paths() {
        assert_eq!(remote.read(&p), Some(read(dir, &p)), "{p}");
    }
    let mut here = 0;
    let mut stack = vec![dir.path().to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(d).expect("dir").flatten() {
            if e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if e.path().is_dir() {
                stack.push(e.path());
            } else {
                here += 1;
            }
        }
    }
    assert_eq!(here, remote.paths().len(), "no file on one side only");
    remote.paths()
}

#[test]
fn a_renamed_folder_of_fifty_notes_syncs_as_a_rename_without_a_question() {
    let (dir, mut app, remote) = fifty();
    folder(&mut app, FolderMsg::Rename("Trip".into()));
    name_it(&mut app, "Journey");
    sync(&mut app);
    assert!(app.s.ask.is_none(), "{:?}", app.s.ask);
    let paths = both_sides(&dir, &remote);
    assert_eq!(paths.len(), 53);
    assert_eq!(
        paths.iter().filter(|p| p.starts_with("Journey/")).count(),
        50
    );
}

#[test]
fn a_note_changed_on_the_server_during_a_folder_rename_is_neither_lost_nor_doubled() {
    let (dir, mut app, remote) = fifty();
    remote.write(
        "Trip/Day 7.md",
        b"# Day 7\n\nfirst\n\nfrom the other side\n",
    );
    folder(&mut app, FolderMsg::Rename("Trip".into()));
    name_it(&mut app, "Journey");
    sync(&mut app);
    sync(&mut app);
    assert!(app.s.ask.is_none(), "{:?}", app.s.ask);
    let paths = both_sides(&dir, &remote);
    assert_eq!(paths.len(), 53, "{paths:?}");
    assert!(read(&dir, "Journey/Day 7.md").contains("from the other side"));
}

#[test]
fn a_folder_renamed_on_another_computer_is_renamed_here_without_a_question() {
    let (dir, mut app, remote) = fifty();
    let (other_dir, mut other) = self::app();
    with_account(&mut other, &other_dir, &remote);
    assert!(other_dir.path().join("Trip/Day 7.md").exists());

    let _ = other.update(Message::Select("Trip/Day 7.md".into()));
    folder(&mut app, FolderMsg::Rename("Trip".into()));
    name_it(&mut app, "Journey");
    sync(&mut app);
    sync(&mut other);
    assert_eq!(other.open_rel(), Some("Journey/Day 7.md"));

    assert!(other.s.ask.is_none(), "{:?}", other.s.ask);
    assert!(!other_dir.path().join("Trip").exists());
    assert_eq!(other.vault.trash_count(), 0);
    assert_eq!(both_sides(&other_dir, &remote).len(), 53);
    assert_eq!(both_sides(&dir, &remote).len(), 53);
}
