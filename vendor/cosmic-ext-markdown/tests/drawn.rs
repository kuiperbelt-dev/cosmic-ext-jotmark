//! What is on screen and what the system is told: selection, marks, placeholder, caret, composed text.

mod stage;

use std::time::Duration;

use cosmic::Element;
use cosmic::iced::advanced::input_method::{Event as Ime, InputMethod};
use cosmic::iced::advanced::mouse::{self, Button};
use cosmic::iced::keyboard::key::Named;
use cosmic::iced::window::RedrawRequest;
use cosmic::iced::{Event, Length, Point, touch};
use cosmic::widget::{Id, scrollable};
use cosmic_ext_markdown::{Action, Content, Editor, Link, Pos, Syntax};
use stage::{App, Stage, down, letter, named, shift, to, up};

#[derive(Clone, Debug)]
enum Message {
    Do(Action),
    Link(Link),
    Right,
}

struct Page {
    content: Content,
    id: Id,
    marks: Vec<(Pos, Pos)>,
    placeholder: &'static str,
    read_only: bool,
    /// The editor is in a page that scrolls, and as tall as its text.
    in_page: bool,
    links: Vec<Link>,
}

impl App for Page {
    type Message = Message;

    fn view(&self) -> Element<'_, Message> {
        let editor = Editor::new(&self.content)
            .signs_at_caret(stage::signs())
            .id(self.id.clone())
            .on_action(Message::Do)
            .on_link(Message::Link)
            .on_right_click(|_| Message::Right)
            .marks(self.marks.iter().map(|m| m.0..m.1).collect())
            .placeholder(self.placeholder)
            .read_only(self.read_only);
        if self.in_page {
            scrollable(editor).height(Length::Fill).into()
        } else {
            editor.into()
        }
    }

    fn update(&mut self, message: Message) {
        match message {
            Message::Do(a) => self.content.perform(a),
            Message::Link(l) => self.links.push(l),
            Message::Right => {}
        }
    }
}

/// A window of 400 by 420 without the keyboard in the editor, so without a caret.
fn page(text: &str) -> Stage<Page> {
    let page = Page {
        content: Content::with_text(text),
        id: Id::unique(),
        marks: Vec::new(),
        placeholder: "",
        read_only: false,
        in_page: false,
        links: Vec::new(),
    };
    Stage::new(page, 400, 420)
}

fn focused(text: &str) -> Stage<Page> {
    let mut s = page(text);
    s.focus(s.app.id.clone());
    s
}

fn at(line: usize, col: usize) -> Pos {
    Pos::new(line, col)
}

/// What is not as in an earlier picture, the scroll bar left out.
fn changed_text(s: &Stage<Page>, before: &[u8]) -> (cosmic::iced::Rectangle<u32>, usize) {
    let mut before = before.to_vec();
    let rows = before.chunks_mut(1600).zip(s.pixels.chunks(1600));
    rows.for_each(|(b, now)| b[1540..].copy_from_slice(&now[1540..]));
    s.changed(&before)
}

/// The second row, from the left edge, as wide as its text.
fn is_second_row(s: &Stage<Page>, before: &[u8], widths: std::ops::Range<u32>) {
    let (r, count) = s.changed(before);
    assert_eq!((r.x, r.y, r.height), (0, 21, 21), "{r:?}");
    assert!(widths.contains(&r.width), "{r:?}");
    // All of it has another color, but for the inside of some letters.
    assert!(
        count as u32 > r.width * r.height * 3 / 4,
        "{count} of {r:?}"
    );
}

#[test]
fn what_the_app_marks_is_drawn_behind_the_text() {
    let mut s = page("one\nfour more\nlast");
    let before = s.pixels.clone();
    s.app.marks = vec![(at(1, 0), at(1, 4))];
    s.turn(&[]);
    is_second_row(&s, &before, 22..36);
    s.app.marks.clear();
    s.turn(&[]);
    assert_eq!(s.changed(&before).1, 0);
}

