//! The widget in a window without a desktop: what only shows with layout, events in one batch, touch and time.

mod stage;

use std::time::Duration;

use cosmic::Element;
use cosmic::iced::advanced::input_method::Event as Ime;
use cosmic::iced::advanced::mouse::Button;
use cosmic::iced::keyboard::{Modifiers, key::Named};
use cosmic::iced::{Event, Length, Point, keyboard, touch};
use cosmic::widget::{Id, container, text};
use cosmic_ext_markdown::text::{Document, Reveal};
use cosmic_ext_markdown::{
    Action, CaretPlace, Content, Editor, Link, Motion, Pos, RightClick, Syntax,
};
use stage::{App, Stage, ctrl, down, letter, named, shift, to, up};

const ROW: f32 = 21.0;

#[derive(Clone, Debug)]
enum Message {
    Do(Action),
    Link(Link),
    Right(RightClick),
    Caret(Option<CaretPlace>),
}

struct Notes {
    content: Content,
    id: Id,
    read_only: bool,
    grows: bool,
    refuse_edits: bool,
    bubble: bool,
    links: Vec<Link>,
    right: Vec<RightClick>,
    caret: Option<CaretPlace>,
}

/// `pic TALL` is an element that tall.
fn embed(line: &str) -> Option<f32> {
    line.strip_prefix("pic ").map(|_| 100.0)
}

impl App for Notes {
    type Message = Message;

    fn view(&self) -> Element<'_, Message> {
        let editor = Editor::new(&self.content)
            .signs_at_caret(stage::signs())
            .id(self.id.clone())
            .on_action(Message::Do)
            .on_link(Message::Link)
            .on_right_click(Message::Right)
            .on_caret(Message::Caret)
            .link_bubble(if self.bubble { "Open link" } else { "" }, "")
            .read_only(self.read_only)
            .embed(|e| {
                let tall: f32 = e.text[4..].parse().unwrap_or(0.0);
                container(text::body("element"))
                    .height(Length::Fixed(tall))
                    .into()
            });
        if self.grows {
            editor.height(Length::Shrink).max_height(10.0 * ROW).into()
        } else {
            editor.into()
        }
    }

    fn update(&mut self, message: Message) {
        match message {
            Message::Do(a) if self.refuse_edits && a.is_edit() => {}
            Message::Do(a) => self.content.perform(a),
            Message::Link(l) => self.links.push(l),
            Message::Right(r) => self.right.push(r),
            Message::Caret(c) => self.caret = c,
        }
    }
}

fn notes(text: &str) -> Notes {
    let syntax = Syntax {
        note_links: true,
        tags: true,
        embed: Some(embed),
    };
    Notes {
        content: Content::with_syntax(text, syntax),
        id: Id::unique(),
        read_only: false,
        grows: false,
        refuse_edits: false,
        bubble: false,
        links: Vec::new(),
        right: Vec::new(),
        caret: None,
    }
}

fn stage(notes: Notes) -> Stage<Notes> {
    let mut s = Stage::new(notes, 400, 420);
    s.focus(s.app.id.clone());
    s
}

fn open(text: &str) -> Stage<Notes> {
    stage(notes(text))
}

fn caret(s: &Stage<Notes>) -> (usize, usize) {
    let p = s.app.content.document().caret();
    (p.line, p.col)
}

fn go(s: &mut Stage<Notes>, line: usize, col: usize) {
    s.app.content.document_mut().move_to(Pos::new(line, col));
    s.turn(&[]);
}

fn top(s: &Stage<Notes>, line: usize) -> f32 {
    s.app.content.line_place(line).expect("a line").0
}

fn click<A: App>(s: &mut Stage<A>, x: f32, y: f32) {
    s.turn(&[to(x, y), down(Button::Left)]);
    s.turn(&[up()]);
    // Two clicks this far apart are not a double click.
    std::thread::sleep(Duration::from_millis(310));
}

#[test]
fn keys_that_arrive_together_are_all_carried_out_in_order() {
    let mut s = open("first\npic 90\nlast");
    s.turn(&[
        named(Named::End),
        letter("x"),
        named(Named::ArrowDown),
        named(Named::ArrowDown),
        letter("y"),
        named(Named::ArrowUp),
        named(Named::ArrowUp),
        letter("z"),
    ]);
    // "lasty" ends nearest the end of "firstx".
    assert_eq!(s.app.content.text(), "firstxz\npic 90\nlasty");
}

