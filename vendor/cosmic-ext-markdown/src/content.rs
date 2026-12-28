//! What an app keeps for an editor: the document and where it is drawn.

use std::cell::{Ref, RefCell};
use std::fmt;

use cosmic::iced::{Point, Rectangle, Size, Vector};
use markdown_text::{Action, Document, Formats, Pos, Shape, Syntax};

use crate::view::View;

/// The text of an [`Editor`](crate::Editor), as `text_editor::Content` is for iced's.
#[derive(Default)]
pub struct Content(pub(crate) RefCell<Inner>);

#[derive(Default)]
pub(crate) struct Inner {
    pub document: Document,
    pub view: View,
    /// Where the visible part of the text begins in the editor.
    pub corner: Vector,
    /// The app wants the editor to take the keyboard, or to give it up.
    pub keyboard: Option<bool>,
}

/// Where the caret is in the editor, for a popup beside it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CaretPlace {
    /// From the left and top of the editor.
    pub x: f32,
    pub top: f32,
    pub bottom: f32,
    /// The size of the editor.
    pub area: Size,
}

/// Where someone was in a text, to be kept while another text is shown, or in a file. It is by lines and not by pixels,
/// so it is good for another width too.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub caret: Pos,
    /// The other end of the selection.
    pub anchor: Option<Pos>,
    /// The first line in view.
    pub line: usize,
    /// How many pixels of that line are above the visible part.
    pub above: f32,
}

impl Content {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_text(text: &str) -> Self {
        Document::new(text).into()
    }

    pub fn with_syntax(text: &str, syntax: Syntax) -> Self {
        Document::with_syntax(text, syntax).into()
    }

    /// The Markdown, byte for byte.
    pub fn text(&self) -> String {
        self.document().text()
    }

    /// Gives the editor the keyboard, as when a dialog of the app's has closed.
    pub fn focus(&mut self) {
        self.0.get_mut().keyboard = Some(true);
    }

    /// Takes the keyboard from the editor. A dialog over it needs that: libcosmic leaves the keyboard with what is
    /// behind a dialog too, and keys that the dialog has no use for, such as Tab, would go into the text.
    pub fn unfocus(&mut self) {
        self.0.get_mut().keyboard = Some(false);
    }

    /// Carries out what the editor sent, or an action of the app's own. After an [`Action::Format`], as from a button,
    /// the editor has the keyboard again.
    pub fn perform(&mut self, action: Action) {
        let Inner {
            document,
            view,
            keyboard,
            ..
        } = self.0.get_mut();
        if matches!(action, Action::Format(_)) {
            *keyboard = Some(true);
        }
        view.sync(document);
        match action {
            Action::Scroll(pixels) => view.scroll_by(pixels),
            action => document.perform(action, view),
        }
    }

    pub fn document(&self) -> Ref<'_, Document> {
        Ref::map(self.0.borrow(), |i| &i.document)
    }

    /// What the commands would do at the selection: which are on, for buttons that stay pressed, and which can do
    /// anything. Cheap enough to ask for in every view.
    pub fn formats(&self) -> Formats {
        self.document().formats()
    }

    /// For edits by the app itself. The editor follows at its next layout.
    pub fn document_mut(&mut self) -> &mut Document {
        &mut self.0.get_mut().document
    }

    /// The caret, the selection and what is in view, for [`go_to`](Self::go_to).
    pub fn place(&self) -> Place {
        let Inner { document, view, .. } = &*self.0.borrow();
        let (line, above) = view.first_in_view();
        Place {
            caret: document.caret(),
            anchor: document
                .selection()
                .map(|(a, b)| if document.caret() == a { b } else { a }),
            line,
            above,
        }
    }

    /// Puts caret, selection and view back to a place from [`place`](Self::place), also before the text was ever shown.
    /// What is not there any more gives way to the nearest that is.
    pub fn go_to(&mut self, place: Place) {
        let Inner { document, view, .. } = self.0.get_mut();
        document.select(place.anchor, place.caret);
        document.take_follow();
        let above = if place.above.is_finite() {
            place.above
        } else {
            0.0
        };
        view.go_to(place.line, above);
    }

    /// Brings the caret into view at the next layout.
    pub fn show_caret(&mut self) {
        self.0.get_mut().view.follow();
    }

    /// Top and bottom of a line, from the top of the text's visible part, as drawn last.
    pub fn line_place(&self, line: usize) -> Option<(f32, f32)> {
        let i = self.0.borrow();
        i.view
            .place(line)
            .filter(|_| line < i.document.lines().len())
    }

    /// What is behind the text between two places, in the text's visible part, as drawn last.
    pub fn places(&self, from: Pos, to: Pos) -> Vec<Rectangle> {
        let mut i = self.0.borrow_mut();
        let Inner { document, view, .. } = &mut *i;
        view.sync(document);
        view.behind(document, from, to)
    }

    /// The place in the text nearest to a point, which counts from the left and top of the editor, as drawn last. For what
    /// is dropped there.
    pub fn place_at(&self, point: Point) -> Pos {
        let mut i = self.0.borrow_mut();
        let Inner {
            document,
            view,
            corner,
            ..
        } = &mut *i;
        view.sync(document);
        let at = markdown_text::Point {
            x: point.x - corner.x,
            y: point.y - corner.y,
        };
        view.at_point(document, at).0
    }

    /// How far down the text is scrolled, in pixels.
    pub fn scrolled(&self) -> f32 {
        self.0.borrow().view.scroll
    }
}

impl From<Document> for Content {
    fn from(document: Document) -> Self {
        Content(RefCell::new(Inner {
            document,
            view: View::default(),
            corner: Vector::ZERO,
            keyboard: None,
        }))
    }
}

/// Without the text, so that it can stand in a log.
impl fmt::Debug for Content {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let lines = self.document().lines().len();
        f.debug_struct("Content")
            .field("lines", &lines)
            .finish_non_exhaustive()
    }
}
