//! The bubble by the link that the caret is in, in a window without a desktop.

mod stage;

use std::time::Duration;

use cosmic::Element;
use cosmic::iced::advanced::mouse::{Button, Event as Mouse, ScrollDelta};
use cosmic::iced::keyboard::{Modifiers, key::Named};
use cosmic::iced::{Event, Length, Padding, Point, keyboard, touch, window};
use cosmic::widget::{Id, column, container, scrollable, space};
use cosmic_ext_markdown::{Action, Content, EditLink, Editor, Link, Pos, Syntax};
use stage::{App, Stage, down, letter, named, shift, to, up};

const ROW: f32 = 21.0;
/// The bubble starts this far below the row and is this tall.
const GAP: f32 = 4.0;
const TALL: f32 = 32.0;

#[derive(Clone, Debug)]
enum Message {
    Do(Action),
    Link(Link),
    Edit(EditLink),
    Right,
}

struct Page {
    content: Content,
    id: Id,
    /// What is above the editor.
    head: f32,
    /// The editor is as tall as its text and the page scrolls.
    scrolls: bool,
    read_only: bool,
    clicks_open: bool,
    as_text: bool,
    words: &'static str,
    edit: &'static str,
    links: Vec<Link>,
    /// The app edits links itself, and these came for it.
    edits: Option<Vec<EditLink>>,
}

impl App for Page {
    type Message = Message;

    fn view(&self) -> Element<'_, Message> {
        let mut editor = Editor::new(&self.content)
            .signs_at_caret(stage::signs())
            .id(self.id.clone())
            .on_action(Message::Do)
            .on_link(Message::Link)
            .on_right_click(|_| Message::Right)
            .link_bubble(self.words, self.edit)
            .links_open_at_click(self.clicks_open)
            .links_as_text(self.as_text)
            .padding(Padding::ZERO.left(10))
            .read_only(self.read_only);
        if self.edits.is_some() {
            editor = editor.on_edit_link(Message::Edit);
        }
        let head = container(space::vertical()).height(Length::Fixed(self.head));
        if self.scrolls {
            let all = column::with_capacity(2)
                .push(head)
                .push(editor.height(Length::Shrink));
            scrollable(all).height(Length::Fill).into()
        } else {
            column::with_capacity(2).push(head).push(editor).into()
        }
    }

    fn update(&mut self, message: Message) {
        match message {
            Message::Do(a) => self.content.perform(a),
            Message::Link(l) => self.links.push(l),
            Message::Edit(l) => self.edits.get_or_insert_default().push(l),
            Message::Right => {}
        }
    }
}

fn page(text: &str) -> Page {
    let syntax = Syntax {
        note_links: true,
        tags: true,
        embed: None,
    };
    Page {
        content: Content::with_syntax(text, syntax),
        id: Id::unique(),
        head: 0.0,
        scrolls: false,
        read_only: false,
        clicks_open: false,
        as_text: false,
        words: "Open link",
        edit: "",
        links: Vec::new(),
        edits: None,
    }
}

fn stage(page: Page) -> Stage<Page> {
    let mut s = Stage::new(page, 400, 420);
    s.focus(s.app.id.clone());
    s
}

fn go(s: &mut Stage<Page>, line: usize, col: usize) {
    s.app.content.document_mut().move_to(Pos::new(line, col));
    s.turn(&[]);
}

fn caret(s: &Stage<Page>) -> (usize, usize) {
    let p = s.app.content.document().caret();
    (p.line, p.col)
}

/// Whether a press at a point opens a link and leaves the caret alone. Nothing changes otherwise.
fn opens(s: &mut Stage<Page>, x: f32, y: f32) -> bool {
    rest(s);
    let (before, count) = (caret(s), s.app.links.len());
    s.turn(&[to(x, y), down(Button::Left)]);
    s.turn(&[up()]);
    let opened = s.app.links.len() > count;
    if opened {
        assert_eq!(caret(s), before, "the press moved the caret");
    } else {
        s.app
            .content
            .document_mut()
            .move_to(Pos::new(before.0, before.1));
        s.turn(&[]);
    }
    opened
}

