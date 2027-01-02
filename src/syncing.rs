//! The app's side of sync: the account, one run on a worker thread, and what the window shows about
//! it (status, notes waiting to upload, conflicts, recent merges). Everything shown is rebuilt from
//! the files and the account's database, so it survives a restart.

use cosmic_ext_log::{debug, info, warning};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use google_drive::Urls;
use notes_sync::drive::Drive;
use notes_sync::engine::{self, Engine};
use notes_sync::merge::{Merge, Pick, merge3};
use notes_sync::provider::{self, Provider};
use notes_sync::webdav::WebDav;
use notes_sync::{Conflict, ConflictKind};

/// What Jotmark asks Google for: the files it made, and no others.
pub const DRIVE_SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
/// The folder in My Drive.
const DRIVE_FOLDER: &str = "Jotmark";
/// The name of Google Drive in the window and the keyring.
pub const DRIVE_NAME: &str = "Google Drive";

/// Google's client of this build and where its services are; `None` in a build without one.
pub type Google = (google_signin::Config, Urls);

pub fn google() -> Option<Google> {
    #[allow(unused_mut)]
    let mut google = (google_signin::Config::from_build().ok()?, Urls::default());
    // Only a debug build can be sent elsewhere, and only to this computer.
    #[cfg(debug_assertions)]
    if let Ok(base) = std::env::var("JOTMARK_TEST_GOOGLE")
        && base.starts_with("http://127.0.0.1:")
    {
        google.0.token_url = format!("{base}/token");
        google.1 = Urls {
            api: format!("{base}/api"),
            upload: format!("{base}/upload"),
        };
    }
    Some(google)
}

/// The Drive of the account signed in with `token`.
pub fn drive_remote((config, urls): Google, token: &str) -> Remote {
    let session = google_signin::Session::new(config, token);
    Box::new(Drive::new(session, urls, DRIVE_FOLDER, None))
}

/// A token on its way to the keyring. Its `Debug` text holds nothing of it.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(pub String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret")
    }
}

/// An account and the local folder it syncs: a WebDAV folder, or Google Drive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    /// Google Drive; `url` and `user` are then empty.
    pub drive: bool,
    pub url: String,
    pub user: String,
    pub vault: PathBuf,
}

/// The folder for the app's own data: `$XDG_DATA_HOME/<app id>`, see [`crate::carried::folder_id`].
pub fn data_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_default()
                .join(".local/share")
        })
        .join(crate::carried::folder_id())
}

impl Account {
    /// A stable id from the server folder and user, used for the keyring entry.
    pub fn id(&self) -> String {
        if self.drive {
            return "google-drive".into();
        }
        let h =
            engine::hash(format!("{}\n{}", self.url.trim_end_matches('/'), self.user).as_bytes());
        format!("webdav-{}", &h[..12])
    }

    /// The database for this server folder, user and local folder. Another local folder, even
    /// with the same account, gets a database of its own.
    pub fn db_path(&self) -> PathBuf {
        let vault = resolved(&self.vault, 0);
        let h = engine::hash(
            format!(
                "{}\n{}\n{}",
                self.url.trim_end_matches('/'),
                self.user,
                vault.display()
            )
            .as_bytes(),
        );
        data_dir()
            .join("sync")
            .join(format!("{}-{}.db", self.id(), &h[..12]))
    }

    /// Databases made before they were keyed on the folder, named by the account alone.
    pub fn old_db_path(&self) -> PathBuf {
        data_dir().join("sync").join(format!("{}.db", self.id()))
    }

    /// Server and folder, for the settings row: `files.example.test · /notes/work`.
    pub fn label(&self) -> String {
        if self.drive {
            return DRIVE_NAME.into();
        }
        let rest = self
            .url
            .split_once("://")
            .map_or(self.url.as_str(), |(_, r)| r);
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        let path = path.trim_end_matches('/');
        // Below a Nextcloud account's files, only the folder.
        let path = path
            .split_once("remote.php/dav/files/")
            .and_then(|(_, account)| account.split_once('/'))
            .map_or(path, |(_, folder)| folder);
        let path = percent_encoding::percent_decode_str(path).decode_utf8_lossy();
        if path.is_empty() {
            host.to_string()
        } else {
            format!("{host} · /{path}")
        }
    }

