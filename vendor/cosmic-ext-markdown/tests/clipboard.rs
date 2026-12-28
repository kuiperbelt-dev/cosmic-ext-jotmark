//! What the editor puts on the clipboard and takes from it.

mod stage;

use cosmic::Element;
use cosmic::iced::keyboard::{Key, Modifiers, key::Named};
use cosmic::iced::widget::Id;
use cosmic_ext_markdown::{Action, Content, Editor, clipboard::OWN};
use stage::{App, Clip, Stage, ctrl, named, press};

struct Note(Content, Id);

impl App for Note {
    type Message = Action;
    fn view(&self) -> Element<'_, Action> {
        Editor::new(&self.0)
            .signs_at_caret(stage::signs())
            .id(self.1.clone())
            .on_action(|a| a)
            .into()
    }
    fn update(&mut self, action: Action) {
        self.0.perform(action);
    }
}

fn note(text: &str) -> Stage<Note> {
    let id = Id::unique();
    let mut s = Stage::new(Note(Content::with_text(text), id.clone()), 400, 300);
    s.focus(id);
    s
}

const HTML: &str = "<p>a <b>b</b></p>";

#[test]
fn copying_offers_all_three() {
    let mut s = note("# A\n- [b](https://x.org)");
    s.turn(&[ctrl("a"), ctrl("c")]);
    s.turn(&[]);
    let all = "# A\n- [b](https://x.org)";
    assert_eq!(
        (s.clip.get(OWN), s.clip.get("text/markdown")),
        (Some(all), Some(all))
    );
    assert_eq!(
        s.clip.get("text/plain;charset=utf-8"),
        Some("A\n- b (https://x.org)")
    );
    assert_eq!(s.clip.get("text/plain"), Some("A\n- b (https://x.org)"));
    assert_eq!(
        s.clip.get("text/html"),
        Some("<meta charset=\"utf-8\"><h1>A</h1><ul><li><a href=\"https://x.org\">b</a></li></ul>")
    );
}

/// The own type goes in letter by letter. `text/markdown` of others is not trusted while there is anything else.
#[test]
fn the_best_of_what_is_offered_is_pasted() {
    let markdown = ("text/markdown", "a \\_ **b**\\\n");
    let cases: [(&[(&str, &str)], &str); 8] = [
        (
            &[
                markdown,
                ("text/html", HTML),
                ("text/plain", "a b"),
                (OWN, "a  *b*\n\n"),
            ],
            "a  *b*\n\n",
        ),
        (
            &[markdown, ("text/html", HTML), ("text/plain", "a b")],
            "a **b**",
        ),
        (
            &[
                markdown,
                ("text/html", "<p>a b</p>"),
                ("text/plain", "a b\0"),
            ],
            "a b",
        ),
        (&[markdown, ("text/plain", "a *b*")], "a *b*"),
        (&[("text/html", HTML)], "a **b**"),
        (&[("text/markdown", "a b\0")], "a b"),
        // Any program can offer this type.
        (&[(OWN, "a\0 **b**\0")], "a **b**"),
        (&[("image/png", "p")], ""),
    ];
    for (clip, text) in cases {
        let mut s = note("");
        s.clip = Clip::of(clip);
        s.turn(&[ctrl("v")]);
        assert_eq!(s.app.0.text(), text, "{clip:?}");
    }
}

#[test]
fn control_shift_v_pastes_the_words_alone() {
    let mut s = note("");
    s.clip = Clip::of(&[(OWN, "**b**"), ("text/html", HTML), ("text/plain", "a b")]);
    s.turn(&[press(
        Key::Character("v".into()),
        None,
        Modifiers::CTRL | Modifiers::SHIFT,
    )]);
    assert_eq!(s.app.0.text(), "a b");
}

#[test]
fn cutting_and_pasting_gives_the_same_text() {
    let text = "# A\n\n- [ ] *b* \\_\n```\nc\n```\n[[d]]";
    let mut s = note(text);
    s.turn(&[ctrl("a"), ctrl("x"), ctrl("v"), named(Named::Home)]);
    s.turn(&[]);
    s.turn(&[]);
    assert_eq!(s.app.0.text(), text);
}
