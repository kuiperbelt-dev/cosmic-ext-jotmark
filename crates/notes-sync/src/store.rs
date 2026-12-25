//! The per-account database: `~/.local/share/<app>/sync/<account>.db`.
//!
//! For each synced file it keeps the remote revision (ETag), a hash, and the full text of the base,
//! compressed; binary files keep only the hash. It also holds the crash journal of steps in flight,
//! the open conflicts, and both inputs of every merge for 30 days.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use crate::provider::Entry;

use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use rusqlite::{Connection, OptionalExtension, params};

/// How long both inputs of a merge are kept.
pub const HISTORY_DAYS: i64 = 30;

/// The last version both sides agreed on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Base {
    /// The remote revision of that version.
    pub etag: String,
    /// SHA-256 of the bytes, hex.
    pub hash: String,
    /// The text, for notes; `None` for binary files.
    pub text: Option<String>,
    /// Size and change time (ctime, ns) of the local file when it was last seen holding this
    /// version, so an unchanged file need not be read again. The change time moves on every write
    /// and cannot be set back by copy tools, unlike the modification time.
    pub size: u64,
    pub stamp: i64,
}

/// A step that writes in more than one place, recorded before the first write so a run that stops
/// halfway can finish it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Journal {
    pub path: String,
    /// Hash of the local file before the step.
    pub local_hash: String,
    /// The remote version the step works from.
    pub remote: Vec<u8>,
    pub remote_etag: String,
    /// What the local file will hold after the step: the merged text, or for a conflict the
    /// unchanged local text.
    pub result_hash: String,
    /// For a conflict, where the remote version is kept.
    pub copy: Option<String>,
}

/// What kind of disagreement a conflict is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictKind {
    /// Both sides changed the same lines; the remote version is in the copy.
    Edited,
    /// Edited here, deleted on the other side; the local file was uploaded again.
    DeletedRemotely,
    /// Deleted here, edited on the other side; the remote version came back.
    DeletedLocally,
}

impl ConflictKind {
    fn code(self) -> &'static str {
        match self {
            ConflictKind::Edited => "edited",
            ConflictKind::DeletedRemotely => "deleted-remotely",
            ConflictKind::DeletedLocally => "deleted-locally",
        }
    }
    fn from_code(s: &str) -> ConflictKind {
        match s {
            "deleted-remotely" => ConflictKind::DeletedRemotely,
            "deleted-locally" => ConflictKind::DeletedLocally,
            _ => ConflictKind::Edited,
        }
    }
}

/// An unresolved conflict, with what the conflict view needs to show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub path: String,
    pub kind: ConflictKind,
    /// The file holding the other version, for `Edited`.
    pub copy: Option<String>,
    pub base: String,
    pub local: String,
    pub remote: String,
    /// Unix seconds.
    pub time: i64,
}

/// Both inputs and the output of a merge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeRecord {
    pub id: i64,
    pub path: String,
    pub time: i64,
    pub base: String,
    pub local: String,
    pub remote: String,
    pub result: String,
}

pub struct Store {
    conn: Connection,
    /// The database file, `None` in memory.
    path: Option<PathBuf>,
}

/// Held while a run uses the database; dropping it lets the next run start.
pub struct RunLock(#[allow(dead_code)] Option<std::fs::File>);

pub type Result<T> = rusqlite::Result<T>;

fn pack(bytes: &[u8]) -> Vec<u8> {
    let mut e = DeflateEncoder::new(Vec::new(), Compression::default());
    // Writing to a Vec cannot fail.
    let _ = e.write_all(bytes);
    e.finish().unwrap_or_default()
}

fn unpack(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let _ = DeflateDecoder::new(bytes).read_to_end(&mut out);
    out
}

fn unpack_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(&unpack(bytes)).into_owned()
}

impl Store {
    pub fn open(path: &Path) -> Result<Store> {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        Store::init(Connection::open(path)?, Some(path.to_path_buf()))
    }

    pub fn in_memory() -> Result<Store> {
        Store::init(Connection::open_in_memory()?, None)
    }

    /// Deletes the database of an account that was removed, with its side files.
    pub fn remove_files(path: &Path) {
        for suffix in ["", "-wal", "-shm", ".lock"] {
            let mut p = path.as_os_str().to_owned();
            p.push(suffix);
            let _ = std::fs::remove_file(PathBuf::from(p));
        }
    }

