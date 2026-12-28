//! The WebDAV provider against a local test server on 127.0.0.1 with a temp folder.

mod davserver;

use std::fs;
use std::sync::atomic::Ordering;

use davserver::DavServer;
use notes_sync::provider::Error;
use notes_sync::webdav::{WebDav, connect};
use notes_sync::{Cond, Engine, Provider, Store};

fn server() -> (tempfile::TempDir, DavServer) {
    let d = tempfile::tempdir().unwrap();
    let s = DavServer::start(&d.path().join("served"), "kit", "app-pass-1");
    (d, s)
}

fn client(s: &DavServer) -> WebDav {
    WebDav::new(&s.url(), "kit", "app-pass-1")
}

#[test]
fn files_round_trip_with_their_revisions() {
    let (_d, s) = server();
    let mut c = client(&s);
    c.check().unwrap();
    let e1 = c
        .put("Work/Trip & plan #2.md", b"one\n", &Cond::Absent)
        .unwrap();
    assert_eq!(
        fs::read_to_string(s.root.join("Work/Trip & plan #2.md")).unwrap(),
        "one\n"
    );
    // Creating over an existing file, or writing over a changed one, is refused.
    assert_eq!(
        c.put("Work/Trip & plan #2.md", b"two\n", &Cond::Absent),
        Err(Error::Changed)
    );
    assert_eq!(
        c.put(
            "Work/Trip & plan #2.md",
            b"two\n",
            &Cond::Match("\"old\"".into())
        ),
        Err(Error::Changed)
    );
    let e2 = c
        .put("Work/Trip & plan #2.md", b"two\n", &Cond::Match(e1.clone()))
        .unwrap();
    assert_ne!(e1, e2);
    assert_eq!(
        c.get("Work/Trip & plan #2.md").unwrap(),
        (b"two\n".to_vec(), e2.clone())
    );
    assert_eq!(c.get("missing.md"), Err(Error::NotFound));

    c.put("Top.md", b"top\n", &Cond::Absent).unwrap();
    fs::create_dir_all(s.root.join(".obsidian")).unwrap();
    fs::write(s.root.join(".obsidian/app.json"), "{}").unwrap();
    let l = c.list(None).unwrap().unwrap();
    let names: Vec<&str> = l.files.keys().map(String::as_str).collect();
    assert_eq!(names, vec!["Top.md", "Work/Trip & plan #2.md"]);
    assert_eq!(l.files["Work/Trip & plan #2.md"].etag, e2);
    assert_eq!(l.files["Top.md"].size, 4);

    let moved = c
        .rename("Work/Trip & plan #2.md", "Archive/2026/Trip.md", &e2)
        .unwrap();
    assert_eq!(c.get("Archive/2026/Trip.md").unwrap().1, moved);
    assert_eq!(
        c.rename("Top.md", "Archive/2026/Trip.md", "x"),
        Err(Error::Changed)
    );
    assert_eq!(
        c.delete("Top.md", &Cond::Match("\"old\"".into())),
        Err(Error::Changed)
    );
    let top = c.get("Top.md").unwrap().1;
    c.delete("Top.md", &Cond::Match(top)).unwrap();
    // Deleting what is already gone is fine.
    c.delete("Top.md", &Cond::Match("\"x\"".into())).unwrap();
    assert!(!s.root.join("Top.md").exists());
}

#[test]
fn a_wrong_password_and_a_dead_server_are_told_apart() {
    let (_d, s) = server();
    let mut bad = WebDav::new(&s.url(), "kit", "wrong");
    assert_eq!(bad.list(None), Err(Error::Auth));
    let mut c = client(&s);
    s.set_offline(true);
    match c.list(None) {
        Err(Error::Offline(_)) => {}
        other => panic!("{other:?}"),
    }
    let mut nobody = WebDav::new("http://127.0.0.1:9/dav/", "kit", "x");
    match nobody.list(None) {
        Err(Error::Offline(_)) => {}
        other => panic!("{other:?}"),
    }
}

