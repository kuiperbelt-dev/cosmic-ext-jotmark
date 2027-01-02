//! What the user decides about a merge or a conflict, carried out on the vault and the database. The
//! next sync sends the result.

use std::collections::BTreeMap;

use super::{Engine, Error, Result, hash, now};
use crate::provider::Provider;
use crate::store::{Conflict, ConflictKind};

impl<P: Provider> Engine<P> {
    /// Puts back this computer's version from before the last merge of `path` and keeps the other
    /// device's version as a conflict copy. `None` when there is no merge to undo or the note was
    /// edited since.
    pub fn undo_merge(&mut self, path: &str) -> Result<Option<String>> {
        let Some(rec) = self.store.last_merge(path)? else {
            return Ok(None);
        };
        let now_text = self.read_local(path);
        if now_text.as_deref() != Some(rec.result.as_bytes()) {
            return Ok(None);
        }
        let copy = self.conflict_name(path, &BTreeMap::new())?;
        self.write_local(&copy, rec.remote.as_bytes(), None)?;
        self.store.add_conflict(&Conflict {
            path: path.to_string(),
            kind: ConflictKind::Edited,
            copy: Some(copy.clone()),
            base: rec.base.clone(),
            local: rec.local.clone(),
            remote: rec.remote.clone(),
            time: now(),
        })?;
        self.write_local(path, rec.local.as_bytes(), None)?;
        Ok(Some(copy))
    }

    /// Settles a conflict: writes `text` (when given) as the note, and trashes the copy unless
    /// `keep_copy`. `seen` is the hash of the note's text the choice was made on; a note that
    /// changed since is left alone and the answer is [`Error::Edited`]. The next sync sends both
    /// changes. Returns the trash name of the copy, when it was trashed.
    pub fn resolve(
        &mut self,
        path: &str,
        text: Option<&str>,
        keep_copy: bool,
        seen: &str,
    ) -> Result<Option<String>> {
        let conflict = self.store.conflicts()?.into_iter().find(|c| c.path == path);
        if let Some(t) = text {
            // A note that is not there was seen as empty text.
            let expect = match self.local_hash(path) {
                Some(_) => Some(seen),
                None if seen == hash(b"") => None,
                None => return Err(Error::Edited),
            };
            if self
                .write_local_if(path, t.as_bytes(), expect, None)?
                .is_none()
            {
                return Err(Error::Edited);
            }
        }
        let mut trashed = None;
        if let Some(copy) = conflict.and_then(|c| c.copy)
            && !keep_copy
            && self.abs(&copy).exists()
        {
            trashed = Some(notes_core::trash::trash_file(&self.root, &copy)?);
        }
        self.store.remove_conflict(path)?;
        Ok(trashed)
    }

    /// Takes a [`Self::resolve`] back: `before` is the note again, the copy returns from the trash
    /// (or is written anew when it was deleted for good) and the conflict is listed again. A note
    /// that no longer reads `settled`, or has a new conflict, is left alone with [`Error::Edited`].
    pub fn unresolve(
        &mut self,
        conflict: &Conflict,
        before: &str,
        settled: &str,
        trashed: Option<&str>,
    ) -> Result<()> {
        let path = &conflict.path;
        if self.read_local(path).as_deref() != Some(settled.as_bytes())
            || self.store.conflicts()?.iter().any(|c| c.path == *path)
        {
            return Err(Error::Edited);
        }
        if let Some(copy) = &conflict.copy
            && let Some(name) = trashed
            && notes_core::trash::untrash_file(&self.root, name, copy).is_err()
        {
            if self.abs(copy).exists() {
                return Err(Error::Edited);
            }
            self.write_local(copy, conflict.remote.as_bytes(), None)?;
        }
        let expect = hash(settled.as_bytes());
        if self
            .write_local_if(path, before.as_bytes(), Some(&expect), None)?
            .is_none()
        {
            return Err(Error::Edited);
        }
        self.store.add_conflict(conflict)?;
        Ok(())
    }
}
