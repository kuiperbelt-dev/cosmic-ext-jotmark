//! Reports files that change under the vault folder, whoever changed them.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use notify::{Config, EventKind, PollWatcher, RecursiveMode};

/// How often a folder that sends no change events is read again.
const POLL: Duration = Duration::from_secs(3);

/// Keeps watching until dropped.
pub struct Watcher {
    _inner: Box<dyn notify::Watcher + Send>,
}

/// True when `root` is on the document portal, through which a Flatpak reaches a folder picked in the
/// file chooser. It passes on no events for changes made outside the sandbox, so such a folder is polled.
/// `mountinfo` is the text of `/proc/self/mountinfo`.
fn on_document_portal(mountinfo: &str, root: &Path) -> bool {
    mountinfo
        .lines()
        .filter_map(|line| {
            let (mount, filesystem) = line.split_once(" - ")?;
            let point = mount.split(' ').nth(4)?.replace("\\040", " ");
            let kind = filesystem.split(' ').next()?;
            root.starts_with(&point).then_some((point.len(), kind))
        })
        // The deepest mount holds the folder; of two at one place, the later one covers the first.
        .max_by_key(|(depth, _)| *depth)
        .is_some_and(|(_, kind)| kind == "fuse.portal")
}

/// True when any part of `path` below `root` starts with a dot: `.obsidian`, `.trash`, temp files.
pub fn is_hidden(root: &Path, path: &Path) -> bool {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
}

impl Watcher {
    /// Watches `root` and everything under it. Paths of created, changed, renamed and removed
    /// entries arrive on the receiver; hidden paths are left out, all but the order file.
    pub fn start(root: &Path) -> notify::Result<(Watcher, Receiver<PathBuf>)> {
        let mounts = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
        Watcher::watch(root, on_document_portal(&mounts, root).then_some(POLL))
    }

    /// Watches by the system's change events, or by reading the folder every `poll`.
    fn watch(root: &Path, poll: Option<Duration>) -> notify::Result<(Watcher, Receiver<PathBuf>)> {
        let (tx, rx) = channel();
        let base = root.to_path_buf();
        let report = move |res: notify::Result<notify::Event>| {
            let Ok(ev) = res else { return };
            if matches!(ev.kind, EventKind::Access(_)) {
                return;
            }
            for p in ev.paths {
                // The order file is hidden, and another computer or sync may change it.
                if !is_hidden(&base, &p) || p == base.join(crate::order::FILE) {
                    let _ = tx.send(p);
                }
            }
        };
        let mut inner: Box<dyn notify::Watcher + Send> = match poll {
            Some(every) => Box::new(PollWatcher::new(
                report,
                Config::default().with_poll_interval(every),
            )?),
            None => Box::new(notify::recommended_watcher(report)?),
        };
        inner.watch(root, RecursiveMode::Recursive)?;
        Ok((Watcher { _inner: inner }, rx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_file_is_reported_and_a_hidden_one_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let (_w, rx) = Watcher::start(dir.path()).unwrap();
        std::fs::write(dir.path().join(".hidden.md"), "x").unwrap();
        std::fs::write(dir.path().join("seen.md"), "x").unwrap();
        let mut got = Vec::new();
        while let Ok(p) = rx.recv_timeout(Duration::from_secs(5)) {
            got.push(p.file_name().unwrap().to_string_lossy().to_string());
            if got.iter().any(|n| n == "seen.md") {
                break;
            }
        }
        assert!(got.iter().any(|n| n == "seen.md"), "got {got:?}");
        assert!(!got.iter().any(|n| n.starts_with('.')), "got {got:?}");
    }
}