#[test]
fn two_devices_merge_through_the_server() {
    let (d, s) = server();
    let dev = |name: &str| {
        let v = d.path().join(name);
        fs::create_dir_all(&v).unwrap();
        Engine::new(
            &v,
            Store::open(&d.path().join(format!("{name}.db"))).unwrap(),
            client(&s),
        )
    };
    let (mut a, mut b) = (dev("a"), dev("b"));
    let plan = "# Trip\n\n- [ ] Tent\n- [ ] Stove\n\nLeave Friday\n";
    fs::create_dir_all(a.root().join("Travel")).unwrap();
    fs::write(a.root().join("Travel/Trip.md"), plan).unwrap();
    a.sync().unwrap();
    b.sync().unwrap();
    fs::write(
        a.root().join("Travel/Trip.md"),
        plan.replace("- [ ] Tent", "- [x] Tent"),
    )
    .unwrap();
    fs::write(
        b.root().join("Travel/Trip.md"),
        plan.replace("Friday", "Saturday"),
    )
    .unwrap();
    a.sync().unwrap();
    assert_eq!(b.sync().unwrap().merged, vec!["Travel/Trip.md"]);
    a.sync().unwrap();
    let both = "# Trip\n\n- [x] Tent\n- [ ] Stove\n\nLeave Saturday\n";
    assert_eq!(
        fs::read_to_string(s.root.join("Travel/Trip.md")).unwrap(),
        both
    );
    assert_eq!(
        fs::read_to_string(a.root().join("Travel/Trip.md")).unwrap(),
        both
    );
}

fn device(d: &tempfile::TempDir, name: &str, s: &DavServer) -> Engine<WebDav> {
    let v = d.path().join(name);
    fs::create_dir_all(&v).unwrap();
    Engine::new(
        &v,
        Store::open(&d.path().join(format!("{name}.db"))).unwrap(),
        client(s),
    )
}

// H1: a server that ignores If-Match.

/// Device A's remote: before its first `PUT`, `hook` runs once (device B syncing meanwhile).
struct BeforePut<F: FnMut()> {
    inner: WebDav,
    hook: Option<F>,
}

impl<F: FnMut()> Provider for BeforePut<F> {
    fn list(
        &mut self,
        t: Option<&str>,
    ) -> notes_sync::provider::Result<Option<notes_sync::Listing>> {
        self.inner.list(t)
    }
    fn get(&mut self, p: &str) -> notes_sync::provider::Result<(Vec<u8>, String)> {
        self.inner.get(p)
    }
    fn put(&mut self, p: &str, d: &[u8], c: &Cond) -> notes_sync::provider::Result<String> {
        if let Some(mut h) = self.hook.take() {
            h();
        }
        self.inner.put(p, d, c)
    }
    fn delete(&mut self, p: &str, c: &Cond) -> notes_sync::provider::Result<()> {
        self.inner.delete(p, c)
    }
    fn rename(&mut self, f: &str, t: &str, e: &str) -> notes_sync::provider::Result<String> {
        self.inner.rename(f, t, e)
    }
    fn probe_conditions(&mut self) -> notes_sync::provider::Result<bool> {
        self.inner.probe_conditions()
    }
    fn check_conditions_first(&mut self, on: bool) {
        self.inner.check_conditions_first(on)
    }
}

#[test]
fn an_edit_is_not_lost_on_a_server_that_ignores_conditions() {
    let (d, s) = server();
    s.odd
        .ignore_conditions
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let mut a = device(&d, "a", &s);
    fs::write(a.root().join("Plan.md"), "line one\nline two\n").unwrap();
    a.sync().unwrap();
    let mut b = device(&d, "b", &s);
    b.sync().unwrap();
    fs::write(a.root().join("Plan.md"), "line one EDIT-A\nline two\n").unwrap();
    fs::write(b.root().join("Plan.md"), "line one\nline two EDIT-B\n").unwrap();
    let a_root = a.root().to_path_buf();
    drop(a);
    let bdb = d.path().join("b.db");
    let broot = d.path().join("b");
    let url = s.url();
    drop(b);
    let mut a = Engine::new(
        &a_root,
        Store::open(&d.path().join("a.db")).unwrap(),
        BeforePut {
            inner: client(&s),
            hook: Some(move || {
                let mut b = Engine::new(
                    &broot,
                    Store::open(&bdb).unwrap(),
                    WebDav::new(&url, "kit", "app-pass-1"),
                );
                assert_eq!(b.sync().unwrap().uploaded, vec!["Plan.md"]);
            }),
        },
    );
    a.sync().unwrap();
    let mut b = device(&d, "b", &s);
    b.sync().unwrap();
    // The two edits clash on neighboring lines, so both versions are kept on both devices.
    let texts = |root: &std::path::Path| {
        let mut t: Vec<String> = fs::read_dir(root)
            .unwrap()
            .flatten()
            .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
            .map(|e| fs::read_to_string(e.path()).unwrap())
            .collect();
        t.sort();
        t
    };
    let both = vec![
        "line one\nline two EDIT-B\n".to_string(),
        "line one EDIT-A\nline two\n".to_string(),
    ];
    assert_eq!(texts(&a_root), both);
    assert_eq!(texts(b.root()), both);
}

