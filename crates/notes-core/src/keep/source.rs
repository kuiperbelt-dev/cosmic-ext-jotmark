//! Reading a Takeout `.zip` or folder. The archive is not trusted: names that leave it, links, oversized files and
//! too many files are refused, and nothing from it is ever used as a path to write to.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use super::{Limits, Skipped, Why};
use crate::vault::join_rel;

/// The files of an export by their name inside it, with `/` separators.
pub(super) enum Source {
    Zip {
        zip: zip::ZipArchive<fs::File>,
        names: BTreeMap<String, usize>,
    },
    Folder {
        files: BTreeMap<String, PathBuf>,
    },
}

/// The name as `a/b/c` when every part is a plain name.
fn plain_name(name: &str) -> Option<String> {
    if name.contains('\\') || name.contains('\0') {
        return None;
    }
    let mut parts = Vec::new();
    for c in Path::new(name).components() {
        match c {
            Component::Normal(p) => parts.push(p.to_str()?),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

impl Source {
    pub(super) fn open(
        path: &Path,
        limits: &Limits,
        skipped: &mut Vec<Skipped>,
    ) -> io::Result<Source> {
        if fs::metadata(path)?.is_dir() {
            let mut files = BTreeMap::new();
            walk(path, "", 0, limits, &mut files, skipped)?;
            return Ok(Source::Folder { files });
        }
        let mut zip = zip::ZipArchive::new(fs::File::open(path)?).map_err(io::Error::other)?;
        if zip.len() > limits.entries {
            return Err(too_many());
        }
        let mut names = BTreeMap::new();
        for i in 0..zip.len() {
            let listed = zip.name_for_index(i).unwrap_or_default().to_string();
            let (name, dir, link) = match zip.by_index_raw(i) {
                Ok(f) => {
                    let link = f.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000);
                    (f.name().to_string(), f.is_dir(), link)
                }
                Err(_) => {
                    skipped.push(Skipped::new(&listed, Why::Unreadable));
                    continue;
                }
            };
            if dir {
                continue;
            }
            match plain_name(&name) {
                Some(n) if !link => {
                    names.insert(n, i);
                }
                _ => skipped.push(Skipped::new(&name, Why::Unsafe)),
            }
        }
        Ok(Source::Zip { zip, names })
    }

    pub(super) fn names(&self) -> Vec<String> {
        match self {
            Source::Zip { names, .. } => names.keys().cloned().collect(),
            Source::Folder { files } => files.keys().cloned().collect(),
        }
    }

    pub(super) fn has(&self, name: &str) -> bool {
        match self {
            Source::Zip { names, .. } => names.contains_key(name),
            Source::Folder { files } => files.contains_key(name),
        }
    }

    /// The bytes of `name`, refused when there are more than `max`. What the archive claims a size to be is not
    /// believed: the reading itself stops.
    pub(super) fn read(&mut self, name: &str, max: u64) -> Result<Vec<u8>, Why> {
        let mut out = Vec::new();
        match self {
            Source::Zip { zip, names } => {
                let i = *names.get(name).ok_or(Why::Unreadable)?;
                let f = zip.by_index(i).map_err(|_| Why::Unreadable)?;
                f.take(max + 1)
                    .read_to_end(&mut out)
                    .map_err(|_| Why::Unreadable)?;
            }
            Source::Folder { files } => {
                let p = files.get(name).ok_or(Why::Unreadable)?;
                fs::File::open(p)
                    .and_then(|f| f.take(max + 1).read_to_end(&mut out))
                    .map_err(|_| Why::Unreadable)?;
            }
        }
        if out.len() as u64 > max {
            return Err(Why::TooLarge);
        }
        Ok(out)
    }
}

fn too_many() -> io::Error {
    io::Error::new(io::ErrorKind::FileTooLarge, "too many files")
}

fn walk(
    dir: &Path,
    rel: &str,
    depth: usize,
    limits: &Limits,
    files: &mut BTreeMap<String, PathBuf>,
    skipped: &mut Vec<Skipped>,
) -> io::Result<()> {
    for e in fs::read_dir(dir)?.flatten() {
        let Some(name) = e.file_name().to_str().map(str::to_string) else {
            let shown = join_rel(rel, &e.file_name().to_string_lossy());
            skipped.push(Skipped::new(&shown, Why::Unreadable));
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let rel = join_rel(rel, &name);
        // `file_type` does not follow links.
        match e.file_type() {
            Ok(t) if t.is_file() => {
                if files.len() >= limits.entries {
                    return Err(too_many());
                }
                files.insert(rel, e.path());
            }
            // An export is at most `Takeout/Keep/file`, a little more when unpacked into its own folder.
            Ok(t) if t.is_dir() && depth < 4 => {
                match walk(&e.path(), &rel, depth + 1, limits, files, skipped) {
                    Ok(()) => {}
                    // A full table ends the whole read; anything else only loses this folder.
                    Err(full) if files.len() >= limits.entries => return Err(full),
                    Err(_) => skipped.push(Skipped::new(&rel, Why::Unreadable)),
                }
            }
            Ok(t) if t.is_symlink() => skipped.push(Skipped::new(&rel, Why::Unsafe)),
            _ => {}
        }
    }
    Ok(())
}
