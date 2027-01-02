//! The first sync after the change of app id, against the stand-in WebDAV server on this computer.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use cosmic_ext_jotmark::carried;
use cosmic_ext_jotmark::syncing::Account;
use notes_sync::{Engine, Store};

#[path = "../crates/notes-sync/tests/davserver/mod.rs"]
mod davserver;
use davserver::DavServer;

const OLD: &str = "io.github.prestonbrown.cosmic_ext_jotmark";

/// Every file below `root`, with what it holds and when it was written.
fn tree(root: &Path) -> BTreeMap<PathBuf, (Vec<u8>, SystemTime)> {
    let mut out = BTreeMap::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).expect("read") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let time = fs::metadata(&path).expect("meta").modified().expect("time");
                let bytes = fs::read(&path).expect("bytes");
                out.insert(
                    path.strip_prefix(root).expect("below").to_path_buf(),
                    (bytes, time),
                );
            }
        }
    }
    out
}

fn sync(account: &Account, db: &Path) -> notes_sync::engine::Report {
    let remote = account.provider("app-pass-1");
    let store = Store::open(db).expect("database");
    Engine::new(&account.vault, store, remote)
        .sync()
        .expect("sync")
}

// The only test in this file: it points the environment at its temp home.
#[test]
fn the_first_sync_after_the_update_changes_nothing_on_either_side() {
    let dir = tempfile::tempdir().expect("tempdir");
    let home = dir.path();
    let data = home.join("data");
    // SAFETY: nothing else runs yet.
    unsafe {
        std::env::set_var("HOME", home);
        std::env::set_var("XDG_DATA_HOME", &data);
        std::env::set_var("XDG_CONFIG_HOME", home.join("config"));
        std::env::set_var("XDG_STATE_HOME", home.join("state"));
    }
    let vault = home.join("vault");
    let served = home.join("served");
    for (path, text) in [
        ("Home/Kitchen.md", "# Kitchen\n"),
        ("Plan.md", "# Plan\n"),
        ("Old.md", "# Old\n"),
    ] {
        let path = vault.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, text).expect("write");
    }
    let server = DavServer::start(&served, "kit", "app-pass-1");
    let account = Account {
        drive: false,
        url: server.url(),
        user: "kit".into(),
        vault: vault.clone(),
    };
    // The earlier version: a first sync, then a deletion that leaves the note in the server's trash.
    let db = data
        .join(OLD)
        .join("sync")
        .join(account.db_path().file_name().expect("name"));
    assert_eq!(sync(&account, &db).uploaded.len(), 3);
    fs::remove_file(vault.join("Old.md")).expect("delete");
    assert_eq!(sync(&account, &db).deleted_remote, ["Old.md"]);

    carried::take_over();
    let db = account.db_path();
    assert!(db.starts_with(data.join("dev.kuiperbelt.Jotmark")) && db.is_file());
    let before = (tree(&vault), tree(&served));
    let report = sync(&account, &db);
    assert!(report.is_empty(), "{report:?}");
    assert_eq!((tree(&vault), tree(&served)), before);
    // The records came along: a deletion is still a deletion, not a note to fetch back.
    fs::remove_file(vault.join("Plan.md")).expect("delete");
    let report = sync(&account, &db);
    assert_eq!(report.deleted_remote, ["Plan.md"]);
    assert!(report.downloaded.is_empty());
}
