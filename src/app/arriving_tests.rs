//! What is done between Ctrl+V and the arrival of what was copied, in both editors.

use cosmic::iced::widget::text_editor::{Action, Motion};

use super::page_tests::{body, select};
use super::tests::{app, type_text};
use super::*;

/// A new note holding `text`, with the caret at its end, in the new editor or the other one.
fn note(new_editor: bool, text: &str) -> (tempfile::TempDir, App) {
    let (dir, mut app) = app();
    app.use_editor(new_editor);
    let _ = app.update(Message::Menu(MenuAction::NewNote));
    // The keyboard comes to the text, as it does in the window.
    if new_editor {
        let at = cosmic_ext_markdown::CaretPlace {
            x: 0.0,
            top: 0.0,
            bottom: 20.0,
            area: cosmic::iced::Size::new(500.0, 400.0),
        };
        let _ = app.update(Message::Page(PageMsg::Caret(Some(at))));
    }
    type_text(&mut app, text);
    (dir, app)
}

/// Ctrl+V: the number under which what it reads comes.
fn ctrl_v(app: &mut App) -> u64 {
    let _ = app.update(Message::Menu(MenuAction::Paste));
    app.x.paste_seq
}

fn arrives(app: &mut App, id: u64, what: Message) {
    let _ = app.update(Message::Arrived(id, Box::new(what)));
}

/// Words, as each editor's read of them ends.
fn words(app: &App, text: &str) -> Message {
    if app.new_editor() {
        let edit = cosmic_ext_markdown::Edit::Paste(std::sync::Arc::new(text.into()));
        Message::Page(PageMsg::Pasted(Some(edit)))
    } else {
        Message::PastedText(Some(text.into()))
    }
}

/// Selects from one byte of the first line to another.
fn choose(app: &mut App, from: usize, to: usize) {
    if app.new_editor() {
        select(app, (0, from), (0, to));
        return;
    }
    let _ = app.update(Message::Edit(Action::Move(Motion::DocumentStart)));
    for _ in 0..from {
        let _ = app.update(Message::Edit(Action::Move(Motion::Right)));
    }
    for _ in from..to {
        let _ = app.update(Message::Edit(Action::Select(Motion::Right)));
    }
}

#[test]
fn keys_typed_right_after_ctrl_v_follow_what_is_pasted() {
    for new in [true, false] {
        let (_d, mut app) = note(new, "a ");
        let id = ctrl_v(&mut app);
        type_text(&mut app, "abc\ndefgh");
        let what = words(&app, "PASTED");
        arrives(&mut app, id, what);
        assert_eq!(body(&app), "a PASTEDabc\ndefgh", "new editor: {new}");
        type_text(&mut app, "!");
        assert_eq!(
            body(&app),
            "a PASTEDabc\ndefgh!",
            "the caret is behind it all"
        );
    }
}

#[test]
fn a_selection_that_ctrl_v_was_to_replace_is_replaced_also_when_typed_over() {
    for new in [true, false] {
        let (_d, mut app) = note(new, "one two");
        choose(&mut app, 0, 3);
        let id = ctrl_v(&mut app);
        // The first letter is that of the selection.
        type_text(&mut app, "on");
        let what = words(&app, "PASTED");
        arrives(&mut app, id, what);
        assert_eq!(body(&app), "PASTEDon two", "new editor: {new}");

        let (_d, mut app) = note(new, "one two");
        choose(&mut app, 0, 3);
        let id = ctrl_v(&mut app);
        let what = words(&app, "PASTED");
        arrives(&mut app, id, what);
        assert_eq!(body(&app), "PASTED two");
    }
}

#[test]
fn nothing_goes_into_another_note_and_it_is_said() {
    for new in [true, false] {
        let (_d, mut app) = note(new, "here");
        let id = ctrl_v(&mut app);
        let _ = app.update(Message::Select("Garden/Plan.md".into()));
        let what = words(&app, "SECRET");
        arrives(&mut app, id, what);
        assert_eq!(body(&app), "# Plan\n", "new editor: {new}");
        assert_eq!(app.x.said, ["Not pasted: the note is no longer open"]);
    }
}

#[test]
fn a_card_takes_the_place_of_the_paste_and_never_of_what_was_typed() {
    use super::card_offer::paste_of;
    let link = scrap_core::Link::new("org.example.Sheet", "total").unwrap();
    let mut card = scrap_core::Card::new(Some(link.clone()), "Total");
    card.value = Some("$5".into());
    let line = "[Total: \\$5](scrap://org.example.Sheet/total)";
    let made = || Ok((link.clone(), card.clone()));
    for new in [true, false] {
        let pasted = || {
            let (dir, mut app) = note(new, "Trip\n");
            let was = body(&app);
            let id = ctrl_v(&mut app);
            let what = words(&app, "$5");
            arrives(&mut app, id, what);
            let paste = paste_of(&app, &was);
            (dir, app, paste)
        };

        // One step of undo for the card, the next for the paste.
        let (_d, mut app, paste) = pasted();
        let _ = app.card_made(paste, made());
        assert_eq!(body(&app), format!("Trip\n{line}\n"), "new editor: {new}");
        let _ = app.update(Message::Undo);
        assert_eq!(body(&app), "Trip\n$5", "new editor: {new}");
        let _ = app.update(Message::Undo);
        assert_eq!(body(&app), "Trip\n", "new editor: {new}");

        // Typed below: the card still takes the place of the value.
        let (_d, mut app, paste) = pasted();
        type_text(&mut app, "\nmore");
        let _ = app.card_made(paste, made());
        assert_eq!(
            body(&app),
            format!("Trip\n{line}\nmore"),
            "new editor: {new}"
        );

        // Typed onto the value: it stays, and the card goes below.
        let (_d, mut app, paste) = pasted();
        type_text(&mut app, " each");
        let _ = app.card_made(paste, made());
        let now = body(&app);
        assert!(
            now.starts_with("Trip\n$5 each\n") && now.contains(line),
            "new editor: {new}: {now:?}"
        );
    }
}
