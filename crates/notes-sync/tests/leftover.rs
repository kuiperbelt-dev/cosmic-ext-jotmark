//! The folders a rename empties: they go on the other device unless something is in them, and
//! stay on the server, where removing one could take along another device's upload.

mod davserver;

use std::fs;
use std::path::{Path, PathBuf};

use davserver::DavServer;
use notes_sync::webdav::WebDav;
use notes_sync::{Engine, Store};

struct Device {
    _dir: tempfile::TempDir,
    vault: PathBuf,
    e: Engine<WebDav>,
}

fn device(s: &DavServer) -> Device {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    fs::create_dir_all(&vault).unwrap();
    let store = Store::open(&dir.path().join("sync.db")).unwrap();
    let e = Engine::new(&vault, store, WebDav::new(&s.url(), "kit", "app-pass-1"));
    Device {
        _dir: dir,
        vault,
        e,
    }
}

fn write(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

/// Two devices in step over one server, with notes in `Trip/Beds` and `Trip`.
fn synced() -> (tempfile::TempDir, DavServer, Device, Device) {
    let d = tempfile::tempdir().unwrap();
    let s = DavServer::start(&d.path().join("served"), "kit", "app-pass-1");
    let mut a = device(&s);
    write(&a.vault, "Trip/One.md", "one\n");
    write(&a.vault, "Trip/Beds/Two.md", "two\n");
    write(&a.vault, "Keep.md", "kept\n");
    a.e.sync().unwrap();
    let mut b = device(&s);
    b.e.sync().unwrap();
    (d, s, a, b)
}

#[test]
fn a_note_another_device_adds_to_the_old_folder_is_on_both_sides() {
    let (_d, s, mut a, mut b) = synced();
    fs::rename(a.vault.join("Trip"), a.vault.join("Journey")).unwrap();
    write(&b.vault, "Trip/Beds/Late.md", "late\n");
    a.e.sync().unwrap();
    b.e.sync().unwrap();
    a.e.sync().unwrap();
    for root in [&s.root, &a.vault, &b.vault] {
        assert_eq!(
            fs::read_to_string(root.join("Trip/Beds/Late.md")).unwrap(),
            "late\n"
        );
        assert!(root.join("Journey/Beds/Two.md").is_file());
    }
}