    /// Takes the database for one run. `None` when another run, in this process or another,
    /// holds it.
    pub fn run_lock(&self) -> std::io::Result<Option<RunLock>> {
        let Some(path) = &self.path else {
            return Ok(Some(RunLock(None)));
        };
        let mut p = path.as_os_str().to_owned();
        p.push(".lock");
        let f = std::fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(PathBuf::from(p))?;
        match f.try_lock() {
            Ok(()) => Ok(Some(RunLock(Some(f)))),
            Err(std::fs::TryLockError::WouldBlock) => Ok(None),
            Err(std::fs::TryLockError::Error(e)) => Err(e),
        }
    }

    fn init(conn: Connection, path: Option<PathBuf>) -> Result<Store> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;
             CREATE TABLE IF NOT EXISTS files (
                 path TEXT PRIMARY KEY, etag TEXT NOT NULL, hash TEXT NOT NULL, base BLOB,
                 size INTEGER NOT NULL, mtime INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS journal (
                 path TEXT PRIMARY KEY, local_hash TEXT NOT NULL, remote BLOB NOT NULL,
                 remote_etag TEXT NOT NULL, result_hash TEXT NOT NULL, copy TEXT);
             CREATE TABLE IF NOT EXISTS conflicts (
                 path TEXT PRIMARY KEY, kind TEXT NOT NULL, copy TEXT, base BLOB NOT NULL,
                 local BLOB NOT NULL, remote BLOB NOT NULL, time INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS history (
                 id INTEGER PRIMARY KEY AUTOINCREMENT, path TEXT NOT NULL, time INTEGER NOT NULL,
                 base BLOB NOT NULL, local BLOB NOT NULL, remote BLOB NOT NULL, result BLOB NOT NULL);
             CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS listing (
                 path TEXT PRIMARY KEY, etag TEXT NOT NULL, size INTEGER NOT NULL);
             DELETE FROM meta WHERE key = 'token' AND EXISTS
                 (SELECT 1 FROM meta WHERE key = 'listing');
             DELETE FROM meta WHERE key = 'listing';",
        )?;
        Ok(Store { conn, path })
    }

    pub fn base(&self, path: &str) -> Result<Option<Base>> {
        self.conn
            .query_row(
                "SELECT etag, hash, base, size, mtime FROM files WHERE path = ?1",
                [path],
                row_base,
            )
            .optional()
    }

