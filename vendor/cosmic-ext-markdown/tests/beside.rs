//! The editor beside other things that take events: elements of the app in the text, a second editor, a scrolled page,
//! and all that can come in before the app has dealt with what was sent.

mod stage;

use std::time::Duration;

use cosmic::Element;
use cosmic::iced::advanced::input_method::Event as Ime;
use cosmic::iced::advanced::mouse::{self, Button};
use cosmic::iced::keyboard::{self, Modifiers, key::Named};
use cosmic::iced::window::RedrawRequest;
use cosmic::iced::{Event, Length, Point, touch};
use cosmic::widget::text_input::text_input;
use cosmic::widget::{Id, button, column, container, mouse_area, scrollable, text};
use cosmic_ext_markdown::{Action, Content, Edit, Editor, Line, LineKind, Pos, Syntax};
use stage::{App, Stage, ctrl, down, letter, named, shift, to, up};

#[derive(Clone, Debug)]
enum Message {
    Do(usize, Action),
    /// What was typed in a field, and the line it is in the place of.
    Field(String, String),
    Other,
}

/// What an element is.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Tall(f32),
    Fill,
    Field,
    Button,
    /// Takes the release of the left button.
    Release,
}

struct Page {
    editors: Vec<(Content, Id)>,
    kind: Kind,
    field: String,
    /// The line of the field that was typed in last.
    typed_in: String,
    /// The editor with `autofocus`.
    autofocus: Option<usize>,
    /// All editors show the first content.
    same: bool,
    /// The editor is in a page that scrolls, and so is as tall as it wants.
    scrolled: bool,
    gaps: bool,
    /// Another text field above or below the editors.
    above: bool,
    below: bool,
}

fn embed(line: &str) -> Option<f32> {
    line.starts_with("pic").then_some(60.0)
}

fn gaps(above: &Line, below: &Line) -> f32 {
    match (above.kind(), below.kind()) {
        (LineKind::Item(_), LineKind::Item(_)) => 2.0,
        (_, LineKind::Heading(_)) => 16.0,
        _ => 8.0,
    }
}

impl App for Page {
    type Message = Message;

    fn view(&self) -> Element<'_, Message> {
        let kind = self.kind;
        let editor = |i: usize| {
            let content = &self.editors[if self.same { 0 } else { i }].0;
            let mut e = Editor::new(content)
                .signs_at_caret(stage::signs())
                .id(self.editors[i].1.clone())
                .on_action(move |a| Message::Do(i, a))
                .embed(move |e| {
                    let label = container(text::body("element"));
                    match kind {
                        Kind::Tall(h) => label.height(Length::Fixed(h)).into(),
                        Kind::Fill => label.height(Length::Fill).into(),
                        Kind::Field => text_input("", self.field.clone())
                            .on_input(move |s| Message::Field(e.text.clone(), s))
                            .into(),
                        Kind::Button => button::text("Press").on_press(Message::Other).into(),
                        Kind::Release => {
                            mouse_area(label.height(Length::Fixed(60.0)).width(Length::Fill))
                                .on_release(Message::Other)
                                .into()
                        }
                    }
                });
            if self.autofocus == Some(i) {
                e = e.autofocus();
            }
            if self.gaps {
                e = e.gaps(gaps);
            }
            Element::from(e)
        };
        if self.scrolled {
            return scrollable(container(editor(0))).height(Length::Fill).into();
        }
        let field =
            || text_input("", self.field.clone()).on_input(|s| Message::Field("below".into(), s));
        let above = column::with_capacity(4).push_maybe(self.above.then(field));
        let all = (0..self.editors.len()).fold(above, |c, i| c.push(editor(i)));
        all.push_maybe(self.below.then(field)).into()
    }

    fn update(&mut self, message: Message) {
        match message {
            Message::Do(i, a) => self.editors[if self.same { 0 } else { i }].0.perform(a),
            Message::Field(line, s) => (self.typed_in, self.field) = (line, s),
            Message::Other => {}
        }
    }
}