#[test]
fn the_selection_is_drawn_where_it_is() {
    let mut s = page("one\nfour more\nlast");
    let before = s.pixels.clone();
    let d = s.app.content.document_mut();
    d.select(at(1, 0), at(1, 9));
    s.turn(&[]);
    is_second_row(&s, &before, 52..80);
    // Over a line ending into an empty line, and with the keyboard.
    let mut s = focused("one\n\nlast");
    s.wait(Duration::from_millis(600)); // the caret is off
    let before = s.pixels.clone();
    s.turn(&[shift(Named::ArrowDown), shift(Named::ArrowDown)]);
    s.wait(Duration::from_millis(600)); // off again
    let (r, _) = s.changed(&before);
    assert_eq!((r.x, r.y, r.height), (0, 0, 42), "{r:?}");
}

#[test]
fn the_placeholder_is_there_until_there_is_text() {
    let mut s = page("");
    let empty = s.pixels.clone();
    s.app.placeholder = "Write something";
    s.turn(&[]);
    let (r, count) = s.changed(&empty);
    assert!(r.x < 3 && r.y + r.height <= 21, "{r:?}");
    assert!(
        (70..130).contains(&r.width) && count > 200,
        "{count} in {r:?}"
    );
    s.app.content = Content::with_text(" ");
    s.turn(&[]);
    assert_eq!(s.changed(&empty).1, 0);
}

#[test]
fn the_caret_blinks_and_asks_for_the_time_it_does() {
    let without = page("one").pixels;
    let mut s = page("one");
    // Only the time of the frames counts, however long the program takes between them.
    std::thread::sleep(Duration::from_millis(600));
    s.focus(s.app.id.clone());
    let on = |s: &Stage<Page>| {
        let (r, count) = s.changed(&without);
        assert!(count == 0 || (r.x, r.y, r.width, r.height) == (0, 0, 1, 21));
        count > 0
    };
    s.now += Duration::from_millis(50);
    s.turn(&[]);
    let mut seen = Vec::new();
    for _ in 0..4 {
        seen.push(on(&s));
        let RedrawRequest::At(next) = s.redraw else {
            panic!("no time for the next blink: {:?}", s.redraw);
        };
        let wait = next.duration_since(s.now);
        assert!(wait <= Duration::from_millis(500), "{wait:?}");
        // To where it was asked to be, and not a moment more.
        s.wait(wait);
    }
    assert_eq!(seen, [true, false, true, false]);
}

#[test]
fn a_key_never_puts_off_the_frame_that_was_asked_for() {
    // iced's event loop runs without a pause from the time it was first given until a later one.
    let ms = Duration::from_millis;
    let mut s = focused("one [two](https://x.org)");
    let next = |s: &Stage<Page>| match s.redraw {
        RedrawRequest::At(at) => at.duration_since(s.now),
        other => panic!("no time for the next frame: {other:?}"),
    };
    // The caret has been on since a while ago, and goes off in 200 ms.
    s.wait(next(&s));
    s.wait(next(&s));
    s.wait(ms(300));
    assert_eq!(next(&s), ms(200));
    s.now += ms(50);
    s.turn(&[letter("x")]);
    assert_eq!(next(&s), ms(150));
    // At that time the caret stays on, for it is 500 ms after the key that it goes off.
    let on = s.pixels.clone();
    s.wait(ms(150));
    assert_eq!((s.changed(&on).1, next(&s)), (0, ms(350)));
    s.wait(ms(350));
    assert_ne!(s.changed(&on).1, 0);
    assert_eq!(next(&s), ms(500));
}

