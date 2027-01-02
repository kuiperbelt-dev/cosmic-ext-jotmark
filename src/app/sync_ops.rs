//! Sync in the window: the account form, runs after saves and on a timer, the merged line with
//! Show and Undo, and the conflict view's choices. The engine runs on a worker thread; the window
//! keeps only what the last run or look reported.

use cosmic_ext_log::{debug, error, warning};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cosmic::Application;
use cosmic::app::Task;
use cosmic::cosmic_config::CosmicConfigEntry;
use cosmic::widget::toaster::Toast;
use google_drive::secret;
use notes_sync::engine::Deletions;
use notes_sync::merge::{Pick, merge3};
use notes_sync::{Conflict, Engine, Store};

use super::drive::{DriveSignIn, Outcome as SignedIn};
use super::sign_in::{SignIn, connect_error, keyring_label};
use super::{App, Message, Nav, Pane, focus_dialog};
use crate::fl;
use crate::leave::Writing;
use crate::syncing::{
    self, Account, ConflictView, Fail, MergeInfo, Outcome, Picked, Remote, Secret, Shared, Status,
    Then,
};

/// How often the account is synced while the window is open.
pub const SYNC_EVERY: Duration = Duration::from_secs(30);
/// How long after a save the next sync starts, so a burst of saves goes up once.
pub const SYNC_AFTER_SAVE: Duration = Duration::from_secs(2);
/// How long removing an account can be undone.
const REMOVE_AFTER: Duration = Duration::from_secs(8);
/// How long after each refused sign-in in a row the timer tries again. One refusal can be a fault
/// on the server's side; the tries stay well below the count at which a server turns a computer
/// away. After the last one only Sync now or a new password tries.
const RETRY_REFUSED: [u64; 4] = [60, 5 * 60, 30 * 60, 2 * 60 * 60];
const CLEARING_RETRY: Duration = Duration::from_millis(500);

/// Combines an outside edit with the text being saved; `None` when they clash.
pub fn merge_texts(base: &str, ours: &str, theirs: &str) -> Option<String> {
    merge3(base, ours, theirs).text()
}

/// What the sync parts of the window ask for.
#[derive(Clone, Debug)]
pub enum SyncMsg {
    /// Sync after a save, unless a newer save asked again.
    Due(u64),
    Tick,
    Now,
    /// The run with this number ended.
    Done(u64, Box<crate::syncing::Outcome>),
    PasswordLoaded(Option<String>),
    /// What to connect to, picked in Settings.
    With(SyncWith),
    AccountUrl(String),
    AccountUser(String),
    AccountPassword(String),
    AccountConnect,
    AccountChecked(Result<String, crate::syncing::Fail>),
    AccountSaved(Result<(), String>),
    /// Ask for a new password for the account the server turned away.
    SignInShow,
    SignInPassword(String),
    SignInSubmit,
    /// The server's answer to the try with this number.
    SignInChecked(u64, Result<(), crate::syncing::Fail>),
    SignInStored(Box<Account>, String, Result<(), String>),
    SignInCancel,
    DriveConnect,
    DriveCancel,
    /// How the sign-in in the browser with this number ended.
    DriveSignedIn(u64, SignedIn),
    /// The keyring holds the token of the folder's account, or could not take it.
    DriveStored(Box<Account>, Secret, Result<(), String>),
    /// A token that changed is in the keyring, or is not.
    DriveKept(Result<(), String>),
    AccountRemove,
    AccountRemoveUndo,
    /// Connect again, once a removed account's files are gone.
    Retry,
    /// The Undo toast of the removal with this number is over.
    AccountRemoveDue(u64),
    /// Show the question a paused sync asks.
    AskShow,
    MergeShow,
    MergeUndo,
    ConflictSelect(String),
    /// Compare the two versions of the open note.
    ConflictCompare(String),
    /// Use one side for a clash: its index, and whether the other device's lines win.
    ConflictPick(usize, bool),
    PickUndo(u64),
    ConflictBoth,
    ConflictByHand,
    ConflictTwoNotes,
    ConflictKeep,
    ConflictDelete,
    /// A change made through the sync engine is done, and what to show next.
    LocalDone(Box<crate::syncing::Outcome>, crate::syncing::Then),
    /// Answers to the question a stopped run asks: keep the files it wanted to delete, delete
    /// them, or decide later.
    DeletionsKeep,
    DeletionsAllow,
    AskLater,
    /// The folder is empty: fill it from the server.
    DownloadAll,
    /// A folder went back in time: merge both sides once, deleting and overwriting nothing.
    MergeOnly,
}

