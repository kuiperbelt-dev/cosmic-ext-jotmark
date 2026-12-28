//! What single keys and clicks do beside typing, commands that come from a button of the app, and a place that is kept.

mod stage;

use cosmic::Element;
use cosmic::iced::advanced::mouse::Button;
use cosmic::iced::keyboard::{Key, Modifiers, key::Named};
use cosmic::iced::{Event, Length};
use cosmic::widget::{Id, button, column};
use cosmic_ext_markdown::{Action, Command, Content, Editor, Pos};
use stage::{App, Stage, down, letter, named, press, shift, to, up};

#[derive(Clone, Debug)]
enum Message {
    Do(Action),
}

/// A button above an editor, as in a tool bar.
struct Page {
    content: Content,
    id: Id,
    field: bool,
    tab: Option<bool>,
}

impl App for Page {
    type Message = Message;

    fn view(&self) -> Element<'_, Message> {
        let mut editor = Editor::new(&self.content)
            .signs_at_caret(stage::signs())
            .id(self.id.clone())
            .on_action(Message::Do);
        if self.field {
            editor = editor.as_field();
        }
        if let Some(on) = self.tab {
            editor = editor.tab_indents(on);
        }
        let bold = button::text("Bold")
            .height(Length::Fixed(40.0))
            .on_press(Message::Do(Action::Format(Command::Bold)));
        column::with_children(vec![bold.into(), editor.into()]).into()
    }

    fn update(&mut self, message: Message) {
        let Message::Do(a) = message;
        self.content.perform(a);
    }
}

fn open(text: &str, field: bool, tab: Option<bool>) -> Stage<Page> {
    let page = Page {
        content: Content::with_text(text),
        id: Id::unique(),
        field,
        tab,
    };
    let mut s = Stage::new(page, 400, 420);
    s.focus(s.app.id.clone());
    s
}

fn go(s: &mut Stage<Page>, line: usize, col: usize) {
    s.app.content.document_mut().move_to(Pos::new(line, col));
    s.turn(&[]);
}

#[test]
fn tab_moves_an_item_and_stays_in_the_text() {
    let mut s = open("- a\n- b\ntext", false, None);
    go(&mut s, 1, 3);
    s.turn(&[named(Named::Tab)]);
    assert_eq!(
        (s.app.content.text().as_str(), &s.taken[..]),
        ("- a\n  - b\ntext", &[true][..])
    );
    s.turn(&[shift(Named::Tab)]);
    assert_eq!(s.app.content.text(), "- a\n- b\ntext");
    // It does nothing in other text, and does not lead out of it.
    go(&mut s, 2, 1);
    s.turn(&[named(Named::Tab), letter("x")]);
    assert_eq!(
        (s.app.content.text().as_str(), &s.taken[..]),
        ("- a\n- b\ntxext", &[true, true][..])
    );
}

#[test]
fn tab_goes_on_to_the_next_field_where_the_app_wants_it() {
    for (field, tab, taken) in [
        (true, None, false),
        (false, Some(false), false),
        (true, Some(true), true),
    ] {
        let mut s = open("- a", field, tab);
        s.turn(&[named(Named::Tab)]);
        assert_eq!(s.taken, [taken]);
        assert_eq!(s.app.content.text(), if taken { "  - a" } else { "- a" });
    }
}

#[test]
fn a_key_with_ctrl_alt_or_super_types_nothing() {
    let mut s = open("", false, None);
    let enter = |m| press(Key::Named(Named::Enter), Some("\r"), m);
    let e = |m| press(Key::Character("e".into()), Some("e"), m);
    let space = |m| press(Key::Character(" ".into()), Some(" "), m);
    for m in [
        Modifiers::CTRL,
        Modifiers::ALT,
        Modifiers::LOGO,
        Modifiers::ALT | Modifiers::SHIFT,
        Modifiers::CTRL | Modifiers::ALT,
        Modifiers::LOGO | Modifiers::SHIFT,
    ] {
        s.turn(&[enter(m), e(m), space(m)]);
        assert_eq!(s.app.content.text(), "", "{m:?}");
        // The app sees them.
        assert_eq!(s.taken, [false; 3], "{m:?}");
    }
    // AltGr is not among the modifiers. What it gives is text.
    s.turn(&[
        press(Key::Character("q".into()), Some("@"), Modifiers::empty()),
        press(Key::Character("e".into()), Some("€"), Modifiers::SHIFT),
        enter(Modifiers::SHIFT),
    ]);
    assert_eq!(s.app.content.text(), "@€\n");
}