#[test]
fn a_cut_among_keys_that_arrive_together_takes_what_they_selected() {
    let mut s = open("one **two** three");
    s.turn(&[
        shift(Named::ArrowRight),
        shift(Named::ArrowRight),
        shift(Named::ArrowRight),
        ctrl("x"),
        letter("1"),
        named(Named::End),
        ctrl("v"),
        shift(Named::Home),
        ctrl("c"),
        letter("!"),
    ]);
    assert_eq!(s.clip.markdown(), Some("1 **two** threeone"));
    assert_eq!(s.app.content.text(), "!");
}

#[test]
fn an_app_can_refuse_an_edit() {
    let mut n = notes("text");
    n.refuse_edits = true;
    let mut s = stage(n);
    s.turn(&[letter("x"), named(Named::ArrowRight), letter("y")]);
    assert_eq!((s.app.content.text(), caret(&s)), ("text".into(), (0, 1)));
}

#[test]
fn composed_text_enters_only_when_it_is_committed() {
    let mut s = open("a **b** c");
    go(&mut s, 0, 4);
    let preedit = |t: &str| Event::InputMethod(Ime::Preedit(t.into(), None));
    s.turn(&[Event::InputMethod(Ime::Opened), preedit("nihao")]);
    assert_eq!(s.app.content.text(), "a **b** c");
    s.turn(&[preedit(""), Event::InputMethod(Ime::Commit("你好".into()))]);
    assert_eq!(s.app.content.text(), "a **你好b** c");
}

#[test]
fn only_the_editor_with_the_keyboard_takes_keys_and_opens_lines() {
    stage::show_signs(true);
    let mut s = Stage::new(notes("# One"), 400, 420);
    s.turn(&[letter("x"), Event::InputMethod(Ime::Commit("y".into()))]);
    assert_eq!(s.app.content.text(), "# One");
    assert_eq!(s.app.content.document().shown(0).text, "One");
    assert_eq!(s.app.caret, None);
    s.focus(s.app.id.clone());
    s.turn(&[]);
    assert_eq!(s.app.content.document().shown(0).text, "# One");
    assert!(s.app.caret.is_some());
    s.turn(&[named(Named::Escape)]);
    s.turn(&[letter("x")]);
    assert_eq!(s.app.content.text(), "# One");
    assert_eq!(s.app.content.document().shown(0).text, "One");
    assert_eq!(s.app.caret, None);
}

/// Every line but the last, opened one after the other: what is below it stays where it is.
fn below_stays(text: &str) {
    stage::show_signs(true);
    let mut s = open(text);
    let last = s.app.content.document().lines().len() - 1;
    go(&mut s, last, 0);
    let tops = |s: &Stage<Notes>| (0..=last).map(|l| top(s, l)).collect::<Vec<_>>();
    let closed = tops(&s);
    for line in 0..last {
        let len = s.app.content.document().lines()[line].text().len();
        for col in [0, len / 2, len] {
            go(&mut s, line, col);
            assert_ne!(s.app.content.document().reveal(line), Reveal::Hidden);
            let open = tops(&s);
            let end = s.app.content.document().lines()[line].block().end;
            let blank = |l: usize| s.app.content.document().lines()[l].text().is_empty();
            for l in end..=last {
                // An empty line right below may give its room to the open one.
                assert!(
                    open[l] == closed[l] || blank(l),
                    "line {line} at {col}: line {l} went from {} to {}",
                    closed[l],
                    open[l]
                );
            }
            go(&mut s, last, 0);
            assert_eq!(tops(&s), closed, "line {line} closed again");
        }
    }
    assert_eq!(s.app.content.text(), text);
}

#[test]
fn nothing_below_moves_when_a_line_opens() {
    below_stays("# Head\ntext\npic 30\nmore\npic 50\n- [ ] item\npic 100\n> said\n---\nend");
    below_stays("| a | b |\n| - | - |\n| 1 | 2 |\n| 3 | 4 |\ntext\n```\ncode\n```\nend");
    // The address needs two more rows, and only one empty line is there for the first of the links.
    let link =
        "A line that nearly fills the row, [link](https://example.org/a/long/address/of/a/page)";
    below_stays(&format!("{link}\n\n\nend"));
}

#[test]
fn a_line_that_needs_a_row_moves_only_what_stands_before_the_next_empty_line() {
    stage::show_signs(true);
    let link = "A line that nearly fills the row, [link](https://example.org/a/long/a)";
    let mut s = open(&format!("{link}\nnext\n\nafter\n\nend"));
    go(&mut s, 5, 0);
    let tops = |s: &Stage<Notes>| (0..6).map(|l| top(s, l) / ROW).collect::<Vec<_>>();
    assert_eq!(tops(&s), [0.0, 1.0, 2.0, 3.0, 4.0, 5.0]);
    go(&mut s, 0, 40);
    // Two rows now; the empty line 2 has none left.
    assert_eq!(tops(&s), [0.0, 2.0, 3.0, 3.0, 4.0, 5.0]);
    go(&mut s, 5, 0);
    assert_eq!(tops(&s), [0.0, 1.0, 2.0, 3.0, 4.0, 5.0]);
}