/// Why a run stopped without a list of deletions to ask about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// The folder is empty and is not the one synced before.
    Empty,
    /// The server folder went back to an older state or was replaced.
    ServerChanged,
    /// This folder went back to an older state.
    VaultRestored,
}

/// What Settings offers to sync with. Its form is open under the choices.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SyncWith {
    #[default]
    Nothing,
    Drive,
    Server,
}

#[derive(Default)]
pub struct SyncUi {
    pub engine: Option<Shared>,
    /// `None` while there is no account for this folder.
    pub status: Option<Status>,
    /// The number of the run in progress.
    pub(super) running: Option<u64>,
    again: bool,
    gen_: u64,
    pub pending: BTreeSet<String>,
    pub conflicts: Vec<Conflict>,
    pub merges: HashMap<String, MergeInfo>,
    /// The open note's merged changes are listed.
    pub show_merge: bool,
    pub conflict: Option<ConflictView>,
    /// Refused sign-ins since the last run that got through.
    pub refused: usize,
    /// When the timer may try a refused sign-in again.
    pub retry_at: Option<Instant>,
    pub with: SyncWith,
    pub form_url: String,
    pub form_user: String,
    pub form_password: String,
    pub form_busy: bool,
    pub form_error: Option<String>,
    pub sign_in: Option<SignIn>,
    /// The sign-in in the browser that is waited for.
    pub drive_wait: Option<DriveSignIn>,
    /// Why the last sign-in to Google did not get there.
    pub drive_error: Option<String>,
    /// The token the keyring holds.
    pub token: Option<Secret>,
    /// Run the engine on the window's thread and answer at once (tests).
    pub inline: bool,
    /// What the last run would have deleted, waiting for the user.
    pub ask: Option<Deletions>,
    /// The last run stopped on a folder that is empty, replaced or older.
    pub stop: Option<Stop>,
    /// The question is shown; "Not now" hides it until the question changes or Sync now.
    pub ask_open: bool,
    /// Files the last run could not sync, with the reason.
    pub failed: Vec<(String, String)>,
}

/// An account taken out of the window while its Undo is offered.
pub struct Removal {
    pub seq: u64,
    pub account: Account,
    /// The window's sync state, engine and run included, which Undo puts back.
    sync: SyncUi,
    /// What a run that ended meanwhile found.
    done: Option<(u64, Box<Outcome>)>,
}

impl App {
    /// The account for the open folder, if there is one.
    pub fn account(&self) -> Option<Account> {
        self.config
            .account()
            .filter(|a| a.vault == self.vault.root())
            .filter(|a| self.x.removing.as_ref().is_none_or(|r| r.account != *a))
    }

    /// Takes the open folder's account out of the window, or else the Drive account of another
    /// folder. Its sync state, password and settings stay until the Undo toast is over or the
    /// window closes.
    fn remove_account(&mut self) -> Task<Message> {
        let Some(acct) = self.account().or_else(|| self.drive_elsewhere()) else {
            return Task::none();
        };
        self.finish_removal(None);
        self.s.drive_wait = None;
        self.x.remove_seq += 1;
        let seq = self.x.remove_seq;
        let empty = SyncUi {
            inline: self.s.inline,
            ..SyncUi::default()
        };
        // Another folder's account has no part in what the window shows.
        let sync = if acct.vault == self.vault.root() {
            std::mem::replace(&mut self.s, empty)
        } else {
            empty
        };
        self.x.removing = Some(Removal {
            seq,
            account: acct,
            sync,
            done: None,
        });
        self.refresh_list();
        // The drawer covers toasts, and this one holds the Undo.
        self.x.drawer = None;
        let toast = self.timed_toast(
            Toast::new(crate::fl!("account-removed"))
                .action(crate::fl!("undo"), |toast| {
                    Message::ToastUndo(toast, Box::new(Message::Sync(SyncMsg::AccountRemoveUndo)))
                })
                .duration(REMOVE_AFTER),
        );
        let timer = Task::future(async move {
            tokio::time::sleep(REMOVE_AFTER).await;
            cosmic::Action::App(Message::Sync(SyncMsg::AccountRemoveDue(seq)))
        });
        Task::batch([toast, timer])
    }

    /// Carries out a removal that is waiting. `replaced` is the id of an account about to store its
    /// own password, which must not be forgotten under it.
    pub(super) fn finish_removal(&mut self, replaced: Option<&str>) {
        let Some(removal) = self.x.removing.take() else {
            return;
        };
        let acct = removal.account;
        self.remove_state(&acct, removal.sync.engine);
        if self.config.account().as_ref() == Some(&acct) {
            self.config.sync_url.clear();
            self.config.sync_user.clear();
            self.config.sync_vault.clear();
            self.config.sync_drive = false;
            self.save_config();
        }
        debug!("notes", "the sync account was removed");
        let id = acct.id();
        if replaced != Some(id.as_str()) {
            self.forget_password(id);
        }
    }