#[test]
fn the_input_method_is_told_where_the_caret_is_and_what_is_composed() {
    let mut s = focused("one\ntwo");
    s.turn(&[named(Named::ArrowDown)]);
    let InputMethod::Enabled {
        cursor, preedit, ..
    } = &s.input_method
    else {
        panic!("nothing was said");
    };
    assert_eq!((cursor.x, cursor.y, cursor.height), (0.0, 21.0, 21.0));
    assert!(preedit.is_none());
    s.turn(&[Event::InputMethod(Ime::Opened)]);
    s.turn(&[Event::InputMethod(Ime::Preedit("nihao".into(), Some(0..2)))]);
    s.wait(Duration::from_millis(16));
    let composed = |s: &Stage<Page>| match &s.input_method {
        InputMethod::Enabled { preedit, .. } => {
            let p = preedit.as_ref();
            p.map(|p| (p.content.clone(), p.selection.clone()))
        }
        InputMethod::Disabled => panic!("nothing was said"),
    };
    assert_eq!(composed(&s), Some(("nihao".into(), Some(0..2))));
    s.turn(&[Event::InputMethod(Ime::Preedit(String::new(), None))]);
    s.turn(&[Event::InputMethod(Ime::Commit("你".into()))]);
    assert_eq!(s.taken, [true]);
    assert_eq!(composed(&s), None);
    assert_eq!(s.app.content.text(), "one\n你two");
    // Without the keyboard, and where nothing can be written, it is not wanted.
    s.turn(&[named(Named::Escape)]);
    assert_eq!(s.input_method, InputMethod::Disabled);
    let mut s = focused("one");
    s.app.read_only = true;
    s.turn(&[]);
    assert_eq!(s.input_method, InputMethod::Disabled);
}

#[test]
fn a_right_click_is_over_at_once() {
    stage::show_signs(true);
    let mut s = focused("one\n**two**");
    s.turn(&[to(10.0, 31.0), down(Button::Right)]);
    let document = s.app.content.document();
    assert!(!document.pointer_is_down());
    assert_eq!(document.shown(1).text, "**two**");
    drop(document);
    // The pointer moves on and selects nothing.
    s.turn(&[to(90.0, 5.0)]);
    assert_eq!(s.app.content.document().selection(), None);
}

#[test]
fn a_finger_that_is_lost_makes_room_for_the_next() {
    let mut s = focused("one\ntwo\nthree");
    let position = Point::new(30.0, 52.0);
    let touch = |e| Event::Touch(e);
    let lost = touch::Finger(1);
    s.turn(&[touch(touch::Event::FingerPressed { id: lost, position })]);
    s.turn(&[touch(touch::Event::FingerLost { id: lost, position })]);
    assert_eq!(s.app.content.document().caret().line, 0);
    let id = touch::Finger(2);
    s.turn(&[touch(touch::Event::FingerPressed { id, position })]);
    s.turn(&[touch(touch::Event::FingerLifted { id, position })]);
    assert_eq!(s.app.content.document().caret().line, 2);
}

#[test]
fn a_link_in_a_table_opens_where_a_click_opens_links() {
    let mut s = page("| a | b |\n| - | - |\n| c | [site](https://x.org) |\n\nend");
    s.app.read_only = true;
    s.turn(&[]);
    let (top, bottom) = s.app.content.line_place(0).expect("a table");
    let y = top + (bottom - top) * 0.75;
    let press = |s: &mut Stage<Page>, x: f32| {
        s.turn(&[to(x, y), down(Button::Left)]);
        s.turn(&[up()]);
    };
    press(&mut s, 20.0);
    assert_eq!(s.app.links, []);
    press(&mut s, 218.0);
    assert_eq!(s.app.links, [Link::Web("https://x.org".into())]);
}

