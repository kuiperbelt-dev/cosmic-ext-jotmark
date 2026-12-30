//! What a remote service must offer the sync engine.
//!
//! Paths are relative to the account's vault folder, with `/` separators. Names starting with a dot
//! are never listed or written.

use std::collections::BTreeMap;
use std::fmt;

/// A remote file as a listing shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The revision: an ETag, rev or similar. It changes whenever the content changes.
    pub etag: String,
    pub size: u64,
}

/// Every remote file, and a token to ask "anything new since?" next time.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    pub files: BTreeMap<String, Entry>,
    pub token: Option<String>,
    /// Folders whose contents could not be listed. Nothing below them counts as missing; a listing
    /// with any has no token.
    pub unlisted: Vec<String>,
}

/// The condition a write carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cond {
    /// Only if the file still has this revision (`If-Match`).
    Match(String),
    /// Only if no file is there (`If-None-Match: *`).
    Absent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The service cannot be reached: no network, DNS, refused, timed out.
    Offline(String),
    /// The service refused the credentials.
    Auth,
    /// The condition failed: the file changed or appeared since it was last seen.
    Changed,
    NotFound,
    /// The service does not offer this operation (a `MOVE` refused with 405 or 501).
    Unsupported,
    /// Anything else, with the status or reason.
    Other(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Offline(why) => write!(f, "offline: {why}"),
            Error::Auth => f.write_str("the server refused the sign-in"),
            Error::Changed => f.write_str("changed on the server"),
            Error::NotFound => f.write_str("not found"),
            Error::Unsupported => f.write_str("not supported by the server"),
            Error::Other(why) => write!(f, "server error: {why}"),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

pub trait Provider {
    /// Every file, or `None` when nothing changed since `token`.
    fn list(&mut self, token: Option<&str>) -> Result<Option<Listing>>;
    /// The content and its revision.
    fn get(&mut self, path: &str) -> Result<(Vec<u8>, String)>;
    /// Writes a file, making its folders, and returns the new revision.
    fn put(&mut self, path: &str, data: &[u8], cond: &Cond) -> Result<String>;
    /// Deletes a file; `Ok` also when it was already gone.
    fn delete(&mut self, path: &str, cond: &Cond) -> Result<()>;
    /// Moves a file whose revision is still `etag` to a free `to`, and returns its new revision.
    fn rename(&mut self, from: &str, to: &str, etag: &str) -> Result<String>;
    /// Whether the service refuses a write whose condition fails. Services that always do keep the
    /// default.
    fn probe_conditions(&mut self) -> Result<bool> {
        Ok(true)
    }
    /// With `on`, checks each write's condition itself just before the write, for a service that
    /// ignores conditions.
    fn check_conditions_first(&mut self, _on: bool) {}
    /// The names of the folders directly inside the hidden folder `dir`; none when it is not
    /// there. Services without hidden folders keep the default.
    fn folders(&mut self, _dir: &str) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
    /// Deletes the hidden folder `dir` and everything in it.
    fn delete_folder(&mut self, _dir: &str) -> Result<()> {
        Ok(())
    }
}

/// An ETag reduced to what identifies the revision: without the weak `W/` mark, the quotes, and
/// the `-gzip` or `-br` suffix compressing servers add to a `GET` reply.
pub fn etag_key(etag: &str) -> &str {
    let e = etag.trim();
    let e = e.strip_prefix("W/").unwrap_or(e).trim_matches('"');
    e.strip_suffix("-gzip")
        .or_else(|| e.strip_suffix("-br"))
        .unwrap_or(e)
}

/// Whether two ETags name the same revision.
pub fn same_etag(a: &str, b: &str) -> bool {
    etag_key(a) == etag_key(b)
}

/// Whether a path is synced: no part starts with a dot.
pub fn is_synced(path: &str) -> bool {
    !path.is_empty()
        && path
            .split('/')
            .all(|p| !p.is_empty() && !p.starts_with('.'))
}

/// Whether a listing holds a path: what is synced, and the order file, which has a step of its own.
pub fn is_listed(path: &str) -> bool {
    path == notes_core::order::FILE || is_synced(path)
}

impl<T: Provider + ?Sized> Provider for Box<T> {
    fn list(&mut self, token: Option<&str>) -> Result<Option<Listing>> {
        (**self).list(token)
    }
    fn get(&mut self, path: &str) -> Result<(Vec<u8>, String)> {
        (**self).get(path)
    }
    fn put(&mut self, path: &str, data: &[u8], cond: &Cond) -> Result<String> {
        (**self).put(path, data, cond)
    }
    fn delete(&mut self, path: &str, cond: &Cond) -> Result<()> {
        (**self).delete(path, cond)
    }
    fn rename(&mut self, from: &str, to: &str, etag: &str) -> Result<String> {
        (**self).rename(from, to, etag)
    }
    fn probe_conditions(&mut self) -> Result<bool> {
        (**self).probe_conditions()
    }
    fn check_conditions_first(&mut self, on: bool) {
        (**self).check_conditions_first(on)
    }
    fn folders(&mut self, dir: &str) -> Result<Vec<String>> {
        (**self).folders(dir)
    }
    fn delete_folder(&mut self, dir: &str) -> Result<()> {
        (**self).delete_folder(dir)
    }
}

/// Whether `path` is `dir` or below it.
pub fn is_under(path: &str, dir: &str) -> bool {
    path == dir || path.strip_prefix(dir).is_some_and(|r| r.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn etags_compare_without_weak_marks_quotes_or_compression_suffixes() {
        assert!(same_etag("\"abc\"", "W/\"abc\""));
        assert!(same_etag("\"abc\"", "\"abc-gzip\""));
        assert!(same_etag("\"abc\"", "\"abc-br\""));
        assert!(same_etag("abc", "\"abc\""));
        assert!(!same_etag("\"abc\"", "\"abd\""));
        assert!(!same_etag("\"abc\"", "\"abc-1\""));
    }
}
