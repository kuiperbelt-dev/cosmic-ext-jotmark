//! The text of a note while it is open. This is all that saving, sync and the rest of the window know of it, whichever
//! editor shows it.

mod one_page;
mod two_page;

use notes_core::Document;
use notes_core::markdown::{self, Checklist};

use crate::pending::Span;

pub use one_page::{Drawn, Left, OnePage, drawn, plain_line};
pub use two_page::TwoPage;

pub enum NoteText {
    Two(TwoPage),
    One(Box<OnePage>),
}

/// The files that the pictures in a text name.
pub fn pictures_of(body: &str) -> Vec<String> {
    let blocks = notes_core::blocks::blocks(body).into_iter();
    blocks
        .filter_map(|b| match b {
            notes_core::Block::Image { target, .. } => Some(target),
            _ => None,
        })
        .collect()
}

/// How a note is opened.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// In the editor that is written in where it is read.
    pub one_page: bool,
    /// As Markdown.
    pub markdown: bool,
}

impl NoteText {
    pub fn new(doc: &Document, look: Look) -> Self {
        if look.one_page {
            NoteText::One(Box::new(OnePage::new(doc.body(), look.markdown)))
        } else {
            NoteText::Two(TwoPage::new(&doc.body_lf(), look.markdown))
        }
    }

    /// Puts the text into the note it was opened from.
    pub fn write_to(&self, doc: &mut Document) {
        let mut body = self.body();
        if !body.is_empty() && !body.ends_with('\n') {
            body.push_str(match self {
                NoteText::Two(_) => "\n",
                NoteText::One(_) => doc.line_ending(),
            });
        }
        match self {
            NoteText::Two(_) => doc.set_body(&body),
            NoteText::One(_) => doc.set_body_as_is(body),
        }
    }

    /// The same text in the other editor. Its steps of undo stay behind.
    pub fn moved_to(&self, doc: &Document, dirty: bool, look: Look) -> Self {
        let mut doc = doc.clone();
        if dirty {
            match self {
                NoteText::Two(t) => doc.set_body(&t.content.text()),
                NoteText::One(t) => doc.set_body_as_is(t.content.text()),
            }
        } else {
            doc.set_body_as_is(self.as_written(doc.body()).to_string());
        }
        let mut new = NoteText::new(&doc, look);
        let (line, col) = self.caret();
        match &mut new {
            NoteText::Two(t) => {
                let source = t.source;
                t.write_at(line);
                t.source = source;
            }
            NoteText::One(t) => t.put_caret(line, col),
        }
        new
    }

