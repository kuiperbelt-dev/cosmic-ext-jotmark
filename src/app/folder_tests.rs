//! Folders from the window: what each action does to the files, the list, the open note and sync.

use cosmic::Application;

use super::tests::{app, put, read, type_text};
use super::*;

fn folder(app: &mut App, m: FolderMsg) {
    let _ = app.update(Message::Folder(m));
}

fn name_it(app: &mut App, name: &str) {
    folder(app, FolderMsg::Input(name.into()));
    folder(app, FolderMsg::Submit);
}

fn exists(dir: &tempfile::TempDir, rel: &str) -> bool {
    dir.path().join(rel).exists()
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
fn a_dropped_note_moves_and_one_of_the_same_name_is_kept() {
    let (dir, mut app) = app();
    put(dir.path(), "Garden/Kitchen.md", "other\n", 40);
    app.vault.rescan();
    folder(
        &mut app,
        FolderMsg::Drop("Garden".into(), Some(NoteDrag("Home/Kitchen.md".into()))),
    );
    assert_eq!(read(&dir, "Garden/Kitchen.md"), "other\n");
    assert!(read(&dir, "Garden/Kitchen (1).md").contains("# Kitchen"));
    assert!(!exists(&dir, "Home/Kitchen.md"));
}