// A reply that refuses one entry's properties.

#[test]
fn a_file_whose_properties_are_refused_is_not_trashed() {
    let (d, s) = server();
    let mut a = device(&d, "a", &s);
    fs::write(a.root().join("Plan.md"), "plan\n").unwrap();
    fs::write(a.root().join("Ideas.md"), "ideas\n").unwrap();
    a.sync().unwrap();
    *s.odd.refuse_entry.lock().unwrap() = Some("Plan.md".into());
    let r = a.sync().unwrap();
    assert!(r.trashed.is_empty() && r.downloaded.is_empty(), "{r:?}");
    assert_eq!(r.failed.len(), 1, "{r:?}");
    assert!(a.root().join("Plan.md").exists());
}

// GET replies whose ETag differs in form from the listing's.

#[test]
fn edits_go_up_behind_a_proxy_that_marks_etags_gzip() {
    let (d, s) = server();
    s.odd.gzip_etag.store(true, Ordering::SeqCst);
    let mut a = device(&d, "a", &s);
    let mut b = device(&d, "b", &s);
    fs::write(a.root().join("Plan.md"), "plan\n").unwrap();
    fs::write(a.root().join("Gone.md"), "gone\n").unwrap();
    a.sync().unwrap();
    assert_eq!(b.sync().unwrap().downloaded.len(), 2);
    fs::write(b.root().join("Plan.md"), "plan edited on b\n").unwrap();
    fs::remove_file(b.root().join("Gone.md")).unwrap();
    let r = b.sync().unwrap();
    assert!(r.failed.is_empty(), "{r:?}");
    assert_eq!(r.uploaded, vec!["Plan.md"]);
    assert_eq!(r.deleted_remote, vec!["Gone.md"]);
    assert_eq!(b.sync().unwrap(), notes_sync::Report::default());
    assert!(b.pending().unwrap().is_empty());
    assert!(!b.root().join("Gone.md").exists());
    a.sync().unwrap();
    assert_eq!(
        fs::read_to_string(a.root().join("Plan.md")).unwrap(),
        "plan edited on b\n"
    );
    assert!(!a.root().join("Gone.md").exists());
}

// A server without MOVE still deletes.

#[test]
fn deletions_go_to_the_server_trash_or_are_deleted_where_move_is_refused() {
    let (d, s) = server();
    let mut a = device(&d, "a", &s);
    for n in ["One", "Two", "Three", "Four"] {
        fs::write(a.root().join(format!("{n}.md")), format!("{n}\n")).unwrap();
    }
    a.sync().unwrap();
    fs::remove_file(a.root().join("One.md")).unwrap();
    assert_eq!(a.sync().unwrap().deleted_remote, vec!["One.md"]);
    let trash = s.root.join(".notes-trash");
    let kept: Vec<_> = fs::read_dir(&trash)
        .unwrap()
        .flatten()
        .map(|e| fs::read_to_string(e.path().join("One.md")).unwrap())
        .collect();
    assert_eq!(kept, vec!["One\n"]);
    assert!(!s.root.join("One.md").exists());

    // A server that answers a missing destination folder with 403, as rclone does.
    s.odd
        .move_parent_403
        .store(true, std::sync::atomic::Ordering::SeqCst);
    fs::remove_file(a.root().join("Three.md")).unwrap();
    assert_eq!(a.sync().unwrap().deleted_remote, vec!["Three.md"]);
    assert_eq!(fs::read_dir(&trash).unwrap().count(), 2);

    s.odd
        .no_move
        .store(true, std::sync::atomic::Ordering::SeqCst);
    fs::remove_file(a.root().join("Two.md")).unwrap();
    assert_eq!(a.sync().unwrap().deleted_remote, vec!["Two.md"]);
    assert!(!s.root.join("Two.md").exists());
    assert!(s.root.join("Four.md").exists());
}

// Apache's mod_dav.