#[test]
fn a_very_long_line_looks_the_same_as_a_shorter_one() {
    let words = "Some **bold** and *slanted* words, a [link](https://x.org) and `code`; ";
    // One that is shaped as a whole, and one that begins with the same rows.
    let mut whole = page(&words.repeat(85));
    let long = page(&words.repeat(170));
    assert_eq!(changed_text(&long, &whole.pixels).1, 0);
    // Farther down, where one of the chunks ends.
    let mut long = long;
    whole.app.content.perform(Action::Scroll(620.0));
    long.app.content.perform(Action::Scroll(620.0));
    whole.turn(&[]);
    long.turn(&[]);
    assert_eq!(changed_text(&long, &whole.pixels).1, 0);
    whole.focus(whole.app.id.clone());
    long.focus(long.app.id.clone());
    for s in [&mut whole, &mut long] {
        let end = s.app.content.document().end();
        s.app.content.document_mut().move_to(end);
        s.turn(&[letter("x")]);
        s.turn(&[]);
    }
    assert_eq!(whole.stale_pixels(), 0);
    assert_eq!(long.stale_pixels(), 0);
}

#[test]
fn all_that_is_in_view_is_drawn_and_no_line_is_missing() {
    let text: String = (0..60).map(|i| format!("line {i}\n")).collect();
    let mut inside = page(&text);
    inside.app.in_page = true;
    inside.turn(&[to(100.0, 100.0)]);
    let delta = mouse::ScrollDelta::Pixels { x: 0.0, y: -210.0 };
    inside.turn(&[Event::Mouse(mouse::Event::WheelScrolled { delta })]);
    inside.turn(&[]);
    // An editor of its own that begins with the tenth line shows the same, but for the scroll bars.
    let own = page(&text[text.find("line 10").expect("the line")..]);
    assert_eq!(changed_text(&inside, &own.pixels).1, 0);
    // Without line 29, the last in view, only its row is another one.
    let shorter = page(&text[text.find("line 10").expect("it")..text.find("line 29").expect("it")]);
    let (r, count) = changed_text(&own, &shorter.pixels);
    assert!((399..406).contains(&r.y) && count > 50, "{count} in {r:?}");
}

#[test]
fn a_selection_has_no_lines_between_its_rows_in_a_page_that_is_scrolled_by_parts_of_a_pixel() {
    let row = format!("a{}b\n", "\u{a0}".repeat(30));
    let mut s = page(&row.repeat(40));
    s.app.in_page = true;
    s.app.content.document_mut().select(at(0, 0), at(39, 0));
    s.turn(&[to(100.0, 100.0)]);
    for by in [10.3, 0.3, 0.3] {
        let delta = mouse::ScrollDelta::Pixels { x: 0.0, y: -by };
        s.turn(&[Event::Mouse(mouse::Event::WheelScrolled { delta })]);
        s.turn(&[]);
        let color = |y: usize| &s.pixels[(y * 400 + 50) * 4..][..3];
        let other = (0..420).find(|y| color(*y) != color(0));
        assert_eq!(other, None, "scrolled {by} more");
    }
}