    /// The account's sync state goes with it, so connecting again starts with a merge. A run or
    /// a change still working on `engine` ends first: leaving waits for that too.
    fn remove_state(&mut self, acct: &Account, engine: Option<Shared>) {
        let files = [acct.db_path(), acct.old_db_path()];
        let remove = move |engine: Option<Shared>| {
            // Closes the database before its files go.
            drop(engine);
            for f in &files {
                Store::remove_files(f);
            }
        };
        let Some(engine) = engine.filter(|e| Arc::strong_count(e) > 1) else {
            return remove(None);
        };
        let clearing = Arc::new(());
        self.x
            .clearing
            .push((acct.db_path(), Arc::downgrade(&clearing)));
        let writing = Writing::new();
        std::thread::spawn(move || {
            let _writing = writing;
            // Every piece of work on the engine holds a clone of it.
            while Arc::strong_count(&engine) > 1 {
                std::thread::sleep(Duration::from_millis(20));
            }
            remove(Some(engine));
            drop(clearing);
        });
    }

    /// Whether the state files of a removed account at `db` are still waiting to be deleted.
    fn is_clearing(&mut self, db: &Path) -> bool {
        self.x.clearing.retain(|(_, c)| c.strong_count() > 0);
        self.x.clearing.iter().any(|(p, _)| p == db)
    }

    /// Puts a waiting removal's account and sync state back.
    fn undo_removal(&mut self) -> Task<Message> {
        let Some(removal) = self.x.removing.take() else {
            return Task::none();
        };
        // Another folder is open: the account is kept, and its engine is made again when its
        // folder is.
        if removal.account.vault != self.vault.root() {
            return Task::none();
        }
        self.s = removal.sync;
        self.refresh_list();
        if self.s.engine.is_none() {
            return self.sync_init();
        }
        let done = match removal.done {
            Some((run, out)) => self.on_sync_message(SyncMsg::Done(run, out)),
            None => Task::none(),
        };
        Task::batch([done, self.start_sync()])
    }

    /// On a thread of its own, which leaving waits for.
    fn forget_password(&mut self, id: String) {
        self.x.forgotten.push(id.clone());
        if cfg!(test) {
            return;
        }
        let writing = Writing::resumable();
        std::thread::spawn(move || {
            let _writing = writing;
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            if rt.block_on(crate::carried::remove_password(&id)).is_err() {
                warning!(
                    "keyring-failed",
                    "the password could not be removed from the keyring"
                );
            }
        });
    }

    pub(super) fn save_config(&self) {
        if let Some(h) = &self.config_handle {
            let _ = self.config.write_entry(h);
        }
    }

    /// Starts sync for the open folder: reads the password from the keyring, then runs.
    pub(super) fn sync_init(&mut self) -> Task<Message> {
        let Some(acct) = self.account() else {
            self.s.status = None;
            return Task::none();
        };
        if self.s.engine.is_some() {
            return Task::none();
        }
        self.s.status = Some(Status::Syncing);
        let id = acct.id();
        Task::future(async move {
            let pw = match crate::carried::load_password(&id).await {
                Ok(p) => p,
                Err(_) => {
                    warning!("read-failed", "the keyring could not be read");
                    None
                }
            };
            cosmic::Action::App(Message::Sync(SyncMsg::PasswordLoaded(pw)))
        })
    }

    /// The open folder changed: an engine for another folder stops.
    pub(super) fn sync_vault_changed(&mut self) {
        let keep = self
            .s
            .engine
            .as_ref()
            .is_some_and(|e| e.lock().is_ok_and(|e| e.root() == self.vault.root()));
        if !keep {
            self.s = SyncUi::default();
        }
    }

    fn make_engine(&mut self, acct: &Account, remote: Remote) -> bool {
        match Store::open(&acct.db_path()) {
            Ok(store) => {
                #[allow(unused_mut)]
                let mut engine = Engine::new(self.vault.root(), store, remote);
                #[cfg(test)]
                {
                    engine.stop_after = self.x.stop_after.take();
                }
                self.s.engine = Some(Arc::new(Mutex::new(engine)));
                true
            }
            Err(_) => {
                error!(
                    "sync-database-failed",
                    "the sync database could not be opened"
                );
                self.s.status = Some(Status::Failed);
                false
            }
        }
    }

