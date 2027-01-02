//! Syncing the order file of the notes list, apart from the notes: it is never deleted on either side, never
//! becomes a conflict, and no rule about deletions counts it. Two sides that both changed are joined
//! ([`Order::merge`]).

use std::fs;

use notes_core::order::{FILE, Order};

use super::{Engine, Result, hash};
use crate::provider::{self, Cond, Provider, same_etag};

/// The file's text and the server's revision as of the last sync, in the database.
const TEXT: &str = "order_text";
const ETAG: &str = "order_etag";

impl<P: Provider> Engine<P> {
    pub(super) fn sync_order(&mut self) -> Result<()> {
        let local = fs::read(self.root.join(FILE)).ok();
        let base = self.store.meta(TEXT)?;
        let known = self.store.meta(ETAG)?;
        // What the server has, when that is not what was synced last. `None` when the server has no file.
        let fetch = match &self.run.order_there {
            // Nothing there has changed since the listing before.
            None => local.is_none() && known.is_some(),
            Some(None) => false,
            Some(Some(there)) => {
                local.is_none() || !known.as_deref().is_some_and(|k| same_etag(k, there))
            }
        };
        let gone_there = matches!(self.run.order_there, Some(None));
        let local_text = local
            .as_deref()
            .map(|l| String::from_utf8_lossy(l).into_owned());
        if !fetch && !gone_there && (local_text.is_none() || local_text == base) {
            return Ok(());
        }
        let there = if fetch {
            match self.remote.get(FILE) {
                Ok((data, etag)) => Some((String::from_utf8_lossy(&data).into_owned(), etag)),
                Err(provider::Error::NotFound) => None,
                Err(e) => return Err(e.into()),
            }
        } else {
            None
        };
        let text = match (&local_text, &there) {
            (None, None) => return Ok(()),
            (None, Some((remote, _))) => remote.clone(),
            (Some(local), None) => local.clone(),
            (Some(local), Some((remote, _))) if Some(local) == base.as_ref() => remote.clone(),
            (Some(local), Some((remote, _))) => {
                let base = base.as_deref().map(Order::parse);
                Order::merge(base.as_ref(), &Order::parse(local), &Order::parse(remote)).text()
            }
        };
        if local_text.as_ref() != Some(&text) {
            let before = local.as_deref().map(hash);
            if self
                .write_local_if(FILE, text.as_bytes(), before.as_deref(), None)?
                .is_none()
            {
                // Changed meanwhile: the next run looks again.
                return self.look_again();
            }
        }
        let cond = match &there {
            Some((remote, etag)) if *remote == text => return self.order_synced(&text, etag),
            Some((_, etag)) => Cond::Match(etag.clone()),
            None => match known.filter(|_| !gone_there) {
                Some(etag) => Cond::Match(etag),
                None => Cond::Absent,
            },
        };
        self.step()?;
        self.before_remote_write()?;
        match self.remote.put(FILE, text.as_bytes(), &cond) {
            Ok(etag) => self.order_synced(&text, &etag),
            Err(provider::Error::Changed) => self.look_again(),
            Err(e @ (provider::Error::Offline(_) | provider::Error::Auth)) => Err(e.into()),
            // A server that refuses the file keeps no order; the notes sync as before.
            Err(_) => Ok(()),
        }
    }

    fn order_synced(&mut self, text: &str, etag: &str) -> Result<()> {
        self.store.set_meta(TEXT, Some(text))?;
        self.store.set_meta(ETAG, Some(etag))?;
        Ok(())
    }

    /// The server's file was not what the listing said: the next run lists in full.
    fn look_again(&mut self) -> Result<()> {
        self.store.set_meta("full_at", None)?;
        self.store.set_meta("token", None)?;
        Ok(())
    }
}