    pub fn provider(&self, password: &str) -> WebDav {
        let mut w = WebDav::new(&self.url, &self.user, password);
        // Nextcloud and ownCloud change a folder's ETag when anything below it changes.
        w.folder_etags = self.url.contains("/remote.php/");
        w
    }
}

/// `path` without symlinks, also when it is not there, as on a drive that is not connected: its
/// database has the same name as while it was.
fn resolved(path: &Path, depth: u8) -> PathBuf {
    if let Ok(p) = std::fs::canonicalize(path) {
        return p;
    }
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return path.to_path_buf();
    };
    // Links that lead in a circle end here.
    if depth == 64 {
        return path.to_path_buf();
    }
    match std::fs::read_link(path) {
        Ok(to) => resolved(&parent.join(to), depth + 1),
        Err(_) => resolved(parent, depth + 1).join(name),
    }
}

pub type Remote = Box<dyn Provider + Send>;
pub type Shared = Arc<Mutex<Engine<Remote>>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fail {
    Offline,
    SignIn,
    /// The account's storage is full.
    Full,
    /// The run would delete more than the guard allows; it waits for the user.
    Deletions(engine::Deletions),
    /// The folder holds no notes and is not the one synced before.
    VaultEmpty,
    /// The server folder went back to an older state or was replaced.
    ServerChanged,
    /// This folder went back to an older state (restored from a backup).
    VaultRestored,
    /// The server's certificate is not one this computer trusts.
    Certificate,
    /// Another run holds the database.
    Busy,
    Other(String),
}

impl Fail {
    /// Why a new account's server did not take the connection.
    pub fn connecting(e: &provider::Error) -> Fail {
        match e {
            provider::Error::Auth => Fail::SignIn,
            provider::Error::Offline(why) if why.contains("invalid peer certificate") => {
                Fail::Certificate
            }
            provider::Error::Offline(_) => Fail::Offline,
            other => Fail::Other(other.to_string()),
        }
    }

    pub fn of(e: &engine::Error) -> Fail {
        match e {
            engine::Error::Remote(provider::Error::Offline(_)) => Fail::Offline,
            engine::Error::Remote(provider::Error::Auth) => Fail::SignIn,
            engine::Error::Remote(provider::Error::Full) => Fail::Full,
            engine::Error::Deletions(d) => Fail::Deletions(d.clone()),
            engine::Error::VaultEmpty => Fail::VaultEmpty,
            engine::Error::ServerChanged => Fail::ServerChanged,
            engine::Error::VaultRestored => Fail::VaultRestored,
            engine::Error::Busy => Fail::Busy,
            other => Fail::Other(other.to_string()),
        }
    }

    /// A word for the log: never a path or a title.
    pub fn code(&self) -> &'static str {
        match self {
            Fail::Offline => "offline",
            Fail::SignIn => "sign-in refused",
            Fail::Full => "the storage is full",
            Fail::Deletions(_) => "deletions wait for a yes",
            Fail::VaultEmpty => "the folder is empty",
            Fail::ServerChanged => "the server folder went back or was replaced",
            Fail::VaultRestored => "the folder was restored",
            Fail::Busy => "another run is going",
            Fail::Certificate => "certificate not trusted",
            Fail::Other(_) => "error",
        }
    }
}

/// Why the runs are stopping, while they are.
static STOPPED: std::sync::Mutex<Option<&'static str>> = std::sync::Mutex::new(None);

/// Whether this stop is news: the first one, or one for another reason.
fn stopped_for(code: &'static str) -> bool {
    STOPPED
        .lock()
        .is_ok_and(|mut s| s.replace(code) != Some(code))
}