fn content(text: &str) -> Content {
    let syntax = Syntax {
        embed: Some(embed),
        ..Syntax::default()
    };
    Content::with_syntax(text, syntax)
}

fn page(texts: &[&str]) -> Page {
    Page {
        editors: texts.iter().map(|t| (content(t), Id::unique())).collect(),
        kind: Kind::Tall(60.0),
        field: String::new(),
        typed_in: String::new(),
        autofocus: None,
        same: false,
        scrolled: false,
        gaps: false,
        above: false,
        below: false,
    }
}

/// The page in a window of 400 by 420, the keyboard in its first editor.
fn stage(page: Page) -> Stage<Page> {
    let mut s = Stage::new(page, 400, 420);
    s.focus(s.app.editors[0].1.clone());
    s
}

fn with(kind: Kind, text: &str) -> Stage<Page> {
    let mut p = page(&[text]);
    p.kind = kind;
    stage(p)
}

fn go(s: &mut Stage<Page>, line: usize, col: usize) {
    let d = s.app.editors[0].0.document_mut();
    d.move_to(Pos::new(line, col));
    s.turn(&[]);
}

fn text_of(s: &Stage<Page>, editor: usize) -> String {
    s.app.editors[editor].0.text()
}

fn middle(s: &Stage<Page>, line: usize) -> f32 {
    let (top, bottom) = s.app.editors[0].0.line_place(line).expect("a line");
    (top + bottom) / 2.0
}

fn click(s: &mut Stage<Page>, x: f32, y: f32) {
    s.turn(&[to(x, y), down(Button::Left)]);
    s.turn(&[up()]);
    s.turn(&[]);
}

fn commit(text: &str) -> Event {
    Event::InputMethod(Ime::Commit(text.into()))
}

// Keys and pointer in one turn

#[test]
fn a_box_clicked_together_with_an_enter_above_it_is_the_one_that_flips() {
    let mut s = stage(page(&["top\n- [ ] one\n- [ ] two\nend"]));
    go(&mut s, 0, 3);
    let y = middle(&s, 2);
    s.turn(&[named(Named::Enter), to(8.0, y), down(Button::Left), up()]);
    assert_eq!(text_of(&s, 0), "top\n\n- [ ] one\n- [x] two\nend");
}

#[test]
fn a_click_right_after_a_copy_does_not_change_what_is_copied() {
    let mut s = stage(page(&["one two\nthree"]));
    let click = [to(20.0, 31.0), down(Button::Left), up()];
    s.turn(&[&[shift(Named::End), ctrl("c")][..], &click].concat());
    s.turn(&[]);
    assert_eq!(s.clip.markdown(), Some("one two"));
    // The click counts too, once it is its turn, and is over.
    let content = &s.app.editors[0].0;
    assert_eq!(content.document().caret().line, 1);
    assert_eq!(content.document().selection(), None);
    s.turn(&[to(90.0, 10.0)]);
    assert_eq!(s.app.editors[0].0.document().selection(), None);
}

#[test]
fn a_cut_a_letter_and_a_click_are_carried_out_in_order() {
    let mut s = stage(page(&["one two\nthree"]));
    s.turn(&[
        shift(Named::End),
        ctrl("x"),
        letter("N"),
        to(200.0, 31.0),
        down(Button::Left),
        up(),
        letter("M"),
    ]);
    s.turn(&[]);
    assert_eq!(s.clip.markdown(), Some("one two"));
    assert_eq!(text_of(&s, 0), "N\nthreeM");
}