#[test]
fn subfolders_redirects_and_young_revisions_on_apache_still_sync() {
    let (d, s) = server();
    s.odd
        .apache
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let mut a = device(&d, "a", &s);
    let mut b = device(&d, "b", &s);
    fs::create_dir_all(a.root().join("Work")).unwrap();
    fs::write(a.root().join("Work/Plan.md"), "one\n").unwrap();
    fs::write(a.root().join("Old.md"), "old\n").unwrap();
    fs::write(a.root().join("Name.md"), "name\n").unwrap();
    let r = a.sync().unwrap();
    assert!(r.failed.is_empty(), "{r:?}");
    let r = b.sync().unwrap();
    assert_eq!(r.downloaded.len(), 3, "{r:?}");
    // At once, while the server's revisions of these files are still weak.
    fs::write(a.root().join("Work/Plan.md"), "one\ntwo\n").unwrap();
    fs::write(a.root().join("Old.md"), "older\n").unwrap();
    let r = a.sync().unwrap();
    assert_eq!(r.uploaded, vec!["Old.md", "Work/Plan.md"], "{r:?}");
    assert!(r.failed.is_empty(), "{r:?}");
    fs::remove_file(a.root().join("Old.md")).unwrap();
    fs::rename(a.root().join("Name.md"), a.root().join("Renamed.md")).unwrap();
    let r = a.sync().unwrap();
    assert_eq!(r.deleted_remote, vec!["Old.md"], "{r:?}");
    assert_eq!(r.renamed.len(), 1, "{r:?}");
    assert!(r.failed.is_empty(), "{r:?}");
    assert!(s.root.join(".notes-trash").is_dir());
    assert!(!s.root.join("Old.md").exists());
    let r = b.sync().unwrap();
    assert!(r.failed.is_empty(), "{r:?}");
    assert_eq!(
        fs::read(b.root().join("Work/Plan.md")).unwrap(),
        b"one\ntwo\n"
    );
    assert!(b.root().join("Renamed.md").exists() && !b.root().join("Old.md").exists());
}

// A server that ignores conditions and writes uploads straight into the file (rclone 1.60).

fn long_text() -> String {
    (0..200).map(|i| format!("- [ ] item {i:03}\n")).collect()
}

/// Two synced devices with one long note on such a server.
fn naive_pair() -> (tempfile::TempDir, DavServer, Engine<WebDav>, Engine<WebDav>) {
    let (d, s) = server();
    s.odd
        .ignore_conditions
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let mut a = device(&d, "a", &s);
    let mut b = device(&d, "b", &s);
    fs::write(a.root().join("Long.md"), long_text()).unwrap();
    a.sync().unwrap();
    b.sync().unwrap();
    (d, s, a, b)
}

/// The names in a vault or server folder, without dot files.
fn names(dir: &std::path::Path) -> Vec<String> {
    let mut n: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.'))
        .collect();
    n.sort();
    n
}

#[test]
fn an_interrupted_upload_cuts_no_note_short() {
    let (_d, s, mut a, mut b) = naive_pair();
    let edited = long_text().replace("item 001", "item EDITED");
    fs::write(a.root().join("Long.md"), &edited).unwrap();
    fs::write(a.root().join("New.md"), long_text()).unwrap();
    for _ in 0..2 {
        *s.odd.cut_put.lock().unwrap() = Some(1000);
        a.sync().unwrap_err();
        // The other device syncing in between sees whole notes only.
        b.sync().unwrap();
        assert_eq!(
            fs::read_to_string(b.root().join("Long.md")).unwrap().len(),
            long_text().len()
        );
    }
    a.sync().unwrap();
    b.sync().unwrap();
    for root in [a.root(), b.root(), s.root.as_path()] {
        assert_eq!(names(root), vec!["Long.md", "New.md"]);
        assert_eq!(fs::read_to_string(root.join("Long.md")).unwrap(), edited);
        assert_eq!(
            fs::read_to_string(root.join("New.md")).unwrap(),
            long_text()
        );
    }
}

#[test]
fn a_full_server_keeps_the_version_it_had() {
    let (_d, s, mut a, mut b) = naive_pair();
    *s.odd.room.lock().unwrap() = Some(long_text().len());
    let longer = format!("{}one more\n", long_text());
    fs::write(a.root().join("Long.md"), &longer).unwrap();
    for _ in 0..2 {
        let r = a.sync().unwrap();
        assert_eq!(r.failed.len(), 1, "{r:?}");
        assert_eq!(
            fs::read_to_string(s.root.join("Long.md")).unwrap(),
            long_text()
        );
        b.sync().unwrap();
        assert_eq!(
            fs::read_to_string(b.root().join("Long.md")).unwrap(),
            long_text()
        );
    }
    assert_eq!(
        fs::read_to_string(a.root().join("Long.md")).unwrap(),
        longer
    );
}

/// Waits until a new second has just begun.
fn start_of_a_second() {
    let into = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .subsec_millis();
    std::thread::sleep(std::time::Duration::from_millis(u64::from(1010 - into)));
}

