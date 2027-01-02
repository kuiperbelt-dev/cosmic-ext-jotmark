//! A paste from the moment it is asked for until it is in the note. The clipboard's owner, or the app that makes a
//! card, can take seconds, and the person goes on meanwhile.

use cosmic::app::Task;
use cosmic_ext_log::warning;

use super::page::PageMsg;
use super::{App, Message, ScrapMsg};
use crate::fl;
use crate::pending::kept;

impl App {
    /// Remembers the open note and the place in it for a paste. `None` without a note.
    pub(super) fn begin_paste(&mut self) -> Option<u64> {
        self.withdraw_card_offer();
        let o = self.desk.get_mut()?;
        self.x.paste_seq += 1;
        let id = self.x.paste_seq;
        // What is typed from here on is a step of undo of its own.
        o.text.end_undo_run();
        o.pastes.add(id, o.text.body(), o.text.selection());
        Some(id)
    }

    /// Ctrl+Z after Ctrl+V, before anything has come: the paste is not wanted.
    pub(super) fn cancel_paste(&mut self) -> bool {
        let Some(o) = self.desk.get_mut().filter(|o| !o.pastes.is_empty()) else {
            return false;
        };
        let off = o.pastes.cancel(&o.text.body());
        if off.is_some() {
            self.x.paste_off = off;
        }
        off.is_some()
    }

    /// The clipboard had nothing for the paste `id`. One that was taken back says nothing.
    fn nothing_to_paste(&mut self, id: u64) -> Task<Message> {
        self.desk.forget_paste(id);
        if self.x.paste_off == Some(id) {
            return Task::none();
        }
        self.small_failure(fl!("paste-nothing"))
    }

    /// What a paste that was asked for as `id` has come to.
    pub(super) fn arrived(&mut self, id: u64, message: Message) -> Task<Message> {
        match message {
            // The app is asked for a card; its answer is the paste.
            Message::Scrap(ScrapMsg::Offered(offer)) => return self.ask_for_card(offer, id),
            Message::PasteSlow | Message::Scrap(ScrapMsg::NothingForCard) => {
                self.desk.forget_paste(id);
                return self.on_message(message);
            }
            Message::PastedText(None) | Message::Page(PageMsg::Pasted(None)) => {
                return self.nothing_to_paste(id);
            }
            Message::PastedText(Some(ref t)) if t.is_empty() => return self.nothing_to_paste(id),
            _ => {}
        }
        let Some(paste) = self.desk.get_mut().and_then(|o| o.pastes.take(id)) else {
            // Of one that was taken back, nothing is said.
            if self.x.paste_off == Some(id) {
                return Task::none();
            }
            warning!("paste-lost", "a paste came for a note that is not open");
            self.desk.forget_paste(id);
            return self.small_failure(fl!("paste-note-left"));
        };
        let Some(o) = self.desk.get_mut() else {
            return Task::none();
        };
        let before = o.text.body();
        let user = o.text.selection();
        // A note that no one writes in takes it at its end.
        let place = user.map(|user| paste.place(&before, user));
        if let Some((place, _)) = place {
            o.text.select_span(place);
        }
        o.text.end_undo_run();
        self.popup = None;
        // What a paste of the clipboard ends in; a card and the app's answer for one are not.
        let from_clipboard = matches!(
            message,
            Message::PastedText(Some(_))
                | Message::Page(PageMsg::Pasted(Some(_)))
                | Message::Pasted(_)
                | Message::Dropped(_)
        );
        let task = self.on_message(message);
        let mut offer = Task::none();
        if let Some(o) = self.desk.get_mut() {
            let after = o.text.body();
            if let (Some(user), Some((place, keep))) = (user, place) {
                if after == before {
                    o.text.select_span(user);
                } else if keep {
                    let (before, after) = (before.len(), after.len());
                    o.text.select_span(kept(user, place, before, after));
                }
            }
            o.text.end_undo_run();
            o.pastes.go_on(&after, o.text.caret_span());
            if from_clipboard && after != before {
                offer = self.look_for_card(before, place.map(|(place, _)| place));
            }
        }
        Task::batch([task, offer])
    }
}
