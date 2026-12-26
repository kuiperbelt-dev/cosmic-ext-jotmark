//! The WebDAV provider against a local test server on 127.0.0.1 with a temp folder.

mod davserver;
mod sim;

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
fn an_unchanged_tree_is_one_request_when_folder_etags_cover_it() {
    let (_d, s) = server();
    let mut c = client(&s);
    c.folder_etags = true;
    c.put("A/B/n.md", b"n", &Cond::Absent).unwrap();
    let token = c.list(None).unwrap().unwrap().token;
    assert!(token.is_some());
    let before = s.requests.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(c.list(token.as_deref()).unwrap(), None);
    assert_eq!(
        s.requests.load(std::sync::atomic::Ordering::SeqCst) - before,
        1
    );
    fs::write(s.root.join("A/B/n.md"), "changed").unwrap();
    assert!(c.list(token.as_deref()).unwrap().is_some());
    // A generic server's folder ETags are not trusted.
    c.folder_etags = false;
    let l = c.list(None).unwrap().unwrap();
    assert_eq!(l.token, None);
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

#[test]
fn two_devices_at_random_over_webdav_lose_no_text() {
    let mut totals = sim::Totals::default();
    for seed in 1..=25u64 {
        let (_d, s) = server();
        let url = s.url();
        let s = std::sync::Arc::new(s);
        let (s1, s2) = (s.clone(), s.clone());
        totals.add(sim::run(
            seed,
            40,
            || WebDav::new(&url, "kit", "app-pass-1"),
            move |n| s1.drop_request(n),
            move || s2.clear_drop(),
        ));
    }
    eprintln!("{totals:?}");
    assert!(totals.merged + totals.conflicts > 10, "{totals:?}");
    assert!(totals.dropped > 5, "{totals:?}");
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

// C3a: a reverse proxy that serves the folder under another path.

#[test]
fn hrefs_under_a_proxied_path_still_list_every_file() {
    let (d, s) = server();
    *s.odd.href_prefix.lock().unwrap() = Some("/backend/vault/".into());
    let c = client(&s);
    c.check().unwrap();
    let mut a = device(&d, "a", &s);
    fs::write(a.root().join("Groceries.md"), "milk\n").unwrap();
    fs::write(a.root().join("Trip.md"), "pack\n").unwrap();
    assert_eq!(a.sync().unwrap().uploaded.len(), 2);
    let r = a.sync().unwrap();
    assert!(r.trashed.is_empty(), "{r:?}");
    assert!(a.root().join("Groceries.md").exists());
    let mut c = client(&s);
    let names: Vec<String> = c.list(None).unwrap().unwrap().files.into_keys().collect();
    assert_eq!(names, vec!["Groceries.md", "Trip.md"]);
}

// H1: a server that ignores If-Match.

#[test]
fn a_server_that_ignores_conditions_is_found_out() {
    let (_d, s) = server();
    let mut c = client(&s);
    assert_eq!(c.probe_conditions(), Ok(true));
    s.odd
        .ignore_conditions
        .store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(c.probe_conditions(), Ok(false));
    // The probe leaves nothing behind.
    assert!(!s.root.join(".notes-probe").exists());
}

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

// H2: one file the server forbids.

#[test]
fn a_forbidden_file_is_that_file_not_the_sign_in() {
    let (d, s) = server();
    *s.odd.refuse_put.lock().unwrap() = Some(("Locked.md".into(), 403));
    let mut a = device(&d, "a", &s);
    fs::write(a.root().join("Locked.md"), "locked\n").unwrap();
    fs::write(a.root().join("Open.md"), "open\n").unwrap();
    let r = a.sync().unwrap();
    assert_eq!(r.uploaded, vec!["Open.md"]);
    assert_eq!(
        r.failed,
        vec![("Locked.md".to_string(), "server error: PUT 403".to_string())]
    );
}

// A GET whose reply has no ETag.

#[test]
fn a_get_without_an_etag_pairs_the_content_with_its_own_revision() {
    let (_d, s) = server();
    let mut c = client(&s);
    c.put("Plan.md", b"mine\n", &Cond::Absent).unwrap();
    s.odd
        .no_get_etag
        .store(true, std::sync::atomic::Ordering::SeqCst);
    *s.odd.write_before_propfind.lock().unwrap() =
        Some(("Plan.md".into(), b"other device edit\n".to_vec()));
    let (data, etag) = c.get("Plan.md").unwrap();
    // The server's ETag is the first 16 hex digits of the content's SHA-256.
    let of_data = format!("\"{}\"", &notes_sync::engine::hash(&data)[..16]);
    assert_eq!(etag, of_data, "{}", String::from_utf8_lossy(&data));
}

// A reply that refuses one entry's properties.

fn work_folder_refused(how: davserver::Refused) {
    let (d, s) = server();
    let mut a = device(&d, "a", &s);
    for i in 0..10 {
        fs::write(a.root().join(format!("N{i}.md")), format!("n{i}\n")).unwrap();
    }
    fs::create_dir_all(a.root().join("Work")).unwrap();
    fs::write(a.root().join("Work/W0.md"), "w0\n").unwrap();
    fs::write(a.root().join("Work/W1.md"), "w1\n").unwrap();
    assert_eq!(a.sync().unwrap().uploaded.len(), 12);
    *s.odd.refuse_entry.lock().unwrap() = Some(("Work".into(), how));
    let r = a.sync().unwrap();
    assert!(r.trashed.is_empty(), "{r:?}");
    assert_eq!(r.failed.len(), 1, "{r:?}");
    assert_eq!(r.failed[0].0, "Work");
    assert_eq!(
        fs::read_to_string(a.root().join("Work/W1.md")).unwrap(),
        "w1\n"
    );
}

#[test]
fn a_folder_whose_properties_are_refused_is_not_taken_for_a_file() {
    work_folder_refused(davserver::Refused::Props);
}

#[test]
fn a_folder_entry_refused_as_a_whole_is_not_taken_for_a_file() {
    work_folder_refused(davserver::Refused::Entry);
}

#[test]
fn a_file_whose_properties_are_refused_is_not_trashed() {
    let (d, s) = server();
    let mut a = device(&d, "a", &s);
    fs::write(a.root().join("Plan.md"), "plan\n").unwrap();
    fs::write(a.root().join("Ideas.md"), "ideas\n").unwrap();
    a.sync().unwrap();
    *s.odd.refuse_entry.lock().unwrap() = Some(("Plan.md".into(), davserver::Refused::Props));
    let r = a.sync().unwrap();
    assert!(r.trashed.is_empty() && r.downloaded.is_empty(), "{r:?}");
    assert_eq!(r.failed.len(), 1, "{r:?}");
    assert!(a.root().join("Plan.md").exists());
}

// GET replies whose ETag differs in form from the listing's.

fn two_devices_behind(odd: davserver::GetEtag) {
    let (d, s) = server();
    *s.odd.get_etag.lock().unwrap() = Some(odd);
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

#[test]
fn edits_go_up_behind_a_proxy_that_marks_etags_gzip() {
    two_devices_behind(davserver::GetEtag::Gzip);
}

#[test]
fn edits_go_up_behind_a_proxy_that_makes_etags_weak() {
    two_devices_behind(davserver::GetEtag::Weak);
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

#[test]
fn a_rename_goes_up_behind_a_proxy_that_marks_etags_gzip() {
    let (d, s) = server();
    *s.odd.get_etag.lock().unwrap() = Some(davserver::GetEtag::Gzip);
    let mut a = device(&d, "a", &s);
    let mut b = device(&d, "b", &s);
    fs::write(a.root().join("Plan.md"), "plan\n").unwrap();
    a.sync().unwrap();
    b.sync().unwrap();
    fs::rename(b.root().join("Plan.md"), b.root().join("Garden plan.md")).unwrap();
    let r = b.sync().unwrap();
    assert_eq!(
        r.renamed,
        vec![("Plan.md".to_string(), "Garden plan.md".to_string())],
        "{r:?}"
    );
    assert!(s.root.join("Garden plan.md").exists());
    assert!(!s.root.join("Plan.md").exists());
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
    let (_d, s) = server();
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
}

#[test]
fn a_server_in_maintenance_or_turning_requests_away_counts_as_unreachable() {
    let (_d, s) = server();
    let mut c = client(&s);
    c.put("Plan.md", b"one\n", &Cond::Absent).unwrap();
    let maintenance = "<d:error xmlns:d=\"DAV:\" xmlns:s=\"http://sabredav.org/ns\">\
        <s:exception>OCA\\DAV\\Exception\\ServerMaintenanceMode</s:exception></d:error>";
    for (status, body) in [(503, maintenance), (429, "")] {
        *s.odd.closed.lock().unwrap() = Some((status, body.to_string()));
        assert!(matches!(c.check(), Err(Error::Offline(_))), "{status}");
        assert!(
            matches!(c.get("Plan.md"), Err(Error::Offline(_))),
            "{status}"
        );
    }
    // Any other 503, such as one folder whose storage is away, is that request's own error.
    *s.odd.closed.lock().unwrap() = Some((503, "storage not available".into()));
    assert!(matches!(c.get("Plan.md"), Err(Error::Other(_))));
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
fn another_webdav_server_is_taken_at_its_word() {
    let (_d, s) = server();
    assert_eq!(connect(&s.url(), "kit", "app-pass-1"), Ok(s.url()));
    let nowhere = format!("http://127.0.0.1:{}/elsewhere", s.port);
    assert_eq!(connect(&nowhere, "kit", "app-pass-1"), Err(Error::NotFound));
}

#[test]
fn an_overwrite_gets_a_new_revision_whatever_the_date_header_says() {
    for skew in [1, 2, -1, -2, i64::MIN] {
        let (_d, s) = server();
        s.odd.etag_by_second.store(true, Ordering::SeqCst);
        s.odd.date_skew.store(skew, Ordering::SeqCst);
        let mut c = client(&s);
        c.folder_etags = true;
        start_of_a_second();
        let first = c.put("Plan.md", b"- [ ] tent\n", &Cond::Absent).unwrap();
        let second = c
            .put("Plan.md", b"- [x] tent\n", &Cond::Match(first.clone()))
            .unwrap();
        assert_ne!(first, second, "skew {skew}");
        assert_eq!(
            c.put("Plan.md", b"- [ ] stove\n", &Cond::Match(first)),
            Err(Error::Changed),
            "skew {skew}"
        );
    }
}

/// With the probe's write refused, each write checks first and goes up beside the file, then moves
/// over it.
#[test]
fn an_overwrite_gets_a_new_revision_when_conditions_are_checked_first() {
    for skew in [0, -2] {
        let (_d, s) = server();
        s.odd.etag_by_second.store(true, Ordering::SeqCst);
        s.odd.date_skew.store(skew, Ordering::SeqCst);
        let mut c = client(&s);
        c.folder_etags = true;
        c.check_conditions_first(true);
        start_of_a_second();
        let first = c.put("Plan.md", b"one\n", &Cond::Absent).unwrap();
        let second = c
            .put("Plan.md", b"two\n", &Cond::Match(first.clone()))
            .unwrap();
        assert_ne!(first, second, "skew {skew}");
    }
}

#[test]
fn two_devices_lose_no_line_to_a_server_clock_that_is_behind() {
    let (d, s) = server();
    s.odd.etag_by_second.store(true, Ordering::SeqCst);
    s.odd.date_skew.store(-1, Ordering::SeqCst);
    let nextcloud = || {
        let mut c = client(&s);
        c.folder_etags = true;
        c
    };
    let device = |name: &str| {
        let root = d.path().join(name);
        fs::create_dir_all(&root).unwrap();
        let store = Store::open(&d.path().join(format!("{name}.db"))).unwrap();
        Engine::new(&root, store, nextcloud())
    };
    let (mut a, mut b) = (device("a"), device("b"));
    fs::write(a.root().join("Plan.md"), "start\n").unwrap();
    a.sync().unwrap();
    b.sync().unwrap();
    let mut added = Vec::new();
    for i in 0..3 {
        start_of_a_second();
        for (n, e) in [("a", &mut a), ("b", &mut b)] {
            e.sync().unwrap();
            let f = e.root().join("Plan.md");
            let line = format!("{n}{i}");
            fs::write(&f, format!("{}{line}\n", fs::read_to_string(&f).unwrap())).unwrap();
            e.sync().unwrap();
            added.push(line);
        }
    }
    for _ in 0..2 {
        a.sync().unwrap();
        b.sync().unwrap();
    }
    // A clash keeps the other version in a copy, so every line is in some file.
    let text: String = names(&s.root)
        .iter()
        .map(|n| fs::read_to_string(s.root.join(n)).unwrap())
        .collect();
    for line in added {
        assert!(text.lines().any(|l| l == line), "{line} in {text}");
    }
}

#[test]
fn another_programs_save_in_the_same_second_is_seen_when_the_size_differs() {
    let (d, s) = server();
    s.odd.etag_by_second.store(true, Ordering::SeqCst);
    let mut a = device(&d, "a", &s);
    fs::write(a.root().join("Plan.md"), "one\n").unwrap();
    a.sync().unwrap();
    let served = s.root.join("Plan.md");
    let when = fs::metadata(&served).unwrap().modified().unwrap();
    fs::write(&served, "one\nfrom the web\n").unwrap();
    let f = fs::File::options().write(true).open(&served).unwrap();
    f.set_modified(when).unwrap();

    let r = a.sync().unwrap();
    assert_eq!(r.downloaded, ["Plan.md"], "{r:?}");
    assert_eq!(
        fs::read_to_string(a.root().join("Plan.md")).unwrap(),
        "one\nfrom the web\n"
    );
    let r = a.sync().unwrap();
    assert!(r.downloaded.is_empty() && r.uploaded.is_empty(), "{r:?}");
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
