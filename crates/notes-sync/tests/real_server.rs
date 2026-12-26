//! The sync engine against a real WebDAV server: two devices, made-up notes, and both devices and
//! the server compared after each scenario. `tools/real-servers.sh` starts local servers and runs
//! this; against any other server, set the variables and run it with `--ignored`:
//!
//! - `NOTES_SYNC_URL`, `NOTES_SYNC_USER`, `NOTES_SYNC_PASSWORD`: an existing folder, used only
//!   through a new subfolder that is deleted afterwards. The password is never printed.
//! - `NOTES_SYNC_SERVER_DIR`: the same folder on disk, when the server is local.
//! - `NOTES_SYNC_SMALL_URL`: a folder with about 1 MB of room, for the full-disk scenario.
//! - `NOTES_SYNC_ONLY`: run only the scenarios whose name holds this.
//! - `NOTES_SYNC_SKIP`: names, separated by commas, of scenarios this server cannot take. They
//!   are listed as not run; without this they fail.
//!
//! Breaking a connection in the middle ("cut", "lost replies", "random runs") needs a plain
//! `http://` address.

mod realsrv;
mod sim;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use notes_sync::engine::Error;
use notes_sync::provider::Error as Remote;
use notes_sync::webdav::{WebDav, has_userinfo, is_plain_http};
use notes_sync::{Engine, Provider, Report, Store};
use realsrv::proxy::Proxy;