    /// Uses `remote` for the open folder's account (tests give an in-memory one).
    pub fn sync_with(&mut self, remote: Remote) -> Task<Message> {
        let Some(acct) = self.account() else {
            return Task::none();
        };
        if self.is_clearing(&acct.db_path()) {
            self.s.status = Some(Status::Syncing);
            return Task::future(async {
                tokio::time::sleep(CLEARING_RETRY).await;
                cosmic::Action::App(Message::Sync(SyncMsg::Retry))
            });
        }
        if self.make_engine(&acct, remote) {
            return self.start_sync();
        }
        Task::none()
    }

    pub(super) fn schedule_sync(&mut self) -> Task<Message> {
        if self.s.engine.is_none() {
            return Task::none();
        }
        self.s.gen_ += 1;
        let g = self.s.gen_;
        Task::future(async move {
            tokio::time::sleep(SYNC_AFTER_SAVE).await;
            cosmic::Action::App(Message::Sync(SyncMsg::Due(g)))
        })
    }

    /// A sync nobody asked for, by the timer or after a save. After a refused sign-in it waits:
    /// each try with a wrong password counts against this computer, and after some the server
    /// turns away every sign-in from it.
    fn sync_unasked(&mut self) -> Task<Message> {
        let due = self.s.retry_at.is_some_and(|t| Instant::now() >= t);
        if self.s.status == Some(Status::SignIn) && !due {
            return Task::none();
        }
        self.start_sync()
    }

    pub(super) fn start_sync(&mut self) -> Task<Message> {
        let Some(engine) = self.s.engine.clone() else {
            return Task::none();
        };
        if self.s.running.is_some() {
            self.s.again = true;
            return Task::none();
        }
        self.save_now();
        self.x.runs += 1;
        let run = self.x.runs;
        self.s.running = Some(run);
        self.s.status = Some(Status::Syncing);
        if self.s.inline {
            let out = engine
                .lock()
                .map(|mut e| syncing::run(&mut e))
                .unwrap_or_default();
            return self.update(Message::Sync(SyncMsg::Done(run, Box::new(out))));
        }
        let writing = Writing::resumable();
        Task::future(async move {
            let out = tokio::task::spawn_blocking(move || {
                let _writing = writing;
                match engine.lock() {
                    Ok(mut e) => syncing::run(&mut e),
                    Err(_) => Outcome {
                        fail: Some(Fail::Other("engine lock".into())),
                        ..Outcome::default()
                    },
                }
            })
            .await
            .unwrap_or_default();
            cosmic::Action::App(Message::Sync(SyncMsg::Done(run, Box::new(out))))
        })
    }

    /// Runs `f` on the engine off the window's thread, then shows the state after it.
    pub(super) fn on_engine(
        &mut self,
        then: Then,
        f: impl FnOnce(&mut Engine<Remote>) -> Result<(), String> + Send + 'static,
    ) -> Task<Message> {
        let Some(engine) = self.s.engine.clone() else {
            return Task::none();
        };
        self.save_now();
        let work = move || match engine.lock() {
            Ok(mut e) => {
                let r = f(&mut e);
                let mut out = syncing::snapshot(&e);
                if let Err(why) = r {
                    out.fail = Some(Fail::Other(why));
                }
                out
            }
            Err(_) => Outcome::default(),
        };
        if self.s.inline {
            let out = work();
            return self.update(Message::Sync(SyncMsg::LocalDone(Box::new(out), then)));
        }
        let writing = Writing::new();
        Task::future(async move {
            let out = tokio::task::spawn_blocking(move || {
                let _writing = writing;
                work()
            })
            .await
            .unwrap_or_default();
            cosmic::Action::App(Message::Sync(SyncMsg::LocalDone(Box::new(out), then)))
        })
    }

