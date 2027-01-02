//! The hidden markers that tell a run whether the folder and the server folder are the ones the
//! database was made with, and whether either went back in time.
//!
//! Each holds an id and a generation (`<id> <generation>`): `.notes-sync` in the vault,
//! [`REMOTE_MARKER`] on the server. A run that changed anything raises the generation, and the
//! database keeps the last one seen. A marker with another id, or a lower generation, means the
//! folder was swapped or restored from a backup: the run stops and asks.

use std::collections::BTreeMap;
use std::fs;
use std::time::SystemTime;

use super::{Engine, Error, Local, MARKER, Report, Result, date_of, hash, now};
use crate::provider::{self, Cond, Entry, Listing, Provider};
use crate::store::{Conflict, ConflictKind};

/// The hidden file on the server that names the server folder and its generation.
pub const REMOTE_MARKER: &str = ".notes-sync-remote";

/// Why the last run stopped to ask, kept so the answer knows what to do.
const SERVER_OLDER: &str = "server-older";
const SERVER_OTHER: &str = "server-other";
const VAULT_OLDER: &str = "vault-older";

/// A folder's id and generation, as its marker holds them: `<id> <generation>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Marker {
    pub id: String,
    pub generation: u64,
}

impl Marker {
    pub(super) fn parse(text: &str) -> Option<Marker> {
        let mut words = text.split_whitespace();
        let id = words.next()?.to_string();
        let generation = match words.next() {
            Some(g) => g.parse().ok()?,
            None => 0,
        };
        Some(Marker { id, generation })
    }

    pub(super) fn text(&self) -> String {
        format!("{} {}\n", self.id, self.generation)
    }
}

pub(super) fn meta_num(v: Option<String>) -> Option<i64> {
    v.and_then(|g| g.parse().ok())
}

impl<P: Provider> Engine<P> {
    /// Forgets what the database knows about this folder and the server. The next run only merges:
    /// it copies each side's files to the other and deletes nothing.
    pub fn reset_pairing(&mut self) -> Result<()> {
        self.store.reset()?;
        Ok(())
    }

    /// Answers [`Error::ServerChanged`] and [`Error::VaultRestored`]: the next run only merges, so
    /// nothing is deleted or written over. A note that differs keeps the newer side's text and
    /// gets a conflict copy with the other: this computer's text after a server change, the
    /// server's after a restore here. A server that went back gets a new id, so every other
    /// device asks once too.
    pub fn merge_only(&mut self) -> Result<()> {
        let question = self.store.meta("question")?;
        self.store.reset()?;
        match question.as_deref() {
            Some(SERVER_OLDER) => self.store.set_meta("remote_renew", Some("1"))?,
            Some(VAULT_OLDER) => self.store.set_meta("prefer", Some("server"))?,
            _ => {}
        }
        self.store.set_meta("question", None)?;
        Ok(())
    }

    /// Whether the database holds anything a swapped or older folder could make the run delete or
    /// write over.
    fn has_state(&self) -> Result<bool> {
        Ok(!self.store.bases()?.is_empty() || !self.store.journal()?.is_empty())
    }

    pub(super) fn new_id(&self) -> String {
        let seed = format!(
            "{}\n{}\n{}",
            self.root.display(),
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
        );
        hash(seed.as_bytes())[..24].to_string()
    }

    /// Raises the local marker's generation after a run that changed anything. The marker is
    /// written before the database, so a stop between the two reads as an older database, which
    /// only merges.
    pub(super) fn bump_local(&mut self) -> Result<()> {
        let Some(id) = self.store.meta("pairing")? else {
            return Ok(());
        };
        let generation = meta_num(self.store.meta("local_gen")?).unwrap_or(0) as u64 + 1;
        {
            let _lock = notes_core::write_lock();
            self.write_unlocked(MARKER, Marker { id, generation }.text().as_bytes(), None)?;
        }
        self.store
            .set_meta("local_gen", Some(&generation.to_string()))?;
        Ok(())
    }