/// Whether the ground of the bubble is in the picture, below a link in the first row.
fn is_seen(s: &Stage<Page>) -> bool {
    let row = (ROW + GAP) as usize + 3;
    let pixel = |x: usize| &s.pixels[(row * 400 + x) * 4..][..4];
    pixel(100) != pixel(390)
}

/// Time enough for the bubble to come and to take a press.
fn rest(s: &mut Stage<Page>) {
    s.turn(&[]);
    s.wait(Duration::from_millis(1000));
    s.turn(&[]);
}

/// Whether the bubble is in the window, asked without a press: with the pointer on it a press of the middle button is
/// taken, which the editor itself never does.
fn is_at(s: &mut Stage<Page>, x: f32, y: f32) -> bool {
    rest(s);
    s.turn(&[to(x, y), down(Button::Middle)]);
    s.taken[1]
}

const LINK: &str = "see [the site](https://x.org) now\nnext line\n[[Boat ramp|ramp]] #tag\nlast";

#[test]
fn it_stands_below_the_row_of_the_link_and_opens_it() {
    let mut s = stage(page(LINK));
    assert!(!is_at(&mut s, 50.0, ROW + GAP + 10.0));
    go(&mut s, 0, 6);
    // Above its top edge, below its bottom edge, and left of the link, which starts after "see ".
    assert!(!is_at(&mut s, 50.0, ROW + GAP - 1.0));
    assert!(!is_at(&mut s, 50.0, ROW + GAP + TALL + 1.0));
    assert!(!is_at(&mut s, 30.0, ROW + GAP + 10.0));
    assert!(is_at(&mut s, 50.0, ROW + GAP + 1.0));
    assert!(is_at(&mut s, 50.0, ROW + GAP + TALL - 1.0));
    assert!(opens(&mut s, 50.0, ROW + GAP + 10.0));
    assert_eq!(s.app.links, [Link::Web("https://x.org".into())]);
    // It stays, and the letters go where they went before.
    s.turn(&[letter("x")]);
    assert_eq!(
        s.app.content.document().lines()[0].text(),
        "see [txhe site](https://x.org) now"
    );
    assert!(opens(&mut s, 50.0, ROW + GAP + 10.0));
    // A link to a note.
    go(&mut s, 2, 3);
    assert!(opens(&mut s, 20.0, 3.0 * ROW + GAP + 10.0));
    assert_eq!(s.app.links[2], Link::Note("Boat ramp".into()));
}

#[test]
fn a_click_into_a_link_brings_it_and_one_elsewhere_takes_it_away() {
    let mut s = stage(page(LINK));
    go(&mut s, 3, 0);
    s.turn(&[to(60.0, 10.0), down(Button::Left)]);
    let y = ROW + GAP + 10.0;
    assert!(!is_at(&mut s, 60.0, y), "while the button is down");
    s.turn(&[to(60.0, 10.0), up()]);
    assert!(is_at(&mut s, 60.0, y));
    // The way from the link to the bubble, slowly.
    for i in 0..15 {
        s.turn(&[to(60.0, 10.0 + 2.0 * i as f32)]);
    }
    assert!(opens(&mut s, 60.0, y));
    s.turn(&[to(200.0, 3.0 * ROW + 10.0), down(Button::Left)]);
    s.turn(&[up()]);
    assert!(!is_at(&mut s, 60.0, y));
}

#[test]
fn a_press_right_after_it_came_goes_to_the_row_below_it() {
    let mut s = stage(page(LINK));
    let press = |s: &mut Stage<Page>, y| {
        s.turn(&[to(50.0, y), down(Button::Left)]);
        s.turn(&[up()]);
    };
    press(&mut s, 10.0);
    s.wait(Duration::from_millis(490));
    press(&mut s, ROW + GAP + 10.0);
    assert_eq!((caret(&s).0, s.app.links.len()), (1, 0));
    press(&mut s, 10.0);
    s.wait(Duration::from_millis(510));
    press(&mut s, ROW + GAP + 10.0);
    assert_eq!((caret(&s).0, s.app.links.len()), (0, 1));
}

