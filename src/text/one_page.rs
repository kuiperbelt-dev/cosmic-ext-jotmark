//! A note that is written where it is read, in the editor of `cosmic-ext-markdown`. The text holds the note's own
//! bytes, line endings included.

use cosmic_ext_markdown::text::{Item, LineKind, LinkMarks, Plain, Reveal};
use cosmic_ext_markdown::{
    Action, Clip, Command, Content, Document, Edit, EditLink, Formats, Line, Pos, Syntax,
};
use notes_core::blocks::{self, Block};
use notes_core::markdown::Checklist;
use notes_core::{links, reading};

use crate::pending::{Span, offset, position};

/// About how tall a picture is, until it was drawn once.
const PICTURE: f32 = 240.0;

/// What is read in a note: the same as in the list and the search, and the lines that Jotmark draws itself.
const SYNTAX: Syntax = Syntax {
    embed: Some(claim),
    ..reading::SYNTAX
};

/// What Jotmark draws in place of a line of text.
pub enum Drawn {
    Picture {
        target: String,
        alt: String,
        width: Option<u32>,
    },
}

pub fn drawn(line: &str) -> Option<Drawn> {
    match blocks::drawn_line(line, 0)? {
        Block::Image {
            target, alt, width, ..
        } => Some(Drawn::Picture { target, alt, width }),
        _ => None,
    }
}

fn claim(line: &str) -> Option<f32> {
    Some(match drawn(line)? {
        Drawn::Picture { .. } => PICTURE,
    })
}

/// Where a note was left.
pub struct Left {
    place: cosmic_ext_markdown::Place,
    placed: bool,
}

pub struct OnePage {
    pub content: Content,
    /// Someone has put the caret somewhere. Until then what is added goes to the end of the note.
    placed: bool,
    /// The caret stands where something was added at the end, and no one has moved it since.
    added: bool,
}

/// How what is added at the end of a note stands to the text before it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Apart {
    /// It goes on in the last line.
    No,
    /// On a line of its own.
    Line,
    /// As a paragraph of its own.
    Paragraph,
}

/// Whether no letter of its line is before a place. Where signs are hidden, the first letter has them before it.
fn starts_line(document: &Document, at: Pos) -> bool {
    let prefix = document.line(at.line).map_or(0, Line::prefix);
    at.col <= prefix || document.shown(at.line).to_shown(at.col) == 0
}

/// One line of Markdown as it is copied for programs that know no formatting.
pub fn plain_line(line: &str) -> Option<String> {
    let mut document = Document::with_syntax(line, SYNTAX);
    document.select(Pos::new(0, 0), document.end());
    Some(document.clip()?.plain)
}

impl OnePage {
    pub fn new(body: &str, as_text: bool) -> Self {
        let mut content = Content::with_syntax(body, SYNTAX);
        let document = content.document_mut();
        document.set_as_text(as_text);
        let start = document.line(0).map_or(0, Line::prefix);
        // Behind the `#` of the title, so that what is typed there belongs to it.
        document.move_to(Pos::new(0, start));
        document.take_follow();
        OnePage {
            content,
            placed: false,
            added: false,
        }
    }

    /// Runs `f` and says whether it changed the text.
    fn changes(&mut self, f: impl FnOnce(&mut Self)) -> bool {
        let before = self.content.document().edits();
        f(self);
        self.content.document().edits() != before
    }

    /// Carries out what the editor sent. Returns whether it changed the text.
    pub fn perform(&mut self, action: Action) -> bool {
        match action {
            Action::Scroll(_) => {}
            Action::Undo | Action::Redo => self.placed = true,
            Action::Edit(edit @ (Edit::Paste(_) | Edit::PasteFormatted(_))) if !self.placed => {
                return self.paste_at_end(edit);
            }
            _ => self.place(),
        }
        if action == Action::Edit(Edit::Enter) {
            self.leave_link();
        }
        self.changes(|t| t.content.perform(action))
    }

    /// Pastes into a note that no one has written in yet.
    fn paste_at_end(&mut self, edit: Edit) -> bool {
        self.changes(|t| {
            t.add_at_end(Apart::Paragraph, |d| {
                d.perform(Action::Edit(edit), &mut Plain::default());
            });
        })
    }

    /// Moves the caret out of a picture or a link that is on show as text, to where Enter may end the line. A
    /// link that is drawn is parted by the editor, into two that lead to the same place.
    fn leave_link(&mut self) {
        let document = self.content.document_mut();
        let at = document.caret();
        let Some(line) = document.line(at.line) else {
            return;
        };
        let code = matches!(line.kind(), LineKind::Code | LineKind::Fence);
        if document.selection().is_some() || code || !line.text().contains('[') {
            return;
        }
        let as_text = |link: usize| match document.reveal(at.line) {
            Reveal::All => true,
            Reveal::Link(open) | Reveal::At(_, LinkMarks::Of(open)) => open == link,
            Reveal::At(_, LinkMarks::Touched) => true,
            Reveal::At(_, LinkMarks::Hidden) | Reveal::Hidden => false,
        };
        let to = links::place_for_enter(line.text(), at.col, as_text);
        if to != at.col {
            document.move_to(Pos::new(at.line, to));
        }
    }