#[test]
fn letters_before_a_click_elsewhere_are_kept_and_those_after_it_go_there() {
    let mut p = page(&["one two"]);
    p.below = true;
    let mut s = stage(p);
    let keys = [shift(Named::End), ctrl("c"), named(Named::End), letter("N")];
    let elsewhere = [to(60.0, 405.0), down(Button::Left), up()];
    s.turn(&[&keys[..], &elsewhere, &[letter("f")]].concat());
    s.turn(&[]);
    s.turn(&[letter("g")]);
    assert_eq!(
        (text_of(&s, 0), s.app.field.as_str()),
        ("one twoN".into(), "fg")
    );
    assert_eq!(s.clip.markdown(), Some("one two"));
}

#[test]
fn a_click_that_waits_takes_the_keyboard_at_once() {
    let mut p = page(&["one two\nthree"]);
    p.below = true;
    let mut s = stage(p);
    let click = |y| [to(60.0, y), down(Button::Left), up()];
    let copy = [shift(Named::End), ctrl("c")];
    s.turn(&[&copy[..], &click(405.0), &click(31.0), &[letter("x")]].concat());
    s.turn(&[]);
    assert_eq!(
        (text_of(&s, 0), s.app.field.as_str()),
        ("one two\nthreex".into(), "")
    );
}

#[test]
fn a_shift_pressed_after_a_click_that_waits_does_not_make_it_select() {
    let mut s = stage(page(&["one two\nthree"]));
    let held = |m| Event::Keyboard(keyboard::Event::ModifiersChanged(m));
    let click = [to(200.0, 31.0), down(Button::Left), up()];
    let copy = [shift(Named::End), ctrl("c")];
    s.turn(&[&copy[..], &click, &[held(Modifiers::SHIFT)]].concat());
    s.turn(&[]);
    let caret = |s: &Stage<Page>| {
        let d = s.app.editors[0].0.document();
        (d.caret(), d.selection())
    };
    assert_eq!(caret(&s), (Pos::new(1, 5), None));
    // The shift counts from then on.
    s.turn(&[to(1.0, 31.0), down(Button::Left), up()]);
    let selected = Some((Pos::new(1, 0), Pos::new(1, 5)));
    assert_eq!(caret(&s), (Pos::new(1, 0), selected));
}

#[test]
fn a_tap_and_the_wheel_wait_for_a_copy_too() {
    let mut s = stage(page(&["line\n".repeat(60).as_str()]));
    let id = touch::Finger(1);
    let position = Point::new(20.0, 52.0);
    s.turn(&[
        shift(Named::End),
        ctrl("c"),
        Event::Touch(touch::Event::FingerPressed { id, position }),
        Event::Touch(touch::Event::FingerLifted { id, position }),
    ]);
    s.turn(&[]);
    assert_eq!(s.clip.markdown(), Some("line"));
    assert_eq!(s.app.editors[0].0.document().caret().line, 2);
}

#[test]
fn a_click_that_waits_does_not_take_the_keyboard_back_from_a_later_one() {
    let mut p = page(&["one two\nthree"]);
    p.below = true;
    let mut s = stage(p);
    s.turn(&[
        shift(Named::End),
        ctrl("c"),
        to(20.0, 31.0),
        down(Button::Left),
        up(),
        to(60.0, 405.0),
        down(Button::Left),
        up(),
    ]);
    s.turn(&[]);
    s.turn(&[named(Named::ArrowDown)]);
    s.turn(&[letter("f")]);
    assert_eq!(s.app.editors[0].0.document().caret().line, 1);
    assert!(!s.app.editors[0].0.document().is_active());
    assert_eq!(
        (text_of(&s, 0), s.app.field.as_str()),
        ("one two\nthree".into(), "f")
    );
}

// Who has the keyboard

#[test]
fn an_editor_that_appears_in_another_window_takes_the_keyboard_only_there() {
    let mut one = stage(page(&["one"]));
    one.turn(&[letter("a")]);
    let mut p = page(&["two"]);
    p.autofocus = Some(0);
    let mut two = Stage::new(p, 400, 420);
    one.turn(&[letter("b")]);
    two.turn(&[letter("c")]);
    assert_eq!(
        (text_of(&one, 0), text_of(&two, 0)),
        ("abone".into(), "ctwo".into())
    );
}