    /// Checks that the folder is there and is the one the database was made with. A database made
    /// with another folder is reset, so the run only merges; an empty folder in its place stops the
    /// run.
    pub(super) fn check_pairing(&mut self) -> Result<()> {
        if !self.root.is_dir() {
            return Err(Error::VaultMissing);
        }
        let marker = fs::read_to_string(self.root.join(MARKER))
            .ok()
            .and_then(|t| Marker::parse(&t));
        let pairing = self.store.meta("pairing")?;
        if let (Some(p), Some(m)) = (&pairing, &marker)
            && *p == m.id
        {
            let seen = meta_num(self.store.meta("local_gen")?).map(|g| g as u64);
            match seen {
                Some(g) if m.generation < g && self.has_state()? => {
                    self.store.set_meta("question", Some(VAULT_OLDER))?;
                    return Err(Error::VaultRestored);
                }
                // The database is older than the folder: restored from a backup, or a run stopped
                // between writing the marker and the database. Merging is safe either way.
                Some(g) if m.generation > g => self.store.reset()?,
                _ => {
                    self.store
                        .set_meta("local_gen", Some(&m.generation.to_string()))?;
                    return Ok(());
                }
            }
        }
        if self.has_state()? {
            let scan = self.scan(&BTreeMap::new())?;
            if scan.files.is_empty() && scan.blind.is_empty() {
                return Err(Error::VaultEmpty);
            }
            self.store.reset()?;
        }
        let m = match marker {
            Some(m) => m,
            None => {
                let m = Marker {
                    id: self.new_id(),
                    generation: 0,
                };
                let _lock = notes_core::write_lock();
                self.write_unlocked(MARKER, m.text().as_bytes(), None)?;
                m
            }
        };
        self.store.set_meta("pairing", Some(&m.id))?;
        self.store
            .set_meta("local_gen", Some(&m.generation.to_string()))?;
        Ok(())
    }

