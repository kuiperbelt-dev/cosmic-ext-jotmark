//! What Undo takes back: the note that was deleted or renamed, under its own name, in its own folder.

use super::page_tests::{outside, page_app, save};
use super::tests::{app, put, read, type_text};
use super::*;

const PLAN: &str = "Garden/Plan.md";

fn delete(app: &mut App, rel: &str) {
    let _ = app.update(Message::Select(rel.into()));
    let _ = app.update(Message::Menu(MenuAction::DeleteNote));
}

#[test]
fn two_deleted_notes_of_one_name_both_come_back_under_it() {
    let (dir, mut app) = app();
    put(dir.path(), "Home/Plan.md", "# Home plan\n", 40);
    let _ = app.update(Message::Fs(vec![dir.path().join("Home/Plan.md")]));
    delete(&mut app, PLAN);
    delete(&mut app, "Home/Plan.md");
    let _ = app.update(Message::Undo);
    assert_eq!(read(&dir, PLAN), "# Plan\n");
    assert_eq!(read(&dir, "Home/Plan.md"), "# Home plan\n");
}

#[test]
fn undo_of_a_delete_leaves_another_notes_folder_alone() {
    let (dir, mut app) = app();
    delete(&mut app, PLAN);
    let gone = Message::UndoTrash(vec![last::Gone {
        name: "Plan.md".into(),
        own: "Plan.md".into(),
        folder: "Garden".into(),
        vault: dir.path().to_path_buf(),
        modified: None,
    }]);
    let other = tempfile::tempdir().unwrap();
    put(
        other.path(),
        ".trash/Plan.md",
        "# Thrown away in the other\n",
        5,
    );
    let _ = app.update(Message::VaultChosen(Some(other.path().to_path_buf())));
    let _ = app.update(gone);
    assert!(other.path().join(".trash/Plan.md").is_file());
}

#[test]
fn frontmatter_that_was_typed_is_the_notes_own_when_it_is_pinned_or_tagged() {
    for left in [true, false] {
        for new_editor in [true, false] {
            let (dir, mut app) = page_app();
            app.use_editor(new_editor);
            outside(&mut app, &dir, "x.md", "");
            let _ = app.update(Message::Select("x.md".into()));
            type_text(&mut app, "---\ntags: [a]\n---\nwords");
            save(&mut app);
            if left {
                let _ = app.update(Message::Select(PLAN.into()));
                let _ = app.update(Message::Select("x.md".into()));
                assert_eq!(app.open_tags().0, ["a"]);
            }
            let _ = app.update(Message::TagInput("b".into()));
            let _ = app.update(Message::TagAdd);
            let _ = app.update(Message::Pin);
            let file = read(&dir, "x.md");
            // Where no sign is on show, the line above a typed `---` is empty: right below text it would make a heading.
            let gap = if new_editor { "\n" } else { "" };
            assert_eq!(
                file,
                format!("---\ntags: [a, b]\n{gap}pinned: true\n---\nwords\n")
            );
            assert_eq!(app.open_tags().0, ["a", "b"]);
        }
    }
}