#[test]
fn inline_code_has_a_ground_within_its_row() {
    // Where the ground is: from its left to its right edge in a row, but for its corners, and from its top to its bottom.
    let pixel = |s: &Stage<Page>, x: usize, y: usize| s.pixels[(y * 400 + x) * 4..][..3].to_vec();
    let ground = |s: &Stage<Page>, top: usize, height: usize| {
        let back = pixel(s, 390, 410);
        let row = top + 3;
        let xs: Vec<_> = (0..380).filter(|x| pixel(s, *x, row) != back).collect();
        let (left, right) = (xs[0], xs[xs.len() - 1]);
        let middle = (left + right) / 2;
        let ys: Vec<_> = (top..top + height)
            .filter(|y| pixel(s, middle, *y) != back)
            .collect();
        assert_eq!(ys.len(), ys[ys.len() - 1] - ys[0] + 1, "in one piece");
        (left, right, ys[0] - top, ys[ys.len() - 1] - top)
    };
    // Blanks in code are as wide as its letters, 8.4 px at this size, and do not hide the ground.
    let blank = "\u{a0}".repeat(10);
    let code = format!("`{blank}`");
    let s = page(&format!(
        "{blank}{code}\n# {blank}{code}\n> {blank}{code}\nend"
    ));
    let x = |line: usize| s.app.content.document().shown(line).text.len();
    assert_eq!(x(0), 40);
    // One pixel of the row is free above and below in text of 21, three in a title of 43.
    let (left, right, top, bottom) = ground(&s, 0, 21);
    assert_eq!((top, bottom), (1, 19));
    // 84 px of code and 2 more at each side.
    assert!((87..=89).contains(&(right - left + 1)), "{left} to {right}");
    let (_, _, top, bottom) = ground(&s, 21, 43);
    assert_eq!((top, bottom), (3, 39));

    // At the start of a line the ground begins with the editor.
    let s = page(&format!("{code}\nend"));
    assert_eq!(ground(&s, 0, 21).0, 0);
    // The rows of a piece that goes on in the next one have a ground each.
    let long = page(&format!("`a{0} a{0} b`\nend", "\u{a0}".repeat(30)));
    let back = pixel(&long, 390, 410);
    for y in [10, 31] {
        assert_ne!(pixel(&long, 100, y), back, "{y}");
    }
    assert_eq!(pixel(&long, 100, 20), back, "between the rows");
    // Selected, it shows through.
    let mut s = page(&format!("{blank}{code}{blank}\nend"));
    let end = s.app.content.document().lines()[0].text().len();
    s.app.content.document_mut().select(at(0, 0), at(0, end));
    s.turn(&[]);
    assert_ne!(pixel(&s, 80, 10), pixel(&s, 20, 10));
    // In a code block and in a table that is open as text there is none.
    let s = page(&format!("```\n{blank}a\n```\nend"));
    assert_eq!(pixel(&s, 50, 30), pixel(&s, 300, 30));
    // In a cell of a table it is as in text: 8 px above the text, and one pixel of its row free.
    let s = page(&format!("| a | b |\n| - | - |\n| {code} | b |\n\nend"));
    let (top, bottom) = s.app.content.line_place(0).expect("a table");
    let row = ((top + bottom) / 2.0) as usize;
    let card = pixel(&s, 150, row + 12);
    let ys: Vec<_> = (row..bottom as usize - 2)
        .filter(|y| pixel(&s, 50, *y) != card)
        .collect();
    assert!(
        ys.windows(2).filter(|w| w[1] - w[0] == 1).count() >= 18,
        "{ys:?}"
    );
}

#[test]
fn notes_and_tags_become_links_when_the_app_turns_them_on() {
    let text = "see [[Note]] and #tag";
    let with_links = Syntax {
        note_links: true,
        tags: true,
        embed: None,
    };
    let mut before = page(text);
    before.app.content.document_mut().set_syntax(with_links);
    before.turn(&[]);
    let mut from_the_start = page("");
    from_the_start.app.content = Content::with_syntax(text, with_links);
    from_the_start.turn(&[]);
    assert_eq!(before.changed(&from_the_start.pixels).1, 0);
    assert_ne!(before.changed(&page(text).pixels).1, 0);
}

#[test]
fn struck_text_has_a_line_through_it_and_highlighted_text_a_ground() {
    let mut s = page("plain\nmmmm\nmmmm\nend");
    let pixel = |s: &Stage<Page>, x: usize, y: usize| s.pixels[(y * 400 + x) * 4..][..4].to_vec();
    s.app
        .content
        .document_mut()
        .change_from_outside("plain\n~~mmmm~~\n==mmmm==\nend");
    s.turn(&[]);
    // The line is one pixel high and as wide as the word.
    let (line, _) = (0..21)
        .map(|y| {
            (
                y,
                (0..40).all(|x| pixel(&s, x, 21 + y) != pixel(&s, 390, 5)),
            )
        })
        .find(|(_, all)| *all)
        .expect("a line through the word");
    assert!((9..14).contains(&line), "{line}");
    // The ground is all of the row's height.
    for y in [42, 62] {
        assert_ne!(pixel(&s, 1, y), pixel(&s, 390, 5));
        assert_eq!(pixel(&s, 60, y), pixel(&s, 390, 5));
    }
}