    fn read_remote_marker(&mut self) -> Result<Option<(Marker, String)>> {
        match self.remote.get(REMOTE_MARKER) {
            Ok((data, etag)) => {
                // A marker that cannot be read names no folder this database knows.
                let m = Marker::parse(&String::from_utf8_lossy(&data)).unwrap_or(Marker {
                    id: String::new(),
                    generation: 0,
                });
                Ok(Some((m, etag)))
            }
            Err(provider::Error::NotFound) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn adopt_remote(&mut self, m: Marker, etag: String) -> Result<()> {
        self.store.set_meta("remote_id", Some(&m.id))?;
        self.store
            .set_meta("remote_gen", Some(&m.generation.to_string()))?;
        self.run.marker = Some((m, etag));
        Ok(())
    }

    /// Checks that the server folder is the one the database was made with and has not gone
    /// back: its marker has the same id and a generation at least the last one seen. Otherwise,
    /// when the database holds bases, the run stops with [`Error::ServerChanged`].
    pub(super) fn check_server(&mut self) -> Result<()> {
        let known = self.store.meta("remote_id")?;
        let known_gen = meta_num(self.store.meta("remote_gen")?).unwrap_or(0) as u64;
        let renew = self.store.meta("remote_renew")?.is_some();
        let mut found = self.read_remote_marker()?;
        let is_known = |m: &Marker| known.as_deref() == Some(m.id.as_str());
        if !renew {
            match found.take() {
                Some((m, etag)) if is_known(&m) && m.generation >= known_gen => {
                    return self.adopt_remote(m, etag);
                }
                Some((m, etag)) if known.is_none() || !self.has_state()? => {
                    return self.adopt_remote(m, etag);
                }
                None if known.is_none() || !self.has_state()? => {}
                other => {
                    let q = match other {
                        Some((m, _)) if !is_known(&m) => SERVER_OTHER,
                        _ => SERVER_OLDER,
                    };
                    self.store.set_meta("question", Some(q))?;
                    return Err(Error::ServerChanged);
                }
            }
        }
        // A new marker: the first run against this server, or a fresh start after it went back.
        for _ in 0..3 {
            if let Some((m, etag)) = found.take_if(|(m, _)| renew && !is_known(m)) {
                // Another device already made a fresh start.
                self.adopt_remote(m, etag)?;
                break;
            }
            let m = Marker {
                id: self.new_id(),
                generation: 1,
            };
            let cond = match &found {
                Some((_, e)) => Cond::Match(e.clone()),
                None => Cond::Absent,
            };
            match self.remote.put(REMOTE_MARKER, m.text().as_bytes(), &cond) {
                Ok(etag) => {
                    self.adopt_remote(m, etag)?;
                    break;
                }
                Err(provider::Error::Changed) => {
                    found = self.read_remote_marker()?;
                    if !renew && let Some((m, etag)) = found.take() {
                        // Another device made the first marker meanwhile.
                        self.adopt_remote(m, etag)?;
                        break;
                    }
                }
                Err(e) => return Err(e.into()),
            }
        }
        self.store.set_meta("remote_renew", None)?;
        Ok(())
    }

    /// Raises the server marker's generation. Called before a run's first write on the server,
    /// so a device that lists the server and then reads the marker never records an older
    /// generation than the files it saw; and after its last, so a backup taken during the run
    /// is older than what the database keeps.
    pub(super) fn bump_remote(&mut self) -> Result<()> {
        for _ in 0..3 {
            let Some((m, etag)) = self.run.marker.clone() else {
                return Ok(());
            };
            let known = meta_num(self.store.meta("remote_gen")?).unwrap_or(0) as u64;
            let next = Marker {
                id: m.id.clone(),
                generation: m.generation.max(known) + 1,
            };
            match self
                .remote
                .put(REMOTE_MARKER, next.text().as_bytes(), &Cond::Match(etag))
            {
                Ok(e) => return self.adopt_remote(next, e),
                Err(provider::Error::Changed) => match self.read_remote_marker()? {
                    Some((f, e)) if f.id == m.id && f.generation >= known => {
                        self.run.marker = Some((f, e));
                    }
                    other => {
                        let q = match other {
                            Some((f, _)) if f.id != m.id => SERVER_OTHER,
                            _ => SERVER_OLDER,
                        };
                        self.store.set_meta("question", Some(q))?;
                        return Err(Error::ServerChanged);
                    }
                },
                Err(e) => return Err(e.into()),
            }
        }
        // A server whose revisions never hold still: the run goes on without a new generation.
        Ok(())
    }

    /// Before each write on the server: the first one of a run raises the generation.
    pub(super) fn before_remote_write(&mut self) -> Result<()> {
        if !self.run.bumped {
            self.bump_remote()?;
            self.run.bumped = true;
        }
        Ok(())
    }

    /// At the end of a run: raises the generation again after writes, or records the generation
    /// of what a full listing saw.
    pub(super) fn finish_server(&mut self) -> Result<()> {
        if self.run.bumped {
            return self.bump_remote();
        }
        if self.run.fresh_listing
            && let Some((m, etag)) = self.read_remote_marker()?
            && self.run.marker.as_ref().is_some_and(|(k, _)| k.id == m.id)
        {
            let known = meta_num(self.store.meta("remote_gen")?).unwrap_or(0) as u64;
            if m.generation > known {
                self.adopt_remote(m, etag)?;
            }
        }
        Ok(())
    }

    /// Keeps both where the server's text is the newer one (this folder was restored from a
    /// backup): the local text goes to a conflict copy, a new note that goes up next pass, and the
    /// server's text takes its place.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn keep_server_text(
        &mut self,
        p: &str,
        ldata: &[u8],
        local: &Local,
        (remote, etag, date): (&[u8], String, Option<SystemTime>),
        listing: &mut Listing,
        report: &mut Report,
    ) -> Result<bool> {
        let copy = self.conflict_name(p, &listing.files)?;
        // The copy holds this computer's text, so it keeps this file's date.
        let ours = fs::metadata(self.abs(p)).ok();
        let ours = ours.as_ref().and_then(date_of);
        if self.write_local_if(&copy, ldata, None, ours)?.is_none() {
            return Ok(false);
        }
        let Some((size, stamp)) = self.write_local_if(p, remote, Some(&local.hash), date)? else {
            // Edited meanwhile: the next pass looks again.
            return Ok(true);
        };
        let b = self.base_of(p, remote, etag.clone(), size, stamp);
        self.step()?;
        let conflict = Conflict {
            path: p.to_string(),
            kind: ConflictKind::Edited,
            copy: Some(copy),
            base: String::new(),
            local: String::from_utf8_lossy(remote).into_owned(),
            remote: String::from_utf8_lossy(ldata).into_owned(),
            time: now(),
        };
        self.note_file(p)?;
        self.store.atomically(|s| {
            s.set_base(p, &b)?;
            s.add_conflict(&conflict)
        })?;
        listing.files.insert(
            p.to_string(),
            Entry {
                etag,
                size: remote.len() as u64,
            },
        );
        report.conflicts.push(p.to_string());
        Ok(true)
    }
}