    fn apply_outcome(&mut self, o: Outcome, from_run: bool) {
        self.s.pending = o.pending.into_iter().collect();
        self.s.conflicts = o.conflicts;
        self.s.merges = o.merges;
        // The open note follows a move made on another computer.
        let root = self.vault.root().to_path_buf();
        let moved = self.open_rel().and_then(|rel| {
            o.moved.iter().find(|(from, to)| {
                from == rel && !root.join(from).exists() && root.join(to).exists()
            })
        });
        if let Some((from, to)) = moved {
            self.desk.moved(from, to);
            self.vault.rescan();
        }
        for (from, to) in &o.moved {
            if !root.join(from).exists() && root.join(to).exists() {
                self.vault.keep_place(from, to);
            }
        }
        if from_run {
            let (ask, stop) = match &o.fail {
                Some(Fail::Deletions(d)) => (Some(d.clone()), None),
                Some(Fail::VaultEmpty) => (None, Some(Stop::Empty)),
                Some(Fail::ServerChanged) => (None, Some(Stop::ServerChanged)),
                Some(Fail::VaultRestored) => (None, Some(Stop::VaultRestored)),
                // Another run holds the database: what it finds is shown when it ends.
                Some(Fail::Busy) => return,
                _ => (None, None),
            };
            if ask != self.s.ask || stop != self.s.stop {
                self.s.ask_open = ask.is_some() || stop.is_some();
            }
            self.s.ask = ask;
            self.s.stop = stop;
            self.s.failed = o.failed;
            self.s.status = Some(match o.fail {
                None => Status::Synced(o.time),
                Some(Fail::Offline) => Status::Offline,
                Some(Fail::SignIn) => Status::SignIn,
                Some(Fail::Full) => Status::Full,
                Some(
                    Fail::Deletions(_)
                    | Fail::VaultEmpty
                    | Fail::ServerChanged
                    | Fail::VaultRestored,
                ) => Status::Paused,
                Some(Fail::Other(_) | Fail::Busy | Fail::Certificate) => Status::Failed,
            });
            match self.s.status {
                Some(Status::SignIn) => {
                    let pause = RETRY_REFUSED.get(self.s.refused);
                    self.s.retry_at = pause.map(|s| Instant::now() + Duration::from_secs(*s));
                    self.s.refused += 1;
                }
                Some(Status::Synced(_)) => (self.s.refused, self.s.retry_at) = (0, None),
                _ => {}
            }
        } else if let Some(Fail::Other(_)) = o.fail {
            error!("sync-change-failed", "a sync change could not be made");
        }
        self.refresh_list();
        self.refresh_conflict();
    }

    /// Rebuilds the conflict view for the selected conflict from the note as it is now.
    fn refresh_conflict(&mut self) {
        let sel = self.s.conflict.as_ref().map(|v| v.conflict.path.clone());
        let pick = sel
            .and_then(|p| self.s.conflicts.iter().find(|c| c.path == p).cloned())
            .or_else(|| {
                (self.nav == Nav::Conflicts)
                    .then(|| self.s.conflicts.first().cloned())
                    .flatten()
            });
        self.s.conflict = pick.map(|c| {
            let now = std::fs::read_to_string(self.vault.root().join(&c.path)).unwrap_or_default();
            ConflictView::new(c, &now)
        });
    }

    pub(super) fn show_conflicts(&mut self) -> Task<Message> {
        if self.narrow {
            self.sidebar_open = false;
            self.pane = Pane::List;
        }
        self.save_now();
        self.name_left();
        self.drop_blank_untitled();
        self.desk.put(None);
        self.popup = None;
        self.query.clear();
        self.nav = Nav::Conflicts;
        self.s.conflict = None;
        self.refresh_conflict();
        Task::none()
    }

    fn settle(&mut self, text: Option<String>, keep_copy: bool, then: Then) -> Task<Message> {
        self.settle_noting(text, keep_copy, then, Default::default())
    }

    /// `settle`, leaving the trash name of the other version's copy in `trashed`.
    fn settle_noting(
        &mut self,
        text: Option<String>,
        keep_copy: bool,
        then: Then,
        trashed: Arc<Mutex<Option<String>>>,
    ) -> Task<Message> {
        let Some(v) = self.s.conflict.take() else {
            return Task::none();
        };
        let (path, seen) = (v.conflict.path.clone(), v.seen.clone());
        debug!("notes", "a conflict was resolved");
        self.on_engine(then, move |e| {
            let name = e
                .resolve(&path, text.as_deref(), keep_copy, &seen)
                .map_err(|e| e.to_string())?;
            if let Ok(mut t) = trashed.lock() {
                *t = name;
            }
            Ok(())
        })
    }

