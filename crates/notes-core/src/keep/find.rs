//! Looking for a Takeout export with Keep notes in a folder, such as the one downloads go to. Nothing is written.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use chrono::{DateTime, NaiveDateTime, Utc};

use super::Limits;
use super::note::KeepNote;
use super::source::Source;

/// The most files of one zip that are read to find a note.
const TRIES: usize = 50;

/// What there is to say about the newest export with notes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// It is whole, and can be imported.
    Export {
        path: PathBuf,
        /// When Takeout made it, as its name says, else when the file was last written.
        made: DateTime<Utc>,
    },
    /// Takeout cut it into several zips, which have to be unpacked into one folder.
    Parts,
}

/// What was seen in each file, so that one that stays as it is gets opened once.
#[derive(Default)]
pub struct Seen(HashMap<PathBuf, (u64, SystemTime, bool)>);

/// The newest `takeout-*.zip` in `dir` that holds Keep notes. A download that is not finished is passed over.
pub fn find(dir: &Path, seen: &mut Seen) -> Option<Found> {
    let names = names(dir);
    let mut all = Vec::new();
    for name in &names {
        if !name.starts_with("takeout-") || !name.ends_with(".zip") {
            continue;
        }
        let path = dir.join(name);
        // A browser keeps what has arrived in a `.part` file beside the name it will have.
        if dir.join(format!("{name}.part")).exists() {
            continue;
        }
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        let (true, Ok(written)) = (meta.is_file(), meta.modified()) else {
            continue;
        };
        let made = stamp(name).unwrap_or_else(|| written.into());
        all.push((made, path, name, meta.len(), written));
    }
    all.sort_by(|a, b| (b.0, &b.1).cmp(&(a.0, &a.1)));
    all.into_iter()
        .find_map(|(made, path, name, len, written)| {
            let holds = match seen.0.get(&path) {
                Some(&(l, w, holds)) if (l, w) == (len, written) => holds,
                _ => {
                    let holds = holds_notes(&path);
                    seen.0.insert(path.clone(), (len, written, holds));
                    holds
                }
            };
            holds.then(|| match split(name, &names) {
                true => Found::Parts,
                false => Found::Export { path, made },
            })
        })
}

/// Whether the zip at `path` is one of several that make up an export, as far as the names beside it tell.
pub fn in_parts(path: &Path) -> bool {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str())) else {
        return false;
    };
    path.is_file() && split(name, &names(dir))
}

fn names(dir: &Path) -> Vec<String> {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    entries
        .filter_map(|e| e.file_name().into_string().ok())
        .collect()
}

/// Its own number says so, or another part of the same export is among `names`, whole or still arriving.
fn split(name: &str, names: &[String]) -> bool {
    let Some(own) = part(name) else {
        return false;
    };
    own.number != 1
        || names
            .iter()
            .filter_map(|n| part(n))
            .any(|other| other.stamp == own.stamp && other.stem != own.stem)
}

struct Part<'a> {
    stamp: &'a str,
    /// The name without what a browser adds to it: `takeout-20261227T162503Z-1-001`.
    stem: &'a str,
    number: u32,
}

/// The parts of `takeout-20261227T162503Z-1-001 (1).zip`.
fn part(name: &str) -> Option<Part<'_>> {
    let name = name.strip_suffix(".part").unwrap_or(name);
    let name = name.strip_suffix(".crdownload").unwrap_or(name);
    let mut stem = name.strip_suffix(".zip")?;
    // A second download of the same file is numbered in round brackets.
    if let Some((before, copy)) = stem.strip_suffix(')').and_then(|s| s.rsplit_once('('))
        && copy.bytes().all(|b| b.is_ascii_digit())
    {
        stem = before.trim_end();
    }
    self::stamp(stem)?;
    let (_, number) = stem.get(24..)?.rsplit_once('-')?;
    let digits = number.len() == 3 && number.bytes().all(|b| b.is_ascii_digit());
    Some(Part {
        stamp: stem.get(8..24)?,
        stem,
        number: digits.then(|| number.parse().ok())??,
    })
}

/// The time in `takeout-20261227T162503Z-1-001.zip`.
fn stamp(name: &str) -> Option<DateTime<Utc>> {
    let at = name.strip_prefix("takeout-")?.get(..16)?;
    let time = NaiveDateTime::parse_from_str(at, "%Y%m%dT%H%M%SZ").ok()?;
    Some(time.and_utc())
}

fn holds_notes(path: &Path) -> bool {
    // The zip reader looks for this through all of a file, however large. It is at the end of every zip.
    if !has_end_record(path) {
        return false;
    }
    let limits = Limits::default();
    let Ok(mut source) = Source::open(path, &limits, &mut Vec::new()) else {
        return false;
    };
    let mut names = source.names();
    names.retain(|n| n.ends_with(".json"));
    // Those in a Keep folder first.
    names.sort_by_key(|n| n.split('/').rev().nth(1).is_none_or(|d| d != "Keep"));
    names.iter().take(TRIES).any(|name| {
        let read = source.read(name, limits.note);
        read.is_ok_and(|bytes| KeepNote::parse(&bytes, "").is_some())
    })
}

fn has_end_record(path: &Path) -> bool {
    // The record and the longest comment that can follow it.
    const TAIL: u64 = 22 + 0xffff;
    let tail = || -> io::Result<Vec<u8>> {
        let mut file = fs::File::open(path)?;
        let len = file.metadata()?.len();
        file.seek(SeekFrom::Start(len.saturating_sub(TAIL)))?;
        let mut tail = Vec::new();
        file.take(TAIL).read_to_end(&mut tail)?;
        Ok(tail)
    };
    tail().is_ok_and(|t| t.windows(4).any(|w| w == b"PK\x05\x06"))
}
