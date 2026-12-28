//! Commands by key: those of a list, the link that the app asks an address for, and copying as Markdown.

mod stage;

use cosmic::Element;
use cosmic::iced::keyboard::key::Named;
use cosmic::iced::widget::text_editor::KeyPress;
use cosmic::widget::Id;
use cosmic_ext_markdown::{Action, Binding, Command, Content, EditKind, EditLink, Editor, Pos};
use stage::{App, Stage, ctrl, letter, named, shift};

#[derive(Clone, Debug)]
enum Message {
    Do(Action),
    Edit(EditLink),
}

struct Page {
    content: Content,
    id: Id,
    read_only: bool,
    links: Vec<EditLink>,
}

fn on_key(press: KeyPress) -> Option<Binding<Message>> {
    let key = press.key.to_latin(press.physical_key);
    match key.filter(|_| press.modifiers.command()) {
        Some('k') => Some(Binding::Action(Action::Format(Command::Link))),
        Some('m') => Some(Binding::CopySource),
        _ => Binding::from_key_press(press),
    }
}

impl App for Page {
    type Message = Message;

    fn view(&self) -> Element<'_, Message> {
        Editor::new(&self.content)
            .signs_at_caret(stage::signs())
            .id(self.id.clone())
            .on_action(Message::Do)
            .on_edit_link(Message::Edit)
            .key_binding(on_key)
            .read_only(self.read_only)
            .into()
    }

    fn update(&mut self, message: Message) {
        match message {
            Message::Do(a) => self.content.perform(a),
            Message::Edit(l) => self.links.push(l),
        }
    }
}

fn open(text: &str, read_only: bool) -> Stage<Page> {
    let page = Page {
        content: Content::with_text(text),
        id: Id::unique(),
        read_only,
        links: Vec::new(),
    };
    let mut s = Stage::new(page, 400, 300);
    s.focus(s.app.id.clone());
    s
}

#[test]
fn the_link_command_asks_the_app_with_the_selected_words() {
    let mut s = open("see the page", false);
    // In one burst: what is selected by the first keys is known to the last.
    s.turn(&[named(Named::End), shift(Named::Home), ctrl("k")]);
    s.turn(&[]);
    let link = s.app.links.pop().expect("the app is asked");
    assert_eq!(
        (link.label.as_str(), link.address.as_str(), link.kind),
        ("see the page", "", EditKind::New)
    );
    assert_eq!(s.app.content.text(), "see the page");
    let d = s.app.content.document_mut();
    assert!(d.set_link(&link, "the page", "lakecamp.org"));
    assert_eq!(s.app.content.text(), "[the page](https://lakecamp.org)");
    // In a link it is that one.
    s.app.content.document_mut().move_to(Pos::new(0, 3));
    s.turn(&[ctrl("k")]);
    let link = s.app.links.pop().expect("the app is asked");
    assert_eq!(
        (link.address.as_str(), link.kind),
        ("https://lakecamp.org", EditKind::Web)
    );
    let mut s = open("see the page", true);
    s.turn(&[ctrl("a"), ctrl("k")]);
    s.turn(&[]);
    assert!(s.app.links.is_empty());
}

#[test]
fn copying_as_markdown_offers_the_source_to_every_program() {
    let source = "# A `x`\n- [ ] **b** \\*";
    let mut s = open(source, false);
    s.turn(&[ctrl("a"), ctrl("m")]);
    s.turn(&[]);
    for mime in [
        "text/plain",
        "text/plain;charset=utf-8",
        "UTF8_STRING",
        "text/markdown",
    ] {
        assert_eq!(s.clip.get(mime), Some(source), "{mime}");
    }
    assert_eq!(s.clip.get("text/html"), None);
    // With nothing selected the clipboard stays as it is.
    s.turn(&[named(Named::End), ctrl("m"), ctrl("c"), ctrl("x")]);
    s.turn(&[]);
    assert_eq!(s.clip.get("text/plain"), Some(source));
}

/// The hidden bracket of a link is selected by a key, but nothing is seen of that.
#[test]
fn nothing_seen_is_nothing_cut() {
    let mut s = open("[ab](u)", false);
    s.clip = stage::Clip::plain("kept");
    s.app.content.document_mut().move_to(Pos::new(0, 1));
    s.turn(&[shift(Named::ArrowLeft), ctrl("c"), ctrl("x")]);
    s.turn(&[]);
    assert_eq!(s.clip.get("text/plain"), Some("kept"));
    assert_eq!(s.app.content.text(), "[ab](u)");
}

#[test]
fn tab_moves_items_but_not_in_a_text_that_is_only_read() {
    let text = "- a\n- b";
    let mut s = open(text, false);
    s.app.content.document_mut().move_to(Pos::new(1, 3));
    s.turn(&[named(Named::Tab)]);
    assert_eq!(s.app.content.text(), "- a\n  - b");
    assert!(s.taken[0]);
    s.turn(&[shift(Named::Tab)]);
    assert_eq!(s.app.content.text(), text);
    let mut s = open("- a\n  - b", true);
    s.app.content.document_mut().move_to(Pos::new(1, 5));
    s.turn(&[named(Named::Tab), shift(Named::Tab), letter("x")]);
    assert_eq!(s.app.content.text(), "- a\n  - b");
    // The keyboard can go on from there.
    assert!(!s.taken[0] && !s.taken[1]);
}
