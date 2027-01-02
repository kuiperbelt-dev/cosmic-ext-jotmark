//! One sync run over a vault folder: compare each file's local copy, remote copy and base, then
//! upload, download, merge, or keep both sides as a conflict.
//!
//! Every step that writes in more than one place is safe to stop at any point. Single writes are
//! ordered so a re-run finds the two sides equal and only records the base. A merge or conflict is
//! journaled in the store before its first write, and the next run finishes or drops it.
//!
//! A file missing from one side only counts as deleted when the run can trust that side:
//! - the folder is the one the database was made with ([`MARKER`]), and is there;
//! - the server folder is the one the database was made with ([`REMOTE_MARKER`]);
//! - neither went back to an older state since the last run;
//! - the folder it sits in, here and on the server, was read in full;
//! - the run does not delete more than [`Guard`] allows without the user's yes.
//!
//! Deletions on the server move the file into [`SERVER_TRASH`] where the server allows it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use sha2::{Digest, Sha256};

use crate::merge::merge3;
use crate::provider::{
    self, Cond, Entry, Listing, Provider, is_listed, is_synced, is_under, same_etag,
};
use crate::store::{Base, Conflict, ConflictKind, Journal, MergeRecord, Store};

mod actions;
mod markers;
mod order;
mod safety;

pub use markers::REMOTE_MARKER;
pub use safety::{Deletions, Guard, SERVER_TRASH};
use safety::{Moved, RunState, per_file, rename_pairs};

/// Notes larger than this are not merged; both versions are kept instead.
pub const MERGE_LIMIT: usize = 1_000_000;

#[derive(Debug)]
pub enum Error {
    Remote(provider::Error),
    Store(rusqlite::Error),
    Io(io::Error),
    /// The run was stopped by `stop_after` (tests).
    Stopped,
    /// The vault folder is not there.
    VaultMissing,
    /// The vault folder holds no notes and is not the folder the database was made with: a drive
    /// that is not mounted, or a new folder. [`Engine::reset_pairing`] syncs it from the server.
    VaultEmpty,
    /// The run would delete more files than [`Guard`] allows. Nothing was changed;
    /// [`Engine::allow_deletions`] or [`Engine::keep_files`] answers it.
    Deletions(Deletions),
    /// The server folder is not the one last synced, or holds an older state of it (restored from
    /// a backup). Nothing was changed; [`Engine::merge_only`] answers it.
    ServerChanged,
    /// The local folder holds an older state than the last run left (restored from a backup).
    /// Nothing was changed; [`Engine::merge_only`] answers it.
    VaultRestored,
    /// Another run holds the database.
    Busy,
    /// The note changed since the choice was made.
    Edited,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Remote(e) => e.fmt(f),
            Error::Store(e) => write!(f, "sync database: {e}"),
            Error::Io(e) => write!(f, "local file: {e}"),
            Error::Stopped => f.write_str("stopped"),
            Error::VaultMissing => f.write_str("the notes folder is missing"),
            Error::VaultEmpty => f.write_str("the notes folder is empty"),
            Error::Deletions(d) => write!(
                f,
                "{} deletions on the server and {} here wait for a yes",
                d.remote.len(),
                d.local.len()
            ),
            Error::ServerChanged => f.write_str("the server folder went back or was replaced"),
            Error::VaultRestored => f.write_str("the notes folder was restored from a backup"),
            Error::Busy => f.write_str("another sync is running"),
            Error::Edited => f.write_str("the note changed meanwhile"),
        }
    }
}

impl From<provider::Error> for Error {
    fn from(e: provider::Error) -> Error {
        Error::Remote(e)
    }
}
impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Error {
        Error::Store(e)
    }
}
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Error {
        Error::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// The hidden file in the vault that names it, so the database knows the folder it was made with.
pub const MARKER: &str = ".notes-sync";

/// A full listing is made at least this often (seconds), even when the folder token says nothing
/// changed: some servers do not update a folder's revision for changes deep below it.
pub const FULL_LISTING_EVERY: i64 = 600;

/// What a run did, by path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub uploaded: Vec<String>,
    pub downloaded: Vec<String>,
    pub deleted_remote: Vec<String>,
    /// Deleted on the other side and moved to the local `.trash`.
    pub trashed: Vec<String>,
    /// Moved on one side, so moved on the other.
    pub renamed: Vec<(String, String)>,
    /// Merged without a clash; the history holds both inputs.
    pub merged: Vec<String>,
    /// Kept both sides; the store lists them as conflicts.
    pub conflicts: Vec<String>,
    /// Not synced this run, with the reason: refused by the server, unreadable here, or in a
    /// folder that could not be listed. The rest of the run went on.
    pub failed: Vec<(String, String)>,
}

impl Report {
    pub fn is_empty(&self) -> bool {
        *self == Report::default()
    }
}

/// A local file as a scan found it.
#[derive(Clone, Debug)]
struct Local {
    hash: String,
    size: u64,
    stamp: i64,
}