    /// What a file holds, as the text that is in the editor. A file ends its last line, which in the editor may still be
    /// being written: then the end that `write_to` gave it is no change.
    fn as_written<'a>(&self, file: &'a str) -> &'a str {
        if self.body().ends_with('\n') {
            return file;
        }
        let Some(text) = file.strip_suffix('\n') else {
            return file;
        };
        let text = text.strip_suffix('\r').unwrap_or(text);
        // A lone line end is all there is to show.
        if text.is_empty() { file } else { text }
    }

    pub fn body(&self) -> String {
        match self {
            NoteText::Two(t) => t.content.text(),
            NoteText::One(t) => t.content.text(),
        }
    }

    /// Line and byte of the caret.
    pub fn caret(&self) -> (usize, usize) {
        match self {
            NoteText::Two(t) => t.caret(),
            NoteText::One(t) => t.caret(),
        }
    }

    pub fn two(&self) -> Option<&TwoPage> {
        match self {
            NoteText::Two(t) => Some(t),
            NoteText::One(_) => None,
        }
    }

    pub fn two_mut(&mut self) -> Option<&mut TwoPage> {
        match self {
            NoteText::Two(t) => Some(t),
            NoteText::One(_) => None,
        }
    }

    pub fn one(&self) -> Option<&OnePage> {
        match self {
            NoteText::Two(_) => None,
            NoteText::One(t) => Some(t),
        }
    }

    pub fn one_mut(&mut self) -> Option<&mut OnePage> {
        match self {
            NoteText::Two(_) => None,
            NoteText::One(t) => Some(t),
        }
    }

    /// The file changed elsewhere, and `doc` is what it holds now.
    pub fn change_from_outside(&mut self, doc: &Document) {
        let text = self.as_written(doc.body()).to_string();
        match self {
            NoteText::Two(t) => t.replace_all(&doc.body_lf()),
            NoteText::One(t) => {
                t.content.document_mut().change_from_outside(&text);
            }
        }
    }

    pub fn can_undo(&self) -> bool {
        match self {
            NoteText::Two(t) => t.can_undo(),
            NoteText::One(t) => t.content.document().can_undo(),
        }
    }

    pub fn can_redo(&self) -> bool {
        match self {
            NoteText::Two(t) => t.can_redo(),
            NoteText::One(t) => t.content.document().can_redo(),
        }
    }

    /// Takes a step back, or forward again. Returns whether there was one.
    pub fn undo(&mut self, redo: bool) -> bool {
        match self {
            NoteText::Two(t) => t.undo(redo),
            NoteText::One(t) => t.undo(redo),
        }
    }

    /// The selection as byte offsets in the text, or the caret.
    pub fn caret_span(&self) -> Span {
        match self {
            NoteText::Two(t) => t.caret_span(),
            NoteText::One(t) => t.caret_span(),
        }
    }

    /// The same where someone writes: `None` when what is added goes to the end of the note.
    pub fn selection(&self) -> Option<Span> {
        let written_in = match self {
            NoteText::Two(t) => t.at_caret(),
            NoteText::One(t) => t.is_placed(),
        };
        written_in.then(|| self.caret_span())
    }

    pub fn select_span(&mut self, span: Span) {
        match self {
            NoteText::Two(t) => t.select_span(span),
            NoteText::One(t) => t.select_span(span),
        }
    }

    /// The next edit is a step of undo of its own.
    pub fn end_undo_run(&mut self) {
        match self {
            NoteText::Two(t) => t.end_undo_run(),
            NoteText::One(t) => t.content.document_mut().end_undo_run(),
        }
    }

    /// The files that the pictures of the note name.
    pub fn pictures(&self) -> Vec<String> {
        match self {
            NoteText::Two(t) => pictures_of(&t.content.text()),
            NoteText::One(t) => t.pictures(),
        }
    }

    /// Whether the Markdown is on show.
    pub fn is_markdown(&self) -> bool {
        match self {
            NoteText::Two(t) => t.source,
            NoteText::One(t) => t.content.document().is_as_text(),
        }
    }

    pub fn show_markdown(&mut self, on: bool) {
        match self {
            NoteText::Two(t) => {
                t.source = on;
                t.typing = false;
            }
            NoteText::One(t) => t.content.document_mut().set_as_text(on),
        }
    }

    /// The note comes back into the editor: the keyboard is elsewhere.
    pub fn settle(&mut self) {
        if let NoteText::Two(t) = self {
            t.typing = false;
        }
    }

    /// Whether keys can go into the text as it is shown now.
    pub fn takes_keys(&self) -> bool {
        match self {
            NoteText::Two(t) => t.source,
            NoteText::One(_) => true,
        }
    }

    /// Shows the text so that it can be written in.
    pub fn show_for_writing(&mut self) {
        if let NoteText::Two(t) = self {
            t.source = true;
        }
    }

    /// Shows the text so that it can be written in, with the caret at the start of `line`.
    pub fn write_at(&mut self, line: usize) {
        match self {
            NoteText::Two(t) => t.write_at(line),
            NoteText::One(t) => {
                t.place();
                t.put_caret(line, 0);
            }
        }
    }

    /// Makes the caret's line a checklist item, or takes its box away.
    pub fn checklist_command(&mut self) -> bool {
        match self {
            NoteText::Two(t) => {
                t.checklist();
                true
            }
            NoteText::One(t) => t.format(cosmic_ext_markdown::Command::CheckList),
        }
    }

    /// Checks or unchecks the item on `line`.
    pub fn toggle_item(&mut self, line: usize) -> bool {
        match self {
            NoteText::Two(t) => t.toggle_item(line),
            NoteText::One(t) => t.toggle_item(line),
        }
    }

    /// Checks or unchecks the item at the caret.
    pub fn toggle_check(&mut self) -> bool {
        match self {
            NoteText::Two(t) => {
                let (line, _) = t.caret();
                t.toggle_item(line)
            }
            NoteText::One(t) => t.toggle_check(),
        }
    }

    /// What was typed after an open `[[` at the caret, and where in the line that starts.
    pub fn open_link(&self) -> Option<(usize, String)> {
        match self {
            NoteText::Two(t) => t.open_link(),
            NoteText::One(t) => t.open_link(),
        }
    }

    pub fn finish_link(&mut self, start: usize, name: &str) {
        match self {
            NoteText::Two(t) => t.finish_link(start, name),
            NoteText::One(t) => t.finish_link(start, name),
        }
    }

    pub fn start_link(&mut self) {
        match self {
            NoteText::Two(t) => t.start_link(),
            NoteText::One(t) => t.start_link(),
        }
    }

    /// Puts lines of their own, each a picture, where the person writes.
    pub fn add_pictures(&mut self, lines: Vec<String>) {
        match self {
            NoteText::Two(t) => t.add_lines(lines),
            NoteText::One(t) => t.add_lines(&lines),
        }
    }

    /// Whether a paste would go to a line with nothing on it, outside code and tables. Where no one has put the
    /// caret, a paste gets a line of its own.
    pub fn on_empty_line(&self) -> bool {
        match self {
            NoteText::Two(t) => t.on_empty_line(),
            NoteText::One(t) => t.on_empty_line(),
        }
    }

    /// Puts the line of a card in place of the lines in `span`, as one step of undo. A caret in them goes to the
    /// line below the card; one elsewhere stays with its text.
    pub fn replace_with_card(&mut self, span: Span, line: &str, markdown: bool) {
        let user = self.caret_span();
        let inside = user.1 >= span.0 && user.1 <= span.1;
        let new = if inside {
            format!("{line}\n")
        } else {
            line.to_string()
        };
        match self {
            NoteText::Two(t) => t.replace_with_card(span, user, inside, &new, markdown),
            NoteText::One(t) => t.replace(span, &new),
        }
    }

    /// Puts the line of a card where the person writes. `markdown`: the Markdown is what they chose to see.
    pub fn add_card(&mut self, line: &str, markdown: bool) {
        match self {
            NoteText::Two(t) => t.add_card(line, markdown),
            NoteText::One(t) => t.add_lines(&[line.to_string()]),
        }
    }

    pub fn checklist(&self) -> Checklist {
        match self {
            NoteText::Two(t) => markdown::checklist(&t.content.text()),
            NoteText::One(t) => t.checklist(),
        }
    }

    /// The other apps' things that the note shows.
    pub fn things(&self) -> Vec<scrap_core::Link> {
        match self {
            NoteText::Two(t) => {
                let body = t.content.text();
                if body.to_ascii_lowercase().contains("scrap://") {
                    crate::cards::links_of(&body)
                } else {
                    Vec::new()
                }
            }
            NoteText::One(t) => t.things(),
        }
    }
}