#[test]
fn it_comes_when_the_keys_rest() {
    let mut s = stage(page(LINK));
    go(&mut s, 0, 3);
    for _ in 0..6 {
        s.turn(&[named(Named::ArrowRight)]);
        s.wait(Duration::from_millis(400));
        assert!(!is_seen(&s), "while the caret walks through it");
    }
    s.wait(Duration::from_millis(100));
    s.turn(&[]);
    assert!(is_seen(&s));
    // Once it is there, it stays while the caret is in this link.
    s.turn(&[named(Named::ArrowRight)]);
    s.turn(&[letter("x")]);
    assert!(is_seen(&s));
    // Typed as text, a new link has none either until the keys rest.
    let mut s = stage(page(""));
    for c in "https://x.org/a".chars() {
        s.turn(&[letter(&c.to_string())]);
        s.wait(Duration::from_millis(120));
        assert!(!is_seen(&s), "while {c} is typed");
    }
    // The frames that bring it are asked for.
    for _ in 0..4 {
        match s.redraw {
            window::RedrawRequest::At(next) => s.wait(next.duration_since(s.now)),
            _ => s.wait(Duration::ZERO),
        }
    }
    assert!(is_seen(&s));
}

#[test]
fn it_is_gone_outside_of_the_link_with_a_selection_and_by_a_tag() {
    let mut s = stage(page(LINK));
    let y = ROW + GAP + 10.0;
    for (col, there) in [(4, false), (5, true), (13, true), (29, false)] {
        go(&mut s, 0, col);
        assert_eq!(is_at(&mut s, 50.0, y), there, "caret at {col}");
    }
    go(&mut s, 0, 6);
    s.turn(&[shift(Named::ArrowRight)]);
    assert!(!is_at(&mut s, 50.0, y));
    go(&mut s, 2, 21);
    for x in (15..390).step_by(20) {
        assert!(!is_at(&mut s, x as f32, 3.0 * ROW + GAP + 10.0));
    }
}

#[test]
fn escape_sends_it_away_and_only_the_next_one_reaches_the_app() {
    let mut s = stage(page(LINK));
    let y = ROW + GAP + 10.0;
    go(&mut s, 0, 6);
    rest(&mut s);
    s.turn(&[named(Named::Escape)]);
    assert_eq!(s.taken, [true]);
    assert!(!is_at(&mut s, 50.0, y));
    // Moving and typing in the same link does not bring it back.
    s.turn(&[named(Named::ArrowRight), letter("x")]);
    assert!(!is_at(&mut s, 50.0, y));
    assert_eq!(
        s.app.content.document().lines()[0].text(),
        "see [thxe site](https://x.org) now"
    );
    // Leaving it does, and so does a click.
    go(&mut s, 1, 0);
    go(&mut s, 0, 6);
    assert!(is_at(&mut s, 50.0, y));
    s.turn(&[named(Named::Escape)]);
    s.turn(&[to(60.0, 10.0), down(Button::Left)]);
    s.turn(&[up()]);
    assert!(is_at(&mut s, 50.0, y));
    s.turn(&[named(Named::Escape)]);
    s.turn(&[named(Named::Escape)]);
    assert_eq!(s.taken, [false]);
    s.turn(&[letter("z")]);
    assert!(
        !s.app.content.text().contains('z'),
        "the second one gives the keyboard up"
    );
}

#[test]
fn escape_in_one_link_says_nothing_of_the_next() {
    let mut s = stage(page("[[a]] [[b]]"));
    go(&mut s, 0, 2);
    rest(&mut s);
    s.turn(&[named(Named::Escape)]);
    assert!(!is_at(&mut s, 20.0, ROW + GAP + 10.0));
    go(&mut s, 0, 8);
    assert!(opens(&mut s, 50.0, ROW + GAP + 10.0));
    assert_eq!(s.app.links, [Link::Note("b".into())]);
}

