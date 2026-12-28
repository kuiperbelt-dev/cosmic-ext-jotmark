//! Where keys must not reach a text: behind a dialog, and in a note that was deleted. The window's own widgets get the
//! keys here.

use cosmic::Application;
use cosmic::iced::keyboard::key::{NativeCode, Physical};
use cosmic::iced::{Event, Point, keyboard, mouse, window};
use cosmic_ext_parts::named::screen::Screen;

use super::page_tests::{body, open, page_app};
use super::*;

const PLAN: &str = "Garden/Plan.md";
/// In the text, below its last line.
const TEXT: Point = Point::new(760.0, 300.0);

fn screen() -> Screen {
    Screen::new(1100.0, 720.0)
}

/// One event and a frame, and all that the widgets make of them.
fn send(screen: &mut Screen, app: &mut App, event: Event) {
    let frame = window::Event::RedrawRequested(Instant::now());
    for e in [event, Event::Window(frame)] {
        for m in screen.send(app.view(), e, Some(TEXT)) {
            let _ = app.update(m);
        }
    }
}

fn click(screen: &mut Screen, app: &mut App) {
    screen.show(app.view(), None);
    for e in [
        mouse::Event::CursorMoved { position: TEXT },
        mouse::Event::ButtonPressed(mouse::Button::Left),
        mouse::Event::ButtonReleased(mouse::Button::Left),
    ] {
        send(screen, app, Event::Mouse(e));
    }
}

fn key(screen: &mut Screen, app: &mut App, letter: &str) {
    let key = Key::Character(letter.into());
    let pressed = keyboard::Event::KeyPressed {
        key: key.clone(),
        modified_key: key,
        physical_key: Physical::Unidentified(NativeCode::Unidentified),
        location: keyboard::Location::Standard,
        modifiers: Modifiers::empty(),
        text: Some(letter.into()),
        repeat: false,
    };
    send(screen, app, Event::Keyboard(pressed));
}

type Case = (&'static str, fn(&mut App));

#[test]
fn a_note_cannot_be_written_in_behind_a_dialog() {
    let (_dir, mut app) = page_app();
    open(&mut app, PLAN);
    let mut screen = screen();
    click(&mut screen, &mut app);
    key(&mut screen, &mut app, "x");
    assert_eq!(body(&app).matches('x').count(), 1, "without one it can");
    let before = body(&app);
    let dialogs: [Case; 3] = [
        ("delete for good", |a| a.x.purge_ask = Some(Vec::new())),
        ("import", |a| a.x.import = ImportState::Choose),
        ("rename", |a| a.x.rename_input = Some("Plan".into())),
    ];
    for (name, up) in dialogs {
        up(&mut app);
        assert!(app.dialog().is_some(), "{name}");
        let text = app.editor_id.clone();
        screen.show(app.view(), Some(&text));
        key(&mut screen, &mut app, "y");
        assert_eq!(body(&app), before, "{name}");
        let _ = app.escape(false);
        assert!(app.dialog().is_none(), "{name}");
    }
}