#[test]
fn an_editor_that_appears_with_autofocus_takes_the_keyboard_from_the_other() {
    let mut s = stage(page(&["one"]));
    s.turn(&[letter("a")]);
    s.app.editors.push((content("two"), Id::unique()));
    s.app.autofocus = Some(1);
    s.turn(&[]);
    s.turn(&[letter("x")]);
    s.turn(&[commit("é")]);
    s.turn(&[]);
    assert_eq!(
        (text_of(&s, 0), text_of(&s, 1)),
        ("aone".into(), "xétwo".into())
    );
    // It took the keyboard once, and does not take it again.
    click(&mut s, 200.0, 10.0);
    s.turn(&[letter("b")]);
    s.turn(&[]);
    s.turn(&[letter("c")]);
    assert_eq!(text_of(&s, 0), "aonebc");
    assert_eq!(text_of(&s, 1), "xétwo");
}

#[test]
fn an_editor_that_appears_above_another_takes_the_keyboard_as_well() {
    let mut s = stage(page(&["one"]));
    s.app.editors.insert(0, (content("new"), Id::unique()));
    s.app.autofocus = Some(0);
    s.turn(&[]);
    s.turn(&[letter("x")]);
    s.turn(&[commit("é")]);
    assert_eq!(
        (text_of(&s, 0), text_of(&s, 1)),
        ("xénew".into(), "one".into())
    );
}

#[test]
fn a_text_field_gives_the_keyboard_to_an_editor_that_appears() {
    let mut p = page(&["one"]);
    p.above = true;
    let mut s = stage(p);
    click(&mut s, 60.0, 15.0);
    s.turn(&[letter("f")]);
    s.app.editors.push((content("two"), Id::unique()));
    s.app.autofocus = Some(1);
    s.turn(&[]);
    s.turn(&[]);
    s.turn(&[letter("x")]);
    assert_eq!(
        (text_of(&s, 0), text_of(&s, 1), s.app.field.as_str()),
        ("one".into(), "xtwo".into(), "f")
    );
}

const WITH_ELEMENT: &str = "top\npic\nafter\nend";

#[test]
fn no_key_in_a_field_of_an_element_reaches_the_text() {
    let keys = [
        letter("m"),
        named(Named::Enter),
        named(Named::ArrowUp),
        named(Named::ArrowDown),
        named(Named::ArrowLeft),
        named(Named::Backspace),
        named(Named::Delete),
        named(Named::PageDown),
        ctrl("z"),
        ctrl("v"),
        commit("é"),
    ];
    for key in keys {
        let mut s = with(Kind::Field, WITH_ELEMENT);
        s.turn(&[letter("T")]);
        s.clip = stage::Clip::plain("clip");
        let y = middle(&s, 1);
        click(&mut s, 60.0, y);
        s.turn(std::slice::from_ref(&key));
        s.turn(&[letter("b")]);
        assert_eq!(text_of(&s, 0), "Ttop\npic\nafter\nend", "{key:?}");
        assert!(s.app.field.contains('b'), "{key:?}");
        assert_eq!(
            s.app.editors[0].0.document().caret(),
            Pos::new(0, 1),
            "{key:?}"
        );
    }
}

#[test]
fn a_press_on_an_element_takes_the_keyboard_and_one_on_a_check_box_does_not() {
    let mut s = with(Kind::Button, "top\n- [ ] a\npic\nend");
    click(&mut s, 8.0, 31.0);
    s.turn(&[letter("x")]);
    assert_eq!(text_of(&s, 0), "xtop\n- [x] a\npic\nend");
    let y = middle(&s, 2);
    click(&mut s, 30.0, y);
    s.turn(&[letter("y")]);
    assert_eq!(text_of(&s, 0), "xtop\n- [x] a\npic\nend");
}