#[test]
fn it_goes_with_the_keyboard() {
    let mut s = stage(page(LINK));
    let y = ROW + GAP + 10.0;
    go(&mut s, 0, 6);
    s.turn(&[Event::Window(window::Event::Unfocused)]);
    assert!(!is_at(&mut s, 50.0, y));
    s.turn(&[named(Named::Escape)]);
    assert_eq!(s.taken, [false], "nothing is there for Escape to close");
    let mut s = stage(page(LINK));
    go(&mut s, 0, 6);
    s.turn(&[Event::Window(window::Event::Unfocused)]);
    s.turn(&[Event::Window(window::Event::Focused)]);
    assert!(is_at(&mut s, 50.0, y));
}

#[test]
fn what_is_typed_before_and_after_the_link_takes_it_away() {
    let y = ROW + GAP + 10.0;
    let mut s = stage(page("https://x.org"));
    // At its end an address goes on.
    s.turn(&[named(Named::End), letter("/")]);
    assert!(opens(&mut s, 20.0, y));
    assert_eq!(s.app.links, [Link::Web("https://x.org/".into())]);
    s.turn(&[letter(" ")]);
    assert!(!is_at(&mut s, 20.0, y));
    s.turn(&[named(Named::Home)]);
    assert!(is_at(&mut s, 20.0, y));
    s.turn(&[letter("(")]);
    assert!(!is_at(&mut s, 30.0, y));
    s.turn(&[letter("(")]);
    assert!(!is_at(&mut s, 30.0, y));
    s.turn(&[named(Named::ArrowRight)]);
    assert!(is_at(&mut s, 30.0, y));
}

#[test]
fn it_is_above_the_link_at_the_foot_and_follows_the_wheel() {
    let text = format!(
        "{}[link](https://x.org)\n{}",
        "line\n".repeat(30),
        "more\n".repeat(30)
    );
    let mut s = stage(page(&text));
    go(&mut s, 30, 3);
    // The caret was brought to the foot of the editor: its row ends 4 px above the edge.
    let top = s.app.content.line_place(30).unwrap().0;
    assert_eq!(top, 420.0 - 4.0 - ROW);
    assert!(is_at(&mut s, 40.0, top - GAP - 1.0));
    assert!(!is_at(&mut s, 40.0, top - GAP - TALL - 1.0));
    // With the wheel over the text, then over the bubble.
    let wheel = |y| {
        Event::Mouse(Mouse::WheelScrolled {
            delta: ScrollDelta::Lines { x: 0.0, y },
        })
    };
    s.turn(&[to(300.0, 100.0), wheel(-1.0)]);
    let top = top - 60.0;
    assert_eq!(s.app.content.line_place(30).unwrap().0, top);
    assert!(is_at(&mut s, 40.0, top + ROW + GAP + 1.0));
    s.turn(&[to(40.0, top + ROW + GAP + 10.0), wheel(-1.0)]);
    let top = top - 60.0;
    assert_eq!(s.app.content.line_place(30).unwrap().0, top);
    assert!(is_at(&mut s, 40.0, top + ROW + GAP + 1.0));
    // Out of view it is not there, and Escape is the app's.
    s.turn(&[to(300.0, 100.0), wheel(-6.0)]);
    assert!(s.app.content.line_place(30).unwrap().1 < 0.0);
    s.turn(&[named(Named::Escape)]);
    assert_eq!(s.taken, [false]);
}

#[test]
fn it_follows_the_row_of_the_caret_in_a_wrapped_link() {
    let label = "a label that is longer than one row of this window can ever be, so it goes on";
    let mut s = stage(page(&format!("[{label}](https://x.org)\n\n\nend")));
    go(&mut s, 0, 5);
    assert!(is_at(&mut s, 20.0, ROW + GAP + 1.0));
    go(&mut s, 0, 70);
    assert!(!is_at(&mut s, 20.0, ROW + GAP + 1.0));
    assert!(is_at(&mut s, 20.0, 2.0 * ROW + GAP + 1.0));
}

