//! Operations on the editor's `Content`: Enter in lists, replacing text, going to a line, and snapshots for undo.

use std::sync::Arc;

use cosmic::iced::widget::text_editor::{Action, Content, Cursor, Edit, Motion, Position};
use notes_core::markdown::{self, Continue};
use notes_core::{blocks, links};

use crate::history::{Kind, Snap};
use crate::pending::{self, Span};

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

/// The selection as byte offsets in the text, or the caret.
pub fn span(content: &Content) -> Span {
    let c = content.cursor();
    let text = content.text();
    let at = |p: Position| pending::offset(&text, p.line, p.column);
    let caret = at(c.position);
    let other = c.selection.map_or(caret, at);
    (caret.min(other), caret.max(other))
}

pub fn select(content: &mut Content, (from, to): Span) {
    let text = content.text();
    let at = |o| {
        let (line, column) = pending::position(&text, o);
        Position { line, column }
    };
    // Moving the caret does not end a selection by itself.
    content.perform(Action::ClearSelection);
    content.move_to(Cursor {
        position: at(to),
        selection: (from != to).then(|| at(from)),
    });
}

/// Puts the caret at the start of a line.
pub fn goto_line(content: &mut Content, line: usize) {
    let line = line.min(content.line_count().saturating_sub(1));
    // Moving the caret does not end a selection by itself.
    content.perform(Action::ClearSelection);
    content.move_to(Cursor {
        position: Position { line, column: 0 },
        selection: None,
    });
}

/// What Enter does in the editor: continue a list item, or break the line, behind a picture, card or link.
pub fn enter_in(content: &mut Content) {
    leave_link(content);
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

/// Moves the caret out of a picture, a card or a link, to where Enter may end the line.
fn leave_link(content: &mut Content) {
    let cur = content.cursor();
    let at = cur.position;
    let Some(line) = content.line(at.line).map(|l| l.text.to_string()) else {
        return;
    };
    if cur.selection.is_some() || !line.contains('[') {
        return;
    }
    let to = links::place_for_enter(&line, at.column, |_| true);
    if to != at.column && !blocks::is_code(&content.text(), at.line) {
        content.move_to(Cursor {
            position: Position {
                line: at.line,
                column: to,
            },
            selection: None,
        });
    }
}

/// Tab and Shift+Tab: moves the cursor's line, or every selected line, one step in or out. A step is the width of a
/// list mark, so an item goes under the one above. Returns whether the text changed.
pub fn indent(content: &mut Content, out: bool) -> bool {
    let old = content.cursor();
    let (a, b) = (old.position, old.selection.unwrap_or(old.position));
    let (start, end) = if (a.line, a.column) <= (b.line, b.column) {
        (a, b)
    } else {
        (b, a)
    };
    // A selection that ends at the start of a line does not reach into it.
    let last = if end.line > start.line && end.column == 0 {
        end.line - 1
    } else {
        end.line
    };
    let mut moved = Vec::new();
    for line in start.line..=last {
        let Some(text) = content.line(line).map(|l| l.text.to_string()) else {
            continue;
        };
        let body = text.trim_start_matches([' ', '\t']);
        let numbered = body.starts_with(|c: char| c.is_ascii_digit());
        let step = if numbered { 3 } else { 2 };
        let new = if !out {
            format!("{}{text}", " ".repeat(step))
        } else if let Some(rest) = text.strip_prefix('\t') {
            rest.to_string()
        } else {
            let spaces = text.len() - text.trim_start_matches(' ').len();
            text[spaces.min(step)..].to_string()
        };
        if new != text {
            moved.push((line, new.len() as isize - text.len() as isize));
            replace_line(content, line, &new);
        }
    }
    let shift = |mut p: Position| {
        // The start of a selection stays at the start of its line, so the whole line stays selected.
        let stays = old.selection.is_some() && p.column == 0;
        if let Some((_, by)) = moved.iter().find(|(l, _)| *l == p.line)
            && !stays
        {
            p.column = p.column.saturating_add_signed(*by);
        }
        p
    };
    content.move_to(Cursor {
        position: shift(old.position),
        selection: old.selection.map(shift),
    });
    !moved.is_empty()
}

/// Replaces the text of a line. A cursor on that line stays before the same text, so a mark put in front moves it
/// along; a cursor elsewhere stays where it is.
pub fn replace_line(content: &mut Content, line: usize, new: &str) {
    let old = content.cursor();
    let old_len = content.line(line).map_or(0, |l| l.text.len());
    // A selection left in place would reach from here to its old end, and all of that would be replaced.
    content.perform(Action::ClearSelection);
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
    let mut position = old.position;
    if position.line == line {
        let after = old_len.saturating_sub(position.column);
        let mut column = new.len().saturating_sub(after);
        while !new.is_char_boundary(column) {
            column -= 1;
        }
        position.column = column;
    }
    content.move_to(Cursor {
        position,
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
