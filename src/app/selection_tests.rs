//! What is done to a line while text is selected changes only what it says it changes.

use cosmic::iced::widget::text_editor::{Action, Content, Cursor, Position};

use super::tests::{old_app, put, type_text};
use super::*;

#[test]
fn tab_on_any_two_lines_of_many_byte_text_keeps_every_line() {
    let long = "é語🎉 ".repeat(8);
    let text = format!("- ñandú {long}\n\t- 語\n 3. 🎉x\n\n   é\nlast");
    for l0 in 0..6usize {
        for l1 in 0..6usize {
            let mut c = Content::with_text(&text);
            let pos = |c: &Content, l: usize, frac: usize| {
                let t = c.line(l).unwrap().text.to_string();
                let mut b = t.len() * frac / 3;
                while !t.is_char_boundary(b) {
                    b -= 1;
                }
                Position { line: l, column: b }
            };
            for (f0, f1) in [(0, 3), (1, 2), (3, 0), (2, 1)] {
                let (a, b) = (pos(&c, l0, f0), pos(&c, l1, f1));
                c.move_to(Cursor {
                    position: a,
                    selection: Some(b),
                });
                crate::editing::indent(&mut c, false);
                crate::editing::indent(&mut c, true);
                crate::editing::indent(&mut c, true);
                let strip = |t: &str| {
                    t.trim_end()
                        .lines()
                        .map(|l| l.trim_start().to_string())
                        .collect::<Vec<_>>()
                };
                assert_eq!(strip(&c.text()), strip(&text));
            }
        }
    }
}

const LIST: &str = "- apples\n- bread\n- cheese\n- dates\n";
fn listed_app() -> (tempfile::TempDir, App) {
    let (dir, mut app) = old_app();
    put(dir.path(), "List.md", LIST, 1);
    let _ = app.update(Message::Fs(vec![dir.path().join("List.md")]));
    let _ = app.update(Message::Select("List.md".into()));
    (dir, app)
}
#[test]
fn a_click_into_the_drawn_view_after_select_all_types_without_replacing() {
    let (_d, mut app) = listed_app();
    let _ = app.update(Message::EditAt(0));
    let _ = app.update(Message::Edit(Action::SelectAll));
    let _ = app.update(Message::ToggleMarkdown);
    let _ = app.update(Message::EditAt(1));
    type_text(&mut app, "x");
    assert_eq!(
        app.open_body().unwrap().trim_end(),
        "- apples\nx- bread\n- cheese\n- dates"
    );
}