#[test]
fn a_line_of_an_element_opens_inside_it() {
    stage::show_signs(true);
    let mut s = open("top\npic 44\npic 200\nend");
    go(&mut s, 1, 3);
    let p = s.app.caret.unwrap();
    // In the middle of a low element, at the top of a tall one.
    assert_eq!((p.top - top(&s, 1), p.bottom - p.top), (11.0, ROW));
    go(&mut s, 2, 3);
    assert_eq!(s.app.caret.unwrap().top, top(&s, 2));
}

#[test]
fn the_clicked_place_stays_under_the_pointer() {
    let long = "words and **bold** words that fill the row up to its end ".repeat(3);
    let mut s = open(&format!("{long}\n\nsome *other* line\nend"));
    go(&mut s, 0, 12);
    let y = top(&s, 2) + 10.0;
    click(&mut s, 60.0, y);
    assert_eq!(caret(&s).0, 2);
    assert!((top(&s, 2) + 10.0 - y).abs() < 1.0);
    let x = s.app.caret.unwrap().x;
    // The mark before the word is on show now, so the caret is up to its width to the right.
    assert!((60.0..76.0).contains(&(x + 5.0)), "{x}");
}

#[test]
fn the_text_above_the_caret_stands_still_while_lines_come_and_go_at_it() {
    let text: String = (0..100).map(|i| format!("line {i}\n")).collect();
    let mut s = open(&text);
    for scrolled in [0.0, 420.0] {
        let line = if scrolled > 0.0 { 30 } else { 5 };
        go(&mut s, line, 0);
        let by = scrolled - s.app.content.scrolled();
        s.app.content.perform(Action::Scroll(by));
        s.turn(&[]);
        let mut place = |keys: &[Event]| {
            s.turn(keys);
            assert_eq!(s.app.content.scrolled(), scrolled, "{keys:?}");
            top(&s, caret(&s).0)
        };
        let at = 210.0 - if scrolled > 0.0 { 0.0 } else { 105.0 };
        assert_eq!(place(&[]), at);
        // At the start of a line, where all of it moves on, and in the middle of one.
        assert_eq!(place(&[named(Named::Enter)]), at + ROW);
        assert_eq!(place(&[named(Named::Enter)]), at + 2.0 * ROW);
        assert_eq!(place(&[named(Named::Backspace)]), at + ROW);
        assert_eq!(place(&[named(Named::Backspace)]), at);
        assert_eq!(place(&[named(Named::Backspace)]), at - ROW);
        assert_eq!(place(&[named(Named::Enter)]), at);
        assert_eq!(place(&[ctrl("z")]), at - ROW);
        assert_eq!(place(&[ctrl("z")]), at);
    }
}

#[test]
fn another_document_can_take_the_place_of_one_with_more_changes() {
    let mut s = open("one");
    s.turn(&[letter("a"), letter("b")]);
    *s.app.content.document_mut() = Document::new("two\nthree");
    s.turn(&[]);
    assert_eq!(top(&s, 1), ROW);
    // One with as many changes and lines is another one too: its first line takes two rows and more.
    let text = format!("{}\nthree", "many words ".repeat(10));
    *s.app.content.document_mut() = Document::new(&text);
    s.turn(&[]);
    assert!(top(&s, 1) >= 2.0 * ROW, "{}", top(&s, 1));
}

#[test]
fn a_change_from_outside_leaves_the_caret_where_it_is_on_screen() {
    let text: String = (0..60).map(|i| format!("line {i}\n")).collect();
    let mut s = open(&text);
    go(&mut s, 30, 4);
    let before = (s.app.caret.unwrap(), s.app.content.scrolled());
    let changed = format!(
        "new\nnew\nnew\n{}",
        text.replace("line 10\n", "line 10\n\n\n")
    );
    s.app.content.document_mut().change_from_outside(&changed);
    s.turn(&[]);
    assert_eq!(caret(&s), (35, 4));
    assert_eq!(s.app.caret.unwrap(), before.0);
    assert_eq!(s.app.content.scrolled(), before.1 + 5.0 * ROW);
    // The same when the caret is out of view: the first line in view stays.
    s.turn(&[to(50.0, 50.0), wheel(-10.0)]);
    let first = (0..70).find(|l| top(&s, *l) >= 0.0).unwrap();
    let y = top(&s, first);
    let more = format!("again\n{}", s.app.content.text());
    s.app.content.document_mut().change_from_outside(&more);
    s.turn(&[]);
    assert_eq!(top(&s, first + 1), y);
}