#[test]
fn an_overwrite_gets_a_new_revision_where_one_second_has_one() {
    let (d, s) = server();
    s.odd.etag_by_second.store(true, Ordering::SeqCst);
    let mut c = client(&s);
    c.folder_etags = true;
    start_of_a_second();
    let first = c.put("Plan.md", b"- [ ] tent\n", &Cond::Absent).unwrap();
    let second = c
        .put("Plan.md", b"- [x] tent\n", &Cond::Match(first.clone()))
        .unwrap();
    assert_ne!(first, second);
    // A device that still has the first revision is refused.
    assert_eq!(
        c.put("Plan.md", b"- [ ] stove\n", &Cond::Match(first)),
        Err(Error::Changed)
    );

    // Another program's save in the same second keeps the revision; the size gives it away.
    let mut a = device(&d, "a", &s);
    a.sync().unwrap();
    let served = s.root.join("Plan.md");
    let when = fs::metadata(&served).unwrap().modified().unwrap();
    fs::write(&served, "- [x] tent\nfrom the web\n").unwrap();
    let f = fs::File::options().write(true).open(&served).unwrap();
    f.set_modified(when).unwrap();
    assert_eq!(a.sync().unwrap().downloaded, ["Plan.md"]);
}

#[test]
fn any_nextcloud_address_a_person_has_leads_to_a_folder() {
    let (_d, s) = server();
    s.odd.nextcloud.store(true, Ordering::SeqCst);
    fs::create_dir_all(s.root.join("Work/My notes")).unwrap();
    let host = format!("http://127.0.0.1:{}", s.port);
    let files = format!("{host}/remote.php/dav/files/kit");
    for (typed, folder) in [
        ("", "Notes"),
        ("/", "Notes"),
        ("/login", "Notes"),
        ("/apps/files/files", "Notes"),
        ("/apps/files/files/12?dir=/", "Notes"),
        ("/index.php/apps/notes/", "Notes"),
        (
            "/apps/files/files/7?dir=/Work/My%20notes",
            "Work/My%20notes",
        ),
        ("/remote.php/dav/", "Notes"),
        ("/remote.php/dav/files/kit/", "Notes"),
        ("/remote.php/webdav/", "Notes"),
        ("/remote.php/webdav/Work", "Work"),
        ("/remote.php/dav/files/kit/Work", "Work"),
    ] {
        let got = connect(&format!("{host}{typed}"), "kit", "app-pass-1");
        assert_eq!(got, Ok(format!("{files}/{folder}")), "{typed}");
    }
    assert!(s.root.join("Notes").is_dir());
    assert_eq!(connect(&host, "kit", "wrong"), Err(Error::Auth));
    // A folder the browser showed is never made: a mistyped one is an error.
    let gone = format!("{host}/apps/files/files?dir=/Nowhere");
    assert!(connect(&gone, "kit", "app-pass-1").is_err());
    assert!(!s.root.join("Nowhere").exists());
}

#[test]
fn an_address_of_another_kind_is_never_replaced_by_the_notes_folder() {
    let (_d, s) = server();
    s.odd.nextcloud.store(true, Ordering::SeqCst);
    fs::create_dir_all(s.root.join("Work")).unwrap();
    let host = format!("http://127.0.0.1:{}", s.port);
    for path in [
        "/remote.php/dav/spaces/abc/Work",
        "/remote.php/dav/public-files/tok/Work",
        "/remote.php/dav/calendars/kit",
        "/remote.php/dav/principals/users/kit",
    ] {
        let got = connect(&format!("{host}{path}"), "kit", "app-pass-1");
        // The stand-in has no such folder, so it is an error; a server that has one gets the
        // address as typed.
        assert!(got.is_err(), "{path}: {got:?}");
    }
    assert!(!s.root.join("Notes").exists());
}

#[test]
fn a_redirect_to_another_host_is_not_followed() {
    use std::io::{Read, Write};
    let other = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = other.local_addr().unwrap().port();
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let seen = asked.clone();
    std::thread::spawn(move || {
        for mut c in other.incoming().flatten() {
            seen.store(true, Ordering::SeqCst);
            let _ = c.read(&mut [0; 4096]);
            let _ = c.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Length: 14\r\nConnection: close\r\n\r\nPlease sign in",
            );
        }
    });
    let (_d, s) = server();
    let mut c = client(&s);
    c.put("Plan.md", b"plan\n", &Cond::Absent).unwrap();
    *s.odd.redirect_get.lock().unwrap() = Some(format!("http://localhost:{port}/login"));
    let got = c.get("Plan.md");
    assert!(matches!(got, Err(Error::Other(_))), "{got:?}");
    assert!(!asked.load(Ordering::SeqCst));
}