#[test]
fn a_field_keeps_the_keyboard_when_lines_come_and_go_above_it() {
    let mut s = with(Kind::Field, "top\npic a\npic b\nend");
    let y = middle(&s, 2);
    click(&mut s, 60.0, y);
    let mut type_after = |text: &str| {
        let d = s.app.editors[0].0.document_mut();
        d.change_from_outside(text);
        s.turn(&[]);
        s.app.typed_in.clear();
        s.turn(&[letter("x")]);
        s.app.typed_in.clone()
    };
    assert_eq!(type_after("top\npic new\npic a\npic b\nend"), "pic b");
    assert_eq!(type_after("top\npic b\nend"), "pic b");
    // With its line the field goes, and no other takes its place.
    assert_eq!(type_after("top\npic a\nend"), "");
}

#[test]
fn a_text_put_in_place_of_another_starts_with_fields_of_its_own() {
    let mut s = with(Kind::Field, WITH_ELEMENT);
    let y = middle(&s, 1);
    click(&mut s, 60.0, y);
    s.turn(&[letter("a")]);
    assert_eq!(s.app.field, "a");
    s.app.editors[0].0 = content("x\npic of another note\ny");
    s.turn(&[]);
    s.turn(&[letter("b")]);
    assert_eq!(s.app.field, "a");
}

#[test]
fn a_release_that_an_element_takes_ends_the_drag() {
    let mut s = with(Kind::Release, "first line\npic\nlast line here");
    let y = middle(&s, 1);
    s.turn(&[to(1.0, 10.0), down(Button::Left)]);
    s.turn(&[to(50.0, y)]);
    s.turn(&[up()]);
    let selected = s.app.editors[0].0.document().selection();
    assert_eq!(selected, Some((Pos::new(0, 0), Pos::new(1, 0))));
    s.turn(&[to(60.0, y + 45.0)]);
    let document = s.app.editors[0].0.document();
    assert_eq!(
        (document.selection(), document.pointer_is_down()),
        (selected, false)
    );
}

// Sizes

#[test]
fn an_element_without_an_end_to_its_height_gets_the_one_it_was_claimed_with() {
    for kind in [Kind::Fill, Kind::Tall(f32::NAN), Kind::Tall(f32::INFINITY)] {
        let mut s = with(kind, WITH_ELEMENT);
        for line in 0..4 {
            go(&mut s, line, 0);
        }
        go(&mut s, 3, 0);
        assert_eq!(s.app.editors[0].0.line_place(2), Some((81.0, 102.0)));
    }
}

#[test]
fn an_editor_that_fills_a_scrolled_page_is_as_tall_as_its_text() {
    let mut p = page(&["line\n".repeat(50).as_str()]);
    p.scrolled = true;
    let mut s = stage(p);
    s.turn(&[named(Named::PageDown), named(Named::PageDown)]);
    assert_eq!(s.app.editors[0].0.document().caret().line, 50);
    s.turn(&[letter("x")]);
    assert!(text_of(&s, 0).ends_with("line\nx"));
    // The page ends where the text does: 51 rows of 21, of which 420 px are in view.
    s.turn(&[to(100.0, 100.0)]);
    let delta = mouse::ScrollDelta::Pixels { x: 0.0, y: -9000.0 };
    s.turn(&[Event::Mouse(mouse::Event::WheelScrolled { delta })]);
    click(&mut s, 100.0, 5.0);
    assert_eq!(s.app.editors[0].0.document().caret().line, 31);
}

#[test]
fn an_element_can_change_its_height() {
    let mut s = stage(page(&[WITH_ELEMENT]));
    let top = |s: &Stage<Page>| s.app.editors[0].0.line_place(2).expect("a line").0;
    assert_eq!(top(&s), 81.0);
    for (tall, below) in [(90.0, 111.0), (0.0, 21.0), (200.0, 221.0)] {
        s.app.kind = Kind::Tall(tall);
        s.turn(&[]);
        assert_eq!(top(&s), below);
    }
}