#[test]
fn lines_from_outside_in_view_above_the_caret_do_not_move_it() {
    let text: String = (0..60).map(|i| format!("line {i}\n")).collect();
    let mut s = open(&text);
    go(&mut s, 30, 4);
    let before = s.app.caret.unwrap();
    assert!(top(&s, 27) > 0.0);
    let changed = text.replace("line 27\n", "line 27\n\n\n");
    s.app.content.document_mut().change_from_outside(&changed);
    s.turn(&[]);
    assert_eq!(caret(&s), (32, 4));
    assert_eq!(s.app.caret.unwrap(), before);
}

fn wheel(notches: f32) -> Event {
    use cosmic::iced::advanced::mouse::{Event as Mouse, ScrollDelta};
    let delta = ScrollDelta::Lines { x: 0.0, y: notches };
    Event::Mouse(Mouse::WheelScrolled { delta })
}

#[test]
fn small_turns_of_a_wheel_add_up_to_whole_quarters_of_a_pixel() {
    let mut s = open(&"line\n".repeat(60));
    let mut scrolled = Vec::new();
    for _ in 0..10 {
        s.app.content.perform(Action::Scroll(0.1));
        scrolled.push(s.app.content.scrolled());
    }
    assert_eq!(scrolled[..5], [0.0, 0.25, 0.25, 0.5, 0.5]);
    assert_eq!(scrolled[9], 1.0);
    s.app.content.perform(Action::Scroll(33.3));
    assert_eq!(s.app.content.scrolled(), 34.25);
    s.app.content.perform(Action::Scroll(f32::INFINITY));
    s.app.content.perform(Action::Scroll(-1.0));
    s.turn(&[]);
    assert_eq!(top(&s, 1) - top(&s, 0), 21.0);
}

#[test]
fn a_drag_held_below_the_text_scrolls_and_selects_on() {
    let text: String = (0..100).map(|i| format!("line {i}\n")).collect();
    let mut s = open(&text);
    s.turn(&[to(30.0, 10.0), down(Button::Left)]);
    s.turn(&[to(30.0, 470.0)]);
    let start = s.app.content.scrolled();
    let mut last = start;
    for _ in 0..30 {
        s.wait(Duration::from_millis(16));
        let now = s.app.content.scrolled();
        // 50 pixels out: 400 pixels a second, in steps of a quarter.
        assert!((now - last - 6.4).abs() < 0.3, "{last} to {now}");
        last = now;
    }
    // Nothing gets lost on the way.
    assert!((last - start - 30.0 * 6.4).abs() < 0.3, "{start} to {last}");
    let (a, b) = s.app.content.document().selection().unwrap();
    assert_eq!(a.line, 0);
    assert_eq!(b.line, ((419.0 + last) / ROW) as usize);
    s.turn(&[up()]);
    s.wait(Duration::from_millis(100));
    assert_eq!(s.app.content.scrolled(), last);
    // And up again, to the start.
    s.turn(&[to(30.0, 100.0), down(Button::Left)]);
    s.turn(&[to(30.0, -300.0)]);
    for _ in 0..30 {
        s.wait(Duration::from_millis(50));
    }
    assert_eq!((s.app.content.scrolled(), caret(&s).0), (0.0, 0));
}

#[test]
fn a_press_counts_where_it_was_made() {
    let mut s = open("- [ ] first line\nsecond line\nthird line\nfourth line");
    s.turn(&[
        to(30.0, 31.0),
        down(Button::Left),
        to(30.0, 73.0),
        to(300.0, 73.0),
        up(),
    ]);
    let (a, b) = s.app.content.document().selection().unwrap();
    assert_eq!((a.line, b), (1, Pos::new(3, 11)));
    s.turn(&[to(8.0, 10.0), down(Button::Left), up(), to(200.0, 73.0)]);
    assert!(s.app.content.text().starts_with("- [x]"));
}

#[test]
fn a_finger_scrolls_and_a_tap_puts_the_caret() {
    let text: String = (0..100).map(|i| format!("line {i}\n")).collect();
    let mut s = open(&text);
    let id = touch::Finger(1);
    let at = |y| Point::new(30.0, y);
    let finger = |e| Event::Touch(e);
    s.turn(&[finger(touch::Event::FingerPressed {
        id,
        position: at(300.0),
    })]);
    s.turn(&[finger(touch::Event::FingerMoved {
        id,
        position: at(200.0),
    })]);
    s.turn(&[finger(touch::Event::FingerMoved {
        id,
        position: at(90.0),
    })]);
    s.turn(&[finger(touch::Event::FingerLifted {
        id,
        position: at(90.0),
    })]);
    assert_eq!((s.app.content.scrolled(), caret(&s)), (210.0, (0, 0)));
    s.turn(&[
        finger(touch::Event::FingerPressed {
            id,
            position: at(31.0),
        }),
        finger(touch::Event::FingerMoved {
            id,
            position: at(33.0),
        }),
        finger(touch::Event::FingerLifted {
            id,
            position: at(33.0),
        }),
    ]);
    assert_eq!(caret(&s).0, 11);
    assert_eq!(s.app.content.scrolled(), 210.0);
}

