//! A new app password for an account the server turned away. It is tried against the account's
//! folder first; only one the server takes replaces the old one in the keyring. The account, the
//! folder and the sync database stay, so nothing is copied again.

use cosmic::app::Task;
use cosmic_ext_log::{debug, error, warning};
#[cfg(not(test))]
use google_drive::secret;

use super::{App, Drawer, Message, SyncMsg, focus_dialog};
use crate::fl;
use crate::syncing::{Account, Fail, Remote};

/// The open sign-in dialog.
pub struct SignIn {
    pub account: Account,
    pub password: String,
    /// The password is being tried or saved.
    pub busy: bool,
    pub error: Option<String>,
    /// Which try an answer belongs to.
    seq: u64,
}

/// What to say about an account whose server did not take a connection.
pub(super) fn connect_error(f: &Fail) -> String {
    match f {
        Fail::SignIn => fl!("webdav-auth-failed"),
        Fail::Offline => fl!("webdav-unreachable"),
        Fail::Certificate => fl!("webdav-certificate"),
        _ => fl!("webdav-not-dav"),
    }
}

/// How the keyring names the password of `account`.
pub(super) fn keyring_label(account: &Account) -> String {
    format!("{}: {}", crate::DISPLAY_NAME, account.label())
}

fn check(account: &Account, password: &str) -> Result<(), Fail> {
    account
        .provider(password)
        .check()
        .map_err(|e| Fail::connecting(&e))
}

impl App {
    pub(super) fn show_sign_in(&mut self) -> Task<Message> {
        let Some(account) = self.account() else {
            return Task::none();
        };
        // Google is signed in to in the browser; Settings shows that it is waited for.
        if account.drive {
            self.x.drawer = Some(Drawer::Settings);
            return self.drive_connect();
        }
        self.x.sign_ins += 1;
        self.s.sign_in = Some(SignIn {
            account,
            password: String::new(),
            busy: false,
            error: None,
            seq: self.x.sign_ins,
        });
        focus_dialog()
    }

    pub(super) fn submit_sign_in(&mut self) -> Task<Message> {
        let inline = self.s.inline;
        let Some(s) = self.s.sign_in.as_mut() else {
            return Task::none();
        };
        if s.busy || s.password.is_empty() {
            return Task::none();
        }
        s.busy = true;
        s.error = None;
        let (seq, account, password) = (s.seq, s.account.clone(), s.password.clone());
        if inline {
            return self.sign_in_checked(seq, check(&account, &password));
        }
        Task::future(async move {
            let r = tokio::task::spawn_blocking(move || check(&account, &password))
                .await
                .unwrap_or_else(|e| Err(Fail::Other(e.to_string())));
            cosmic::Action::App(Message::Sync(SyncMsg::SignInChecked(seq, r)))
        })
    }

    /// The server's answer. A dialog closed or opened again since asking ignores it.
    pub(super) fn sign_in_checked(&mut self, seq: u64, r: Result<(), Fail>) -> Task<Message> {
        let Some(s) = self.s.sign_in.as_mut().filter(|s| s.seq == seq) else {
            return Task::none();
        };
        if let Err(f) = r {
            warning!(
                "sign-in-failed",
                "the new password was not taken: {}",
                f.code()
            );
            s.busy = false;
            s.error = Some(connect_error(&f));
            return Task::none();
        }
        let (account, password) = (s.account.clone(), s.password.clone());
        self.store_password(account, password)
    }

    fn store_password(&mut self, account: Account, password: String) -> Task<Message> {
        #[cfg(test)]
        {
            self.x.stored.push((account.id(), password.clone()));
            self.sign_in_stored(account, password, Ok(()))
        }
        #[cfg(not(test))]
        Task::future(async move {
            let r = secret::store(
                crate::APP_ID,
                &account.id(),
                &keyring_label(&account),
                &password,
            )
            .await;
            cosmic::Action::App(Message::Sync(SyncMsg::SignInStored(
                Box::new(account),
                password,
                r,
            )))
        })
    }

    /// The keyring holds the new password, or could not take it. Once it does, sync goes on with
    /// it even if the dialog is gone by now.
    pub(super) fn sign_in_stored(
        &mut self,
        account: Account,
        password: String,
        r: Result<(), String>,
    ) -> Task<Message> {
        if r.is_err() {
            error!(
                "keyring-failed",
                "the password could not be stored in the keyring"
            );
            if let Some(s) = self.s.sign_in.as_mut().filter(|s| s.account == account) {
                s.busy = false;
                s.error = Some(fl!("webdav-keyring-failed"));
            }
            return Task::none();
        }
        if self.account().as_ref() != Some(&account) {
            return Task::none();
        }
        debug!("notes", "the account has a new password");
        self.s.sign_in = None;
        (self.s.refused, self.s.retry_at) = (0, None);
        self.s.status = Some(crate::syncing::Status::Syncing);
        let remote: Remote = Box::new(account.provider(&password));
        if self.s.engine.is_none() {
            return self.sync_with(remote);
        }
        self.on_engine(crate::syncing::Then::Nothing, move |e| {
            e.remote = remote;
            Ok(())
        })
    }
}
