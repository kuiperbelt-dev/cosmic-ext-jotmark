//! A note that is read on one page and written on another: the rich view (`crate::rich`), and its Markdown in
//! libcosmic's text editor.

use std::sync::Arc;
use std::time::Instant;

use cosmic::iced::widget::text_editor::{Action, Content, Cursor, Edit, Motion, Position};
use notes_core::{links, markdown};

use crate::cards;
use crate::editing;
use crate::history::{History, Kind};
use crate::pending::{Span, kept};

pub struct TwoPage {
    pub content: Content,
    /// Showing the Markdown text instead of the rich view.
    pub source: bool,
    /// A card was pasted while typing, so the note is drawn; the next key typed goes on at the caret. Stays set
    /// until the editor has the keyboard again.
    pub typing: bool,
    history: History,
}

impl TwoPage {
    pub fn new(body: &str, source: bool) -> Self {
        TwoPage {
            content: Content::with_text(body),
            source: source || body.trim().is_empty(),
            typing: false,
            history: History::default(),
        }
    }

    /// Whether the caret is where the person writes. In the rich view it is not: what is added goes to the end.
    pub fn at_caret(&self) -> bool {
        self.source || self.typing
    }

    /// Notes the text as it is before an edit, as the start of a step of undo.
    fn record(&mut self, kind: Kind) {
        let content = &self.content;
        self.history
            .record(kind, Instant::now(), || editing::snap(content));
    }

    fn line_text(&self, line: usize) -> String {
        self.content
            .line(line)
            .map(|l| l.text.to_string())
            .unwrap_or_default()
    }

    pub fn caret(&self) -> (usize, usize) {
        let at = self.content.cursor().position;
        (at.line, at.column)
    }

    pub fn caret_span(&self) -> Span {
        editing::span(&self.content)
    }

    pub fn select_span(&mut self, span: Span) {
        editing::select(&mut self.content, span);
    }

    pub fn end_undo_run(&mut self) {
        self.history.end_run();
    }

    /// Carries out what the editor sent. Returns whether that may have changed the text.
    pub fn perform(&mut self, action: Action) -> bool {
        let kind = editing::kind_of(&action);
        if let Some(k) = kind {
            self.record(k);
        }
        self.content.perform(action);
        kind.is_some()
    }

    pub fn enter(&mut self) {
        self.record(Kind::Other);
        editing::enter_in(&mut self.content);
    }

    pub fn indent(&mut self, out: bool) -> bool {
        let before = editing::snap(&self.content);
        if !editing::indent(&mut self.content, out) {
            return false;
        }
        self.history.record(Kind::Other, Instant::now(), || before);
        true
    }