fn click(s: &mut Stage<Page>, x: f32, y: f32) {
    let events: [Event; 2] = [to(x, y), down(Button::Left)];
    s.turn(&events);
    s.turn(&[up()]);
    std::thread::sleep(std::time::Duration::from_millis(310));
}

#[test]
fn a_click_below_the_text_goes_to_its_end() {
    let mut s = open("first line\nlast line", false, None);
    let caret = |s: &Stage<Page>| s.app.content.document().caret();
    click(&mut s, 5.0, 300.0);
    assert_eq!(caret(&s), Pos::new(1, 9));
    // On the last line it goes to the letter.
    click(&mut s, 1.0, 40.0 + 21.0 + 10.0);
    assert_eq!(caret(&s), Pos::new(1, 0));
    // A drag down there takes everything.
    s.turn(&[to(1.0, 50.0), down(Button::Left)]);
    s.turn(&[to(1.0, 300.0)]);
    s.turn(&[up()]);
    let all = s.app.content.document().selection();
    assert_eq!(all, Some((Pos::new(0, 0), Pos::new(1, 9))));
}

#[test]
fn after_a_button_the_keyboard_is_in_the_text() {
    let mut s = open("one two", false, None);
    s.app
        .content
        .document_mut()
        .select(Pos::new(0, 4), Pos::new(0, 7));
    s.turn(&[]);
    s.turn(&[to(20.0, 20.0), down(Button::Left)]);
    s.turn(&[up()]);
    assert_eq!(s.app.content.text(), "one **two**");
    assert!(s.app.content.formats().is_on(Command::Bold));
    s.turn(&[letter("x")]);
    assert_eq!(s.app.content.text(), "one **x**");
}

#[test]
fn an_app_takes_the_keyboard_and_gives_it_back() {
    let mut s = open("one", false, None);
    s.app.content.unfocus();
    s.turn(&[]);
    s.turn(&[letter("x"), named(Named::Tab)]);
    assert_eq!(
        (s.app.content.text().as_str(), &s.taken[..]),
        ("one", &[false; 2][..])
    );
    s.app.content.focus();
    s.turn(&[]);
    s.turn(&[letter("x")]);
    assert_eq!(s.app.content.text(), "xone");
}

#[test]
fn a_place_in_one_text_is_found_again_after_another() {
    let long = (0..80)
        .map(|i| format!("line {i} {}", "word ".repeat(i % 30)))
        .collect::<Vec<_>>()
        .join("\n");
    let mut s = open(&long, false, None);
    s.app
        .content
        .document_mut()
        .select(Pos::new(50, 3), Pos::new(51, 2));
    s.turn(&[]);
    s.app.content.perform(Action::Scroll(-133.0));
    s.turn(&[]);
    let place = s.app.content.place();
    let picture = s.pixels.clone();
    assert_eq!(
        (place.caret, place.anchor),
        (Pos::new(51, 2), Some(Pos::new(50, 3)))
    );
    assert!(place.line > 20 && place.above > 0.0, "{place:?}");
    // Another text, and then this one read anew. Its lines had no height yet when it is told where to go.
    s.app.content = Content::with_text("short");
    s.turn(&[]);
    s.app.content = Content::with_text(&long);
    s.app.content.go_to(place);
    assert_eq!(s.app.content.place(), place);
    s.turn(&[]);
    assert_eq!(s.app.content.place(), place);
    assert_eq!(
        s.app.content.line_place(place.line).unwrap().0,
        -place.above
    );
    // The scroll bar at the right goes by the heights of lines that were never drawn, which are guesses.
    let (changed, count) = s.changed(&picture);
    assert!(count == 0 || changed.x >= 388, "{changed:?}");
    // Neither a caret far from there, nor that it was to be brought into view, moves the picture.
    let mut away = place;
    away.caret = Pos::new(2, 0);
    away.anchor = None;
    s.app.content = Content::with_text(&long);
    s.app.content.show_caret();
    s.app.content.go_to(away);
    s.turn(&[]);
    s.turn(&[]);
    assert_eq!(s.app.content.place(), away);
    s.app.content.go_to(place);
    s.turn(&[]);
    // Typing brings the caret into view as ever.
    s.turn(&[letter("x")]);
    assert!(s.app.content.line_place(50).unwrap().0 < 420.0);
    // A text that has become shorter.
    s.app.content = Content::with_text("one\ntwo");
    s.app.content.go_to(place);
    s.turn(&[]);
    assert_eq!(
        (s.app.content.document().caret(), s.app.content.scrolled()),
        (Pos::new(1, 3), 0.0)
    );
}