#[test]
fn it_is_where_the_link_is_on_a_scrolled_page() {
    let mut p = page("[link](https://x.org)\ntext");
    (p.head, p.scrolls) = (500.0, true);
    let mut s = stage(p);
    go(&mut s, 0, 3);
    let wheel = |y| {
        Event::Mouse(Mouse::WheelScrolled {
            delta: ScrollDelta::Pixels { x: 0.0, y },
        })
    };
    // 542 px of page in 420: scrolled by 122, the link is at 378 and only above it is room.
    s.turn(&[to(200.0, 50.0), wheel(-300.0)]);
    assert!(opens(&mut s, 40.0, 378.0 - GAP - 10.0));
    // Scrolled back by 60 the link is at 438, below the edge.
    s.turn(&[to(200.0, 50.0), wheel(60.0)]);
    for y in (0..420).step_by(10) {
        assert!(!is_at(&mut s, 40.0, y as f32));
    }
}

#[test]
fn a_field_of_one_row_has_it_outside_of_itself() {
    let mut p = page("[link](https://x.org)");
    (p.head, p.scrolls) = (100.0, true);
    let mut s = stage(p);
    go(&mut s, 0, 3);
    assert!(opens(&mut s, 40.0, 100.0 + ROW + GAP + 10.0));
}

#[test]
fn a_finger_opens_with_it() {
    let mut s = stage(page(LINK));
    go(&mut s, 0, 6);
    rest(&mut s);
    let (id, position) = (touch::Finger(1), Point::new(50.0, ROW + GAP + 10.0));
    s.turn(&[Event::Touch(touch::Event::FingerPressed { id, position })]);
    s.turn(&[Event::Touch(touch::Event::FingerLifted { id, position })]);
    assert_eq!((s.app.links.len(), caret(&s)), (1, (0, 6)));
}

#[test]
fn a_press_that_leaves_it_opens_nothing() {
    let mut s = stage(page(LINK));
    go(&mut s, 0, 6);
    rest(&mut s);
    s.turn(&[to(50.0, ROW + GAP + 10.0), down(Button::Left)]);
    s.turn(&[to(300.0, 300.0)]);
    s.turn(&[up()]);
    assert_eq!((s.app.links.len(), caret(&s)), (0, (0, 6)));
    assert!(s.app.content.document().selection().is_none());
}

#[test]
fn a_right_click_leaves_the_place_to_the_menu_of_the_app() {
    let mut s = stage(page(LINK));
    s.turn(&[to(60.0, 10.0), down(Button::Right)]);
    assert_eq!(caret(&s).0, 0);
    assert!(!is_at(&mut s, 60.0, ROW + GAP + 10.0));
    s.turn(&[to(60.0, 10.0), down(Button::Left)]);
    s.turn(&[up()]);
    assert!(is_at(&mut s, 60.0, ROW + GAP + 10.0));
}

#[test]
fn there_is_none_where_the_app_wants_none_or_a_click_opens() {
    let y = ROW + GAP + 10.0;
    let changes: [fn(&mut Page); 3] = [
        |p| p.words = "",
        |p| p.read_only = true,
        |p| p.clicks_open = true,
    ];
    for change in changes {
        let mut p = page(LINK);
        change(&mut p);
        let mut s = stage(p);
        go(&mut s, 0, 6);
        assert!(!is_at(&mut s, 50.0, y));
    }
}

#[test]
fn ctrl_and_a_click_still_opens() {
    let mut s = stage(page(LINK));
    s.turn(&[Event::Keyboard(keyboard::Event::ModifiersChanged(
        Modifiers::CTRL,
    ))]);
    s.turn(&[to(60.0, 10.0), down(Button::Left)]);
    s.turn(&[up()]);
    assert_eq!(s.app.links, [Link::Web("https://x.org".into())]);
}

#[test]
fn nothing_of_it_is_left_in_the_picture() {
    let mut s = stage(page(LINK));
    for (line, col) in [(0, 6), (0, 12), (2, 3), (3, 1), (0, 6), (1, 0)] {
        go(&mut s, line, col);
        rest(&mut s);
        assert_eq!(s.stale_pixels(), 0, "caret at {line}, {col}");
    }
}

fn with_edit(text: &str, own: bool) -> Stage<Page> {
    let mut p = page(text);
    p.edit = "Edit";
    p.edits = own.then(Vec::new);
    stage(p)
}

