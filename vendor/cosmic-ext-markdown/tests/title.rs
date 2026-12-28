//! The first line drawn as a title, and from a point to a place in the text.

mod stage;

use cosmic::Element;
use cosmic::iced::Point;
use cosmic::iced::keyboard::key::Named;
use cosmic::widget::Id;
use cosmic_ext_markdown::{Action, Content, Editor, LineKind, Pos, Syntax};
use stage::{App, Stage, ctrl, letter, named};

#[derive(Clone, Debug)]
enum Message {
    Do(Action),
}

struct Page {
    content: Content,
    id: Id,
    title: bool,
}

fn embed(line: &str) -> Option<f32> {
    line.starts_with("pic").then_some(60.0)
}

impl App for Page {
    type Message = Message;

    fn view(&self) -> Element<'_, Message> {
        Editor::new(&self.content)
            .signs_at_caret(stage::signs())
            .id(self.id.clone())
            .on_action(Message::Do)
            .first_line_is_title(self.title)
            .padding([5, 12, 0, 10])
            .into()
    }

    fn update(&mut self, message: Message) {
        let Message::Do(a) = message;
        self.content.perform(a);
    }
}

fn page(text: &str, title: bool) -> Stage<Page> {
    let syntax = Syntax {
        note_links: true,
        tags: true,
        embed: Some(embed),
    };
    let page = Page {
        content: Content::with_syntax(text, syntax),
        id: Id::unique(),
        title,
    };
    Stage::new(page, 330, 300)
}

fn focused(text: &str) -> Stage<Page> {
    let mut s = page(text, true);
    s.focus(s.app.id.clone());
    s
}

/// How tall a line is drawn: a row of text has 21 pixels, one of the first heading 43.
fn height(s: &Stage<Page>, line: usize) -> f32 {
    let (top, bottom) = s.app.content.line_place(line).expect("a line");
    bottom - top
}

#[test]
fn a_plain_first_line_looks_like_a_heading() {
    for (plain, heading) in [
        (
            "Lake camp\nWe leave at eight",
            "# Lake camp\nWe leave at eight",
        ),
        (
            "The **big** trip `now` to [the lake](https://x.org) and [[Plan]] #tag\n\nx",
            "# The **big** trip `now` to [the lake](https://x.org) and [[Plan]] #tag\n\nx",
        ),
    ] {
        let s = page(plain, true);
        assert_eq!(s.changed(&page(heading, false).pixels).1, 0, "{plain}");
        assert_eq!(s.app.content.text(), plain);
        assert_eq!(s.app.content.document().lines()[0].kind(), LineKind::Text);
        assert_ne!(s.changed(&page(plain, false).pixels).1, 0, "{plain}");
    }
}

#[test]
fn other_first_lines_stay_as_they_are() {
    for text in [
        "",
        "\nLake camp",
        "  \nLake camp",
        "- Lake\n- camp",
        "- [ ] Lake\ncamp",
        "1. Lake\ncamp",
        "> Lake\ncamp",
        "## Lake\ncamp",
        "---\ncamp",
        "```\nLake\n```",
        "| a | b |\n| --- | --- |\n| c | d |",
        "pic of the lake\ncamp",
    ] {
        let s = page(text, true);
        assert_eq!(s.changed(&page(text, false).pixels).1, 0, "{text}");
    }
}

#[test]
fn as_text_it_is_a_row_like_any_other() {
    let mut s = page("Lake **camp**\nx", true);
    s.app.content.document_mut().set_as_text(true);
    s.turn(&[]);
    assert_eq!([height(&s, 0), height(&s, 1)], [21.0, 21.0]);
    let mut other = page("Lake **camp**\nx", false);
    other.app.content.document_mut().set_as_text(true);
    other.turn(&[]);
    assert_eq!(s.changed(&other.pixels).1, 0);
    s.app.content.document_mut().set_as_text(false);
    s.turn(&[]);
    assert_eq!([height(&s, 0), height(&s, 1)], [43.0, 21.0]);
}