    pub(super) fn on_sync_message(&mut self, message: SyncMsg) -> Task<Message> {
        match message {
            SyncMsg::Due(g) if g == self.s.gen_ => return self.sync_unasked(),
            SyncMsg::Due(_) => {}
            SyncMsg::Tick => return self.sync_unasked(),
            SyncMsg::Now => {
                self.s.ask_open = self.s.ask.is_some() || self.s.stop.is_some();
                let focus = if self.s.ask_open {
                    focus_dialog()
                } else {
                    Task::none()
                };
                return Task::batch([focus, self.start_sync()]);
            }
            SyncMsg::AskShow => {
                self.s.ask_open = self.s.ask.is_some() || self.s.stop.is_some();
                if self.s.ask_open {
                    return focus_dialog();
                }
            }
            SyncMsg::AskLater => self.s.ask_open = false,
            SyncMsg::DeletionsKeep => {
                let Some(d) = self.s.ask.take() else {
                    return Task::none();
                };
                self.s.ask_open = false;
                debug!(
                    "notes",
                    "deletions kept: {} here, {} on the server",
                    d.remote.len(),
                    d.local.len()
                );
                return self.on_engine(Then::Nothing, move |e| {
                    e.keep_files(&d).map_err(|e| e.to_string())
                });
            }
            SyncMsg::DeletionsAllow => {
                let Some(d) = self.s.ask.take() else {
                    return Task::none();
                };
                self.s.ask_open = false;
                debug!(
                    "notes",
                    "deletions allowed: {} on the server, {} here",
                    d.remote.len(),
                    d.local.len()
                );
                return self.on_engine(Then::Nothing, move |e| {
                    e.allow_deletions(d);
                    Ok(())
                });
            }
            SyncMsg::MergeOnly => {
                self.s.stop = None;
                self.s.ask_open = false;
                debug!("notes", "both sides are merged once, nothing deleted");
                return self
                    .on_engine(Then::Nothing, |e| e.merge_only().map_err(|e| e.to_string()));
            }
            SyncMsg::DownloadAll => {
                self.s.stop = None;
                self.s.ask_open = false;
                debug!("notes", "the empty folder is filled from the server");
                return self.on_engine(Then::Nothing, |e| {
                    e.reset_pairing().map_err(|e| e.to_string())
                });
            }
            SyncMsg::Done(run, o) if self.s.running != Some(run) => {
                // A run whose account is being removed reports after Undo; any other run that
                // outlived its engine has nothing to report.
                if let Some(r) = self.x.removing.as_mut()
                    && r.sync.running == Some(run)
                {
                    r.done = Some((run, o));
                }
            }
            SyncMsg::Done(_, mut o) => {
                self.s.running = None;
                // A refused run's token is not the one to keep: a new sign-in may have replaced it.
                let token = o.secret.take().filter(|_| o.fail != Some(Fail::SignIn));
                let keep = match token {
                    Some(token) => self.keep_token(token),
                    None => Task::none(),
                };
                let was_open = self.s.ask_open;
                self.apply_outcome(*o, true);
                let focus = if self.s.ask_open && !was_open {
                    focus_dialog()
                } else {
                    Task::none()
                };
                // What asked for another run while this one was out does not cut a pause short.
                if std::mem::take(&mut self.s.again) && self.s.status != Some(Status::SignIn) {
                    return Task::batch([keep, focus, self.start_sync()]);
                }
                return Task::batch([keep, focus]);
            }
            SyncMsg::PasswordLoaded(pw) => {
                let Some(acct) = self.account() else {
                    return Task::none();
                };
                match pw {
                    Some(token) if acct.drive => return self.sync_drive(Secret(token)),
                    Some(_) if notes_sync::webdav::is_plain_http(&acct.url) => {
                        warning!(
                            "sync-refused",
                            "sync refused: the account uses plain http to another machine"
                        );
                        self.s.status = Some(Status::Failed);
                    }
                    Some(pw) => {
                        let remote: Remote = Box::new(acct.provider(&pw));
                        return self.sync_with(remote);
                    }
                    None => self.s.status = Some(Status::SignIn),
                }
            }
            SyncMsg::With(with) if self.s.form_busy || with == self.s.with => {}
            SyncMsg::With(with) => {
                self.s.with = with;
                self.s.drive_wait = None;
                self.s.drive_error = None;
                self.s.form_error = None;
            }
            SyncMsg::AccountUrl(t) => self.s.form_url = t,
            SyncMsg::AccountUser(t) => self.s.form_user = t,
            SyncMsg::AccountPassword(t) => self.s.form_password = t,
            SyncMsg::AccountConnect => {
                self.s.form_url = notes_sync::webdav::with_scheme(&self.s.form_url);
                self.s.drive_wait = None;
                self.s.drive_error = None;
                let acct = Account {
                    drive: false,
                    url: self.s.form_url.clone(),
                    user: self.s.form_user.trim().to_string(),
                    vault: self.vault.root().to_path_buf(),
                };
                if acct.url.is_empty() || acct.user.is_empty() {
                    return Task::none();
                }
                if notes_sync::webdav::is_plain_http(&acct.url) {
                    self.s.form_error = Some(crate::fl!("webdav-insecure"));
                    return Task::none();
                }
                if notes_sync::webdav::has_userinfo(&acct.url) {
                    self.s.form_error = Some(crate::fl!("webdav-userinfo"));
                    return Task::none();
                }
                self.s.form_busy = true;
                self.s.form_error = None;
                let pw = self.s.form_password.clone();
                return Task::future(async move {
                    let r = tokio::task::spawn_blocking(move || {
                        notes_sync::webdav::connect(&acct.url, &acct.user, &pw)
                            .map_err(|e| Fail::connecting(&e))
                    })
                    .await
                    .unwrap_or_else(|e| Err(Fail::Other(e.to_string())));
                    cosmic::Action::App(Message::Sync(SyncMsg::AccountChecked(r)))
                });
            }
            SyncMsg::AccountChecked(r) => match r {
                Ok(url) => {
                    debug!("notes", "the WebDAV account answered");
                    // The folder found is what is saved and shown.
                    self.s.form_url = url;
                    let acct = Account {
                        drive: false,
                        url: self.s.form_url.trim().to_string(),
                        user: self.s.form_user.trim().to_string(),
                        vault: self.vault.root().to_path_buf(),
                    };
                    let (id, label) = (acct.id(), keyring_label(&acct));
                    let pw = self.s.form_password.clone();
                    self.finish_removal(Some(&id));
                    return Task::future(async move {
                        let r = secret::store(crate::APP_ID, &id, &label, &pw).await;
                        cosmic::Action::App(Message::Sync(SyncMsg::AccountSaved(r)))
                    });
                }
                Err(f) => {
                    warning!("account-unreachable", "the WebDAV account did not answer");
                    self.s.form_busy = false;
                    self.s.form_error = Some(connect_error(&f));
                }
            },
            SyncMsg::AccountSaved(r) => {
                self.s.form_busy = false;
                if r.is_err() {
                    error!(
                        "keyring-failed",
                        "the password could not be stored in the keyring"
                    );
                    self.s.form_error = Some(crate::fl!("webdav-keyring-failed"));
                    return Task::none();
                }
                // A Drive account that gives way, such as another folder's, leaves no token.
                if self.config.account().is_some_and(|a| a.drive) {
                    self.forget_password("google-drive".into());
                }
                self.config.sync_url = self.s.form_url.trim().to_string();
                self.config.sync_user = self.s.form_user.trim().to_string();
                self.config.sync_vault = self.vault.root().to_string_lossy().into_owned();
                self.config.sync_drive = false;
                self.save_config();
                let pw = std::mem::take(&mut self.s.form_password);
                if let Some(acct) = self.account() {
                    let remote: Remote = Box::new(acct.provider(&pw));
                    return self.sync_with(remote);
                }
            }
            SyncMsg::SignInShow => return self.show_sign_in(),
            SyncMsg::SignInPassword(t) => {
                if let Some(s) = self.s.sign_in.as_mut().filter(|s| !s.busy) {
                    s.password = t;
                }
            }
            SyncMsg::SignInSubmit => return self.submit_sign_in(),
            SyncMsg::SignInChecked(seq, r) => return self.sign_in_checked(seq, r),
            SyncMsg::SignInStored(account, pw, r) => {
                return self.sign_in_stored(*account, pw, r);
            }
            SyncMsg::SignInCancel => self.s.sign_in = None,
            SyncMsg::DriveConnect => return self.drive_connect(),
            SyncMsg::DriveCancel => self.s.drive_wait = None,
            SyncMsg::DriveSignedIn(seq, r) => return self.drive_signed_in(seq, r),
            SyncMsg::DriveStored(account, token, r) => {
                return self.drive_stored(*account, token, r);
            }
            SyncMsg::DriveKept(r) => {
                if r.is_err() {
                    error!(
                        "keyring-failed",
                        "the sign-in could not be kept in the keyring"
                    );
                }
            }
            SyncMsg::AccountRemove => return self.remove_account(),
            SyncMsg::AccountRemoveUndo => return self.undo_removal(),
            SyncMsg::Retry => return self.sync_init(),
            SyncMsg::AccountRemoveDue(seq) => {
                if self.x.removing.as_ref().is_some_and(|r| r.seq == seq) {
                    self.finish_removal(None);
                }
            }
            SyncMsg::MergeShow => {
                self.s.show_merge = !self.s.show_merge;
                if self.s.show_merge {
                    let n = self.open_merge().map_or(0, |m| m.changes.len());
                    debug!("notes", "merged changes shown: {n}");
                }
            }
            SyncMsg::MergeUndo => {
                let Some(rel) = self.open_rel().map(str::to_string) else {
                    return Task::none();
                };
                self.s.show_merge = false;
                let path = rel.clone();
                return self.on_engine(Then::ShowConflict(rel), move |e| {
                    e.undo_merge(&path).map(|_| ()).map_err(|e| e.to_string())
                });
            }
            SyncMsg::ConflictCompare(path) => {
                let show = self.show_conflicts();
                let select = self.on_sync_message(SyncMsg::ConflictSelect(path));
                return Task::batch([show, select]);
            }
            SyncMsg::ConflictSelect(path) => {
                if let Some(c) = self.s.conflicts.iter().find(|c| c.path == path).cloned() {
                    let now = std::fs::read_to_string(self.vault.root().join(&c.path))
                        .unwrap_or_default();
                    self.s.conflict = Some(ConflictView::new(c, &now));
                    if self.narrow {
                        self.pane = Pane::Editor;
                    }
                }
            }
            SyncMsg::ConflictPick(i, remote) => {
                let p = if remote { Pick::Remote } else { Pick::Local };
                let Some(v) = self.s.conflict.as_mut() else {
                    return Task::none();
                };
                let picks = v.picks.clone();
                if let Some(text) = v.pick(i, p) {
                    let conflict = v.conflict.clone();
                    let path = self.vault.root().join(&conflict.path);
                    let before = std::fs::read_to_string(path).unwrap_or_default();
                    let picked = Picked {
                        conflict,
                        picks,
                        before,
                        settled: text.clone(),
                        trashed: Default::default(),
                    };
                    let trashed = picked.trashed.clone();
                    self.x.undo_seq += 1;
                    let n = self.x.undo_seq;
                    self.x.picks.push((n, picked));
                    return self.settle_noting(Some(text), false, Then::Picked(n), trashed);
                }
            }
            SyncMsg::PickUndo(n) => {
                let Some(i) = self.x.picks.iter().position(|(seq, _)| *seq == n) else {
                    return Task::none();
                };
                let (_, u) = self.x.picks.remove(i);
                let then = Then::Unpicked(u.conflict.path.clone(), u.picks.clone());
                return self.on_engine(then, move |e| {
                    let trashed = u.trashed.lock().ok().and_then(|t| t.clone());
                    e.unresolve(&u.conflict, &u.before, &u.settled, trashed.as_deref())
                        .map_err(|e| e.to_string())
                });
            }
            SyncMsg::ConflictBoth => {
                let text = self.s.conflict.as_ref().map(ConflictView::both);
                return self.settle(text, false, Then::Nothing);
            }
            SyncMsg::ConflictByHand => {
                let Some(v) = self.s.conflict.as_ref() else {
                    return Task::none();
                };
                let (text, path) = (v.both(), v.conflict.path.clone());
                return self.settle(Some(text), false, Then::EditNote(path));
            }
            SyncMsg::ConflictTwoNotes | SyncMsg::ConflictKeep => {
                return self.settle(None, true, Then::Nothing);
            }
            SyncMsg::ConflictDelete => {
                let Some(path) = self.s.conflict.as_ref().map(|v| v.conflict.path.clone()) else {
                    return Task::none();
                };
                if self.vault.note(&path).is_some() && self.vault.trash(&path).is_err() {
                    error!("trash-failed", "a note could not be moved to the trash");
                    return Task::none();
                }
                return self.settle(None, true, Then::Nothing);
            }
            SyncMsg::LocalDone(..) if self.s.engine.is_none() => {}
            SyncMsg::LocalDone(o, then) => {
                let done = o.fail.is_none();
                self.apply_outcome(*o, false);
                let mut toast = Task::none();
                match then {
                    Then::Picked(n) if done => {
                        toast = self.offer_undo(
                            fl!("conflict-resolved"),
                            Message::Sync(SyncMsg::PickUndo(n)),
                        );
                    }
                    Then::Picked(n) => self.x.picks.retain(|(seq, _)| *seq != n),
                    Then::Unpicked(rel, picks) if done => {
                        let _ = self.show_conflicts();
                        let _ = self.on_sync_message(SyncMsg::ConflictSelect(rel));
                        if let Some(v) = self.s.conflict.as_mut() {
                            v.picks = picks;
                        }
                    }
                    Then::Unpicked(..) => {
                        toast = self.timed_toast(Toast::new(fl!("conflict-undo-failed")));
                    }
                    Then::Nothing => {}
                    Then::EditNote(rel) => {
                        self.nav = Nav::All;
                        self.refresh_list();
                        self.open_note(&rel);
                        if let Some(o) = self.desk.get_mut() {
                            o.text.show_for_writing();
                        }
                        self.show_editor();
                    }
                    Then::ShowConflict(rel) => {
                        let _ = self.show_conflicts();
                        let _ = self.on_sync_message(SyncMsg::ConflictSelect(rel));
                    }
                }
                if self.nav == Nav::Conflicts && self.s.conflicts.is_empty() {
                    self.nav = Nav::All;
                    self.refresh_list();
                    self.select_first_if_none_visible();
                }
                return Task::batch([toast, self.start_sync()]);
            }
        }
        Task::none()
    }

    /// The merge line for the open note: shown while the note still holds the merged text.
    pub fn open_merge(&self) -> Option<&MergeInfo> {
        let o = self.desk.get()?;
        self.s
            .merges
            .get(&o.rel)
            .filter(|m| m.result == o.on_disk && !o.dirty)
    }
}
