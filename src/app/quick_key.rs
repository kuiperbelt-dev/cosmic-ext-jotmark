//! The window's side of the Quick Note key: the offer on first run and the row in Settings.

use std::time::Duration;

use cosmic::app::Task;
use cosmic::cosmic_config::CosmicConfigEntry;
use cosmic::widget::toaster::Toast;

use super::{App, Message, log};
use crate::fl;
use crate::keys::{self, Installed, Setup, State};

impl App {
    pub(super) fn find_quick_key(&mut self, setup: Option<Setup>) {
        self.x.keys = setup;
        self.refresh_quick_key();
    }

    pub(super) fn refresh_quick_key(&mut self) {
        self.x.key_state = self.x.keys.as_ref().and_then(|s| keys::state(s).ok());
    }

    /// The line above the note list: only while the key is free and the question is open.
    pub(crate) fn offers_quick_key(&self) -> bool {
        !self.config.quick_note_key_answered && self.x.key_state == Some(State::Free)
    }

    pub(crate) fn quick_key_state(&self) -> Option<&State> {
        self.x.key_state.as_ref()
    }

    pub(super) fn answer_quick_key(&mut self) {
        self.config.quick_note_key_answered = true;
        if let Some(h) = &self.config_handle {
            let _ = self.config.write_entry(h);
        }
    }

    pub(super) fn install_quick_key(&mut self) -> Task<Message> {
        let Some(setup) = self.x.keys.clone() else {
            return Task::none();
        };
        self.answer_quick_key();
        let said = match keys::install(&setup, false) {
            Ok(Installed::Bound) => {
                self.refresh_quick_key();
                return self
                    .toasts
                    .push(
                        Toast::new(fl!("quick-key-bound"))
                            .action(fl!("undo"), |toast| {
                                Message::ToastUndo(toast, Box::new(Message::KeyRemove))
                            })
                            .duration(Duration::from_secs(8)),
                    )
                    .map(cosmic::Action::App);
            }
            Ok(Installed::AlreadyBound) => fl!("quick-key-bound"),
            Ok(Installed::Refused(_)) => fl!("quick-key-taken"),
            Err(why) => {
                log("the Quick Note key could not be set");
                fl!("quick-key-failed", why = why)
            }
        };
        self.quick_key_said(said)
    }

    pub(super) fn remove_quick_key(&mut self) -> Task<Message> {
        let Some(setup) = self.x.keys.clone() else {
            return Task::none();
        };
        let said = match keys::remove(&setup) {
            Ok(_) => fl!("quick-key-removed"),
            Err(why) => {
                log("the Quick Note key could not be removed");
                fl!("quick-key-failed", why = why)
            }
        };
        self.quick_key_said(said)
    }

    fn quick_key_said(&mut self, said: String) -> Task<Message> {
        self.refresh_quick_key();
        self.toasts
            .push(Toast::new(said).duration(Duration::from_secs(6)))
            .map(cosmic::Action::App)
    }
}
