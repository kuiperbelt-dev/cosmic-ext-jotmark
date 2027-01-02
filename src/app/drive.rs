//! Signing in to Google Drive: the browser, the wait for its answer, and the account that comes of
//! it. The token goes to the keyring and nowhere else.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use cosmic::app::Task;
use cosmic_ext_log::{debug, error, warning};
#[cfg(not(test))]
use google_drive::secret;
use google_signin::{Error, Page, SignIn, Words};

#[cfg(not(test))]
use super::sign_in::keyring_label;
use super::{App, Message, SyncMsg};
use crate::fl;
use crate::syncing::{self, Account, Google, Secret, Status};

/// How long the browser has to come back.
const TIME_LIMIT: Duration = Duration::from_secs(5 * 60);

/// The token, or why there is none.
pub type Outcome = Result<Secret, Error>;

/// A sign-in the browser has not answered yet. Dropping it ends the wait.
pub struct DriveSignIn {
    seq: u64,
    cancel: Arc<AtomicBool>,
}

impl Drop for DriveSignIn {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
    }
}

fn said(e: &Error) -> String {
    match e {
        Error::TimedOut => fl!("drive-timed-out"),
        Error::Denied => fl!("drive-denied"),
        Error::Offline(_) => fl!("drive-unreachable"),
        _ => fl!("drive-failed"),
    }
}

/// A word for the log: never an address, a code or a token.
fn code(e: &Error) -> &'static str {
    match e {
        Error::TimedOut => "no answer in time",
        Error::Denied => "access not given",
        Error::Offline(_) => "offline",
        _ => "error",
    }
}

/// What the browser shows at the end.
fn answer_page() -> Page {
    let words = |title, text| Words { title, text };
    Page {
        icon: include_str!("../../res/dev.kuiperbelt.Jotmark.svg"),
        signed_in: words(fl!("drive-page-title"), fl!("drive-page")),
        denied: words(fl!("drive-denied"), fl!("drive-page-again")),
        failed: words(fl!("drive-failed"), fl!("drive-page-again")),
    }
}

impl App {
    /// Google's client, or `None` in a build without one, which offers no Google Drive.
    pub fn google(&self) -> Option<Google> {
        #[cfg(test)]
        {
            self.x.google.clone()
        }
        #[cfg(not(test))]
        {
            syncing::google()
        }
    }

    /// The Drive account of a notes folder that is not the open one. One account at a time:
    /// Drive is not connected a second time.
    pub fn drive_elsewhere(&self) -> Option<Account> {
        self.config
            .account()
            .filter(|a| a.drive && a.vault != self.vault.root())
            .filter(|a| self.x.removing.as_ref().is_none_or(|r| r.account != *a))
    }

    /// Opens the browser to sign in and waits for it, for a new account or the folder's own one.
    pub(super) fn drive_connect(&mut self) -> Task<Message> {
        if self.s.drive_wait.is_some() || self.drive_elsewhere().is_some() {
            return Task::none();
        }
        let Some((config, _)) = self.google() else {
            return Task::none();
        };
        self.s.drive_error = None;
        let signin = match SignIn::start(&config, syncing::DRIVE_SCOPE) {
            Ok(s) => s,
            Err(e) => {
                warning!(
                    "sign-in-failed",
                    "Google sign-in did not start: {}",
                    code(&e)
                );
                self.s.drive_error = Some(said(&e));
                return Task::none();
            }
        };
        self.x.sign_ins += 1;
        let seq = self.x.sign_ins;
        let cancel = Arc::new(AtomicBool::new(false));
        self.s.drive_wait = Some(DriveSignIn {
            seq,
            cancel: cancel.clone(),
        });
        let url = signin.url();
        let page = answer_page();
        let (send, answer) = tokio::sync::oneshot::channel();
        // A thread of its own: closing the window ends the wait with the process.
        std::thread::spawn(move || {
            let r = signin
                .wait(&page, TIME_LIMIT, &cancel)
                .map(|s| Secret(s.refresh_token().to_string()));
            let _ = send.send(r);
        });
        self.hand_on(url);
        Task::future(async move {
            let r = answer.await.unwrap_or(Err(Error::Canceled));
            cosmic::Action::App(Message::Sync(SyncMsg::DriveSignedIn(seq, r)))
        })
    }

