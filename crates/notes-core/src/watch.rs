//! Reports files that change under the vault folder, whoever changed them.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};

/// Keeps watching until dropped.
pub struct Watcher {
    _inner: RecommendedWatcher,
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
    /// entries arrive on the receiver; hidden paths are left out.
    pub fn start(root: &Path) -> notify::Result<(Watcher, Receiver<PathBuf>)> {
        let (tx, rx) = channel();
        let base = root.to_path_buf();
        let mut inner = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            let Ok(ev) = res else { return };
            if matches!(ev.kind, EventKind::Access(_)) {
                return;
            }
            for p in ev.paths {
                if !is_hidden(&base, &p) {
                    let _ = tx.send(p);
                }
            }
        })?;
        inner.watch(root, RecursiveMode::Recursive)?;
        Ok((Watcher { _inner: inner }, rx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn hidden_means_a_dot_below_the_root() {
        let root = Path::new("/home/x/.local/Notes");
        assert!(!is_hidden(root, Path::new("/home/x/.local/Notes/a/b.md")));
        assert!(is_hidden(
            root,
            Path::new("/home/x/.local/Notes/.obsidian/app.json")
        ));
        assert!(is_hidden(
            root,
            Path::new("/home/x/.local/Notes/a/.b.md.tmp")
        ));
    }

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