#[test]
fn what_is_typed_changes_the_look_at_once() {
    let mut s = focused("Lake\ncamp");
    assert_eq!([height(&s, 0), height(&s, 1)], [43.0, 21.0]);
    // An item, and one undo a title again.
    s.turn(&[letter("-")]);
    assert_eq!(height(&s, 0), 43.0);
    s.turn(&[letter(" ")]);
    assert_eq!(
        (s.app.content.text().as_str(), height(&s, 0)),
        ("- Lake\ncamp", 21.0)
    );
    while s.app.content.document().can_undo() {
        s.turn(&[ctrl("z")]);
    }
    assert_eq!(
        (s.app.content.text().as_str(), height(&s, 0)),
        ("Lake\ncamp", 43.0)
    );
    // A smaller heading.
    s.turn(&[letter("#"), letter("#"), letter(" ")]);
    assert_eq!(
        (s.app.content.text().as_str(), height(&s, 0)),
        ("## Lake\ncamp", 36.0)
    );
    while s.app.content.document().can_undo() {
        s.turn(&[ctrl("z")]);
    }
    // Enter in its middle leaves the first half as the title, and one at its start leaves none.
    s.app.content.document_mut().move_to(Pos::new(0, 2));
    s.turn(&[named(Named::Enter)]);
    assert_eq!(s.app.content.text(), "La\nke\ncamp");
    assert_eq!([0, 1, 2].map(|i| height(&s, i)), [43.0, 21.0, 21.0]);
    s.turn(&[ctrl("z")]);
    assert_eq!([0, 1].map(|i| height(&s, i)), [43.0, 21.0]);
    s.app.content.document_mut().move_to(Pos::new(0, 0));
    s.turn(&[named(Named::Enter)]);
    assert_eq!([0, 1, 2].map(|i| height(&s, i)), [21.0, 21.0, 21.0]);
    s.turn(&[named(Named::Backspace)]);
    assert_eq!([0, 1].map(|i| height(&s, i)), [43.0, 21.0]);
}

#[test]
fn a_title_that_moves_down_while_out_of_view_is_a_row_again() {
    let text = format!("Lake\n{}", "camp\n".repeat(60));
    let mut s = focused(&text);
    s.app.content.perform(Action::Scroll(600.0));
    s.turn(&[]);
    let changed = format!("New\n{text}");
    s.app.content.document_mut().change_from_outside(&changed);
    s.turn(&[]);
    assert_eq!([0, 1, 2].map(|i| height(&s, i)), [43.0, 21.0, 21.0]);
}

#[test]
fn a_long_title_wraps_as_a_heading_and_the_caret_goes_by_its_rows() {
    let words = "a long way round the lake and home again";
    let mut s = focused(&format!("{words}\nx"));
    let rows = height(&s, 0) / 43.0;
    assert!(rows >= 2.0 && rows.fract() == 0.0, "{rows}");
    s.turn(&[named(Named::ArrowDown)]);
    let c = s.app.content.document().caret();
    assert!(c.line == 0 && c.col > 0, "{c:?}");
}

#[test]
fn a_point_leads_to_a_place_in_the_text() {
    let s = page("Lake\ncamp\n- [ ] tent", true);
    let at = |x, y| s.app.content.place_at(Point::new(x, y));
    // The text begins at 10 and 5. The title is 43 high, a row 21.
    assert_eq!(at(10.0, 6.0), Pos::new(0, 0));
    assert_eq!(at(200.0, 46.0), Pos::new(0, 4));
    assert_eq!(at(10.0, 50.0), Pos::new(1, 0));
    assert_eq!(at(200.0, 68.0), Pos::new(1, 4));
    assert_eq!(at(0.0, 0.0), Pos::new(0, 0));
    // Below all of the text.
    assert_eq!(at(10.0, 250.0), Pos::new(2, 10));
    // Before it was ever shown.
    let new = Content::with_text("");
    assert_eq!(new.place_at(Point::new(5.0, 5.0)), Pos::new(0, 0));
}