type Files = BTreeMap<String, Vec<u8>>;
type Scenario = (&'static str, fn(&Server));

struct Server {
    /// The folder to work in, ending in `/`, through the proxy where there is one.
    url: String,
    user: String,
    password: String,
    dir: Option<PathBuf>,
    proxy: Option<Proxy>,
    /// The name of this run's subfolder.
    run: String,
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn need(name: &str) -> String {
    env(name).unwrap_or_else(|| panic!("{name} is not set; see the top of this file"))
}

/// The folder URL through a proxy on this computer, and the proxy, for a plain http address.
fn behind_proxy(url: &str) -> (String, Option<Proxy>) {
    let url = format!("{}/", url.trim_end_matches('/'));
    let Some(rest) = url.strip_prefix("http://") else {
        return (url, None);
    };
    assert!(!is_plain_http(&url), "plain http only to this computer");
    let (host, path) = rest.split_once('/').unwrap();
    let proxy = Proxy::start(host.to_string());
    (
        format!("http://127.0.0.1:{}/{path}", proxy.port),
        Some(proxy),
    )
}

impl Server {
    fn from_env() -> Server {
        let url = need("NOTES_SYNC_URL");
        assert!(!has_userinfo(&url), "no user name or password in the URL");
        let (url, proxy) = behind_proxy(&url);
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let s = Server {
            url,
            user: need("NOTES_SYNC_USER"),
            password: need("NOTES_SYNC_PASSWORD"),
            dir: env("NOTES_SYNC_SERVER_DIR").map(PathBuf::from),
            proxy,
            run: format!("notes-test-{}-{}", std::process::id(), stamp.as_secs()),
        };
        s.ok("MKCOL", &s.run, &[], &[201]);
        s
    }

    fn proxy(&self) -> &Proxy {
        self.proxy
            .as_ref()
            .expect("breaking a connection needs a plain http address: not tested")
    }

    /// One request below the folder, with the status and the reply's headers.
    fn raw(&self, method: &str, rel: &str, headers: &[(&str, &str)], body: &[u8]) -> Reply {
        raw(
            &format!("{}{}", self.url, encode(rel)),
            (&self.user, &self.password),
            method,
            headers,
            body,
        )
    }

    fn ok(&self, method: &str, rel: &str, headers: &[(&str, &str)], want: &[u16]) {
        let r = self.raw(method, rel, headers, &[]);
        assert!(want.contains(&r.status), "{method} {rel}: {}", r.status);
    }

    fn move_folder(&self, from: &str, to: &str) {
        let dest = format!("{}{}/", self.url, encode(to));
        self.ok(
            "MOVE",
            &format!("{from}/"),
            &[("Destination", &dest), ("Overwrite", "F")],
            &[201, 204],
        );
    }

    /// A new folder for a scenario, as a path below the server's folder.
    fn folder(&self, name: &str) -> String {
        let rel = format!("{}/{name}", self.run);
        self.ok("MKCOL", &rel, &[], &[201]);
        rel
    }

    fn client_url(&self, folder: &str) -> String {
        format!("{}{}", self.url, encode(folder))
    }

    fn client(&self, folder: &str) -> WebDav {
        let mut c = WebDav::new(&self.client_url(folder), &self.user, &self.password);
        // As the app sets it for a Nextcloud address.
        c.folder_etags = self.url.contains("/remote.php/");
        c
    }

    /// The synced files on the server, read from its disk when it is at hand.
    fn files(&self, folder: &str) -> Files {
        if let Some(d) = &self.dir {
            return files_below(&d.join(folder));
        }
        let mut c = self.client(folder);
        let listing = c.list(None).unwrap().unwrap();
        assert!(listing.unlisted.is_empty(), "{:?}", listing.unlisted);
        listing
            .files
            .keys()
            .map(|p| (p.clone(), c.get(p).unwrap().0))
            .collect()
    }
}

struct Reply {
    status: u16,
    etag: Option<String>,
    body: String,
}

fn raw(
    url: &str,
    (user, password): (&str, &str),
    method: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> Reply {
    let agent = ureq::Agent::new_with_config(
        ureq::config::Config::builder()
            .http_status_as_error(false)
            .allow_non_standard_methods(true)
            // A redirect is one of the things to see.
            .max_redirects(0)
            .max_redirects_will_error(false)
            .proxy(None)
            .build(),
    );
    let auth = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{password}"));
    let mut req = ureq::http::Request::builder()
        .method(method)
        .uri(url)
        .header("Authorization", format!("Basic {auth}"));
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let mut resp = agent.run(req.body(body).unwrap()).unwrap();
    Reply {
        status: resp.status().as_u16(),
        etag: resp
            .headers()
            .get("ETag")
            .map(|v| v.to_str().unwrap().to_string()),
        body: resp.body_mut().read_to_string().unwrap_or_default(),
    }
}

fn encode(rel: &str) -> String {
    rel.split('/')
        .map(|s| {
            percent_encoding::utf8_percent_encode(s, percent_encoding::NON_ALPHANUMERIC).to_string()
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Every synced file below `dir`: no name starting with a dot.
fn files_below(dir: &Path) -> Files {
    fn walk(dir: &Path, rel: &str, out: &mut Files) {
        for e in fs::read_dir(dir).unwrap() {
            let e = e.unwrap();
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let r = format!("{rel}{name}");
            if e.file_type().unwrap().is_dir() {
                walk(&e.path(), &format!("{r}/"), out);
            } else {
                out.insert(r, fs::read(e.path()).unwrap());
            }
        }
    }
    let mut out = Files::new();
    walk(dir, "", &mut out);
    out
}

struct Device {
    _dir: tempfile::TempDir,
    root: PathBuf,
    engine: Engine<WebDav>,
}

impl Device {
    fn new(remote: WebDav) -> Device {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("vault");
        fs::create_dir_all(&root).unwrap();
        let store = Store::open(&dir.path().join("sync.db")).unwrap();
        Device {
            engine: Engine::new(&root, store, remote),
            root,
            _dir: dir,
        }
    }

    fn write(&self, rel: &str, data: impl AsRef<[u8]>) {
        let p = self.root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, data).unwrap();
    }

    fn remove(&self, rel: &str) {
        fs::remove_file(self.root.join(rel)).unwrap();
    }

    fn rename(&self, from: &str, to: &str) {
        let to = self.root.join(to);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::rename(self.root.join(from), to).unwrap();
    }

    fn files(&self) -> Files {
        files_below(&self.root)
    }

    /// One run in which every file synced.
    fn sync(&mut self) -> Report {
        let r = self.engine.sync().unwrap_or_else(|e| panic!("sync: {e}"));
        assert!(r.failed.is_empty(), "not synced: {:?}", r.failed);
        r
    }

    /// A run that says yes to the deletions it asks about.
    fn sync_yes(&mut self) -> Report {
        match self.engine.sync() {
            Err(Error::Deletions(d)) => {
                self.engine.allow_deletions(d);
                self.sync()
            }
            r => {
                let r = r.unwrap_or_else(|e| panic!("sync: {e}"));
                assert!(r.failed.is_empty(), "not synced: {:?}", r.failed);
                r
            }
        }
    }
}

fn text(files: &[(&str, &str)]) -> Files {
    files
        .iter()
        .map(|(p, t)| (p.to_string(), t.as_bytes().to_vec()))
        .collect()
}

/// The names that differ, without printing whole files.
/// Names compare in the composed Unicode form: Nextcloud stores every name that way, so the second
/// device gets it so.
fn composed(name: &str) -> String {
    icu_normalizer::ComposingNormalizerBorrowed::new_nfc()
        .normalize(name)
        .into_owned()
}

fn same(what: &str, got: &Files, want: &Files) {
    let by_form = |f: &Files| -> Files {
        let all: Files = f.iter().map(|(k, v)| (composed(k), v.clone())).collect();
        assert_eq!(all.len(), f.len(), "{what}: a name is there in two forms");
        all
    };
    let (got, want) = (&by_form(got), &by_form(want));
    let missing: Vec<_> = want.keys().filter(|k| !got.contains_key(*k)).collect();
    let extra: Vec<_> = got.keys().filter(|k| !want.contains_key(*k)).collect();
    let differ: Vec<String> = want
        .iter()
        .filter_map(|(k, v)| {
            let g = got.get(k)?;
            (g != v).then(|| format!("{k} ({} bytes, not {})", g.len(), v.len()))
        })
        .collect();
    assert!(
        missing.is_empty() && extra.is_empty() && differ.is_empty(),
        "{what}: missing {:?}, extra {:?}, differ {:?}",
        &missing[..missing.len().min(8)],
        &extra[..extra.len().min(8)],
        &differ[..differ.len().min(8)],
    );
}

/// Syncs until both devices are up to date, then checks that both and the server hold exactly
/// `want`, and that another run of each finds nothing to do.
fn settled(s: &Server, folder: &str, a: &mut Device, b: &mut Device, want: &Files) {
    a.sync();
    b.sync();
    a.sync();
    same("device A", &a.files(), want);
    same("device B", &b.files(), want);
    same("server", &s.files(folder), want);
    for (name, d) in [("A", a), ("B", b)] {
        let r = d.sync();
        assert!(r.is_empty(), "device {name} is not at rest: {r:?}");
    }
}

fn pair(s: &Server, name: &str) -> (String, Device, Device) {
    let f = s.folder(name);
    let (a, b) = (Device::new(s.client(&f)), Device::new(s.client(&f)));
    (f, a, b)
}

/// Bytes that do not compress and are not text.
fn picture(seed: u64, len: usize) -> Vec<u8> {
    let mut r = sim::Rng::new(seed);
    let mut out = vec![0x89, b'P', b'N', b'G', 0, 0xff];
    out.extend((out.len()..len).map(|_| r.below(256) as u8));
    out
}

/// Numbered lines, about 24 bytes each.
fn long_note(lines: usize) -> String {
    (0..lines)
        .map(|i| format!("- [ ] made-up item {i:05}\n"))
        .collect()
}

fn files_and_pictures(s: &Server) {
    let (f, mut a, mut b) = pair(s, "basic");
    let mut want = text(&[
        ("Groceries.md", "milk\n"),
        ("Work/Plan.md", "# Plan\n"),
        ("Work/Old.md", "old\n"),
        ("Empty.md", ""),
    ]);
    want.insert("attachments/photo.png".into(), picture(1, 200_000));
    for (p, d) in &want {
        a.write(p, d);
    }
    settled(s, &f, &mut a, &mut b, &want);

    // Edit, rename, move, delete and a changed picture, one after another without a pause.
    b.write("Groceries.md", "milk\neggs\n");
    b.rename("Work/Plan.md", "Work/Plan 2027.md");
    b.rename("Work/Old.md", "Archive/2026/Old.md");
    b.remove("Empty.md");
    b.write("attachments/photo.png", picture(2, 150_000));
    want = text(&[
        ("Groceries.md", "milk\neggs\n"),
        ("Work/Plan 2027.md", "# Plan\n"),
        ("Archive/2026/Old.md", "old\n"),
    ]);
    want.insert("attachments/photo.png".into(), picture(2, 150_000));
    settled(s, &f, &mut b, &mut a, &want);

    for i in 0..5 {
        a.write("Groceries.md", format!("round {i}\n"));
        a.sync();
        b.sync();
        assert_eq!(b.files()["Groceries.md"], format!("round {i}\n").as_bytes());
    }
}

const NAMES: &[&str] = &[
    "Über Äpfel.md",
    "Straße 12.md",
    "Hash # tag.md",
    "100% sure.md",
    "Literal %20 name.md",
    "Party 🎉 plan.md",
    "A & B + C = D; E.md",
    "Question? [yes] {no}.md",
    "It's \"quoted\" <here>.md",
    "Back`tick^ and|pipe.md",
    "colon: and, comma @ $5 !.md",
    "  spaces  at both ends .md",
    "Ordner mit # und %/Unter Ordner 🎈/Zettel ü.md",
    "Cafe\u{301} decomposed.md",
    "日本語のメモ.md",
];

fn awkward_names(s: &Server) {
    let (f, mut a, mut b) = pair(s, "names");
    let mut want = Files::new();
    for (i, n) in NAMES.iter().enumerate() {
        a.write(n, format!("note {i}\n"));
        want.insert(n.to_string(), format!("note {i}\n").into_bytes());
    }
    settled(s, &f, &mut a, &mut b, &want);
    for (i, n) in NAMES.iter().enumerate() {
        // The form of the name the second device was given.
        let there = if b.files().contains_key(*n) {
            n.to_string()
        } else {
            composed(n)
        };
        b.write(&there, format!("note {i}\nedited\n"));
        want.insert(n.to_string(), format!("note {i}\nedited\n").into_bytes());
    }
    settled(s, &f, &mut b, &mut a, &want);
    // Every one renamed, then every one deleted.
    let moved: Files = want
        .iter()
        .map(|(n, d)| (format!("Neu # 🎉/{n}"), d.clone()))
        .collect();
    for n in want.keys() {
        a.rename(n, &format!("Neu # 🎉/{n}"));
    }
    a.sync();
    b.sync_yes();
    settled(s, &f, &mut a, &mut b, &moved);
    for n in moved.keys() {
        a.remove(n);
    }
    a.sync_yes();
    b.sync_yes();
    same("server", &s.files(&f), &Files::new());
    same("device B", &b.files(), &Files::new());
}

fn case_only_renames(s: &Server) {
    let (f, mut a, mut b) = pair(s, "case");
    a.write("shopping.md", "bread\n");
    a.write("work/notes.md", "n\n");
    a.write("work/other.md", "o\n");
    a.write("keep.md", "k\n");
    let want = text(&[
        ("shopping.md", "bread\n"),
        ("work/notes.md", "n\n"),
        ("work/other.md", "o\n"),
        ("keep.md", "k\n"),
    ]);
    settled(s, &f, &mut a, &mut b, &want);
    a.rename("shopping.md", "Shopping.md");
    a.rename("work", "Work");
    a.sync();
    b.sync_yes();
    let want = text(&[
        ("Shopping.md", "bread\n"),
        ("Work/notes.md", "n\n"),
        ("Work/other.md", "o\n"),
        ("keep.md", "k\n"),
    ]);
    settled(s, &f, &mut a, &mut b, &want);
    b.rename("Shopping.md", "SHOPPING.md");
    b.write("SHOPPING.md", "bread\nbutter\n");
    let mut want = want;
    want.remove("Shopping.md");
    want.insert("SHOPPING.md".into(), b"bread\nbutter\n".to_vec());
    settled(s, &f, &mut b, &mut a, &want);
    // Two names that differ only in case are two notes.
    a.write("twin.md", "lower\n");
    a.write("Twin.md", "upper\n");
    want.insert("twin.md".into(), b"lower\n".to_vec());
    want.insert("Twin.md".into(), b"upper\n".to_vec());
    settled(s, &f, &mut a, &mut b, &want);
}

fn both_change(s: &Server) {
    let (f, mut a, mut b) = pair(s, "both");
    let base = "# Trip\n\n- [ ] Tent\n- [ ] Stove\n\nLeave Friday\n";
    a.write("Merge.md", base);
    a.write("Same.md", "one line\n");
    a.write("pic.png", picture(3, 5000));
    a.sync();
    b.sync();
    a.write("Merge.md", base.replace("- [ ] Tent", "- [x] Tent"));
    b.write("Merge.md", base.replace("Friday", "Saturday"));
    a.write("Same.md", "from A\n");
    b.write("Same.md", "from B\n");
    a.write("pic.png", picture(4, 5000));
    b.write("pic.png", picture(5, 5000));
    a.write("New.md", "new on A\n");
    b.write("New.md", "new on B\n");
    a.sync();
    let r = b.sync();
    assert_eq!(r.merged, vec!["Merge.md"], "{r:?}");
    assert_eq!(r.conflicts.len(), 3, "{r:?}");
    a.sync();
    let got = a.files();
    same("device B", &b.files(), &got);
    same("server", &s.files(&f), &got);
    assert_eq!(
        String::from_utf8_lossy(&got["Merge.md"]),
        "# Trip\n\n- [x] Tent\n- [ ] Stove\n\nLeave Saturday\n"
    );
    // Each clash: the two versions, under the name and one copy of it.
    assert_eq!(got.len(), 7, "{:?}", got.keys());
    let versions = |start: &str| -> BTreeSet<Vec<u8>> {
        got.iter()
            .filter(|(p, _)| p.starts_with(start))
            .map(|(_, d)| d.clone())
            .collect()
    };
    let two = |x: &[u8], y: &[u8]| BTreeSet::from([x.to_vec(), y.to_vec()]);
    assert_eq!(versions("Same"), two(b"from A\n", b"from B\n"));
    assert_eq!(versions("New"), two(b"new on A\n", b"new on B\n"));
    assert_eq!(versions("pic"), two(&picture(4, 5000), &picture(5, 5000)));
    // Deleted on one, edited on the other: the edit survives.
    a.remove("Merge.md");
    b.write("Merge.md", "still wanted\n");
    b.remove("Same.md");
    a.write("Same.md", "kept by A\n");
    a.sync();
    b.sync();
    a.sync();
    assert_eq!(a.files()["Merge.md"], b"still wanted\n");
    assert_eq!(b.files()["Same.md"], b"kept by A\n");
    same("device B", &b.files(), &a.files());
    same("server", &s.files(&f), &a.files());
}

fn many_notes(s: &Server) {
    let (f, mut a, mut b) = pair(s, "many");
    let name = |i: usize| format!("Folder {:02}/Note {i:04}.md", i / 100);
    let mut want = Files::new();
    for i in 0..2000 {
        a.write(&name(i), format!("note number {i}\n"));
        want.insert(name(i), format!("note number {i}\n").into_bytes());
    }
    let t = Instant::now();
    assert_eq!(a.sync().uploaded.len(), 2000);
    eprintln!("  2000 up in {:.1?}", t.elapsed());
    let t = Instant::now();
    assert_eq!(b.sync().downloaded.len(), 2000);
    eprintln!("  2000 down in {:.1?}", t.elapsed());
    let t = Instant::now();
    assert!(a.sync().is_empty());
    eprintln!("  nothing to do in {:.1?}", t.elapsed());
    for i in 0..100 {
        let to = format!("Moved/Note {i:04}.md");
        a.rename(&name(i), &to);
        want.remove(&name(i));
        want.insert(to, format!("note number {i}\n").into_bytes());
        b.write(&name(1000 + i), format!("edited {i}\n"));
        want.insert(name(1000 + i), format!("edited {i}\n").into_bytes());
    }
    let r = a.sync();
    assert_eq!(r.renamed.len(), 100, "{} up", r.uploaded.len());
    b.sync_yes();
    settled(s, &f, &mut a, &mut b, &want);
}

fn delete_many(s: &Server) {
    let (f, mut a, mut b) = pair(s, "delete");
    let mut want = Files::new();
    for i in 0..80 {
        a.write(&format!("N{i:02}.md"), format!("n{i}\n"));
        want.insert(format!("N{i:02}.md"), format!("n{i}\n").into_bytes());
    }
    settled(s, &f, &mut a, &mut b, &want);
    for i in 0..60 {
        a.remove(&format!("N{i:02}.md"));
    }
    let Err(Error::Deletions(d)) = a.engine.sync() else {
        panic!("60 of 80 deleted without asking");
    };
    assert_eq!((d.remote.len(), d.local.len()), (60, 0));
    same("server before the yes", &s.files(&f), &want);
    want.retain(|p, _| p.as_str() >= "N60.md");
    a.engine.allow_deletions(d);
    assert_eq!(a.sync().deleted_remote.len(), 60);
    assert_eq!(b.sync_yes().trashed.len(), 60);
    settled(s, &f, &mut a, &mut b, &want);
}

fn wrong_password(s: &Server) {
    let (f, mut a, _b) = pair(s, "password");
    a.write("Plan.md", "plan\n");
    a.sync();
    let right = std::mem::replace(
        &mut a.engine.remote,
        WebDav::new(&s.client_url(&f), &s.user, "not the password"),
    );
    a.write("Plan.md", "plan two\n");
    match a.engine.sync() {
        Err(Error::Remote(Remote::Auth)) => {}
        other => panic!("{other:?}"),
    }
    same("server", &s.files(&f), &text(&[("Plan.md", "plan\n")]));
    same("device A", &a.files(), &text(&[("Plan.md", "plan two\n")]));
    a.engine.remote = right;
    a.sync();
    same("server", &s.files(&f), &text(&[("Plan.md", "plan two\n")]));
}

/// The run must stop or report a failure, with the connection broken in it.
fn broken(s: &Server, d: &mut Device) {
    let r = d.engine.sync();
    assert!(s.proxy().fired(), "the connection was never cut: {r:?}");
    s.proxy().heal();
}

/// An upload cut off in the middle. `b_first` decides which device syncs first afterwards: the
/// other one reads whatever the server was left with.
fn upload_cut(s: &Server, name: &str, b_first: bool, edit: bool) {
    let (f, mut a, mut b) = pair(s, name);
    let old = long_note(20_000);
    let mut want = text(&[("Small.md", "s\n")]);
    want.insert("Long.md".into(), old.clone().into_bytes());
    for (p, d) in &want {
        a.write(p, d);
    }
    settled(s, &f, &mut a, &mut b, &want);
    if edit {
        // An edit near the top of a long note: a copy cut short on the server differs from the
        // base only at the far end.
        let new = old.replacen("item 00001", "item EDITED", 1);
        a.write("Long.md", &new);
        want.insert("Long.md".into(), new.into_bytes());
    } else {
        a.write("New picture.png", picture(6, 3_000_000));
        a.write("New long.md", long_note(30_000));
        want.insert("New picture.png".into(), picture(6, 3_000_000));
        want.insert("New long.md".into(), long_note(30_000).into_bytes());
    }
    s.proxy().cut_upload_after(200_000);
    broken(s, &mut a);
    if b_first {
        b.engine.sync().unwrap();
    }
    settled(s, &f, &mut a, &mut b, &want);
}

fn upload_cut_edit(s: &Server) {
    upload_cut(s, "up-edit", false, true);
}
fn upload_cut_edit_other_first(s: &Server) {
    upload_cut(s, "up-edit-b", true, true);
}
fn upload_cut_new(s: &Server) {
    upload_cut(s, "up-new", false, false);
}
fn upload_cut_new_other_first(s: &Server) {
    upload_cut(s, "up-new-b", true, false);
}

fn download_cut(s: &Server) {
    let (f, mut a, mut b) = pair(s, "down");
    let old = long_note(20_000);
    a.write("Long.md", &old);
    let mut want = text(&[]);
    want.insert("Long.md".into(), old.clone().into_bytes());
    settled(s, &f, &mut a, &mut b, &want);
    let new = old.replacen("item 00001", "item EDITED", 1);
    a.write("Long.md", &new);
    a.write("New picture.png", picture(7, 3_000_000));
    a.sync();
    want.insert("Long.md".into(), new.clone().into_bytes());
    want.insert("New picture.png".into(), picture(7, 3_000_000));
    for after in [100_000, 700_000] {
        s.proxy().cut_download_after(after);
        broken(s, &mut b);
        // Whole files only: the old one or the new one.
        for (p, d) in b.files() {
            let whole = want[&p] == d || (p == "Long.md" && d == old.as_bytes());
            assert!(whole, "{p} is half a file: {} bytes", d.len());
        }
    }
    settled(s, &f, &mut a, &mut b, &want);
}

/// A write the server carried out, whose reply never arrived.
fn lost_replies(s: &Server) {
    let (f, mut a, mut b) = pair(s, "reply");
    a.write("Plan.md", "one\ntwo\n");
    a.write("Move me.md", "m\n");
    a.write("Delete me.md", "d\n");
    for i in 0..6 {
        a.write(&format!("Other {i}.md"), format!("{i}\n"));
    }
    a.sync();
    b.sync();
    let mut want = a.files();
    // Some servers need no MOVE for a write; where none is sent there is nothing to lose.
    let step = |s: &Server, a: &mut Device, method: &str, file: &str, must: bool| {
        s.proxy().lose_reply_to(method, &file.replace(' ', "%20"));
        let r = a.engine.sync();
        assert!(!must || s.proxy().fired(), "no {method} of {file}: {r:?}");
        s.proxy().heal();
    };
    a.write("Plan.md", "one EDITED\ntwo\n");
    want.insert("Plan.md".into(), b"one EDITED\ntwo\n".to_vec());
    step(s, &mut a, "PUT", "Plan.md", false);
    step(s, &mut a, "MOVE", "Plan.md", false);
    a.write("Fresh.md", "fresh\n");
    want.insert("Fresh.md".into(), b"fresh\n".to_vec());
    step(s, &mut a, "PUT", "Fresh.md", false);
    step(s, &mut a, "MOVE", "Fresh.md", false);
    a.rename("Move me.md", "Moved.md");
    want.remove("Move me.md");
    want.insert("Moved.md".into(), b"m\n".to_vec());
    step(s, &mut a, "MOVE", "Move me.md", true);
    a.remove("Delete me.md");
    want.remove("Delete me.md");
    step(s, &mut a, "MOVE", "Delete me.md", true);
    a.sync();
    b.sync();
    settled(s, &f, &mut a, &mut b, &want);
}

fn folder_removed_and_restored(s: &Server) {
    let (f, mut a, mut b) = pair(s, "removed");
    let mut want = Files::new();
    for i in 0..20 {
        want.insert(format!("N{i}.md"), format!("n{i}\n").into_bytes());
    }
    for i in 0..8 {
        want.insert(format!("Work/W{i}.md"), format!("w{i}\n").into_bytes());
    }
    want.insert("Single/S.md".into(), b"s\n".to_vec());
    for (p, d) in &want {
        a.write(p, d);
    }
    settled(s, &f, &mut a, &mut b, &want);
    let away = s.folder("removed-away");

    // A whole folder gone asks first, and coming back it needs nothing.
    s.move_folder(&format!("{f}/Work"), &format!("{away}/Work"));
    match a.engine.sync() {
        Err(Error::Deletions(d)) => assert_eq!(d.local.len(), 8),
        other => panic!("a folder gone on the server: {other:?}"),
    }
    same("device A", &a.files(), &want);
    s.move_folder(&format!("{away}/Work"), &format!("{f}/Work"));
    settled(s, &f, &mut a, &mut b, &want);

    // One file in a folder goes to the trash here, and returns with the folder.
    s.move_folder(&format!("{f}/Single"), &format!("{away}/Single"));
    assert_eq!(a.sync().trashed, vec!["Single/S.md"]);
    s.move_folder(&format!("{away}/Single"), &format!("{f}/Single"));
    settled(s, &f, &mut a, &mut b, &want);

    // The whole vault folder gone: nothing here may change.
    s.move_folder(&f, &format!("{away}/vault"));
    let r = a.engine.sync();
    assert!(r.is_err(), "the folder is gone on the server: {r:?}");
    same("device A", &a.files(), &want);
    s.move_folder(&format!("{away}/vault"), &f);
    settled(s, &f, &mut a, &mut b, &want);
}

/// A renamed folder is gone on the other device. On the server it may stay, with no file in it.
fn folder_gone(s: &Server, folder: &str, other: &Device, old: &str) {
    fn holds_a_file(dir: &Path) -> bool {
        fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| !e.path().is_dir() || holds_a_file(&e.path()))
    }
    assert!(!other.root.join(old).exists(), "{old} is still on device B");
    if let Some(d) = &s.dir {
        assert!(
            !holds_a_file(&d.join(folder).join(old)),
            "a file is left in {old} on the server"
        );
    }
}

/// Two folders each with an `Index.md` of the same text, renamed here while the other device
/// edits one of them. With a file of their own beside it, the folders tell the two apart.
fn folder_renames_equal_notes(s: &Server) {
    for siblings in [true, false] {
        let name = if siblings {
            "equal-beside"
        } else {
            "equal-alone"
        };
        let (f, mut a, mut b) = pair(s, name);
        let mut want = text(&[
            ("Work/Index.md", "# Index\n"),
            ("Home/Index.md", "# Index\n"),
        ]);
        if siblings {
            want.extend(text(&[
                ("Work/Work plan.md", "work\n"),
                ("Home/Home plan.md", "home\n"),
            ]));
        }
        for (p, d) in &want {
            a.write(p, d);
        }
        settled(s, &f, &mut a, &mut b, &want);

        b.write("Work/Index.md", "the work index, edited\n");
        a.rename("Work", "Job");
        a.rename("Home", "House");
        a.sync();
        b.sync_yes();
        a.sync_yes();
        b.sync();
        let got = a.files();
        same("device B", &b.files(), &got);
        same("server", &s.files(&f), &got);
        let edited: Vec<&String> = got
            .iter()
            .filter(|(_, d)| *d == b"the work index, edited\n")
            .map(|(p, _)| p)
            .collect();
        if siblings {
            assert_eq!(edited, ["Job/Index.md"], "{:?}", got.keys());
            assert_eq!(got.len(), 4, "{:?}", got.keys());
            folder_gone(s, &f, &b, "Work");
            folder_gone(s, &f, &b, "Home");
        } else {
            // Nothing tells the two apart: the edit stays under the name it was made to.
            assert_eq!(edited, ["Work/Index.md"], "{:?}", got.keys());
            assert_eq!(got.len(), 3, "{:?}", got.keys());
        }
    }
}

/// Fifty notes renamed as a folder while the other device edits one of them.
fn folder_renames_edit_elsewhere(s: &Server) {
    let (f, mut a, mut b) = pair(s, "rename-and-edit");
    let under = |dir: &str| -> Files {
        (0..50)
            .map(|i| {
                (
                    format!("{dir}/Note {i:02}.md"),
                    format!("note {i}\n").into_bytes(),
                )
            })
            .collect()
    };
    let mut want = under("Projects");
    for (p, d) in &want {
        a.write(p, d);
    }
    settled(s, &f, &mut a, &mut b, &want);
    b.write("Projects/Note 07.md", "note 7, edited elsewhere\n");
    a.rename("Projects", "Done");
    a.sync();
    // No question: the edit moves with its note.
    b.sync();
    want = under("Done");
    want.insert(
        "Done/Note 07.md".into(),
        b"note 7, edited elsewhere\n".to_vec(),
    );
    settled(s, &f, &mut a, &mut b, &want);
    folder_gone(s, &f, &b, "Projects");
}

/// A folder of 50 notes under a new name: each note is moved, and nothing is left behind, lost or
/// doubled. The other device follows without a question, and no empty folder stays behind.
fn folder_renames(s: &Server) {
    let (f, mut a, mut b) = pair(s, "folder-rename");
    let under = |dir: &str| -> Files {
        (0..50)
            .map(|i| {
                (
                    format!("{dir}/Note {i:02}.md"),
                    format!("note {i}\n").into_bytes(),
                )
            })
            .collect()
    };
    let mut want = under("Projects");
    want.insert("Top.md".into(), b"top\n".to_vec());
    for (p, d) in &want {
        a.write(p, d);
    }
    settled(s, &f, &mut a, &mut b, &want);

    let mut at = "Projects";
    for to in ["Plans # 2027", "plans # 2027", "Archive/2027/Plans 🎉"] {
        fs::create_dir_all(a.root.join(to).parent().unwrap()).unwrap();
        fs::rename(a.root.join(at), a.root.join(to)).unwrap();
        let moved = a.sync();
        let asked = match b.engine.sync() {
            Err(Error::Deletions(d)) => {
                b.engine.allow_deletions(d);
                b.sync();
                true
            }
            r => {
                r.unwrap();
                false
            }
        };
        eprintln!(
            "  {at} -> {to}: {} moved, {} uploaded; the other device asked: {asked}",
            moved.renamed.len(),
            moved.uploaded.len()
        );
        for p in under(at).keys() {
            want.remove(p);
        }
        want.extend(under(to));
        settled(s, &f, &mut a, &mut b, &want);
        assert!(!asked, "{at} -> {to} asked about deletions");
        folder_gone(s, &f, &b, at);
        at = to;
    }

    // The connection drops in the middle of the moves.
    fs::rename(a.root.join(at), a.root.join("Halfway")).unwrap();
    s.proxy().drop_request(30);
    let r = a.engine.sync();
    s.proxy().heal();
    eprintln!("  dropped in the middle of the moves: {}", r.is_err());
    a.sync_yes();
    b.sync_yes();
    for p in under(at).keys() {
        want.remove(p);
    }
    want.extend(under("Halfway"));
    settled(s, &f, &mut a, &mut b, &want);

    // Renamed here while the other device edits and adds a note inside.
    fs::rename(a.root.join("Halfway"), a.root.join("Done")).unwrap();
    b.write("Halfway/Note 07.md", "note 7, edited elsewhere\n");
    b.write("Halfway/Fresh.md", "written elsewhere\n");
    a.sync();
    b.sync_yes();
    a.sync_yes();
    b.sync_yes();
    a.sync();
    let got = a.files();
    same("device B", &b.files(), &got);
    same("server", &s.files(&f), &got);
    let holds = |text: &str| got.values().filter(|d| *d == text.as_bytes()).count();
    assert_eq!(holds("note 7, edited elsewhere\n"), 1, "{:?}", got.keys());
    assert_eq!(holds("written elsewhere\n"), 1, "{:?}", got.keys());
    for i in (0..50).filter(|i| *i != 7) {
        assert_eq!(holds(&format!("note {i}\n")), 1, "note {i}");
    }
    assert!(got.len() <= 53, "{:?}", got.keys());
    if let Some(d) = &s.dir {
        let empty = |root: &Path| root.join("Halfway").is_dir();
        eprintln!(
            "  the old folder is still there on the server: {}, on the other device: {}",
            empty(&d.join(&f)),
            empty(&b.root)
        );
    }
}

fn both_at_once(s: &Server) {
    let (f, mut a, mut b) = pair(s, "at-once");
    // Each device knows the server folder before the two write at once.
    a.sync();
    b.sync();
    for i in 0..60 {
        a.write(&format!("A/{i}.md"), format!("a{i}\n"));
        b.write(&format!("B/{i}.md"), format!("b{i}\n"));
        b.write(&format!("Both/{i}.md"), "the same\n");
        a.write(&format!("Both/{i}.md"), "the same\n");
    }
    std::thread::scope(|t| {
        for d in [&mut a, &mut b] {
            t.spawn(move || {
                for _ in 0..3 {
                    // A file the other device is writing may be left for the next run.
                    d.engine.sync().unwrap();
                }
            });
        }
    });
    let mut want = Files::new();
    for i in 0..60 {
        want.insert(format!("A/{i}.md"), format!("a{i}\n").into_bytes());
        want.insert(format!("B/{i}.md"), format!("b{i}\n").into_bytes());
        want.insert(format!("Both/{i}.md"), b"the same\n".to_vec());
    }
    settled(s, &f, &mut a, &mut b, &want);
}

fn random_runs(s: &Server) {
    let mut totals = sim::Totals::default();
    for seed in 1..=8u64 {
        let f = s.folder(&format!("random-{seed}"));
        totals.add(sim::run(
            seed,
            40,
            || s.client(&f),
            |n| s.proxy().drop_request(n),
            || s.proxy().heal(),
        ));
    }
    eprintln!("  {totals:?}");
    assert!(totals.merged + totals.conflicts > 3, "{totals:?}");
}

/// A server with about 1 MB of room.
fn full_disk(_: &Server) {
    let (url, proxy) = behind_proxy(&need("NOTES_SYNC_SMALL_URL"));
    let s = Server {
        url,
        user: need("NOTES_SYNC_USER"),
        password: need("NOTES_SYNC_PASSWORD"),
        dir: None,
        proxy,
        run: format!("notes-test-{}", std::process::id()),
    };
    s.ok("MKCOL", &s.run, &[], &[201]);
    let (f, mut a, mut b) = pair(&s, "full");
    let mut want = text(&[]);
    want.insert("Long.md".into(), long_note(16_000).into_bytes());
    want.insert("Z.md".into(), b"z\n".to_vec());
    for (p, d) in &want {
        a.write(p, d);
    }
    settled(&s, &f, &mut a, &mut b, &want);

    // Neither a new picture nor a longer version of a note fits.
    a.write("Big.png", picture(8, 2_000_000));
    a.write("Long.md", long_note(40_000));
    a.write("Z.md", "z two\n");
    for round in 0..3 {
        let r = a.engine.sync();
        eprintln!(
            "  full, run {round}: {}",
            match &r {
                Ok(r) => format!("{} up, failed {:?}", r.uploaded.len(), r.failed),
                Err(e) => e.to_string(),
            }
        );
        assert!(
            r.as_ref().map_or(true, |r| !r.failed.is_empty()),
            "a full server reported as synced: {r:?}"
        );
        let r = b.engine.sync();
        eprintln!("  full, other device: {r:?}");
        let got = b.files();
        assert_eq!(
            got.get("Long.md"),
            want.get("Long.md"),
            "the other device's note was cut or removed: {:?} bytes",
            got.get("Long.md").map(Vec::len)
        );
        assert!(
            got.get("Big.png")
                .is_none_or(|d| *d == picture(8, 2_000_000)),
            "the other device got half a picture"
        );
    }
    // Everything that does fit went through, however often the rest failed.
    assert_eq!(s.files(&f)["Z.md"], b"z two\n", "a small note is held up");
    assert_eq!(a.files()["Long.md"], long_note(40_000).into_bytes());

    // Smaller again, everything settles.
    a.remove("Big.png");
    a.write("Long.md", long_note(100));
    want.insert("Long.md".into(), long_note(100).into_bytes());
    want.insert("Z.md".into(), b"z two\n".to_vec());
    a.sync_yes();
    b.sync_yes();
    settled(&s, &f, &mut a, &mut b, &want);
}

/// Whether a write that is still arriving passes its `If-Match` after another write with the same
/// condition went through: the server then drops one of two writes made at the same moment,
/// which no client can see.
fn overlapping_writes(s: &Server, file: &str) -> Option<(u16, u16)> {
    let old = s.raw("GET", file, &[], &[]).etag?;
    let rest = s.url.strip_prefix("http://")?;
    let (host, path) = rest.split_once('/')?;
    let auth =
        base64::engine::general_purpose::STANDARD.encode(format!("{}:{}", s.user, s.password));
    let mut slow = TcpStream::connect(host).unwrap();
    write!(
        slow,
        "PUT /{path}{} HTTP/1.1\r\nHost: {host}\r\nAuthorization: Basic {auth}\r\n\
         If-Match: {old}\r\nContent-Length: 10\r\nConnection: close\r\n\r\nslow ",
        encode(file)
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let quick = s.raw("PUT", file, &[("If-Match", &old)], b"quick\n").status;
    slow.write_all(b"slow\n").unwrap();
    let mut reply = String::new();
    slow.read_to_string(&mut reply).unwrap();
    let slow = reply.split_whitespace().nth(1)?.parse().ok()?;
    Some((quick, slow))
}

/// What a `MOVE` of a whole folder does here.
fn folder_move_facts(s: &Server, f: &str) {
    s.ok("MKCOL", &format!("{f}/Dir"), &[], &[201]);
    s.raw("PUT", &format!("{f}/Dir/a.md"), &[], b"a\n");
    let etag = |rel: &str| {
        let r = s.raw("PROPFIND", rel, &[("Depth", "0")], &[]);
        r.body
            .split_once("getetag")
            .and_then(|(_, rest)| rest.split_once('>'))
            .map(|(_, rest)| rest.split('<').next().unwrap_or("").to_string())
    };
    let mv = |from: &str, to: &str| {
        let dest = format!("{}{}", s.url, encode(&format!("{f}/{to}")));
        s.raw(
            "MOVE",
            &format!("{f}/{from}"),
            &[("Destination", &dest), ("Overwrite", "F")],
            &[],
        )
        .status
    };
    std::thread::sleep(Duration::from_millis(1100));
    let before = etag(&format!("{f}/Dir/a.md"));
    let bare = mv("Dir", "Other");
    let from = if bare < 300 { "Other" } else { "Dir" };
    let slashed = mv(&format!("{from}/"), "Moved/");
    let after = etag(&format!("{f}/Moved/a.md"));
    s.ok("MKCOL", &format!("{f}/Taken"), &[], &[201]);
    let onto = mv("Moved/", "Taken/");
    let case = mv("Moved/", "moved/");
    eprintln!(
        "  MOVE of a folder: without / {bare}, with / {slashed}, onto a folder {onto}, case only \
         {case}; a file in it keeps its ETag: {}",
        before == after
    );
}

/// What this server does where servers differ. Prints; asserts nothing.
fn facts(s: &Server) {
    let f = s.folder("facts");
    let file = format!("{f}/sub/a.md");
    s.ok("MKCOL", &format!("{f}/sub"), &[], &[201]);
    let put = s.raw("PUT", &file, &[], b"one\n");
    let prop = |rel: &str| -> (Option<String>, bool) {
        let r = s.raw("PROPFIND", rel, &[("Depth", "0")], &[]);
        let etag = r
            .body
            .split_once("getetag>")
            .or_else(|| r.body.split_once("getetag xmlns"))
            .map(|(_, rest)| rest.split('<').next().unwrap_or("").to_string());
        (etag, r.body.contains("http://owncloud.org/ns\">"))
    };
    let at_once = prop(&file).0;
    let get = s.raw("GET", &file, &[], &[]).etag;
    std::thread::sleep(Duration::from_millis(2100));
    let later = prop(&file).0;
    eprintln!(
        "  ETag: PUT {:?}, at once {at_once:?}, GET {get:?}, 2 s later {later:?}",
        put.etag
    );
    let stale = s
        .raw("PUT", &file, &[("If-Match", "\"never\"")], b"two\n")
        .status;
    let present = s
        .raw("PUT", &file, &[("If-None-Match", "*")], b"two\n")
        .status;
    let del = s
        .raw("DELETE", &file, &[("If-Match", "\"never\"")], &[])
        .status;
    eprintln!(
        "  conditions that cannot hold: PUT If-Match {stale}, If-None-Match {present}, DELETE {del}"
    );
    s.raw("PUT", &file, &[], b"one\n");
    let dest = format!("{}{}", s.url, encode(&format!("{f}/no-folder/a.md")));
    let missing = s
        .raw(
            "MOVE",
            &file,
            &[("Destination", &dest), ("Overwrite", "F")],
            &[],
        )
        .status;
    s.raw("PUT", &format!("{f}/b.md"), &[], b"b\n");
    let dest = format!("{}{}", s.url, encode(&file));
    let onto = s
        .raw(
            "MOVE",
            &format!("{f}/b.md"),
            &[("Destination", &dest), ("Overwrite", "F")],
            &[],
        )
        .status;
    let moved = s.raw(
        "MOVE",
        &format!("{f}/b.md"),
        &[("Destination", &format!("{dest}2")), ("Overwrite", "F")],
        &[],
    );
    eprintln!(
        "  MOVE: into a missing folder {missing}, onto a file {onto}, plain {} with ETag {:?}",
        moved.status, moved.etag
    );
    let root = prop(&f);
    s.raw("PUT", &file, &[], b"changed deep down\n");
    std::thread::sleep(Duration::from_millis(1100));
    let after = prop(&f);
    eprintln!(
        "  folder ETag: {:?}, after a change below {:?}; oc:id {}",
        root.0, after.0, after.1
    );
    std::thread::sleep(Duration::from_millis(1100));
    eprintln!(
        "  two writes with one If-Match, overlapping (quick, slow): {:?}",
        overlapping_writes(s, &file)
    );
    folder_move_facts(s, &f);
    let honored = s.client(&f).probe_conditions();
    eprintln!("  the engine's probe: conditions honored {honored:?}");
}

#[test]
#[ignore = "needs a server: tools/real-servers.sh"]
fn a_real_server_keeps_every_note() {
    let s = Server::from_env();
    let only = env("NOTES_SYNC_ONLY").unwrap_or_default();
    let all: &[Scenario] = &[
        ("facts", facts),
        ("files and pictures", files_and_pictures),
        ("awkward names", awkward_names),
        ("case-only renames", case_only_renames),
        ("both change", both_change),
        ("delete of many", delete_many),
        ("folder renames", folder_renames),
        ("folder renames, equal notes", folder_renames_equal_notes),
        (
            "folder renames, edit elsewhere",
            folder_renames_edit_elsewhere,
        ),
        ("wrong password", wrong_password),
        ("upload cut, edit", upload_cut_edit),
        ("upload cut, edit, other first", upload_cut_edit_other_first),
        ("upload cut, new", upload_cut_new),
        ("upload cut, new, other first", upload_cut_new_other_first),
        ("download cut", download_cut),
        ("lost replies", lost_replies),
        ("folder removed and restored", folder_removed_and_restored),
        ("both at once", both_at_once),
        ("random runs", random_runs),
        ("full disk", full_disk),
        ("2000 notes", many_notes),
    ];
    let mut failed = Vec::new();
    let skip = env("NOTES_SYNC_SKIP").unwrap_or_default();
    let skip: Vec<&str> = skip.split(',').filter(|s| !s.is_empty()).collect();
    for (name, run) in all.iter().filter(|(n, _)| n.contains(&only)) {
        if skip.iter().any(|k| name.contains(k)) {
            eprintln!("== {name}: NOT RUN (NOTES_SYNC_SKIP)");
            continue;
        }
        eprintln!("== {name}");
        let t = Instant::now();
        let r = catch_unwind(AssertUnwindSafe(|| run(&s)));
        if let Some(p) = &s.proxy {
            p.heal();
        }
        eprintln!(
            "== {name}: {} in {:.1?}",
            if r.is_ok() { "ok" } else { "FAILED" },
            t.elapsed()
        );
        if r.is_err() {
            failed.push(*name);
        }
    }
    s.ok("DELETE", &format!("{}/", s.run), &[], &[200, 204]);
    assert!(failed.is_empty(), "failed: {failed:?}");
}
