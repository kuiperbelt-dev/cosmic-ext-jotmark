//! The last delete or move: its toast, what Ctrl+Z does while that is up, and notes deleted one after another, which
//! share one toast and come back together.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use cosmic::app::Task;
use cosmic::widget::toaster::{Toast, ToastId};

use super::{App, Message};
use crate::fl;

/// How long the toast of a delete or a move stays.
const UNDO_FOR: Duration = Duration::from_secs(15);

/// A deleted note: its name in the trash, its own file name, the folder it was in, and the date it had.
#[derive(Clone, Debug)]
pub struct Gone {
    pub name: String,
    /// The trash numbers a name it already holds.
    pub own: String,
    pub folder: String,
    /// The notes folder it was deleted in; in another one there is nothing to bring back.
    pub vault: std::path::PathBuf,
    pub modified: Option<std::time::SystemTime>,
}

pub struct LastAction {
    undo: Message,
    /// The notes this delete and the ones just before it put in the trash.
    deleted: Vec<Gone>,
    /// Set by the toast when it is drawn, which is where its number is first told.
    toast: Rc<Cell<Option<ToastId>>>,
    at: Instant,
}

impl App {
    /// Offers to take back a delete or a move, in a toast and on Ctrl+Z.
    pub(super) fn offer_last(&mut self, said: String, undo: Message) -> Task<Message> {
        self.offer(said, undo, Vec::new())
    }

    /// The same for a note that was deleted. While the toast of the delete before it is up, both are one.
    pub(super) fn offer_restore(&mut self, gone: Gone) -> Task<Message> {
        let before = self.x.last.take().filter(|l| l.at.elapsed() < UNDO_FOR);
        let mut deleted = Vec::new();
        if let Some(l) = before
            && !l.deleted.is_empty()
        {
            if let Some(id) = l.toast.get() {
                self.toasts.remove(id);
            }
            deleted = l.deleted;
        }
        deleted.push(gone);
        let said = match deleted.len() {
            1 => fl!("moved-to-trash"),
            n => fl!("notes-deleted", count = n),
        };
        self.offer(said, Message::UndoTrash(deleted.clone()), deleted)
    }

    fn offer(&mut self, said: String, undo: Message, deleted: Vec<Gone>) -> Task<Message> {
        let toast = Rc::new(Cell::new(None));
        let drawn = toast.clone();
        let pressed = undo.clone();
        self.x.last = Some(LastAction {
            undo,
            deleted,
            toast,
            at: Instant::now(),
        });
        self.timed_toast(
            Toast::new(said)
                .action(fl!("undo"), move |id| {
                    drawn.set(Some(id));
                    Message::ToastUndo(id, Box::new(pressed.clone()))
                })
                .duration(UNDO_FOR),
        )
    }

    /// The timer of a toast pushed now. A notes folder that is opened starts the toasts' numbers anew, so a timer
    /// says which folder's toasts it counts in.
    pub(super) fn toast_timer(&self) -> impl Fn(ToastId) -> Message + Send + 'static + use<> {
        let of = self.x.toasts_of;
        move |id| Message::ToastExpired(of, id)
    }

    pub(super) fn small_failure(&mut self, text: String) -> Task<Message> {
        #[cfg(test)]
        self.x.said.push(text.clone());
        self.timed_toast(Toast::new(text).duration(Duration::from_secs(5)))
    }

    /// Shows a toast that goes by itself. Its cross and its end are two messages: only a person's press can move the
    /// keyboard.
    pub(super) fn timed_toast(&mut self, toast: Toast<Message>) -> Task<Message> {
        let timer = self.toast_timer();
        self.toasts
            .push(toast)
            .map(move |m| match m {
                Message::CloseToast(id) => timer(id),
                m => m,
            })
            .map(cosmic::Action::App)
    }

    /// The toast `id` is gone, and with it what it offered.
    pub(super) fn toast_gone(&mut self, id: ToastId) {
        if self
            .x
            .last
            .as_ref()
            .is_some_and(|l| l.toast.get() == Some(id))
        {
            self.x.last = None;
        }
        self.toasts.remove(id);
    }

    /// Ctrl+Z while the toast of a delete or a move is up.
    pub(super) fn undo_last(&mut self) -> Option<Task<Message>> {
        let last = self.x.last.take().filter(|l| l.at.elapsed() < UNDO_FOR)?;
        if let Some(id) = last.toast.get() {
            self.toasts.remove(id);
        }
        Some(self.on_message(last.undo))
    }
}