    /// Shows the Markdown with the caret at the start of `line`.
    pub fn write_at(&mut self, line: usize) {
        self.source = true;
        editing::goto_line(&mut self.content, line);
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    pub fn undo(&mut self, redo: bool) -> bool {
        let current = editing::snap(&self.content);
        let step = if redo {
            self.history.redo(current)
        } else {
            self.history.undo(current)
        };
        let Some(snap) = step else { return false };
        self.content = editing::restore(&snap);
        true
    }

    /// The text is another one, and there is nothing to undo in it.
    pub fn replace_all(&mut self, body: &str) {
        let line = self.content.cursor().position.line;
        self.content = Content::with_text(body);
        self.history = History::default();
        let last = self.content.line_count().saturating_sub(1);
        self.content.move_to(Cursor {
            position: Position {
                line: line.min(last),
                column: 0,
            },
            selection: None,
        });
    }

    /// Checks or unchecks the item on `line`, as one step of undo.
    pub fn toggle_item(&mut self, line: usize) -> bool {
        let Some(new) = markdown::toggle_check(&self.line_text(line)) else {
            return false;
        };
        self.record(Kind::Other);
        editing::replace_line(&mut self.content, line, &new);
        true
    }

    /// Makes the caret's line a checklist item, or takes its box away. In the rich view there is no caret, so an
    /// item is added at the end of the note.
    pub fn checklist(&mut self) {
        self.record(Kind::Other);
        if !self.at_caret() {
            self.content.perform(Action::Move(Motion::DocumentEnd));
            let line = self.content.cursor().position.line;
            if self.content.line(line).is_some_and(|l| !l.text.is_empty()) {
                self.content.perform(Action::Edit(Edit::Enter));
            }
        }
        self.source = true;
        let line = self.content.cursor().position.line;
        let old = self.line_text(line);
        editing::replace_line(&mut self.content, line, &markdown::toggle_checklist(&old));
    }

    /// What was typed after an open `[[` at the caret, and where that starts.
    pub fn open_link(&self) -> Option<(usize, String)> {
        let cur = self.content.cursor();
        if !self.source || cur.selection.is_some() {
            return None;
        }
        let line = self.line_text(cur.position.line);
        links::open_link_query(&line, cur.position.column).map(|(at, typed)| (at, typed.into()))
    }

    /// Puts the link to the note `name` in place of what stands between byte `start` of the line and the caret.
    pub fn finish_link(&mut self, start: usize, name: &str) {
        self.record(Kind::Other);
        let (line, column) = self.caret();
        editing::replace_span(
            &mut self.content,
            line,
            start,
            column,
            &format!("[[{name}]]"),
        );
    }

    pub fn start_link(&mut self) {
        self.source = true;
        self.record(Kind::Other);
        self.put("[[".to_string());
    }

    fn put(&mut self, text: String) {
        self.content
            .perform(Action::Edit(Edit::Paste(Arc::new(text))));
    }

    /// Puts each line on a line of its own at the caret, or at the end of the note in the rich view.
    pub fn add_lines(&mut self, lines: Vec<String>) {
        self.record(Kind::Other);
        if !self.at_caret() {
            self.content.perform(Action::Move(Motion::DocumentEnd));
        }
        let line = self.content.cursor().position.line;
        let blank = self
            .content
            .line(line)
            .is_none_or(|l| l.text.trim().is_empty());
        self.content.perform(Action::Move(Motion::End));
        if !blank {
            self.content.perform(Action::Edit(Edit::Enter));
        }
        for l in lines {
            self.put(l);
            self.content.perform(Action::Edit(Edit::Enter));
        }
    }

    pub fn on_empty_line(&self) -> bool {
        !self.at_caret()
            || (self.content.cursor().selection.is_none()
                && self
                    .line_text(self.content.cursor().position.line)
                    .trim()
                    .is_empty())
    }

    /// Replaces `span` with `new`. `inside` says that the person's caret, at `user`, is in what goes: then the card
    /// is drawn at once, as one pasted while typing is.
    pub fn replace_with_card(
        &mut self,
        span: Span,
        user: Span,
        inside: bool,
        new: &str,
        markdown: bool,
    ) {
        self.record(Kind::Other);
        let before = self.content.text().len();
        self.select_span(span);
        let paste = Edit::Paste(Arc::new(new.to_string()));
        self.content.perform(Action::Edit(paste));
        if !inside {
            let after = self.content.text().len();
            self.select_span(kept(user, span, before, after));
        } else if self.at_caret() && !markdown {
            self.source = false;
            self.typing = true;
        }
    }

    /// Puts the line of a card on a line of its own at the caret, or at the end of the note in the rich view.
    /// Someone typing sees the card at once, not its link: the note is drawn until the next key, unless `markdown`
    /// is the view they chose.
    pub fn add_card(&mut self, line: &str, markdown: bool) {
        self.record(Kind::Other);
        if !self.at_caret() {
            self.content.perform(Action::Move(Motion::DocumentEnd));
        }
        // What is selected goes first, so that the text around the caret is what stays.
        if self.content.cursor().selection.is_some() {
            self.content.perform(Action::Edit(Edit::Delete));
        }
        let at = self.content.cursor().position;
        let text = self.line_text(at.line);
        let (before, after) = text.split_at(at.column.min(text.len()));
        let mut insert = cards::own_line(before, line, after);
        if self.at_caret() && !markdown {
            // The caret waits below the card.
            if !insert.ends_with('\n') {
                insert.push('\n');
            }
            self.source = false;
            self.typing = true;
        }
        self.put(insert);
    }
}