fn recovered() {
    if STOPPED.lock().is_ok_and(|mut s| s.take().is_some()) {
        info!("sync-recovered", "Sync works again");
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Syncing,
    /// Unix seconds of the last good run.
    Synced(i64),
    Offline,
    SignIn,
    Full,
    /// Stopped until the user answers a question.
    Paused,
    Failed,
}

/// The latest merge of a note that has not been edited since.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeInfo {
    /// Unix seconds.
    pub time: i64,
    /// The merged text, still the file's text.
    pub result: String,
    /// What came from the other device, one short line each.
    pub changes: Vec<String>,
}

/// What a run, or a look at the database, found.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub fail: Option<Fail>,
    /// Files changed on either side by the run.
    pub changed: usize,
    pub pending: Vec<String>,
    pub conflicts: Vec<Conflict>,
    pub merges: HashMap<String, MergeInfo>,
    /// Files the run could not sync, with the reason.
    pub failed: Vec<(String, String)>,
    /// Files the run moved on either side, from and to.
    pub moved: Vec<(String, String)>,
    pub time: i64,
    /// The sign-in's secret after the run, where the service has one that can change.
    pub secret: Option<Secret>,
}

/// The state shown without the network: waiting changes, conflicts, merges not edited since.
pub fn snapshot<P: Provider>(e: &Engine<P>) -> Outcome {
    let mut merges = HashMap::new();
    for m in e.store.latest_merges().unwrap_or_default() {
        let path = m
            .path
            .split('/')
            .fold(e.root().to_path_buf(), |p, s| p.join(s));
        if std::fs::read(&path).is_ok_and(|now| now == m.result.as_bytes()) {
            let changes = merge3(&m.base, &m.local, &m.remote).remote_summary();
            merges.insert(
                m.path.clone(),
                MergeInfo {
                    time: m.time,
                    result: m.result,
                    changes,
                },
            );
        }
    }
    Outcome {
        fail: None,
        changed: 0,
        pending: e.pending().unwrap_or_default(),
        conflicts: e.store.conflicts().unwrap_or_default(),
        merges,
        failed: Vec::new(),
        moved: Vec::new(),
        time: chrono::Utc::now().timestamp(),
        secret: None,
    }
}

/// One sync, then the state after it.
pub fn run<P: Provider>(e: &mut Engine<P>) -> Outcome {
    let started = std::time::Instant::now();
    let result = e.sync();
    let mut out = snapshot(e);
    out.secret = e.remote.secret().map(Secret);
    match result {
        Ok(r) => {
            out.changed = r.uploaded.len()
                + r.downloaded.len()
                + r.deleted_remote.len()
                + r.trashed.len()
                + r.renamed.len()
                + r.merged.len()
                + r.conflicts.len();
            recovered();
            debug!(
                "synced",
                "sync done in {} ms: {} up, {} down, {} merged, {} conflicts, {} failed, {} waiting",
                started.elapsed().as_millis(),
                r.uploaded.len(),
                r.downloaded.len(),
                r.merged.len(),
                r.conflicts.len(),
                r.failed.len(),
                out.pending.len()
            );
            if !r.failed.is_empty() {
                warning!(
                    "note-not-synced",
                    "{} notes were not synced",
                    r.failed.len()
                );
            }
            out.failed = r.failed;
            out.moved = r.renamed;
        }
        Err(err) => {
            let fail = Fail::of(&err);
            let line = format!(
                "sync stopped after {} ms: {}, {} waiting",
                started.elapsed().as_millis(),
                fail.code(),
                out.pending.len()
            );
            // A warning when it starts or its reason changes, not at every try.
            if stopped_for(fail.code()) {
                warning!("sync-stopped", "{line}");
            } else {
                debug!("sync-stopped", "{line}");
            }
            out.fail = Some(fail);
        }
    }
    out
}