    /// A command from a menu or a button.
    pub fn format(&mut self, command: Command) -> bool {
        self.changes(|t| {
            let apart = if command == Command::CheckList {
                Apart::Line
            } else {
                Apart::No
            };
            t.go_where_text_is_added(apart);
            t.content.perform(Action::Format(command));
        })
    }

    pub fn formats(&self) -> Formats {
        self.content.formats()
    }

    /// The keyboard is in the text, so that the caret is where the person writes.
    pub fn place(&mut self) {
        self.placed = true;
        self.added = false;
    }

    /// Whether the buttons show what is at the caret.
    pub fn is_placed(&self) -> bool {
        self.placed
    }

    /// Puts the caret at the end of a note that no one has written in yet, and begins a line or a paragraph there if
    /// asked. A caret that someone has put somewhere stays.
    fn go_where_text_is_added(&mut self, apart: Apart) {
        self.add_at_end(apart, |_| {});
    }

    /// The same, with what `f` adds there, all as one step of undo.
    fn add_at_end(&mut self, apart: Apart, f: impl FnOnce(&mut Document)) {
        let placed = std::mem::replace(&mut self.placed, true);
        let document = self.content.document_mut();
        if placed {
            return document.step(f);
        }
        self.added = true;
        document.move_to(document.end());
        let last = document.lines().iter().rev();
        let last = last.enumerate().find(|(_, l)| !l.text().trim().is_empty());
        let breaks = last.map_or(0, |(empty, l)| {
            let wanted = match apart {
                Apart::No => 0,
                Apart::Line => 1,
                Apart::Paragraph if matches!(l.kind(), LineKind::Heading(_)) => 1,
                Apart::Paragraph => 2,
            };
            wanted - empty.min(wanted)
        });
        document.step(|d| {
            if breaks > 0 {
                d.insert(&"\n".repeat(breaks));
            }
            f(d);
        });
    }

    pub fn caret(&self) -> (usize, usize) {
        let at = self.content.document().caret();
        (at.line, at.col)
    }

    pub fn caret_span(&self) -> Span {
        let document = self.content.document();
        let caret = document.caret();
        let (a, b) = document.selection().unwrap_or((caret, caret));
        let text = self.content.text();
        (offset(&text, a.line, a.col), offset(&text, b.line, b.col))
    }

    pub fn select_span(&mut self, (from, to): Span) {
        let text = self.content.text();
        let at = |o| {
            let (line, col) = position(&text, o);
            Pos::new(line, col)
        };
        let document = self.content.document_mut();
        if from == to {
            document.move_to(at(from));
        } else {
            document.select(at(from), at(to));
        }
    }

    pub fn put_caret(&mut self, line: usize, col: usize) {
        self.content.document_mut().move_to(Pos::new(line, col));
    }

    pub fn leave(&self) -> Left {
        Left {
            place: self.content.place(),
            placed: self.placed,
        }
    }

    /// Puts caret and view where the note was left.
    pub fn come_back(&mut self, left: Left) {
        self.placed = left.placed;
        self.content.go_to(left.place);
    }

    pub fn undo(&mut self, redo: bool) -> bool {
        let changed = self.perform(if redo { Action::Redo } else { Action::Undo });
        if self.added && !self.content.document().can_undo() {
            // What was added is gone, and the note is again as it was opened.
            self.added = false;
            self.placed = false;
        }
        changed
    }

    pub fn toggle_item(&mut self, line: usize) -> bool {
        self.changes(|t| t.content.document_mut().toggle_check(line))
    }

    /// Checks or unchecks the items that are selected, or the one with the caret.
    pub fn toggle_check(&mut self) -> bool {
        self.changes(|t| {
            let document = t.content.document_mut();
            let (from, to) = match document.selection() {
                Some((a, b)) if b.line > a.line && starts_line(document, b) => (a.line, b.line - 1),
                Some((a, b)) => (a.line, b.line),
                None => (document.caret().line, document.caret().line),
            };
            document.step(|d| {
                for line in from..=to {
                    d.toggle_check(line);
                }
            });
        })
    }