/// The vault as a scan found it.
struct Scan {
    files: BTreeMap<String, Local>,
    /// Folders that could not be listed and files that could not be read: nothing below them
    /// counts as missing.
    blind: Vec<String>,
}

/// The folders a file is in, as paths below the vault.
fn folders_above(p: &str) -> impl Iterator<Item = &str> {
    p.match_indices('/').map(|(i, _)| &p[..i])
}

pub fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The file's change time in ns: it moves on every write, and copy tools cannot set it back.
fn stamp_of(m: &fs::Metadata) -> i64 {
    use std::os::unix::fs::MetadataExt;
    m.ctime().saturating_mul(1_000_000_000) + m.ctime_nsec()
}

/// Text that merges: a note, valid UTF-8, not too large.
fn as_text(path: &str, bytes: &[u8]) -> Option<String> {
    (path.ends_with(".md") && bytes.len() <= MERGE_LIMIT)
        .then(|| String::from_utf8(bytes.to_vec()).ok())
        .flatten()
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// A hook given the path of a local file just read.
pub type AfterRead = Box<dyn FnMut(&Path) + Send>;

/// The database's name for [`Provider::state`].
const REMOTE_STATE: &str = "remote_state";
/// Followed by a path: [`Provider::file_state`] of a file synced since the state was saved.
const REMOTE_FILE: &str = "remote_file:";
/// Followed by a path: when the remote version in the journal was written.
const REMOTE_DATE: &str = "remote_date:";

/// The file's modification time, taken as now when it lies ahead.
fn date_of(m: &fs::Metadata) -> Option<SystemTime> {
    m.modified().ok().map(|t| t.min(SystemTime::now()))
}

fn restore<P: Provider>(store: &Store, remote: &mut P) {
    if let Ok(Some(state)) = store.meta(REMOTE_STATE) {
        remote.restore(&state);
    }
    for (path, state) in store.meta_under(REMOTE_FILE).unwrap_or_default() {
        remote.restore_file(&path, &state);
    }
}

pub struct Engine<P: Provider> {
    root: PathBuf,
    pub store: Store,
    pub remote: P,
    /// Stops the run with [`Error::Stopped`] before the write after this many (tests).
    pub stop_after: Option<usize>,
    steps: usize,
    pub guard: Guard,
    /// Deletions the user said yes to, for the next run.
    allowed: Option<Deletions>,
    /// Runs after a local file is read for upload (tests: a save landing then).
    pub after_read: Option<AfterRead>,
    run: RunState,
}

impl<P: Provider> Engine<P> {
    pub fn new(root: &Path, store: Store, mut remote: P) -> Engine<P> {
        restore(&store, &mut remote);
        Engine {
            root: root.to_path_buf(),
            store,
            remote,
            stop_after: None,
            steps: 0,
            guard: Guard::default(),
            allowed: None,
            after_read: None,
            run: RunState::default(),
        }
    }

    /// Goes on with another connection to the same account, such as one signed in anew.
    pub fn set_remote(&mut self, mut remote: P) {
        restore(&self.store, &mut remote);
        self.remote = remote;
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn abs(&self, rel: &str) -> PathBuf {
        rel.split('/')
            .fold(self.root.clone(), |p, part| p.join(part))
    }

    fn step(&mut self) -> Result<()> {
        if self.stop_after.is_some_and(|n| self.steps >= n) {
            return Err(Error::Stopped);
        }
        self.steps += 1;
        Ok(())
    }

    fn scan(&self, bases: &BTreeMap<String, Base>) -> Result<Scan> {
        let mut out = BTreeMap::new();
        let mut blind = Vec::new();
        let mut stack = vec![(self.root.clone(), String::new())];
        while let Some((dir, rel)) = stack.pop() {
            let entries = match fs::read_dir(&dir) {
                Ok(e) => e,
                Err(e) if rel.is_empty() => {
                    return Err(if self.root.is_dir() {
                        e.into()
                    } else {
                        Error::VaultMissing
                    });
                }
                Err(_) => {
                    blind.push(rel);
                    continue;
                }
            };
            for e in entries {
                let Ok(e) = e else {
                    // The folder stopped answering partway: what it holds is unknown.
                    blind.push(rel.clone());
                    break;
                };
                let name = e.file_name().to_string_lossy().into_owned();
                let path = if rel.is_empty() {
                    name.clone()
                } else {
                    format!("{rel}/{name}")
                };
                if !is_synced(&path) {
                    continue;
                }
                let Ok(ft) = e.file_type() else {
                    blind.push(path);
                    continue;
                };
                if ft.is_dir() {
                    stack.push((e.path(), path));
                } else if ft.is_file() {
                    let Ok(m) = e.metadata() else {
                        blind.push(path);
                        continue;
                    };
                    let (size, stamp) = (m.len(), stamp_of(&m));
                    let hash = match bases.get(&path) {
                        Some(b) if b.size == size && b.stamp == stamp => b.hash.clone(),
                        _ => match fs::read(e.path()) {
                            Ok(bytes) => hash(&bytes),
                            Err(_) => {
                                blind.push(path);
                                continue;
                            }
                        },
                    };
                    out.insert(path, Local { hash, size, stamp });
                }
            }
        }
        Ok(Scan { files: out, blind })
    }

    fn read_local(&self, rel: &str) -> Option<Vec<u8>> {
        fs::read(self.abs(rel)).ok()
    }

    fn local_hash(&self, rel: &str) -> Option<String> {
        self.read_local(rel).map(|b| hash(&b))
    }

    /// Writes a local file through a hidden temporary file, and returns its size and stamp. With
    /// `date`, the file reads as last written then.
    fn write_local(
        &mut self,
        rel: &str,
        data: &[u8],
        date: Option<SystemTime>,
    ) -> Result<(u64, i64)> {
        self.step()?;
        let _lock = notes_core::write_lock();
        self.write_unlocked(rel, data, date)
    }

    /// Writes a local file only if it still has the hash `expect` (`None`: no file). The app's
    /// saves wait meanwhile, so none lands between the check and the write.
    fn write_local_if(
        &mut self,
        rel: &str,
        data: &[u8],
        expect: Option<&str>,
        date: Option<SystemTime>,
    ) -> Result<Option<(u64, i64)>> {
        self.step()?;
        let _lock = notes_core::write_lock();
        if self.local_hash(rel).as_deref() != expect {
            return Ok(None);
        }
        self.write_unlocked(rel, data, date).map(Some)
    }

    fn write_unlocked(
        &self,
        rel: &str,
        data: &[u8],
        date: Option<SystemTime>,
    ) -> Result<(u64, i64)> {
        let path = self.abs(rel);
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let tmp = path.with_file_name(format!(".{name}.sync"));
        fs::write(&tmp, data)?;
        // Set before the rename, so that the file never shows another date. A date that cannot
        // be set is no reason to fail: the file then reads as written now.
        if let Some(t) = date
            && let Ok(f) = fs::File::options().write(true).open(&tmp)
        {
            let _ = f.set_modified(t.min(SystemTime::now()));
        }
        fs::File::open(&tmp)?.sync_all()?;
        fs::rename(&tmp, &path).inspect_err(|_| {
            let _ = fs::remove_file(&tmp);
        })?;
        let m = fs::metadata(&path)?;
        Ok((m.len(), stamp_of(&m)))
    }

    fn base_of(&self, path: &str, data: &[u8], etag: String, size: u64, stamp: i64) -> Base {
        Base {
            etag,
            hash: hash(data),
            text: as_text(path, data),
            size,
            stamp,
        }
    }

    /// Keeps what the service knows of `path`. Called before a base is written: a run that never
    /// ends must not leave a base whose file the service cannot be asked about.
    fn note_file(&self, path: &str) -> Result<()> {
        if let Some(state) = self.remote.file_state(path) {
            self.store
                .set_meta(&format!("{REMOTE_FILE}{path}"), Some(&state))?;
        }
        Ok(())
    }

    fn set_base(&mut self, path: &str, b: &Base) -> Result<()> {
        self.step()?;
        self.note_file(path)?;
        self.store.set_base(path, b)?;
        Ok(())
    }

    fn remove_base(&mut self, path: &str) -> Result<()> {
        self.step()?;
        self.store.remove_base(path)?;
        Ok(())
    }

    fn save_listing(&mut self, l: &Listing) -> Result<()> {
        self.store.set_listing(&l.files)?;
        let token = l.token.as_deref().filter(|_| l.unlisted.is_empty());
        self.store.set_meta("token", token)?;
        Ok(())
    }

    fn cached_listing(&self) -> Result<Listing> {
        Ok(Listing {
            files: self.store.listing()?,
            token: self.store.meta("token")?,
            unlisted: Vec::new(),
        })
    }

    fn list(&mut self, use_token: bool) -> Result<Listing> {
        let full_at: i64 = self
            .store
            .meta("full_at")?
            .and_then(|t| t.parse().ok())
            .unwrap_or(0);
        let token = if use_token && now() - full_at < FULL_LISTING_EVERY {
            self.store.meta("token")?
        } else {
            None
        };
        let listing = match self.remote.list(token.as_deref())? {
            Some(mut l) => {
                self.run.fresh_listing = true;
                l.files.retain(|p, _| is_listed(p));
                // Kept apart, so that no rule about notes ever counts or moves it.
                let order = l.files.remove(notes_core::order::FILE);
                if !l.unlisted.iter().any(String::is_empty) {
                    self.run.order_there = Some(order.map(|e| e.etag));
                }
                if l.unlisted.is_empty() {
                    self.store.set_meta("full_at", Some(&now().to_string()))?;
                }
                l
            }
            None => self.cached_listing()?,
        };
        Ok(listing)
    }

    /// Local changes not yet on the other side: new, edited and deleted files. Reads no network.
    pub fn pending(&self) -> Result<Vec<String>> {
        let bases = self.store.bases()?;
        let scan = self.scan(&bases)?;
        let local = scan.files;
        let mut out: BTreeSet<String> = BTreeSet::new();
        for (p, l) in &local {
            if bases.get(p).is_none_or(|b| b.hash != l.hash) {
                out.insert(p.clone());
            }
        }
        out.extend(
            bases
                .keys()
                .filter(|p| !local.contains_key(*p) && !scan.blind.iter().any(|b| is_under(p, b)))
                .cloned(),
        );
        Ok(out.into_iter().collect())
    }

    /// One full sync: checks the folder and the server can be trusted, finishes any journaled step,
    /// then runs passes until nothing is left to do.
    pub fn sync(&mut self) -> Result<Report> {
        let Some(_run) = self.store.run_lock()? else {
            return Err(Error::Busy);
        };
        let r = self.sync_locked();
        self.allowed = None;
        // A test stop stands for a crash, which saves nothing more.
        if !matches!(r, Err(Error::Stopped))
            && let Some(state) = self.remote.state()
        {
            self.store.set_meta(REMOTE_STATE, Some(&state))?;
            self.store.clear_meta_under(REMOTE_FILE)?;
        }
        r
    }

    fn sync_locked(&mut self) -> Result<Report> {
        self.steps = 0;
        self.run = RunState::default();
        self.check_pairing()?;
        self.check_conditions()?;
        self.check_server()?;
        let mut report = Report::default();
        let r = self.passes(&mut report).and_then(|()| self.sync_order());
        // Whatever stopped the run, the folder changed if it wrote anything: a backup taken now
        // must read as older than the database. A test stop stands for a crash and writes nothing.
        if self.steps > 0 && !matches!(r, Err(Error::Stopped)) {
            self.bump_local()?;
        }
        r?;
        self.drop_emptied();
        self.finish_server()?;
        self.note_deletions(&report, self.allowed.is_some())?;
        self.store.set_meta("prefer", None)?;
        self.prune_server_trash()?;
        self.store.prune_history(now())?;
        Ok(report)
    }

    /// Removes the folders that moves from the server left empty here; one that holds anything
    /// stays. Folders on the server are left alone: a `DELETE` there takes along whatever another
    /// device has just put inside.
    fn drop_emptied(&self) {
        // Deepest first, so a folder is looked at after the ones inside it.
        for dir in self.run.emptied.iter().rev() {
            let _ = fs::remove_dir(self.abs(dir));
        }
    }

    fn passes(&mut self, report: &mut Report) -> Result<()> {
        let mut listing = self.list(true)?;
        for _ in 0..4 {
            self.recover(report)?;
            let mut relist = false;
            let worked = self.pass(&mut listing, report, &mut relist)?;
            self.save_listing(&listing)?;
            if relist {
                listing = self.list(false)?;
            } else if !worked {
                break;
            }
        }
        Ok(())
    }

    /// Finishes or drops the steps a stopped run left in the journal.
    fn recover(&mut self, report: &mut Report) -> Result<()> {
        for j in self.store.journal()? {
            let local = self.read_local(&j.path);
            let local_hash = local.as_deref().map(hash);
            let remote_base = |me: &Self, size, mtime| {
                me.base_of(&j.path, &j.remote, j.remote_etag.clone(), size, mtime)
            };
            match &j.copy {
                Some(copy) => {
                    // A conflict: keep the remote version in the copy, then record the remote as base so
                    // the local text goes up next.
                    let date_key = format!("{REMOTE_DATE}{}", j.path);
                    let date = self.store.meta(&date_key)?;
                    let date = date.as_deref().and_then(provider::parse_time);
                    let copy = match self.local_hash(copy) {
                        None => {
                            self.write_local(copy, &j.remote, date)?;
                            copy.clone()
                        }
                        Some(h) if h == hash(&j.remote) => copy.clone(),
                        Some(_) => {
                            let c = self.conflict_name(&j.path, &BTreeMap::new())?;
                            self.write_local(&c, &j.remote, date)?;
                            c
                        }
                    };
                    let old = self.store.base(&j.path)?;
                    let b = remote_base(self, 0, 0);
                    let local_text = local
                        .as_deref()
                        .map(|l| String::from_utf8_lossy(l).into_owned())
                        .unwrap_or_default();
                    self.step()?;
                    let path = j.path.clone();
                    self.store.atomically(|s| {
                        s.set_base(&path, &b)?;
                        s.add_conflict(&Conflict {
                            path: path.clone(),
                            kind: ConflictKind::Edited,
                            copy: Some(copy.clone()),
                            base: old.and_then(|o| o.text).unwrap_or_default(),
                            local: local_text,
                            remote: String::from_utf8_lossy(&j.remote).into_owned(),
                            time: now(),
                        })?;
                        s.end(&path)
                    })?;
                    self.store.set_meta(&date_key, None)?;
                    report.conflicts.push(j.path.clone());
                }
                None if local_hash.as_deref() == Some(j.result_hash.as_str()) => {
                    // The merged text reached the local file: it already holds the remote changes, so the
                    // remote version is its base from here on.
                    let b = remote_base(self, 0, 0);
                    self.step()?;
                    let path = j.path.clone();
                    self.store.atomically(|s| {
                        s.set_base(&path, &b)?;
                        s.end(&path)
                    })?;
                }
                None => {
                    // The local file never got the merge, or was edited after; merging again is safe.
                    self.step()?;
                    self.store.end(&j.path)?;
                }
            }
        }
        Ok(())
    }

    fn conflict_name(&self, path: &str, listing: &BTreeMap<String, Entry>) -> Result<String> {
        let bases = self.store.bases()?;
        Ok(notes_core::conflict_rel(path, &today(), |r| {
            self.abs(r).exists() || listing.contains_key(r) || bases.contains_key(r)
        }))
    }

    /// One pass over every path. Returns whether it changed anything.
    fn pass(
        &mut self,
        listing: &mut Listing,
        report: &mut Report,
        relist: &mut bool,
    ) -> Result<bool> {
        let bases = self.store.bases()?;
        let scan = self.scan(&bases)?;
        let local = &scan.files;
        self.align_names(&bases, local, listing, report);
        // Paths whose state on one side is unknown this run: nothing is done to them.
        let unknown: Vec<String> = scan
            .blind
            .iter()
            .chain(&listing.unlisted)
            .cloned()
            .collect();
        // Files that failed earlier in the run wait for the next run.
        let failed: Vec<String> = report.failed.iter().map(|(p, _)| p.clone()).collect();
        let skip = |p: &str| unknown.iter().chain(&failed).any(|u| is_under(p, u));
        for u in &unknown {
            if !report.failed.iter().any(|(p, _)| p == u) {
                report.failed.push((u.clone(), "could not be read".into()));
            }
        }
        let renames = rename_pairs(&bases, local, listing, &skip);
        let moved = self.moved_there(&bases, local, listing, &skip)?;
        let both: Vec<_> = renames
            .iter()
            .cloned()
            .chain(moved.iter().map(|m| (m.base.clone(), m.there.clone())))
            .collect();
        self.check_deletions(&bases, local, listing, &both, &skip)?;
        let mut done: BTreeSet<String> = BTreeSet::new();
        let mut worked = false;

        // A local rename: a base whose file is gone here and unchanged there, and a new local file
        // with the same content.
        for (p, q) in renames {
            let (b, l) = (&bases[&p], local[&q].clone());
            // The listing's form of the revision, which the server checks conditions against.
            let listed = listing
                .files
                .get(&p)
                .map_or(b.etag.clone(), |e| e.etag.clone());
            self.step()?;
            self.before_remote_write()?;
            match self.remote.rename(&p, &q, &listed) {
                Ok(_) => {
                    // The revision is read with the content, so another device's write right after
                    // the move is never recorded as ours.
                    let etag = match self.remote.get(&q) {
                        Ok((data, etag)) if hash(&data) == b.hash => etag,
                        _ => "\"unknown\"".to_string(),
                    };
                    let nb = Base {
                        etag: etag.clone(),
                        size: l.size,
                        stamp: l.stamp,
                        ..b.clone()
                    };
                    self.step()?;
                    self.note_file(&p)?;
                    self.note_file(&q)?;
                    let (from, to) = (p.clone(), q.clone());
                    self.store.atomically(|s| {
                        s.remove_base(&from)?;
                        s.set_base(&to, &nb)?;
                        s.rename_conflict(&from, &to)
                    })?;
                    let size = listing.files.remove(&p).map_or(l.size, |e| e.size);
                    listing.files.insert(q.clone(), Entry { etag, size });
                    report.renamed.push((p.clone(), q.clone()));
                    worked = true;
                }
                Err(provider::Error::Changed | provider::Error::NotFound) => {
                    self.changed_there(&p, report, relist)
                }
                Err(e) => {
                    per_file(report, &p, Err(e.into()))?;
                }
            }
            done.insert(p);
            done.insert(q);
        }

        for m in moved {
            let did = self.move_here(&m, &bases[&m.base], &local[&m.here], listing, report);
            worked |= per_file(report, &m.here, did)?;
            done.extend([m.base, m.here, m.there]);
        }

        let paths: BTreeSet<String> = bases
            .keys()
            .chain(local.keys())
            .chain(listing.files.keys())
            .filter(|p| !done.contains(*p) && !skip(p))
            .cloned()
            .collect();
        for p in paths {
            let (b, l, r) = (bases.get(&p), local.get(&p), listing.files.get(&p).cloned());
            let did = self.one(&p, b, l, r, listing, report, relist);
            worked |= per_file(report, &p, did)?;
        }
        Ok(worked)
    }

    /// Moves the local file as the server's was moved.
    /// An edit made here since the last sync moves with the file and goes up: the server's copy is
    /// the one both started from. A file at the new name is never written over.
    fn move_here(
        &mut self,
        m: &Moved,
        base: &Base,
        local: &Local,
        listing: &Listing,
        report: &mut Report,
    ) -> Result<bool> {
        let (old, new) = (self.abs(&m.here), self.abs(&m.there));
        self.step()?;
        let lock = notes_core::write_lock();
        // Saved again since the scan: the next run sees it.
        if self.local_hash(&m.here).as_deref() != Some(local.hash.as_str()) {
            return Ok(false);
        }
        if let Some(dir) = new.parent() {
            fs::create_dir_all(dir)?;
        }
        notes_core::vault::rename_new(&old, &new)?;
        drop(lock);
        self.run
            .emptied
            .extend(folders_above(&m.here).map(str::to_string));
        let mut b = self.store.base(&m.base)?.unwrap_or_else(|| base.clone());
        if let Some(e) = listing.files.get(&m.there) {
            b.etag = e.etag.clone();
        }
        // An edited file must not look unchanged to the next scan.
        (b.size, b.stamp) = if local.hash == b.hash {
            (local.size, local.stamp)
        } else {
            (local.size, 0)
        };
        self.step()?;
        self.note_file(&m.base)?;
        self.note_file(&m.there)?;
        self.store.atomically(|s| {
            s.remove_base(&m.base)?;
            s.set_base(&m.there, &b)?;
            s.rename_conflict(&m.base, &m.there)
        })?;
        report.renamed.push((m.here.clone(), m.there.clone()));
        Ok(true)
    }

    /// Syncs one path.
    #[allow(clippy::too_many_arguments)]
    fn one(
        &mut self,
        p: &str,
        b: Option<&Base>,
        l: Option<&Local>,
        r: Option<Entry>,
        listing: &mut Listing,
        report: &mut Report,
        relist: &mut bool,
    ) -> Result<bool> {
        let p = p.to_string();
        let l_changed = match (b, l) {
            (Some(b), Some(l)) => b.hash != l.hash,
            (None, None) => false,
            _ => true,
        };
        let r_changed = match (b, &r) {
            (Some(b), Some(r)) => {
                !same_etag(&b.etag, &r.etag) || self.saved_under_one_revision(&p, b, r)?
            }
            (None, None) => false,
            _ => true,
        };
        let did = match (b, l, &r, l_changed, r_changed) {
            (_, _, _, false, false) => {
                if let (Some(b), Some(l)) = (b, l)
                    && (b.size, b.stamp) != (l.size, l.stamp)
                {
                    self.store.touch_base(&p, l.size, l.stamp)?;
                }
                // The same revision written another way: keep the listing's form, which the
                // server checks conditions against.
                if let (Some(b), Some(r)) = (b, &r)
                    && b.etag != r.etag
                {
                    let mut nb = self.store.base(&p)?.unwrap_or_else(|| b.clone());
                    nb.etag = r.etag.clone();
                    self.store.set_base(&p, &nb)?;
                }
                false
            }
            // Changed here only.
            (Some(_), Some(_), Some(r), true, false) => {
                self.upload(&p, Cond::Match(r.etag.clone()), listing, report, relist)?
            }
            (Some(_), None, Some(r), true, false) => {
                self.step()?;
                self.before_remote_write()?;
                match self.remove_remote(&p, &r.etag) {
                    Ok(()) => {
                        self.remove_base(&p)?;
                        listing.files.remove(&p);
                        report.deleted_remote.push(p.clone());
                        true
                    }
                    Err(provider::Error::Changed) => {
                        self.changed_there(&p, report, relist);
                        false
                    }
                    Err(e) => return Err(e.into()),
                }
            }
            // Changed there only.
            (Some(b), Some(_), Some(_), false, true) => {
                self.download(&p, Some(&b.hash), listing, report, relist)?
            }
            (Some(b), Some(_), None, false, true) => {
                self.step()?;
                let lock = notes_core::write_lock();
                if self.local_hash(&p).as_deref() != Some(b.hash.as_str()) {
                    false
                } else {
                    notes_core::trash::trash_file(&self.root, &p)?;
                    drop(lock);
                    self.remove_base(&p)?;
                    report.trashed.push(p.clone());
                    true
                }
            }
            // Gone on both sides.
            (Some(_), None, None, _, _) => {
                self.remove_base(&p)?;
                true
            }
            // Edited here, deleted there: upload it again and flag it.
            (Some(b), Some(_), None, true, true) => {
                let local_text = self
                    .read_local(&p)
                    .map(|d| String::from_utf8_lossy(&d).into_owned())
                    .unwrap_or_default();
                self.step()?;
                let base_text = b.text.clone().unwrap_or_default();
                let path = p.clone();
                self.store.atomically(|s| {
                    s.remove_base(&path)?;
                    s.add_conflict(&Conflict {
                        path: path.clone(),
                        kind: ConflictKind::DeletedRemotely,
                        copy: None,
                        base: base_text,
                        local: local_text,
                        remote: String::new(),
                        time: now(),
                    })
                })?;
                report.conflicts.push(p.clone());
                self.upload(&p, Cond::Absent, listing, report, relist)?;
                true
            }
            // Deleted here, edited there: bring it back and flag it.
            (Some(b), None, Some(_), true, true) => {
                let base_text = b.text.clone().unwrap_or_default();
                if self.download(&p, None, listing, report, relist)? {
                    let remote_text = self
                        .read_local(&p)
                        .map(|d| String::from_utf8_lossy(&d).into_owned())
                        .unwrap_or_default();
                    self.store.add_conflict(&Conflict {
                        path: p.clone(),
                        kind: ConflictKind::DeletedLocally,
                        copy: None,
                        base: base_text,
                        local: String::new(),
                        remote: remote_text,
                        time: now(),
                    })?;
                    report.conflicts.push(p.clone());
                }
                true
            }
            // New here.
            (None, Some(_), None, _, _) => {
                self.upload(&p, Cond::Absent, listing, report, relist)?
            }
            // New there.
            (None, None, Some(_), _, _) => self.download(&p, None, listing, report, relist)?,
            // Changed on both sides, or new on both.
            (b, Some(l), Some(r), true, true) => {
                let (b, l) = (b.cloned(), l.clone());
                self.both_changed(&p, b, &l, r.clone(), listing, report, relist)?
            }
            _ => false,
        };
        Ok(did)
    }

    /// A server that keeps one revision per second gives another program's save the revision
    /// of the write just before it. A size that differs gives it away; the content says whether
    /// it is so.
    fn saved_under_one_revision(&mut self, p: &str, b: &Base, r: &Entry) -> Result<bool> {
        if r.size == 0 || r.size == b.size {
            return Ok(false);
        }
        match self.remote.get(p) {
            Ok((data, _)) => Ok(hash(&data) != b.hash),
            Err(provider::Error::NotFound) => Ok(false),
            Err(e) => Err(e.into()),
        }
    }

    fn upload(
        &mut self,
        p: &str,
        cond: Cond,
        listing: &mut Listing,
        report: &mut Report,
        relist: &mut bool,
    ) -> Result<bool> {
        let path = self.abs(p);
        // The stamp is taken before the read: a save after it leaves a newer stamp on the file, so
        // the next scan reads it again rather than taking the old hash for it.
        let Ok(m) = fs::metadata(&path) else {
            return Ok(false);
        };
        let Ok(data) = fs::read(&path) else {
            return Ok(false);
        };
        if let Some(f) = self.after_read.as_mut() {
            f(&path);
        }
        self.step()?;
        self.before_remote_write()?;
        match self.remote.put_dated(p, &data, &cond, date_of(&m)) {
            Ok(etag) => {
                let b = self.base_of(p, &data, etag.clone(), m.len(), stamp_of(&m));
                self.set_base(p, &b)?;
                listing.files.insert(
                    p.to_string(),
                    Entry {
                        etag,
                        size: data.len() as u64,
                    },
                );
                report.uploaded.push(p.to_string());
                Ok(true)
            }
            Err(provider::Error::Changed) => {
                self.changed_there(p, report, relist);
                Ok(false)
            }
            Err(e) => Err(e.into()),
        }
    }

    /// The revision a read returned, in the form the listing gave it, or `None` when the two name
    /// different revisions: the file changed since the listing, or the server's revisions do not
    /// hold still.
    fn listed_revision(&self, p: &str, read: String, listing: &Listing) -> Option<String> {
        match listing.files.get(p) {
            Some(e) if same_etag(&e.etag, &read) => Some(e.etag.clone()),
            Some(_) => None,
            None => Some(read),
        }
    }

    /// Fetches the remote file into place if the local file still has `expect` (`None`: no file).
    fn download(
        &mut self,
        p: &str,
        expect: Option<&str>,
        listing: &mut Listing,
        report: &mut Report,
        relist: &mut bool,
    ) -> Result<bool> {
        let (data, etag, date) = match self.remote.get_dated(p) {
            Ok(v) => v,
            Err(provider::Error::NotFound) => {
                listing.files.remove(p);
                return Ok(false);
            }
            Err(e) => return Err(e.into()),
        };
        let Some(etag) = self.listed_revision(p, etag, listing) else {
            self.changed_there(p, report, relist);
            return Ok(false);
        };
        let Some((size, mtime)) = self.write_local_if(p, &data, expect, date)? else {
            return Ok(false);
        };
        let b = self.base_of(p, &data, etag.clone(), size, mtime);
        self.set_base(p, &b)?;
        listing.files.insert(
            p.to_string(),
            Entry {
                etag,
                size: data.len() as u64,
            },
        );
        report.downloaded.push(p.to_string());
        Ok(true)
    }

    #[allow(clippy::too_many_arguments)]
    fn both_changed(
        &mut self,
        p: &str,
        base: Option<Base>,
        local: &Local,
        _r: Entry,
        listing: &mut Listing,
        report: &mut Report,
        relist: &mut bool,
    ) -> Result<bool> {
        let (remote, etag, date) = match self.remote.get_dated(p) {
            Ok(v) => v,
            Err(provider::Error::NotFound) => {
                *relist = true;
                return Ok(false);
            }
            Err(e) => return Err(e.into()),
        };
        let Some(etag) = self.listed_revision(p, etag, listing) else {
            self.changed_there(p, report, relist);
            return Ok(false);
        };
        // Stamp before the read, as in `upload`.
        let Ok(m) = fs::metadata(self.abs(p)) else {
            return Ok(false);
        };
        let Some(ldata) = self.read_local(p) else {
            return Ok(false);
        };
        if hash(&ldata) != local.hash {
            return Ok(false);
        }
        if ldata == remote {
            let b = self.base_of(p, &remote, etag.clone(), m.len(), stamp_of(&m));
            self.set_base(p, &b)?;
            listing.files.insert(
                p.to_string(),
                Entry {
                    etag,
                    size: remote.len() as u64,
                },
            );
            return Ok(true);
        }
        let base_text = match &base {
            Some(b) => b.text.clone(),
            None => Some(String::new()),
        };
        let texts = (base_text, as_text(p, &ldata), as_text(p, &remote));
        if let (Some(b), Some(l), Some(r)) = &texts {
            let m = merge3(b, l, r);
            if let Some(result) = m.text() {
                return self.apply_merge(p, b, l, r, &etag, result, listing, report, relist);
            }
        }
        if base.is_none() && self.store.meta("prefer")?.as_deref() == Some("server") {
            let server = (remote.as_slice(), etag, date);
            return self.keep_server_text(p, &ldata, local, server, listing, report);
        }
        // Keep both: the remote version goes to a conflict copy, the local one stays and goes up.
        let copy = self.conflict_name(p, &listing.files)?;
        self.step()?;
        self.store.set_meta(
            &format!("{REMOTE_DATE}{p}"),
            date.map(provider::rfc3339).as_deref(),
        )?;
        self.store.begin(&Journal {
            path: p.to_string(),
            local_hash: local.hash.clone(),
            remote: remote.clone(),
            remote_etag: etag.clone(),
            result_hash: local.hash.clone(),
            copy: Some(copy),
        })?;
        listing.files.insert(
            p.to_string(),
            Entry {
                etag,
                size: remote.len() as u64,
            },
        );
        self.recover(report)?;
        Ok(true)
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_merge(
        &mut self,
        p: &str,
        base: &str,
        local: &str,
        remote: &str,
        etag: &str,
        result: String,
        listing: &mut Listing,
        report: &mut Report,
        relist: &mut bool,
    ) -> Result<bool> {
        self.step()?;
        self.store.begin(&Journal {
            path: p.to_string(),
            local_hash: hash(local.as_bytes()),
            remote: remote.as_bytes().to_vec(),
            remote_etag: etag.to_string(),
            result_hash: hash(result.as_bytes()),
            copy: None,
        })?;
        let written = Some(SystemTime::now());
        let Some((size, mtime)) =
            self.write_local_if(p, result.as_bytes(), Some(&hash(local.as_bytes())), None)?
        else {
            // Edited meanwhile: drop the step, the next pass merges again.
            self.store.end(p)?;
            return Ok(false);
        };
        self.step()?;
        self.before_remote_write()?;
        let new_etag = match self.remote.put_dated(
            p,
            result.as_bytes(),
            &Cond::Match(etag.to_string()),
            written,
        ) {
            Ok(e) => e,
            Err(provider::Error::Changed) => {
                // The journal makes the next pass treat the remote version as the base.
                self.changed_there(p, report, relist);
                return Ok(true);
            }
            Err(e) => return Err(e.into()),
        };
        let b = self.base_of(p, result.as_bytes(), new_etag.clone(), size, mtime);
        let rec = MergeRecord {
            id: 0,
            path: p.to_string(),
            time: now(),
            base: base.to_string(),
            local: local.to_string(),
            remote: remote.to_string(),
            result: result.clone(),
        };
        self.step()?;
        self.note_file(p)?;
        self.store.atomically(|s| {
            s.set_base(p, &b)?;
            s.add_merge(&rec)?;
            s.end(p)
        })?;
        listing.files.insert(
            p.to_string(),
            Entry {
                etag: new_etag,
                size: result.len() as u64,
            },
        );
        report.merged.push(p.to_string());
        Ok(true)
    }
}
