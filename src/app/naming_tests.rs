//! A new note's file is named after its first line while a dialog is up, a menu is open or a drag goes on: what was
//! begun with the note still reaches it.

use super::page_tests::{body, enter, open, save};
use super::tests::{app, type_text};
use super::*;

const PLAN: &str = "Garden/Plan.md";

/// A new note with a finished first line that is not saved yet.
fn shop(new_editor: bool, line: &str) -> (tempfile::TempDir, App) {
    let (dir, mut app) = app();
    app.use_editor(new_editor);
    let _ = app.update(Message::NewNote);
    type_text(&mut app, line);
    enter(&mut app);
    (dir, app)
}

fn there(dir: &tempfile::TempDir, rel: &str) -> bool {
    dir.path().join(rel).exists()
}

/// The text behind the dialog changes, as through a merge, and the save names the file.
#[test]
fn a_file_that_is_named_while_a_dialog_is_up_is_the_one_it_changes() {
    for new_editor in [true, false] {
        let begun: [fn(&mut App); 2] = [
            |a| {
                let _ = a.update(Message::Menu(MenuAction::Rename));
                let _ = a.update(Message::RenameInput("Garden list".into()));
            },
            |a| {
                let _ = a.update(Message::Menu(MenuAction::MoveNote));
                let _ = a.update(Message::Folder(FolderMsg::Query("Garden".into())));
            },
        ];
        let done = [
            (Message::RenameSubmit, "Garden list.md"),
            (Message::Folder(FolderMsg::Confirm), "Garden/Shop.md"),
        ];
        for (begin, (end, rel)) in begun.into_iter().zip(done) {
            let (dir, mut app) = app();
            app.use_editor(new_editor);
            let _ = app.update(Message::NewNote);
            begin(&mut app);
            type_text(&mut app, "# Shop\nmilk\n");
            save(&mut app);
            assert_eq!(app.open_rel(), Some("Shop.md"));
            let _ = app.update(end);
            assert_eq!(app.open_rel(), Some(rel), "{new_editor}");
            assert!(there(&dir, rel) && !there(&dir, "Shop.md"));
        }
    }
}

fn drag(app: &mut App, rel: &str) {
    let _ = app.update(Message::Folder(FolderMsg::Dragged(rel.into())));
}

fn drop_in_garden(app: &mut App, rel: &str) {
    let note = Some(folders::NoteDrag(rel.into()));
    let _ = app.update(Message::Folder(FolderMsg::Drop("Garden".into(), note)));
}

/// The dragged note is deleted by another program before it is dropped. An earlier one had its name once.
#[test]
fn a_dragged_note_that_is_gone_moves_no_other() {
    for new_editor in [true, false] {
        let (dir, mut app) = shop(new_editor, "Shop");
        save(&mut app);
        let _ = app.update(Message::NewNote);
        type_text(&mut app, "- milk");
        save(&mut app);
        open(&mut app, PLAN);
        drag(&mut app, "Untitled.md");
        let gone = dir.path().join("Untitled.md");
        std::fs::remove_file(&gone).unwrap();
        let _ = app.update(Message::Fs(vec![gone]));
        drop_in_garden(&mut app, "Untitled.md");
        assert!(there(&dir, "Shop.md") && !there(&dir, "Garden/Shop.md"));
        assert!(app.x.moves.is_empty());
    }
}

/// The picture was asked for in the first note. That one has a name now, and a new one has its old name.
#[test]
fn a_picture_goes_into_no_other_note_that_took_the_name() {
    let png = tempfile::tempdir().unwrap();
    let path = png.path().join("tent.png");
    image::RgbaImage::new(2, 2).save(&path).unwrap();
    let (_dir, mut app) = app();
    let _ = app.update(Message::NewNote);
    let _ = app.update(Message::PickImage);
    type_text(&mut app, "# Shop\nmilk\n");
    save(&mut app);
    let _ = app.update(Message::NewNote);
    assert_eq!(app.open_rel(), Some("Untitled.md"));
    let _ = app.update(Message::ImagePicked("Untitled.md".into(), Some(path)));
    assert_eq!(body(&app), "");
}