/// What the window shows after a change made through the engine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Then {
    Nothing,
    /// The note, in the Markdown view.
    EditNote(String),
    /// The note's conflict.
    ShowConflict(String),
    /// Undo is offered for the line choice with this number.
    Picked(u64),
    /// The conflict is open again, with these lines picked.
    Unpicked(String, Vec<Option<Pick>>),
}

/// What one "Use this line" changed, for its Undo.
#[derive(Clone, Debug)]
pub struct Picked {
    pub conflict: Conflict,
    /// The picks before the last one, which settled the conflict.
    pub picks: Vec<Option<Pick>>,
    /// The note before and after.
    pub before: String,
    pub settled: String,
    /// The trash name of the other version's copy, once the engine has moved it there.
    pub trashed: Arc<Mutex<Option<String>>>,
}

/// A conflict as the conflict view shows it: what merged, the clashing lines, and the user's picks.
#[derive(Clone, Debug)]
pub struct ConflictView {
    pub conflict: Conflict,
    pub merge: Merge,
    pub picks: Vec<Option<Pick>>,
    /// Hash of the note's text the view was built from; settling refuses a note changed since.
    pub seen: String,
}

impl ConflictView {
    /// Merges the base and the other version with the note as it is now on disk.
    pub fn new(conflict: Conflict, current: &str) -> ConflictView {
        let merge = merge3(&conflict.base, current, &conflict.remote);
        let picks = vec![None; merge.clashes().count()];
        ConflictView {
            conflict,
            merge,
            picks,
            seen: engine::hash(current.as_bytes()),
        }
    }

    pub fn is_deletion(&self) -> bool {
        self.conflict.kind != ConflictKind::Edited
    }

    /// Sets the pick for clash `i`; returns the settled text once every clash has one.
    pub fn pick(&mut self, i: usize, p: Pick) -> Option<String> {
        if let Some(slot) = self.picks.get_mut(i) {
            *slot = Some(p);
        }
        self.settled()
    }

    pub fn settled(&self) -> Option<String> {
        let picks: Option<Vec<Pick>> = self.picks.iter().cloned().collect();
        picks.map(|p| self.merge.resolve(&p))
    }

    /// Every clash with both sides' lines.
    pub fn both(&self) -> String {
        self.merge.resolve(&vec![Pick::Both; self.picks.len()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conflict(base: &str, local: &str, remote: &str) -> Conflict {
        Conflict {
            path: "Garden/Plan.md".into(),
            kind: ConflictKind::Edited,
            copy: Some("Garden/Plan (conflict 2026-12-20).md".into()),
            base: base.into(),
            local: local.into(),
            remote: remote.into(),
            time: 0,
        }
    }

    #[test]
    fn the_conflict_view_settles_once_every_clash_is_picked() {
        let base = "a\nb\nc\nd\ne\n";
        let mine = "A1\nb\nc\nd\nE1\n";
        let theirs = "A2\nb\nc\nd\nE2\n";
        let mut v = ConflictView::new(conflict(base, mine, theirs), mine);
        assert_eq!(v.picks.len(), 2);
        assert_eq!(v.pick(0, Pick::Remote), None);
        assert_eq!(v.pick(1, Pick::Local).as_deref(), Some("A2\nb\nc\nd\nE1\n"));
        assert_eq!(v.both(), "A1\nA2\nb\nc\nd\nE1\nE2\n");
    }

    #[test]
    fn the_conflict_view_uses_the_note_as_it_is_now() {
        let base = "a\nb\nc\nd\n";
        let theirs = "A2\nb\nc\nd\n";
        // Edited again here after the conflict: the new line merges, the clash stays.
        let now = "A1\nb\nc\nd\nmore\n";
        let mut v = ConflictView::new(conflict(base, "A1\nb\nc\nd\n", theirs), now);
        assert_eq!(
            v.pick(0, Pick::Remote).as_deref(),
            Some("A2\nb\nc\nd\nmore\n")
        );
    }
}