#[test]
fn a_right_click_says_where_and_keeps_a_selection_it_is_on() {
    let mut s = open("see [site](https://x.org) and #tag\nplain");
    s.turn(&[to(34.0, 10.0), down(Button::Right)]);
    let r = s.app.right.pop().unwrap();
    assert_eq!(r.link, Some(Link::Web("https://x.org".into())));
    assert_eq!((r.at, r.place.line), (Point::new(34.0, 10.0), 0));
    assert_eq!(caret(&s), (0, r.place.col));
    s.app
        .content
        .document_mut()
        .select(Pos::new(0, 0), Pos::new(1, 5));
    s.turn(&[]);
    s.turn(&[to(20.0, 30.0), down(Button::Right)]);
    assert!(s.app.content.document().selection().is_some());
    assert_eq!(s.app.right.pop().unwrap().link, None);
    // Far right of the text.
    s.turn(&[to(390.0, 30.0), down(Button::Right)]);
    assert_eq!(s.app.right.pop().unwrap().place, Pos::new(1, 5));
}

#[test]
fn a_link_opens_with_ctrl_and_only_without_a_drag() {
    let mut s = open("[site](https://x.org) end\nnext");
    go(&mut s, 1, 0);
    let mods = |m| Event::Keyboard(keyboard::Event::ModifiersChanged(m));
    click(&mut s, 10.0, 10.0);
    assert!(s.app.links.is_empty());
    go(&mut s, 1, 0);
    s.turn(&[mods(Modifiers::CTRL)]);
    click(&mut s, 10.0, 10.0);
    assert_eq!(s.app.links, [Link::Web("https://x.org".into())]);
    go(&mut s, 1, 0);
    s.turn(&[to(10.0, 10.0), down(Button::Left)]);
    s.turn(&[to(60.0, 10.0), up()]);
    // Beside the text.
    click(&mut s, 300.0, 10.0);
    assert_eq!(s.app.links.len(), 1);
}

#[test]
fn a_read_only_text_can_be_selected_and_copied_and_its_links_open() {
    let mut n = notes("# One\n[site](https://x.org) end\n- [ ] box");
    n.read_only = true;
    let text = n.content.text();
    let mut s = stage(n);
    s.turn(&[
        ctrl("a"),
        ctrl("c"),
        ctrl("v"),
        letter("x"),
        named(Named::Enter),
        ctrl("x"),
    ]);
    assert_eq!(
        (s.app.content.text(), s.clip.markdown()),
        (text.clone(), Some(text.as_str()))
    );
    assert_eq!(s.app.content.document().open_lines(), 0..0);
    let y = top(&s, 1) + 10.0;
    click(&mut s, 10.0, y);
    assert_eq!(s.app.links.len(), 1);
    let y = top(&s, 2) + 10.0;
    click(&mut s, 8.0, y);
    assert_eq!(s.app.content.document().lines()[2].text(), "- [ ] box");
}

#[test]
fn a_check_box_flips_its_line_and_moves_nothing() {
    let mut s = open("para **b**\n- [ ] one\n  - [x] two");
    go(&mut s, 0, 7);
    let before = (caret(&s), s.app.content.document().open_lines(), top(&s, 2));
    // In the room beside the first box, and on the second one.
    click(&mut s, 21.0, 31.0);
    click(&mut s, 32.0, 52.0);
    assert_eq!(s.app.content.text(), "para **b**\n- [x] one\n  - [ ] two");
    assert_eq!(
        before,
        (caret(&s), s.app.content.document().open_lines(), top(&s, 2))
    );
}

