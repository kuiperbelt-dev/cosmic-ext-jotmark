//! The formatted view on screen: where the caret is drawn and where a click puts it.

mod stage;

use std::time::Duration;

use cosmic::Element;
use cosmic::iced::Length;
use cosmic::iced::advanced::mouse::Button;
use cosmic::iced::keyboard::key::Named;
use cosmic::widget::{Id, container, text};
use cosmic_ext_markdown::{Action, CaretPlace, Content, Editor, Pos, Syntax};
use stage::{App, Stage, down, letter, named, to, up};

const ROW: f32 = 21.0;
const WIDTH: f32 = 400.0;

struct Note {
    content: Content,
    id: Id,
    caret: Option<CaretPlace>,
}

#[derive(Clone, Debug)]
enum Message {
    Do(Action),
    Caret(Option<CaretPlace>),
}

impl App for Note {
    type Message = Message;

    fn view(&self) -> Element<'_, Message> {
        Editor::new(&self.content)
            .id(self.id.clone())
            .on_action(Message::Do)
            .on_caret(Message::Caret)
            .embed(|e| {
                container(text::body(e.text))
                    .height(Length::Fixed(100.0))
                    .into()
            })
            .into()
    }

    fn update(&mut self, message: Message) {
        match message {
            Message::Do(a) => self.content.perform(a),
            Message::Caret(c) => self.caret = c,
        }
    }
}

fn open(text: &str) -> Stage<Note> {
    let syntax = Syntax {
        embed: Some(|l| l.starts_with("pic").then_some(100.0)),
        ..Syntax::default()
    };
    let note = Note {
        content: Content::with_syntax(text, syntax),
        id: Id::unique(),
        caret: None,
    };
    let mut s = Stage::new(note, WIDTH as u32, 500);
    s.focus(s.app.id.clone());
    s.turn(&[]);
    s
}

fn click(s: &mut Stage<Note>, x: f32, y: f32) -> Pos {
    s.turn(&[to(x, y), down(Button::Left)]);
    s.turn(&[up()]);
    // Two clicks this far apart are not a double click.
    std::thread::sleep(Duration::from_millis(310));
    s.app.content.document().caret()
}

/// The caret's left, top and height.
fn caret(s: &Stage<Note>) -> (f32, f32, f32) {
    let c = s.app.caret.expect("a caret");
    (c.x, c.top, c.bottom - c.top)
}

fn place(s: &Stage<Note>, line: usize) -> (f32, f32) {
    s.app.content.line_place(line).expect("a line")
}

#[test]
fn a_picture_has_the_caret_at_both_of_its_sides() {
    let mut s = open("top\npic\nend");
    let (above, below) = place(&s, 1);
    assert_eq!(below - above, 100.0);
    let middle = above + 50.0;
    assert_eq!(click(&mut s, WIDTH - 20.0, middle), Pos::new(1, 3));
    assert_eq!(caret(&s), (WIDTH - 1.0, above, 100.0));
    assert_eq!(click(&mut s, 20.0, middle), Pos::new(1, 0));
    assert_eq!(caret(&s), (0.0, above, 100.0));
    s.turn(&[named(Named::Delete)]);
    assert_eq!(s.app.content.text(), "top\n\nend");
}

#[test]
fn a_click_on_a_fence_goes_into_the_code() {
    let mut s = open("top\n```\none\ntwo\n```\nend");
    let y = place(&s, 1).0 + 5.0;
    assert_eq!(click(&mut s, 200.0, y).line, 2);
    let y = place(&s, 4).0 + 5.0;
    assert_eq!(click(&mut s, 200.0, y).line, 3);
    assert_eq!(caret(&s).1, place(&s, 3).0);
}

#[test]
fn below_a_block_at_the_end_one_can_write_on() {
    let mut s = open("```\none\n```");
    click(&mut s, 50.0, 300.0);
    s.turn(&[letter("x")]);
    assert_eq!(s.app.content.text(), "```\none\n```\nx");
}

/// Nothing opens, so nothing moves.
#[test]
fn the_caret_moves_no_line() {
    let text = "# Head\n**bold** and [a link](https://x.org/a/long/one)\n\n- [ ] item\npic\n---\n```\ncode\n```\n> said\nend";
    let mut s = open(text);
    let tops = |s: &Stage<Note>| (0..11).map(|l| place(s, l)).collect::<Vec<_>>();
    let was = tops(&s);
    let mut last = Pos::default();
    for _ in 0..80 {
        s.turn(&[named(Named::ArrowRight)]);
        let now = s.app.content.document().caret();
        assert!(now >= last);
        last = now;
        assert_eq!(tops(&s), was, "at {now:?}");
        let (x, top, height) = caret(&s);
        assert!((0.0..WIDTH).contains(&x) && height >= ROW - 5.0 && top >= 0.0);
    }
    assert_eq!(last, Pos::new(10, 3));
    assert_eq!(s.app.content.text(), text);
}
