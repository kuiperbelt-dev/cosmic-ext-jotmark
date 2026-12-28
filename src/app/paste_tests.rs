//! Where a paste or a drop goes in the new editor.

use std::sync::Arc;

use cosmic_ext_markdown::Edit;

use super::page_tests::{body, open, outside, page_app};
use super::*;

const PLAN: &str = "Garden/Plan.md";

fn paste(app: &mut App, text: &str) {
    let edit = Edit::Paste(Arc::new(text.into()));
    let _ = app.update(Message::Page(PageMsg::Pasted(Some(edit))));
}

/// The note `text`, chosen in the list and not written in.
fn only_opened(text: &str) -> (tempfile::TempDir, App) {
    let (dir, mut app) = page_app();
    outside(&mut app, &dir, PLAN, text);
    open(&mut app, PLAN);
    (dir, app)
}

#[test]
fn a_paste_into_a_note_that_was_only_opened_is_a_paragraph_at_its_end() {
    for (text, want) in [
        ("# Plan\n", "# Plan\nbeans"),
        ("# Plan\nsoil", "# Plan\nsoil\n\nbeans"),
        ("# Plan\nsoil\n", "# Plan\nsoil\n\nbeans"),
        ("# Plan\nsoil\n\n\n", "# Plan\nsoil\n\n\nbeans"),
        ("a\r\nb\r\n", "a\r\nb\r\n\r\nbeans"),
        ("", "beans"),
    ] {
        let (_d, mut app) = only_opened(text);
        paste(&mut app, "beans");
        assert_eq!(body(&app), want);
        let _ = app.update(Message::Undo);
        assert_eq!(body(&app), text, "in one step");
        paste(&mut app, "peas");
        assert_eq!(body(&app), want.replace("beans", "peas"));
    }
}