    /// The browser answered, or the wait ended. One that was canceled or replaced is ignored.
    pub(super) fn drive_signed_in(&mut self, seq: u64, r: Outcome) -> Task<Message> {
        if self.s.drive_wait.as_ref().is_none_or(|w| w.seq != seq) {
            return Task::none();
        }
        self.s.drive_wait = None;
        let token = match r {
            Ok(token) => token,
            Err(e) => {
                warning!("sign-in-failed", "Google sign-in ended: {}", code(&e));
                self.s.drive_error = Some(said(&e));
                return Task::none();
            }
        };
        let account = match self.account() {
            Some(a) if a.drive => a,
            // A server was connected meanwhile: one account at a time.
            Some(_) => return Task::none(),
            None if self.drive_elsewhere().is_some() => return Task::none(),
            None => Account {
                drive: true,
                url: String::new(),
                user: String::new(),
                vault: self.vault.root().to_path_buf(),
            },
        };
        // A removal that waits must not forget the token about to be stored.
        self.finish_removal(Some(&account.id()));
        #[cfg(test)]
        {
            self.x.stored.push((account.id(), token.0.clone()));
            self.drive_stored(account, token, Ok(()))
        }
        #[cfg(not(test))]
        Task::future(async move {
            let r = secret::store(
                crate::APP_ID,
                &account.id(),
                &keyring_label(&account),
                &token.0,
            )
            .await;
            cosmic::Action::App(Message::Sync(SyncMsg::DriveStored(
                Box::new(account),
                token,
                r,
            )))
        })
    }

    /// The keyring took the token: the account is saved, if it is new, and syncs.
    pub(super) fn drive_stored(
        &mut self,
        account: Account,
        token: Secret,
        r: Result<(), String>,
    ) -> Task<Message> {
        if r.is_err() {
            error!(
                "keyring-failed",
                "the sign-in could not be stored in the keyring"
            );
            self.s.drive_error = Some(fl!("drive-keyring-failed"));
            return Task::none();
        }
        if account.vault != self.vault.root() || self.account().is_some_and(|a| a != account) {
            return Task::none();
        }
        if self.account().is_none() {
            self.config.sync_drive = true;
            self.config.sync_url.clear();
            self.config.sync_user.clear();
            self.config.sync_vault = account.vault.to_string_lossy().into_owned();
            self.save_config();
        }
        debug!("notes", "signed in to Google Drive");
        (self.s.refused, self.s.retry_at) = (0, None);
        self.sync_drive(token)
    }

    /// Syncs the folder's Drive account with `token`, which the keyring holds.
    pub(super) fn sync_drive(&mut self, token: Secret) -> Task<Message> {
        let Some(google) = self.google() else {
            self.s.status = Some(Status::Failed);
            return Task::none();
        };
        let remote = syncing::drive_remote(google, &token.0);
        self.s.token = Some(token);
        self.s.status = Some(Status::Syncing);
        if self.s.engine.is_none() {
            return self.sync_with(remote);
        }
        self.on_engine(syncing::Then::Nothing, move |e| {
            e.set_remote(remote);
            Ok(())
        })
    }

    /// Keeps a token that changed during a run.
    pub(super) fn keep_token(&mut self, token: Secret) -> Task<Message> {
        let Some(account) = self.account().filter(|a| a.drive) else {
            return Task::none();
        };
        if self.s.token.as_ref() == Some(&token) {
            return Task::none();
        }
        self.s.token = Some(token.clone());
        #[cfg(test)]
        {
            self.x.stored.push((account.id(), token.0));
            Task::none()
        }
        #[cfg(not(test))]
        Task::future(async move {
            let r = secret::store(
                crate::APP_ID,
                &account.id(),
                &keyring_label(&account),
                &token.0,
            )
            .await;
            cosmic::Action::App(Message::Sync(SyncMsg::DriveKept(r)))
        })
    }
}