#[test]
fn a_box_that_is_scrolled_away_is_not_pressed_outside_of_the_editor() {
    struct Below(Notes);
    impl App for Below {
        type Message = Message;
        fn view(&self) -> Element<'_, Message> {
            let head = container(text::body("head")).height(Length::Fixed(100.0));
            cosmic::widget::column::with_capacity(2)
                .push(head)
                .push(self.0.view())
                .into()
        }
        fn update(&mut self, m: Message) {
            self.0.update(m);
        }
    }
    let text = "- [ ] box\n".repeat(60);
    let mut s = Stage::new(Below(notes(&text)), 400, 420);
    s.turn(&[to(100.0, 200.0), wheel(-1.0)]);
    assert_eq!(s.app.0.content.scrolled(), 60.0);
    for y in [50.0, 60.0, 71.0, 80.0, 90.0] {
        s.turn(&[to(8.0, y), down(Button::Left)]);
        s.turn(&[up()]);
    }
    assert_eq!(s.app.0.content.text(), text);
    s.turn(&[to(8.0, 113.0), down(Button::Left)]);
    s.turn(&[up()]);
    assert_ne!(s.app.0.content.text(), text);
}

#[test]
fn a_field_grows_with_its_text_and_then_scrolls() {
    struct Form(Notes, std::cell::Cell<f32>);
    impl App for Form {
        type Message = Message;
        fn view(&self) -> Element<'_, Message> {
            self.0.view()
        }
        fn update(&mut self, m: Message) {
            if let Message::Caret(Some(c)) = &m {
                self.1.set(c.area.height);
            }
            self.0.update(m);
        }
    }
    let mut n = notes("");
    n.grows = true;
    let mut s = Stage::new(Form(n, 0.0.into()), 400, 420);
    s.focus(s.app.0.id.clone());
    s.turn(&[]);
    let mut heights = vec![s.app.1.get()];
    for _ in 0..11 {
        s.turn(&[named(Named::Enter)]);
        s.turn(&[]);
        heights.push(s.app.1.get());
    }
    let rows: Vec<f32> = heights.iter().map(|h| h / ROW).collect();
    assert_eq!(rows, [1., 2., 3., 4., 5., 6., 7., 8., 9., 10., 10., 10.]);
    assert_eq!(s.app.0.content.scrolled(), 2.0 * ROW);
}

#[test]
fn left_is_left_in_text_that_runs_from_right_to_left() {
    let mut s = open("שלום עולם\nabc");
    let mut at = Vec::new();
    for _ in 0..3 {
        at.push((caret(&s).1, s.app.caret.unwrap().x));
        s.turn(&[named(Named::ArrowLeft)]);
        s.turn(&[]);
    }
    assert_eq!(at.iter().map(|a| a.0).collect::<Vec<_>>(), [0, 2, 4]);
    assert!(
        at[0].1 > 300.0 && at[0].1 > at[1].1 && at[1].1 > at[2].1,
        "{at:?}"
    );
    s.turn(&[named(Named::ArrowRight)]);
    assert_eq!(caret(&s), (0, 4));
}

#[test]
fn the_switch_to_text_keeps_the_caret_and_its_place() {
    let text = "- [ ] item **b**\n".repeat(40);
    let mut s = open(&text);
    go(&mut s, 20, 9);
    let before = s.app.caret.unwrap();
    s.app.content.document_mut().set_as_text(true);
    s.turn(&[]);
    s.turn(&[]);
    assert_eq!(caret(&s), (20, 9));
    assert_eq!(s.app.caret.unwrap().top, before.top);
    s.turn(&[letter("x")]);
    s.app.content.document_mut().set_as_text(false);
    s.app.content.document_mut().undo();
    s.turn(&[]);
    assert_eq!((s.app.content.text(), caret(&s)), (text, (20, 9)));
}

#[test]
fn a_click_in_a_table_goes_to_its_cell() {
    let mut s = open("| a | b |\n| - | - |\n| one | two |\n| x | y |\nend");
    go(&mut s, 4, 0);
    click(&mut s, 215.0, 60.0);
    assert_eq!(caret(&s), (2, 9));
    // Beside the words it is their end, and a second click selects the word.
    click(&mut s, 300.0, 60.0);
    assert_eq!(caret(&s), (2, 11));
}

#[test]
fn odd_characters_stay_and_do_not_break_a_line_apart() {
    let text = "a\rb\u{b}c\u{85}d\u{2028}e\u{2029}f\tg\n\u{feff}h";
    let mut s = open(text);
    s.turn(&[named(Named::End)]);
    assert_eq!(caret(&s), (0, 18));
    let x = s.app.caret.unwrap().x;
    s.turn(&[
        named(Named::Home),
        named(Named::ArrowDown),
        named(Named::ArrowUp),
    ]);
    assert!(x > 40.0);
    assert_eq!((s.app.content.text(), caret(&s)), (text.into(), (0, 0)));
}

