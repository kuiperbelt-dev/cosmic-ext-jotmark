//! Which empty notes go when they are left: those that were made in this run and never held any text.

use cosmic_ext_markdown::{Action, Edit};

use super::page_tests::{act, open, save};
use super::tests::{app, read, type_text};
use super::*;

const PLAN: &str = "Garden/Plan.md";

fn there(dir: &tempfile::TempDir, rel: &str) -> bool {
    dir.path().join(rel).exists()
}

/// Everything out of the open note.
fn empty(app: &mut App) {
    if app.new_editor() {
        act(app, Action::SelectAll);
        act(app, Action::Edit(Edit::Delete));
    } else {
        use cosmic::iced::widget::text_editor::{Action, Edit};
        let _ = app.update(Message::Edit(Action::SelectAll));
        let _ = app.update(Message::Edit(Action::Edit(Edit::Delete)));
    }
}

#[test]
fn a_new_note_that_was_never_written_in_goes_without_a_trace() {
    for new_editor in [true, false] {
        let (dir, mut app) = app();
        app.use_editor(new_editor);
        let _ = app.update(Message::NewNote);
        type_text(&mut app, "  ");
        save(&mut app);
        assert!(there(&dir, "Untitled.md"));
        open(&mut app, PLAN);
        assert!(!there(&dir, "Untitled.md"));
        assert_eq!(app.vault().trash_count(), 0);
        assert!(app.vault().note("Untitled.md").is_none());
    }
}

#[test]
fn a_note_that_was_emptied_stays() {
    for new_editor in [true, false] {
        for saved_before in [true, false] {
            let (dir, mut app) = app();
            app.use_editor(new_editor);
            let _ = app.update(Message::NewNote);
            type_text(&mut app, "Call the plumber");
            if saved_before {
                save(&mut app);
            }
            empty(&mut app);
            save(&mut app);
            open(&mut app, PLAN);
            assert!(there(&dir, "Untitled.md"), "{new_editor} {saved_before}");
            open(&mut app, "Untitled.md");
            let _ = app.update(Message::Undo);
            if new_editor {
                save(&mut app);
                assert_eq!(read(&dir, "Untitled.md").trim(), "Call the plumber");
            }
        }
    }
}