/// Where the second button is: "Open link" with its sign is about 100 px wide.
const EDIT: f32 = 155.0;

#[test]
fn edit_shows_the_link_as_text_until_the_caret_leaves_it() {
    let mut s = with_edit(LINK, false);
    let first = |s: &Stage<Page>| s.app.content.document().shown(0).text;
    go(&mut s, 0, 6);
    assert_eq!(first(&s), "see the site now");
    assert!(opens(&mut s, 60.0, ROW + GAP + 10.0));
    let press = |s: &mut Stage<Page>| {
        rest(s);
        s.turn(&[to(EDIT, ROW + GAP + 10.0), down(Button::Left)]);
        s.turn(&[up()]);
    };
    press(&mut s);
    assert_eq!((s.app.links.len(), caret(&s)), (1, (0, 6)));
    assert_eq!(first(&s), "see [the site](https://x.org) now");
    // The address is there to be typed in, and the bubble opens the link still, without a second button.
    assert!(is_at(&mut s, 60.0, ROW + GAP + 10.0));
    assert!(!is_at(&mut s, EDIT, ROW + GAP + 10.0));
    s.turn(&[to(300.0, 300.0)]);
    for _ in 0..20 {
        s.turn(&[named(Named::ArrowRight)]);
    }
    s.turn(&[letter("9")]);
    assert_eq!(first(&s), "see [the site](https://x.o9rg) now");
    s.turn(&[named(Named::End)]);
    assert_eq!(first(&s), "see the site now");
    go(&mut s, 0, 6);
    assert_eq!(first(&s), "see the site now");
}

#[test]
fn an_app_can_edit_the_link_itself() {
    let mut s = with_edit(LINK, true);
    go(&mut s, 0, 6);
    rest(&mut s);
    s.turn(&[to(EDIT, ROW + GAP + 10.0), down(Button::Left)]);
    s.turn(&[up()]);
    let link = s.app.edits.as_ref().and_then(|e| e.first()).cloned();
    let link = link.expect("a link to edit");
    assert_eq!(
        (link.label.as_str(), link.address.as_str()),
        ("the site", "https://x.org")
    );
    assert_eq!((link.from, link.to), (Pos::new(0, 4), Pos::new(0, 29)));
    let document = s.app.content.document_mut();
    assert!(document.set_link(&link, "it", "https://y.org"));
    s.turn(&[]);
    assert_eq!(
        s.app.content.document().lines()[0].text(),
        "see [it](https://y.org) now"
    );
}

#[test]
fn a_press_that_goes_from_one_button_to_the_other_does_nothing() {
    let mut s = with_edit(LINK, false);
    go(&mut s, 0, 6);
    rest(&mut s);
    s.turn(&[to(60.0, ROW + GAP + 10.0), down(Button::Left)]);
    s.turn(&[to(EDIT, ROW + GAP + 10.0)]);
    s.turn(&[up()]);
    assert_eq!((s.app.links.len(), caret(&s)), (0, (0, 6)));
    assert_eq!(s.app.content.document().shown(0).text, "see the site now");
}

#[test]
fn a_bare_address_is_its_own_text_and_needs_no_edit() {
    let mut s = with_edit("https://x.org", false);
    go(&mut s, 0, 6);
    assert!(is_at(&mut s, 50.0, ROW + GAP + 10.0));
    assert!(!is_at(&mut s, 125.0, ROW + GAP + 10.0));
    let mut s = with_edit("https://x.org", true);
    go(&mut s, 0, 6);
    assert!(is_at(&mut s, 125.0, ROW + GAP + 10.0));
}

#[test]
fn links_can_be_text_while_the_caret_is_in_them() {
    stage::show_signs(true);
    let mut p = page(LINK);
    p.as_text = true;
    let mut s = stage(p);
    go(&mut s, 0, 4);
    assert_eq!(
        s.app.content.document().shown(0).text,
        "see [the site](https://x.org) now"
    );
    assert!(is_at(&mut s, 50.0, ROW + GAP + 10.0));
    go(&mut s, 0, 2);
    assert_eq!(s.app.content.document().shown(0).text, "see the site now");
}