#[test]
fn the_app_sets_the_room_between_lines() {
    let mut p = page(&["one\ntwo\n# head\n- a\n- b\n```\ncode\n```\n|a|\n|-|\n|b|\nend"]);
    p.gaps = true;
    let mut s = stage(p);
    let place = |s: &Stage<Page>, l| s.app.editors[0].0.line_place(l).expect("a line");
    assert_eq!(place(&s, 0), (0.0, 21.0));
    assert_eq!(place(&s, 1), (29.0, 50.0));
    assert_eq!(place(&s, 2), (66.0, 109.0)); // a title is 43 tall
    assert_eq!(place(&s, 3), (117.0, 138.0));
    assert_eq!(place(&s, 4), (140.0, 161.0));
    assert_eq!(place(&s, 5), (169.0, 190.0));
    assert_eq!(place(&s, 6), (190.0, 211.0));
    assert_eq!(place(&s, 7), (211.0, 232.0));
    assert_eq!(place(&s, 8).0, 240.0);
    let table = place(&s, 10);
    assert_eq!(place(&s, 11).0, table.1 + 8.0);
    // A click between two lines goes to the upper one, and below a table into its last row.
    s.turn(&[to(100.0, 25.0), down(Button::Left)]);
    s.turn(&[up()]);
    assert_eq!(s.app.editors[0].0.document().caret(), Pos::new(0, 3));
    std::thread::sleep(Duration::from_millis(310));
    s.turn(&[to(100.0, table.1 + 4.0), down(Button::Left)]);
    s.turn(&[up()]);
    assert_eq!(s.app.editors[0].0.document().caret(), Pos::new(10, 2));
}

// Rest

#[test]
fn two_editors_of_one_content_come_to_rest() {
    let mut p = page(&["# a", ""]);
    p.same = true;
    let mut s = stage(p);
    for _ in 0..20 {
        s.wait(Duration::from_millis(16));
        assert!(!matches!(s.redraw, RedrawRequest::NextFrame));
    }
}

#[test]
fn at_rest_only_the_blink_asks_for_frames() {
    let mut s = stage(page(&["# a\npic\n- [ ] b\n| a |\n| - |\n| 1 |\nend"]));
    go(&mut s, 6, 0);
    s.turn(&[]);
    s.messages = 0;
    for _ in 0..50 {
        s.wait(Duration::from_millis(16));
        assert!(matches!(s.redraw, RedrawRequest::At(_)), "{:?}", s.redraw);
    }
    s.turn(&[named(Named::Escape)]);
    s.turn(&[]);
    assert!(matches!(s.redraw, RedrawRequest::Wait), "{:?}", s.redraw);
    assert_eq!(s.messages, 0);
}

// Small

#[test]
fn a_key_that_gives_two_characters_types_both() {
    let mut s = stage(page(&[""]));
    s.turn(&[letter("e\u{301}"), letter("لا")]);
    assert_eq!(text_of(&s, 0), "e\u{301}لا");
}

#[test]
fn pasting_an_empty_clipboard_leaves_the_selection() {
    let mut s = stage(page(&["keep"]));
    s.turn(&[ctrl("a")]);
    s.clip = stage::Clip::plain("");
    s.turn(&[ctrl("v")]);
    assert_eq!(text_of(&s, 0), "keep");
}

#[test]
fn an_action_for_a_line_that_is_gone_does_nothing() {
    let mut s = stage(page(&["- [ ] a"]));
    let id = s.app.editors[0].0.document().lines()[0].id();
    s.app.editors[0].0 = content("- [ ] b");
    s.app
        .update(Message::Do(0, Action::Edit(Edit::ToggleCheck { id })));
    assert_eq!(text_of(&s, 0), "- [ ] b");
}