    pub fn bases(&self) -> Result<BTreeMap<String, Base>> {
        let mut st = self
            .conn
            .prepare("SELECT etag, hash, base, size, mtime, path FROM files")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(5)?, row_base(r)?)))?;
        rows.collect()
    }

    pub fn set_base(&self, path: &str, b: &Base) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO files (path, etag, hash, base, size, mtime) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                path,
                b.etag,
                b.hash,
                b.text.as_ref().map(|t| pack(t.as_bytes())),
                b.size as i64,
                b.stamp
            ],
        )?;
        Ok(())
    }

    pub fn remove_base(&self, path: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM files WHERE path = ?1", [path])?;
        Ok(())
    }

    /// Records the size and stamp a local file had while holding its base, so the next scan skips it.
    pub fn touch_base(&self, path: &str, size: u64, stamp: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE files SET size = ?2, mtime = ?3 WHERE path = ?1",
            params![path, size as i64, stamp],
        )?;
        Ok(())
    }

    pub fn journal(&self) -> Result<Vec<Journal>> {
        let mut st = self.conn.prepare(
            "SELECT path, local_hash, remote, remote_etag, result_hash, copy FROM journal ORDER BY path",
        )?;
        let rows = st.query_map([], |r| {
            Ok(Journal {
                path: r.get(0)?,
                local_hash: r.get(1)?,
                remote: unpack(&r.get::<_, Vec<u8>>(2)?),
                remote_etag: r.get(3)?,
                result_hash: r.get(4)?,
                copy: r.get(5)?,
            })
        })?;
        rows.collect()
    }

    pub fn begin(&self, j: &Journal) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO journal (path, local_hash, remote, remote_etag, result_hash, copy) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![j.path, j.local_hash, pack(&j.remote), j.remote_etag, j.result_hash, j.copy],
        )?;
        Ok(())
    }

    /// Runs `f` in one transaction: every write in it lands, or none does.
    pub fn atomically<T>(&mut self, f: impl FnOnce(&Store) -> Result<T>) -> Result<T> {
        self.conn.execute_batch("BEGIN IMMEDIATE")?;
        match f(self) {
            Ok(v) => {
                self.conn.execute_batch("COMMIT")?;
                Ok(v)
            }
            Err(e) => {
                let _ = self.conn.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }

    pub fn end(&self, path: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM journal WHERE path = ?1", [path])?;
        Ok(())
    }

    pub fn add_conflict(&self, c: &Conflict) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO conflicts (path, kind, copy, base, local, remote, time) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                c.path,
                c.kind.code(),
                c.copy,
                pack(c.base.as_bytes()),
                pack(c.local.as_bytes()),
                pack(c.remote.as_bytes()),
                c.time
            ],
        )?;
        Ok(())
    }

    pub fn conflicts(&self) -> Result<Vec<Conflict>> {
        let mut st = self.conn.prepare(
            "SELECT path, kind, copy, base, local, remote, time FROM conflicts ORDER BY time DESC, path",
        )?;
        let rows = st.query_map([], |r| {
            Ok(Conflict {
                path: r.get(0)?,
                kind: ConflictKind::from_code(&r.get::<_, String>(1)?),
                copy: r.get(2)?,
                base: unpack_text(&r.get::<_, Vec<u8>>(3)?),
                local: unpack_text(&r.get::<_, Vec<u8>>(4)?),
                remote: unpack_text(&r.get::<_, Vec<u8>>(5)?),
                time: r.get(6)?,
            })
        })?;
        rows.collect()
    }

    pub fn remove_conflict(&self, path: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM conflicts WHERE path = ?1", [path])?;
        Ok(())
    }

    /// Keeps a conflict attached to its note when the note is renamed.
    pub fn rename_conflict(&self, from: &str, to: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE OR REPLACE conflicts SET path = ?2 WHERE path = ?1",
            [from, to],
        )?;
        Ok(())
    }

    pub fn add_merge(&self, r: &MergeRecord) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO history (path, time, base, local, remote, result) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                r.path,
                r.time,
                pack(r.base.as_bytes()),
                pack(r.local.as_bytes()),
                pack(r.remote.as_bytes()),
                pack(r.result.as_bytes())
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// The latest merge of `path`.
    pub fn last_merge(&self, path: &str) -> Result<Option<MergeRecord>> {
        self.conn
            .query_row(
                "SELECT id, path, time, base, local, remote, result FROM history WHERE path = ?1 ORDER BY id DESC LIMIT 1",
                [path],
                row_merge,
            )
            .optional()
    }

    /// The latest merge of every path that has one.
    pub fn latest_merges(&self) -> Result<Vec<MergeRecord>> {
        let mut st = self.conn.prepare(
            "SELECT id, path, time, base, local, remote, result FROM history h
             WHERE id = (SELECT MAX(id) FROM history WHERE path = h.path) ORDER BY path",
        )?;
        let rows = st.query_map([], row_merge)?;
        rows.collect()
    }

    /// Drops merge history older than [`HISTORY_DAYS`] before `now` (Unix seconds).
    pub fn prune_history(&self, now: i64) -> Result<usize> {
        self.conn.execute(
            "DELETE FROM history WHERE time < ?1",
            [now - HISTORY_DAYS * 86_400],
        )
    }

    /// The remote listing kept from the last run.
    pub fn listing(&self) -> Result<BTreeMap<String, Entry>> {
        let mut st = self.conn.prepare("SELECT path, etag, size FROM listing")?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                Entry {
                    etag: r.get(1)?,
                    size: r.get::<_, i64>(2)? as u64,
                },
            ))
        })?;
        rows.collect()
    }

    pub fn set_listing(&mut self, files: &BTreeMap<String, Entry>) -> Result<()> {
        self.atomically(|s| {
            s.conn.execute("DELETE FROM listing", [])?;
            let mut st = s
                .conn
                .prepare("INSERT INTO listing (path, etag, size) VALUES (?1, ?2, ?3)")?;
            for (p, e) in files {
                st.execute(params![p, e.etag, e.size as i64])?;
            }
            Ok(())
        })
    }

    /// Forgets everything known about the pairing of folder and server: bases, the journal,
    /// conflicts, the kept listing and its token. The next run only merges.
    pub fn reset(&mut self) -> Result<()> {
        self.atomically(|s| {
            s.conn.execute_batch(
                "DELETE FROM files; DELETE FROM journal; DELETE FROM conflicts; DELETE FROM listing;
                 DELETE FROM meta WHERE key IN ('token', 'listing', 'full_at', 'pairing');",
            )
        })
    }

    pub fn meta(&self, key: &str) -> Result<Option<String>> {
        self.conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .optional()
    }

    pub fn set_meta(&self, key: &str, value: Option<&str>) -> Result<()> {
        match value {
            Some(v) => self.conn.execute(
                "INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)",
                [key, v],
            )?,
            None => self
                .conn
                .execute("DELETE FROM meta WHERE key = ?1", [key])?,
        };
        Ok(())
    }
}