#[test]
fn page_down_and_the_ends_keep_the_caret_in_view() {
    let text = format!("{}pic 390\n{}", "line\n".repeat(30), "more\n".repeat(30));
    let mut s = open(&text);
    let seen = |s: &Stage<Notes>| {
        let c = s.app.caret.unwrap();
        c.top >= 0.0 && c.bottom <= 420.0
    };
    let mut last = 0;
    for _ in 0..12 {
        s.turn(&[named(Named::PageDown)]);
        s.turn(&[]);
        let line = caret(&s).0;
        assert!(
            seen(&s) && line >= last && line - last <= 20,
            "{last} to {line}"
        );
        last = line;
    }
    assert_eq!(last, 61);
    s.app.content.perform(Action::Move(Motion::DocumentStart));
    s.turn(&[]);
    assert!(seen(&s) && s.app.content.scrolled() == 0.0);
}

#[test]
fn what_is_painted_again_is_all_that_changed() {
    let mut s = open(
        "# Head\n\nsome **bold** words and [a link](https://x.org) that go on and on to a second row\n\n- [ ] box\npic 60\nend",
    );
    s.turn(&[to(30.0, 75.0), down(Button::Left)]);
    for y in [90.0, 100.0, 120.0, 150.0, 170.0, 200.0, 225.0] {
        s.turn(&[to(80.0, y)]);
        assert_eq!(s.stale_pixels(), 0, "drag to {y}");
    }
}

/// The same drawn text in iced's editor says which character is at a point.
#[test]
fn a_click_finds_the_character_that_is_drawn_there() {
    use cosmic::iced::widget::text_editor as old;
    struct Old(old::Content);
    impl App for Old {
        type Message = old::Action;
        fn view(&self) -> Element<'_, old::Action> {
            old::TextEditor::new(&self.0)
                .on_action(|a| a)
                .line_height(cosmic::iced::advanced::text::LineHeight::Absolute(
                    ROW.into(),
                ))
                .padding(0)
                .height(Length::Fill)
                .into()
        }
        fn update(&mut self, a: old::Action) {
            self.0.perform(a);
        }
    }
    let marks = [
        "[[Boat ramp|",
        "]]",
        "](https://example.org/a)",
        "](https://example.org/signs/long)",
        "[",
    ];
    let source = "Take [the lower road](https://example.org/a) to [[Boat ramp|the ramp]] and then follow \
                  [the signs](https://example.org/signs/long) as far as the farm goes this year.\n\nend";
    let drawn = "Take the lower road to the ramp and then follow the signs as far as the farm goes this \
                 year.\n\nend";
    let visible = |s: &str| {
        marks
            .iter()
            .fold(s.to_string(), |s, m| s.replace(m, ""))
            .len()
    };
    assert_eq!(visible(source), drawn.len());
    let mut a = Stage::new(Old(old::Content::with_text(drawn)), 400, 420);
    let mut b = open(source);
    for y in [8.0, 29.0] {
        for x in [
            3.0, 12.0, 61.0, 118.0, 155.0, 197.0, 243.0, 280.0, 351.0, 398.0,
        ] {
            click(&mut a, x, y);
            go(&mut b, 2, 0);
            click(&mut b, x, y);
            let (line, col) = caret(&b);
            let got = visible(&source.lines().nth(line).unwrap()[..col]);
            let want = a.app.0.cursor().position;
            assert_eq!((line, got), (want.line, want.column), "at {x}, {y}");
        }
    }
}

#[test]
fn it_works_inside_something_that_is_scrolled() {
    struct Page(Notes);
    impl App for Page {
        type Message = Message;
        fn view(&self) -> Element<'_, Message> {
            let head = container(text::body("head")).height(Length::Fixed(300.0));
            let all = cosmic::widget::column::with_capacity(2)
                .push(head)
                .push(self.0.view());
            cosmic::widget::scrollable(all).height(Length::Fill).into()
        }
        fn update(&mut self, m: Message) {
            self.0.update(m);
        }
    }
    let mut n = notes("- [ ] one\nsecond line\nthird line\n\n\n\n\n\n\n\nend");
    n.grows = true;
    let mut s = Stage::new(Page(n), 400, 220);
    s.turn(&[to(100.0, 100.0), wheel(-5.0)]);
    // 300 px of head and 210 px of text in 220 px: scrolled by 290, so the text starts at 10.
    s.turn(&[to(8.0, 20.0), down(Button::Left)]);
    s.turn(&[up()]);
    assert_eq!(s.app.0.content.document().lines()[0].text(), "- [x] one");
    s.turn(&[to(20.0, 41.0), down(Button::Left), to(200.0, 62.0), up()]);
    let (a, b) = s.app.0.content.document().selection().unwrap();
    assert_eq!((a.line, b), (1, Pos::new(2, 10)));
}