    /// What was typed after an open `[[` at the caret, and where that starts.
    pub fn open_link(&self) -> Option<(usize, String)> {
        let document = self.content.document();
        let at = document.caret();
        // In a link that is closed its words are edited, or its name while it is written as text.
        if document.selection().is_some() || document.link_around(at).is_some() {
            return None;
        }
        let line = document.line(at.line)?;
        if matches!(line.kind(), LineKind::Code | LineKind::Fence) {
            return None;
        }
        links::open_link_query(line.text(), at.col).map(|(at, typed)| (at, typed.into()))
    }

    /// While names are offered, what is typed belongs to the name of the link.
    pub fn set_completing(&mut self, on: bool) {
        if self.content.document().is_completing_note() != on {
            self.content.document_mut().set_completing_note(on);
        }
    }

    /// Puts the link to the note `name` in place of what stands between byte `start` of the line and the caret.
    pub fn finish_link(&mut self, start: usize, name: &str) {
        let document = self.content.document_mut();
        document.set_completing_note(false);
        let at = document.caret();
        document.select(Pos::new(at.line, start), at);
        document.insert(&format!("[[{name}]]"));
    }

    /// Begins a link to a note at the caret. Words that are selected begin its name.
    pub fn start_link(&mut self) {
        self.go_where_text_is_added(Apart::No);
        let document = self.content.document_mut();
        let selected = document.selection();
        match selected {
            Some((a, b)) if a.line == b.line => {
                let words = document.slice(a, b);
                document.insert(&format!("[[{words}"));
            }
            _ => {
                let at = document.caret();
                document.move_to(at);
                document.insert("[[");
            }
        }
    }

    /// Puts lines of their own below the line with the caret, or above it when the caret is at its start. The
    /// caret waits below them. A table or a block of code is not taken apart.
    pub fn add_lines(&mut self, lines: &[String]) {
        let new = lines.join("\n");
        self.add_at_end(Apart::Paragraph, |d| {
            let at = d.caret();
            let Some(line) = d.line(at.line) else { return };
            let last = line.block().end - 1;
            let whole = matches!(
                line.kind(),
                LineKind::Fence
                    | LineKind::Code
                    | LineKind::TableHead
                    | LineKind::TableRule
                    | LineKind::TableRow
            );
            let end = |d: &Document, l: usize| Pos::new(l, d.line(l).map_or(0, |l| l.text().len()));
            if whole {
                d.move_to(end(d, last));
                d.insert(&format!("\n{new}\n"));
            } else if line.text().trim().is_empty() {
                d.select(Pos::new(at.line, 0), end(d, at.line));
                d.insert(&format!("{new}\n"));
            } else if starts_line(d, at) {
                d.move_to(Pos::new(at.line, 0));
                d.insert(&format!("{new}\n"));
            } else {
                d.move_to(end(d, at.line));
                d.insert(&format!("\n{new}\n"));
            }
        });
    }

    /// Puts the caret at the place in the text nearest to a point of the editor.
    pub fn go_to_point(&mut self, x: f32, y: f32) {
        self.place();
        let at = self.content.place_at(cosmic::iced::Point::new(x, y));
        self.put_caret(at.line, at.col);
    }

    pub fn clip(&self) -> Option<Clip> {
        self.content.document().clip()
    }

    /// Whether the selection is whole lines.
    pub fn selects_whole_lines(&self) -> bool {
        let document = self.content.document();
        document.selection().is_some_and(|(a, b)| {
            let end = document.line(b.line).map_or(0, |l| l.text().len());
            starts_line(&document, a) && (starts_line(&document, b) || b.col >= end)
        })
    }

    /// The link at the caret, or a new one there.
    pub fn link_to_edit(&mut self) -> Option<EditLink> {
        self.go_where_text_is_added(Apart::No);
        self.content.document().link_to_edit()
    }

    /// Returns whether the link could be written.
    pub fn set_link(&mut self, link: &EditLink, label: &str, address: &str) -> bool {
        self.place();
        self.content.document_mut().set_link(link, label, address)
    }

    pub fn checklist(&self) -> Checklist {
        let mut all = Checklist::default();
        for l in self.content.document().lines() {
            if let LineKind::Item(Item {
                check: Some(done), ..
            }) = l.kind()
            {
                all.total += 1;
                all.done += usize::from(done);
            }
        }
        all
    }

    fn drawn_lines<T>(&self, f: impl Fn(Drawn) -> Option<T>) -> Vec<T> {
        let document = self.content.document();
        let lines = document.lines().iter();
        lines
            .filter(|l| matches!(l.kind(), LineKind::Embed { .. }))
            .filter_map(|l| f(drawn(l.text())?))
            .collect()
    }

    /// The files that the pictures name.
    pub fn pictures(&self) -> Vec<String> {
        self.drawn_lines(|d| match d {
            Drawn::Picture { target, .. } => Some(target),
        })
    }
}