fn row_merge(r: &rusqlite::Row) -> Result<MergeRecord> {
    Ok(MergeRecord {
        id: r.get(0)?,
        path: r.get(1)?,
        time: r.get(2)?,
        base: unpack_text(&r.get::<_, Vec<u8>>(3)?),
        local: unpack_text(&r.get::<_, Vec<u8>>(4)?),
        remote: unpack_text(&r.get::<_, Vec<u8>>(5)?),
        result: unpack_text(&r.get::<_, Vec<u8>>(6)?),
    })
}

fn row_base(r: &rusqlite::Row) -> Result<Base> {
    Ok(Base {
        etag: r.get(0)?,
        hash: r.get(1)?,
        text: r.get::<_, Option<Vec<u8>>>(2)?.map(|b| unpack_text(&b)),
        size: r.get::<_, i64>(3)? as u64,
        stamp: r.get(4)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(text: &str) -> Base {
        Base {
            etag: "\"e1\"".into(),
            hash: "h1".into(),
            text: Some(text.into()),
            size: 3,
            stamp: 7,
        }
    }

    #[test]
    fn bases_survive_reopening() {
        let d = tempfile::tempdir().unwrap();
        let db = d.path().join("sync/acct.db");
        {
            let s = Store::open(&db).unwrap();
            s.set_base("Home/Plan.md", &base("Plan\n")).unwrap();
            s.set_base(
                "a.png",
                &Base {
                    text: None,
                    ..base("")
                },
            )
            .unwrap();
        }
        let s = Store::open(&db).unwrap();
        assert_eq!(s.base("Home/Plan.md").unwrap(), Some(base("Plan\n")));
        assert_eq!(s.base("a.png").unwrap().unwrap().text, None);
        assert_eq!(s.bases().unwrap().len(), 2);
        s.remove_base("a.png").unwrap();
        assert_eq!(s.base("a.png").unwrap(), None);
    }

    #[test]
    fn a_failed_transaction_writes_nothing() {
        let mut s = Store::in_memory().unwrap();
        let r: Result<()> = s.atomically(|s| {
            s.set_base("a.md", &base("a"))?;
            Err(rusqlite::Error::InvalidQuery)
        });
        assert!(r.is_err());
        assert_eq!(s.base("a.md").unwrap(), None);
    }

    #[test]
    fn history_older_than_thirty_days_is_pruned() {
        let s = Store::in_memory().unwrap();
        let rec = |time| MergeRecord {
            id: 0,
            path: "a.md".into(),
            time,
            base: "b".into(),
            local: "l".into(),
            remote: "r".into(),
            result: "m".into(),
        };
        let now = 100 * 86_400;
        s.add_merge(&rec(now - 31 * 86_400)).unwrap();
        s.add_merge(&rec(now - 29 * 86_400)).unwrap();
        let mut other = rec(now);
        other.path = "b.md".into();
        s.add_merge(&other).unwrap();
        let latest: Vec<(String, i64)> = s
            .latest_merges()
            .unwrap()
            .into_iter()
            .map(|m| (m.path, m.time))
            .collect();
        assert_eq!(
            latest,
            vec![("a.md".into(), now - 29 * 86_400), ("b.md".into(), now)]
        );
        assert_eq!(s.prune_history(now).unwrap(), 1);
        assert_eq!(
            s.last_merge("a.md").unwrap().unwrap().time,
            now - 29 * 86_400
        );
        assert_eq!(s.last_merge("a.md").unwrap().unwrap().local, "l");
    }
}
