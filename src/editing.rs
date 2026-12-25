//! Operations on the editor's `Content`: Enter in lists, replacing text, going to a line, and snapshots for undo.

use std::sync::Arc;

use cosmic::iced::widget::text_editor::{Action, Content, Cursor, Edit, Motion, Position};
use notes_core::markdown::{self, Continue};

use crate::history::{Kind, Snap};

/// How an editor action changes the text, or `None` when it only moves the caret.
pub fn kind_of(action: &Action) -> Option<Kind> {
    match action {
        Action::Edit(Edit::Insert(_)) => Some(Kind::Typing),
        Action::Edit(Edit::Backspace | Edit::Delete) => Some(Kind::Deleting),
        a if a.is_edit() => Some(Kind::Other),
        _ => None,
    }
}

pub fn snap(content: &Content) -> Snap {
    let c = content.cursor();
    Snap {
        text: content.text(),
        caret: (c.position.line, c.position.column),
        anchor: c.selection.map(|p| (p.line, p.column)),
    }
}

/// A fresh `Content` holding the snapshot's text, with its caret and selection.
pub fn restore(s: &Snap) -> Content {
    let mut content = Content::with_text(&s.text);
    content.move_to(Cursor {
        position: Position {
            line: s.caret.0,
            column: s.caret.1,
        },
        selection: s.anchor.map(|(line, column)| Position { line, column }),
    });
    content
}

/// Puts the caret at the start of a line.
pub fn goto_line(content: &mut Content, line: usize) {
    let line = line.min(content.line_count().saturating_sub(1));
    content.move_to(Cursor {
        position: Position { line, column: 0 },
        selection: None,
    });
}

/// What Enter does in the editor: continue a list item, or break the line.
pub fn enter_in(content: &mut Content) {
    let cur = content.cursor();
    let line = content
        .line(cur.position.line)
        .map(|l| l.text.to_string())
        .unwrap_or_default();
    let cont = if cur.selection.is_none() {
        markdown::continue_list(&line)
    } else {
        None
    };
    match cont {
        Some(Continue::End) => replace_line(content, cur.position.line, ""),
        Some(Continue::Prefix(p)) => {
            content.perform(Action::Edit(Edit::Enter));
            content.perform(Action::Edit(Edit::Paste(Arc::new(p))));
        }
        None => content.perform(Action::Edit(Edit::Enter)),
    }
}

/// Replaces the text of the line the cursor is on, keeping the cursor on it.
pub fn replace_line(content: &mut Content, line: usize, new: &str) {
    let old = content.cursor();
    content.move_to(Cursor {
        position: Position { line, column: 0 },
        selection: None,
    });
    content.perform(Action::Select(Motion::End));
    if new.is_empty() {
        content.perform(Action::Edit(Edit::Delete));
    } else {
        content.perform(Action::Edit(Edit::Paste(Arc::new(new.to_string()))));
    }
    let mut column = old.position.column.min(new.len());
    while !new.is_char_boundary(column) {
        column -= 1;
    }
    content.move_to(Cursor {
        position: Position { line, column },
        selection: None,
    });
}

/// Replaces bytes `from..to` of a line with `new`; the caret ends after it.
pub fn replace_span(content: &mut Content, line: usize, from: usize, to: usize, new: &str) {
    content.move_to(Cursor {
        position: Position { line, column: to },
        selection: Some(Position { line, column: from }),
    });
    content.perform(Action::Edit(Edit::Paste(Arc::new(new.to_string()))));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(content: &mut Content, line: usize, column: usize) {
        content.move_to(Cursor {
            position: Position { line, column },
            selection: None,
        });
    }

    #[test]
    fn a_snapshot_restores_text_and_caret() {
        let mut c = Content::with_text("one\ntwo three\n");
        at(&mut c, 1, 4);
        let s = snap(&c);
        let back = restore(&s);
        assert_eq!(back.text(), c.text());
        assert_eq!(back.cursor().position, Position { line: 1, column: 4 });
    }

    #[test]
    fn replacing_a_span_swaps_only_that_part() {
        let mut c = Content::with_text("see [[Pai now");
        replace_span(&mut c, 0, 4, 9, "[[Paint colors]]");
        assert_eq!(c.line(0).unwrap().text, "see [[Paint colors]] now");
        assert_eq!(c.cursor().position.column, 20);
    }

    #[test]
    fn enter_continues_a_checklist_and_ends_an_empty_one() {
        let mut c = Content::with_text("- [ ] tent");
        at(&mut c, 0, 10);
        enter_in(&mut c);
        assert_eq!(c.line(1).unwrap().text, "- [ ] ");
        enter_in(&mut c);
        assert_eq!(c.line(1).unwrap().text, "");
    }

    #[test]
    fn only_edits_have_a_kind() {
        assert_eq!(
            kind_of(&Action::Edit(Edit::Insert('a'))),
            Some(Kind::Typing)
        );
        assert_eq!(
            kind_of(&Action::Edit(Edit::Backspace)),
            Some(Kind::Deleting)
        );
        assert_eq!(kind_of(&Action::Edit(Edit::Enter)), Some(Kind::Other));
        assert_eq!(kind_of(&Action::Move(Motion::Left)), None);
    }
}
