//! Undo and redo for the editor, which the widget's own content does not keep. Each step is the whole text and cursor
//! from before an edit; typing or deleting in a run is one step.

use std::time::{Duration, Instant};

/// Runs of the same kind of edit closer together than this are one undo step.
pub const GROUP_GAP: Duration = Duration::from_millis(800);
const LIMIT: usize = 300;

/// What an edit did, for grouping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Typed characters.
    Typing,
    /// Backspace or Delete.
    Deleting,
    /// Anything else: Enter, paste, a replaced line. Never grouped.
    Other,
}

/// The text and caret at one moment: the caret as (line, column in bytes) with the selection anchor if any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snap {
    pub text: String,
    pub caret: (usize, usize),
    pub anchor: Option<(usize, usize)>,
}

#[derive(Default)]
pub struct History {
    undo: Vec<Snap>,
    redo: Vec<Snap>,
    last: Option<(Kind, Instant)>,
}

impl History {
    /// Notes that an edit of `kind` is about to change the text that `before` captures. `before` is only built
    /// when it starts a new step.
    pub fn record(&mut self, kind: Kind, now: Instant, before: impl FnOnce() -> Snap) {
        let grouped = kind != Kind::Other
            && self
                .last
                .is_some_and(|(k, t)| k == kind && now.duration_since(t) < GROUP_GAP);
        self.last = Some((kind, now));
        self.redo.clear();
        if grouped {
            return;
        }
        self.undo.push(before());
        if self.undo.len() > LIMIT {
            self.undo.remove(0);
        }
    }

    /// The state to go back to, given the current one (kept for redo).
    pub fn undo(&mut self, current: Snap) -> Option<Snap> {
        let prev = self.undo.pop()?;
        self.redo.push(current);
        self.last = None;
        Some(prev)
    }

    pub fn redo(&mut self, current: Snap) -> Option<Snap> {
        let next = self.redo.pop()?;
        self.undo.push(current);
        self.last = None;
        Some(next)
    }

    /// The next edit starts a step of its own.
    pub fn end_run(&mut self) {
        self.last = None;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(t: &str) -> Snap {
        Snap {
            text: t.into(),
            caret: (0, t.len()),
            anchor: None,
        }
    }

    #[test]
    fn redo_returns_what_undo_left_and_a_new_edit_clears_it() {
        let mut h = History::default();
        let t0 = Instant::now();
        h.record(Kind::Other, t0, || snap("one"));
        let back = h.undo(snap("two")).unwrap();
        assert_eq!(back.text, "one");
        assert!(h.can_redo());
        assert_eq!(h.redo(snap("one")).unwrap().text, "two");
        assert!(h.can_undo());
        h.undo(snap("two"));
        h.record(Kind::Other, t0, || snap("one"));
        assert!(!h.can_redo());
    }
}