/// Keys, pointer, changes from outside and time in any order: nothing breaks, what is painted is right, and undo leads
/// back to the text at the start.
#[test]
fn any_order_of_input_is_dealt_with() {
    let text = "# Head\n\nsome **bold** and [a *link*](https://x.org) that is long enough for two rows\n\n\
                - [ ] one\n  1. two\n\n| a | b |\n| - | :-: |\n| 1 | **2** |\n\n```\ncode\n```\n\n> said\n\
                pic 30\npic 120\n---\nשלום *עולם*\n[[Note|name]] #tag\n\nend";
    for seed in [3u64, 17, 2026] {
        let mut s = open(text);
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut pick = |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        let keys = [
            Named::ArrowUp,
            Named::ArrowDown,
            Named::ArrowLeft,
            Named::ArrowRight,
            Named::Home,
            Named::End,
            Named::PageUp,
            Named::PageDown,
            Named::Enter,
            Named::Backspace,
            Named::Delete,
        ];
        let words = ["a", "*", "`", "|", "[", "]", "#", " ", "-", "é", "ש"];
        for step in 0..500 {
            let mut batch = Vec::new();
            for _ in 0..=pick(3) {
                let (x, y) = (pick(420) as f32, pick(460) as f32 - 20.0);
                batch.push(match pick(12) {
                    0..=2 => named(keys[pick(11) as usize]),
                    3 => shift(keys[pick(8) as usize]),
                    4..=5 => letter(words[pick(11) as usize]),
                    6 => ctrl(["x", "c", "v", "z", "y", "a"][pick(6) as usize]),
                    7 => down(Button::Left),
                    8 => up(),
                    9 => wheel(pick(7) as f32 - 3.0),
                    _ => to(x, y),
                });
            }
            s.turn(&batch);
            s.now += Duration::from_millis(pick(40));
            match pick(40) {
                0 => {
                    let on = s.app.content.document().is_as_text();
                    s.app.content.document_mut().set_as_text(!on);
                }
                1 => s.resize(200 + pick(200) as u32),
                2 => s.resize(400),
                _ => {}
            }
            if step % 25 == 0 {
                // A letter can reach a pixel past the measured width of its row, which iced does not paint again. The
                // caret alone would be 21.
                let stale = s.stale_pixels();
                assert!(stale < 12, "seed {seed}, step {step}: {stale} pixels");
            }
        }
        while s.app.content.document().can_undo() {
            s.app.content.document_mut().undo();
        }
        s.turn(&[]);
        assert_eq!(s.app.content.text(), text, "seed {seed}");
    }
}

#[test]
fn an_app_takes_over_keys_and_the_clipboard() {
    use cosmic_ext_markdown::{Binding, Clip, Edit};
    #[derive(Clone, Debug)]
    enum Own {
        Do(Action),
        Bold,
        Copied(Clip),
        Paste,
    }
    struct Keys(Content, Id, Vec<String>);
    impl App for Keys {
        type Message = Own;
        fn view(&self) -> Element<'_, Own> {
            Editor::new(&self.0)
                .signs_at_caret(stage::signs())
                .id(self.1.clone())
                .on_action(Own::Do)
                .on_copy(Own::Copied)
                .on_paste(Own::Paste)
                .key_binding(|press| match press.key.to_latin(press.physical_key) {
                    Some('b') if press.modifiers.command() => Some(Binding::Sequence(vec![
                        Binding::Action(Action::SelectWord),
                        Binding::Copy,
                        Binding::Custom(Own::Bold),
                    ])),
                    Some('q') => None,
                    _ => Binding::from_key_press(press),
                })
                .into()
        }
        fn update(&mut self, m: Own) {
            match m {
                Own::Do(a) => self.0.perform(a),
                Own::Bold => {
                    let d = self.0.document_mut();
                    let (a, b) = d.selection().expect("a word");
                    let word = d.slice(a, b);
                    d.insert(&format!("**{word}**"));
                }
                Own::Copied(clip) => self.2.push(clip.markdown),
                Own::Paste => self.0.perform(Action::Edit(Edit::Insert('P'))),
            }
        }
    }
    let id = Id::unique();
    let mut s = Stage::new(
        Keys(Content::with_text("one two"), id.clone(), Vec::new()),
        400,
        420,
    );
    s.focus(id);
    s.turn(&[
        ctrl("b"),
        letter("q"),
        letter("x"),
        named(Named::End),
        ctrl("v"),
    ]);
    s.turn(&[]);
    s.turn(&[]);
    assert_eq!(s.app.0.text(), "**one**x twoP");
    assert_eq!(
        (s.app.2.clone(), s.clip.markdown()),
        (vec!["one".to_string()], None)
    );
}
