//! A Nextcloud or other WebDAV folder as a remote: `PROPFIND` for listings and ETags, `PUT` with
//! `If-Match` or `If-None-Match: *`, `DELETE`, `MOVE`, and `MKCOL` for missing folders.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use percent_encoding::{AsciiSet, CONTROLS, percent_decode_str, utf8_percent_encode};
use ureq::http::{Method, Request, Response};

use crate::provider::{Cond, Entry, Error, Listing, Provider, Result, is_synced, same_etag};

mod discover;
pub use discover::{connect, with_scheme};

/// Characters escaped in a path segment.
const SEGMENT: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'[')
    .add(b']')
    .add(b'^')
    .add(b'`')
    .add(b'{')
    .add(b'|')
    .add(b'}')
    .add(b'&')
    .add(b'+')
    .add(b';')
    .add(b'=')
    .add(b'\'');

const MODIFIED_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:"><d:prop><d:getlastmodified/></d:prop></d:propfind>"#;

const PROPFIND_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns"><d:prop><d:getetag/><d:getcontentlength/><d:resourcetype/><oc:id/></d:prop></d:propfind>"#;

/// The hidden file written to test whether the server honors write conditions.
const PROBE: &str = ".notes-probe";

/// The start of the name a file is uploaded under before it takes its real one, on a server that
/// ignores write conditions. The rest is the upload's time (Unix seconds) and a nonce.
const PART: &str = ".notes-upload-";

/// A part file this old (seconds) is what an interrupted upload left behind.
const PART_STALE: u64 = 24 * 3600;

/// How long a write waits for a server that marks a just written file's ETag weak (Apache does
/// for one second) before it can carry an `If-Match` for it.
const STRONG_AFTER: Duration = Duration::from_millis(1100);

/// Long enough for a clock that shows whole seconds to show the next one.
const NEXT_SECOND: Duration = Duration::from_millis(1000);

/// The `getlastmodified` of the one item in a `207` reply.
fn last_modified(xml: &str) -> Option<String> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let node = doc
        .descendants()
        .find(|n| n.tag_name().name() == "getlastmodified")?;
    node.text().map(|t| t.trim().to_string())
}

/// Whether `url` would send the password unencrypted to another machine: plain `http://` to a
/// host other than this computer.
pub fn is_plain_http(url: &str) -> bool {
    let Some((scheme, authority)) = authority(url) else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("http") {
        return false;
    }
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = if let Some(v6) = host.strip_prefix('[') {
        v6.split(']').next().unwrap_or("")
    } else {
        host.split(':').next().unwrap_or("")
    };
    let loopback = host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    !loopback
}

/// Whether `url` carries a user name or password before the host. The address is saved in the
/// settings file, where neither belongs.
pub fn has_userinfo(url: &str) -> bool {
    authority(url).is_some_and(|(_, a)| a.contains('@'))
}

/// The scheme of `url`, and its host with whatever comes with it.
fn authority(url: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = url.trim().split_once("://")?;
    Some((scheme, rest.split(['/', '?', '#']).next().unwrap_or("")))
}

pub struct WebDav {
    /// The vault folder's URL, ending in `/`.
    base: String,
    /// The path the server uses for the vault folder in its replies, decoded, ending in `/`. It
    /// starts as the path of `base` and follows the folder's own entry, so a reverse proxy that
    /// serves the folder under another path still works.
    base_path: RefCell<String>,
    auth: String,
    agent: ureq::Agent,
    /// The server changes a folder's ETag when anything below it changes (Nextcloud does), so an
    /// unchanged top folder means nothing changed. Turned on when the folder reports an `oc:id`.
    pub folder_etags: bool,
    /// Checks each write's condition with a `PROPFIND` first, for servers that ignore `If-Match`.
    check_first: bool,
}

/// One `<d:response>` of a multistatus reply.
#[derive(Debug, PartialEq, Eq)]
struct Prop {
    /// Path below the vault folder, without a trailing `/`; empty for the folder itself.
    rel: String,
    dir: bool,
    etag: String,
    size: u64,
    /// The server gave an ownCloud file id.
    oc_id: bool,
    /// The server reported the item in full: its type (or a size, which only files have), and for
    /// a file its ETag. An entry it refused (a 403 or 404 propstat, or a status in place of
    /// properties) is not.
    ok: bool,
}

/// One `<d:response>` before it is placed below the vault folder.
struct RawProp {
    /// The decoded path of the href, without a trailing `/`.
    path: String,
    prop: Prop,
}

impl WebDav {
    /// `url` is the vault folder, e.g. `https://cloud.example.test/remote.php/dav/files/kit/Notes`.
    pub fn new(url: &str, user: &str, password: &str) -> WebDav {
        let base = format!("{}/", url.trim_end_matches('/'));
        let base_path = base
            .split_once("://")
            .and_then(|(_, rest)| rest.find('/').map(|i| rest[i..].to_string()))
            .unwrap_or_else(|| "/".into());
        let base_path = percent_decode_str(&base_path)
            .decode_utf8_lossy()
            .into_owned();
        let auth = format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode(format!("{user}:{password}"))
        );
        // Timeouts count while nothing moves, so a large file on a slow line still goes through.
        let agent = ureq::Agent::new_with_config(
            ureq::config::Config::builder()
                .http_status_as_error(false)
                .allow_non_standard_methods(true)
                .timeout_connect(Some(Duration::from_secs(10)))
                .timeout_per_read(Some(Duration::from_secs(60)))
                .timeout_per_write(Some(Duration::from_secs(60)))
                .tls_config(
                    ureq::tls::TlsConfig::builder()
                        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                        .build(),
                )
                .build(),
        );
        WebDav {
            base,
            base_path: RefCell::new(base_path),
            auth,
            agent,
            folder_etags: false,
            check_first: false,
        }
    }

    fn url(&self, rel: &str) -> String {
        let enc: Vec<String> = rel
            .split('/')
            .filter(|s| !s.is_empty())
            .map(|s| utf8_percent_encode(s, SEGMENT).to_string())
            .collect();
        format!("{}{}", self.base, enc.join("/"))
    }

    /// A folder's URL ends in `/`: Apache answers one without it with a redirect.
    fn folder_url(&self, rel: &str) -> String {
        if rel.is_empty() {
            self.base.clone()
        } else {
            format!("{}/", self.url(rel))
        }
    }

    fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> Result<(u16, Response<ureq::Body>)> {
        let method =
            Method::from_bytes(method.as_bytes()).map_err(|e| Error::Other(e.to_string()))?;
        let mut req = Request::builder()
            .method(method)
            .uri(url)
            .header("Authorization", &self.auth);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let mut req = req.body(body).map_err(|e| Error::Other(e.to_string()))?;
        // No redirect is followed. It could lead to another host, whose login page would pass for a
        // file, and it may turn a write into a `GET` whose success would pass for the write's.
        req = self
            .agent
            .configure_request(req)
            .max_redirects(0)
            .max_redirects_will_error(false)
            .build();
        let resp = self.agent.run(req).map_err(|e| match e {
            ureq::Error::Timeout(_)
            | ureq::Error::Io(_)
            | ureq::Error::HostNotFound
            | ureq::Error::ConnectionFailed => Error::Offline(e.to_string()),
            other => Error::Other(other.to_string()),
        })?;
        let status = resp.status().as_u16();
        match status {
            401 => Err(Error::Auth),
            // Too many tries from this computer: nothing gets through for a while.
            429 => Err(Error::Offline("429".into())),
            503 => {
                let mut resp = resp;
                let body = resp.body_mut().read_to_string().unwrap_or_default();
                // Nextcloud names maintenance in the reply. Another 503 is about that request,
                // such as a folder whose storage is away.
                if body.contains("ServerMaintenanceMode") {
                    Err(Error::Offline("maintenance".into()))
                } else {
                    Ok((status, resp))
                }
            }
            _ => Ok((status, resp)),
        }
    }

    fn propfind(&self, rel: &str, depth: &str) -> Result<Vec<Prop>> {
        self.propfind_at(self.url(rel), rel, depth)
    }

    fn propfind_folder(&self, rel: &str, depth: &str) -> Result<Vec<Prop>> {
        self.propfind_at(self.folder_url(rel), rel, depth)
    }

    fn propfind_at(&self, url: String, rel: &str, depth: &str) -> Result<Vec<Prop>> {
        let (status, mut resp) = self.send(
            "PROPFIND",
            &url,
            &[
                ("Depth", depth),
                ("Content-Type", "application/xml; charset=utf-8"),
            ],
            PROPFIND_BODY.as_bytes(),
        )?;
        match status {
            207 => {}
            // Refused on the vault folder itself: the account has no access. Below it, one item.
            403 if rel.is_empty() => return Err(Error::Auth),
            404 => return Err(Error::NotFound),
            s => return Err(Error::Other(format!("PROPFIND {s}"))),
        }
        let body = resp
            .body_mut()
            .read_to_string()
            .map_err(|e| Error::Offline(e.to_string()))?;
        let raw = parse_multistatus(&body)?;
        self.place(rel, depth, raw)
    }

    /// Places each entry of a reply below the vault folder. The reply must hold the requested item
    /// itself, and nothing outside the folder: a reply that does not is an error, never a shorter
    /// listing. When the folder's own entry comes back under another path (a reverse proxy), that
    /// path is used from then on; it is taken only from a reply about the folder alone.
    fn place(&self, rel: &str, depth: &str, raw: Vec<RawProp>) -> Result<Vec<Prop>> {
        let want = |base: &str| format!("{base}{rel}").trim_end_matches('/').to_string();
        if rel.is_empty() && !raw.iter().any(|r| r.path == want(&self.base_path.borrow())) {
            match (depth, raw.as_slice()) {
                ("0", [only]) if only.prop.dir => {
                    *self.base_path.borrow_mut() = format!("{}/", only.path);
                }
                ("0", _) => return Err(Error::Other("the reply leaves out the folder".into())),
                _ => {
                    self.propfind_folder("", "0")?;
                    if !raw.iter().any(|r| r.path == want(&self.base_path.borrow())) {
                        return Err(Error::Other("the reply leaves out the folder".into()));
                    }
                }
            }
        }
        let base = self.base_path.borrow().clone();
        if !raw.iter().any(|r| r.path == want(&base)) {
            return Err(Error::Other(
                "the reply leaves out the item asked for".into(),
            ));
        }
        raw.into_iter()
            .map(|r| {
                let rel = if r.path == base.trim_end_matches('/') {
                    ""
                } else {
                    r.path.strip_prefix(&base).ok_or_else(|| {
                        Error::Other("the reply names an item outside the folder".into())
                    })?
                };
                Ok(Prop {
                    rel: rel.to_string(),
                    ..r.prop
                })
            })
            .collect()
    }

    fn etag_of(&self, rel: &str) -> Result<String> {
        self.propfind(rel, "0")?
            .into_iter()
            .find(|p| p.rel == rel && p.ok)
            .map(|p| p.etag)
            .ok_or_else(|| Error::Other("no ETag".into()))
    }

    /// The item's revision now, `None` when it is not there.
    fn current(&self, rel: &str) -> Result<Option<String>> {
        match self.etag_of(rel) {
            Ok(e) => Ok(Some(e)),
            Err(Error::NotFound) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Nextcloud keeps a file's ETag through every write within one second, so a second version
    /// written then would pass for the first. Waits until the server's clock has left the second
    /// `rel` was last written in.
    fn wait_out_its_second(&self, rel: &str) -> Result<()> {
        let headers = [
            ("Depth", "0"),
            ("Content-Type", "application/xml; charset=utf-8"),
        ];
        for _ in 0..3 {
            let (status, mut resp) = self.send(
                "PROPFIND",
                &self.url(rel),
                &headers,
                MODIFIED_BODY.as_bytes(),
            )?;
            if status != 207 {
                break;
            }
            let now = resp.headers().get("Date").and_then(|v| v.to_str().ok());
            let now = now.map(str::to_string);
            let body = resp
                .body_mut()
                .read_to_string()
                .map_err(|e| Error::Offline(e.to_string()))?;
            // Both are HTTP dates, to the second.
            if now.is_none() || last_modified(&body) != now {
                break;
            }
            std::thread::sleep(NEXT_SECOND);
        }
        Ok(())
    }

    /// For a server that ignores conditions: refuses the write when the item no longer meets
    /// `cond`.
    fn check_cond(&self, rel: &str, cond: &Cond) -> Result<()> {
        if !self.check_first {
            return Ok(());
        }
        let now = self.current(rel)?;
        let ok = match cond {
            Cond::Match(e) => now.as_deref().is_some_and(|n| same_etag(n, e)),
            Cond::Absent => now.is_none(),
        };
        if ok { Ok(()) } else { Err(Error::Changed) }
    }

    /// Whether a refused `If-Match` for `etag` is only the server not vouching for a revision
    /// this new: the file still has it, marked weak.
    fn too_young(&self, rel: &str, etag: &str) -> Result<bool> {
        Ok(self
            .current(rel)?
            .is_some_and(|now| now.starts_with("W/") && same_etag(&now, etag)))
    }

    /// A request with write conditions. A 412 for a revision too new to match is asked again
    /// once the server can vouch for it.
    fn conditional(
        &self,
        method: &str,
        rel: &str,
        cond: &Cond,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> Result<(u16, Response<ureq::Body>)> {
        let hs = cond_headers(cond);
        let mut all: Vec<(&str, &str)> = hs.iter().map(|(k, v)| (*k, v.as_str())).collect();
        all.extend_from_slice(headers);
        let url = self.url(rel);
        let first = self.send(method, &url, &all, body)?;
        match cond {
            Cond::Match(e) if first.0 == 412 && self.too_young(rel, e)? => {
                std::thread::sleep(STRONG_AFTER);
                self.send(method, &url, &all, body)
            }
            _ => Ok(first),
        }
    }

    /// Uploads under a part name and moves the file into place, so that an upload that stops
    /// halfway, or fails on a full disk, leaves the version there untouched. For a server that
    /// ignores conditions, where a `PUT` gives nothing up by going this way; some of them write
    /// an upload straight into the file. [`Error::Unsupported`] when the server cannot move.
    fn put_aside(&self, path: &str, data: &[u8], cond: &Cond) -> Result<String> {
        // For a new file the move itself refuses to write over another (`Overwrite: F`).
        if matches!(cond, Cond::Match(_)) {
            self.check_cond(path, cond)?;
        }
        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let name = format!(
            "{PART}{}-{:08x}",
            since.as_secs(),
            since.subsec_nanos() ^ std::process::id().rotate_left(16)
        );
        let part = match path.rsplit_once('/') {
            Some((dir, _)) => format!("{dir}/{name}"),
            None => name,
        };
        let moved = self.upload_and_move(&part, path, data, cond);
        if moved.is_err() {
            // What is left behind if this fails too is cleared by a later listing.
            let _ = self.send("DELETE", &self.url(&part), &[], &[]);
        }
        moved
    }

    fn upload_and_move(&self, part: &str, path: &str, data: &[u8], cond: &Cond) -> Result<String> {
        let url = self.url(part);
        let (mut status, mut resp) = self.send("PUT", &url, &[], data)?;
        if matches!(status, 404 | 409) {
            self.make_parents(part)?;
            (status, resp) = self.send("PUT", &url, &[], data)?;
        }
        if !(200..=299).contains(&status) {
            return Err(Error::Other(format!("PUT {status}")));
        }
        let sent = etag_header(&resp);
        // Again, as near the move as can be.
        if matches!(cond, Cond::Match(_)) {
            self.check_cond(path, cond)?;
        }
        let dest = self.url(path);
        let over = match cond {
            Cond::Match(_) => "T",
            Cond::Absent => "F",
        };
        let headers = [("Destination", dest.as_str()), ("Overwrite", over)];
        let (status, _) = self.send("MOVE", &url, &headers, &[])?;
        match status {
            200..=299 => {}
            412 => return Err(Error::Changed),
            405 | 501 => return Err(Error::Unsupported),
            s => return Err(Error::Other(format!("MOVE {s}"))),
        }
        let now = self.etag_of(path)?;
        if sent.is_some_and(|e| same_etag(&e, &now)) {
            return Ok(now);
        }
        let (there, _) = self.fetch(path)?;
        Ok(if there == data {
            now
        } else {
            "\"unknown\"".into()
        })
    }

    fn put_once(&mut self, path: &str, data: &[u8], cond: &Cond) -> Result<String> {
        // `folder_etags` marks a Nextcloud or ownCloud server.
        if self.folder_etags && matches!(cond, Cond::Match(_)) {
            self.wait_out_its_second(path)?;
        }
        if self.check_first {
            match self.put_aside(path, data, cond) {
                // A server that cannot move takes the upload under its own name.
                Err(Error::Unsupported) => {}
                done => return done,
            }
        }
        self.check_cond(path, cond)?;
        let mut tried_parents = false;
        loop {
            let (status, resp) = self.conditional("PUT", path, cond, &[], data)?;
            match status {
                200..=299 => {
                    if let Some(e) = etag_header(&resp) {
                        return Ok(e);
                    }
                    // No ETag in the reply: read the file back, so a write by someone else in between
                    // shows up as a change rather than being taken for ours.
                    let (now, etag) = self.get(path)?;
                    return Ok(if now == data {
                        etag
                    } else {
                        "\"unknown\"".into()
                    });
                }
                412 => return Err(Error::Changed),
                409 | 404 if !tried_parents => {
                    self.make_parents(path)?;
                    tried_parents = true;
                }
                s => return Err(Error::Other(format!("PUT {s}"))),
            }
        }
    }

    /// Makes every folder above `rel` that is missing.
    fn make_parents(&self, rel: &str) -> Result<()> {
        let parts: Vec<&str> = rel.split('/').collect();
        for n in 1..parts.len() {
            let url = self.folder_url(&parts[..n].join("/"));
            let (status, _) = self.send("MKCOL", &url, &[], &[])?;
            if !matches!(status, 201 | 405) {
                return Err(Error::Other(format!("MKCOL {status}")));
            }
        }
        Ok(())
    }

    /// Checks the URL and the sign-in: the folder must exist, be a folder, and come back in its
    /// own `PROPFIND` reply.
    pub fn check(&self) -> Result<()> {
        let props = self.propfind_folder("", "0")?;
        if props.iter().any(|p| p.rel.is_empty() && p.dir && p.ok) {
            Ok(())
        } else {
            Err(Error::Other("not a folder".into()))
        }
    }

    /// The status of one write with a condition that cannot hold.
    fn probe_status(&self, method: &str, header: (&str, &str), body: &[u8]) -> Result<u16> {
        let (status, _) = self.send(method, &self.url(PROBE), &[header], body)?;
        Ok(status)
    }
}

fn etag_header(resp: &Response<ureq::Body>) -> Option<String> {
    resp.headers()
        .get("ETag")
        .or_else(|| resp.headers().get("OC-ETag"))
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
}

fn cond_headers(cond: &Cond) -> Vec<(&'static str, String)> {
    match cond {
        // The strong form: a weak one never matches, and a listing may have given it for a file
        // that was only just written.
        Cond::Match(e) => vec![("If-Match", e.strip_prefix("W/").unwrap_or(e).to_string())],
        Cond::Absent => vec![("If-None-Match", "*".to_string())],
    }
}

impl Provider for WebDav {
    fn list(&mut self, token: Option<&str>) -> Result<Option<Listing>> {
        let top = self.propfind_folder("", "1")?;
        if !top.iter().any(|p| p.rel.is_empty() && p.dir && p.ok) {
            return Err(Error::Other(
                "the server did not describe the folder".into(),
            ));
        }
        let root_etag = top
            .iter()
            .find(|p| p.rel.is_empty())
            .map(|p| p.etag.clone());
        if self.folder_etags && token.is_some() && root_etag.as_deref() == token {
            return Ok(None);
        }
        if top.iter().any(|p| p.rel.is_empty() && p.oc_id) {
            self.folder_etags = true;
        }
        let mut files = BTreeMap::new();
        let mut unlisted = Vec::new();
        let mut queue: Vec<Prop> = top;
        while let Some(p) = queue.pop() {
            if p.rel.is_empty() || !is_synced(&p.rel) {
                if stale_part(&p.rel) {
                    let _ = self.send("DELETE", &self.url(&p.rel), &[], &[]);
                }
                continue;
            }
            if !p.ok {
                // Whether it is a file or a folder, and what it holds, is unknown.
                unlisted.push(p.rel);
            } else if p.dir {
                match self.propfind_folder(&p.rel, "1") {
                    Ok(kids) => queue.extend(kids.into_iter().filter(|c| c.rel != p.rel)),
                    Err(e @ (Error::Offline(_) | Error::Auth)) => return Err(e),
                    // What the folder holds is unknown, so nothing below it counts as gone.
                    Err(_) => unlisted.push(p.rel),
                }
            } else {
                files.insert(
                    p.rel,
                    Entry {
                        etag: p.etag,
                        size: p.size,
                    },
                );
            }
        }
        Ok(Some(Listing {
            files,
            token: root_etag.filter(|_| self.folder_etags && unlisted.is_empty()),
            unlisted,
        }))
    }

    fn get(&mut self, path: &str) -> Result<(Vec<u8>, String)> {
        let (data, etag) = self.fetch(path)?;
        if let Some(e) = etag {
            return Ok((data, e));
        }
        // No ETag in the reply: read the revision, then the content again. A revision that held
        // across the second read belongs to it; otherwise the revision is unknown and the next run
        // fetches the file again.
        let before = self.etag_of(path)?;
        let (data, _) = self.fetch(path)?;
        let after = self.etag_of(path)?;
        Ok((
            data,
            if before == after {
                before
            } else {
                "\"unknown\"".into()
            },
        ))
    }

    /// An overwrite that leaves the revision as it was is sent again a second later: a server
    /// that keeps one revision per second would let another device write over it unseen.
    fn put(&mut self, path: &str, data: &[u8], cond: &Cond) -> Result<String> {
        let mut again = 0;
        loop {
            let etag = self.put_once(path, data, cond)?;
            if again == 3 || !matches!(cond, Cond::Match(m) if same_etag(m, &etag)) {
                return Ok(etag);
            }
            again += 1;
            std::thread::sleep(NEXT_SECOND);
        }
    }

    fn delete(&mut self, path: &str, cond: &Cond) -> Result<()> {
        if self.check_first && self.current(path)?.is_none() {
            return Ok(());
        }
        self.check_cond(path, cond)?;
        let (status, _) = self.conditional("DELETE", path, cond, &[], &[])?;
        match status {
            200..=299 | 404 => Ok(()),
            412 => Err(Error::Changed),
            s => Err(Error::Other(format!("DELETE {s}"))),
        }
    }

    fn rename(&mut self, from: &str, to: &str, etag: &str) -> Result<String> {
        self.check_cond(from, &Cond::Match(etag.to_string()))?;
        self.check_cond(to, &Cond::Absent)?;
        let dest = self.url(to);
        let headers = [("Destination", dest.as_str()), ("Overwrite", "F")];
        let unchanged = Cond::Match(etag.to_string());
        let mut tried_parents = false;
        loop {
            let (status, resp) = self.conditional("MOVE", from, &unchanged, &headers, &[])?;
            match status {
                200..=299 => {
                    return match etag_header(&resp) {
                        Some(e) => Ok(e),
                        None => self.etag_of(to),
                    };
                }
                412 => return Err(Error::Changed),
                404 => return Err(Error::NotFound),
                405 | 501 => return Err(Error::Unsupported),
                // A missing folder at the destination: 409, 403 from servers built on Go's
                // x/net/webdav (rclone), or 500 from Apache.
                403 | 409 | 500 if !tried_parents => {
                    self.make_parents(to)?;
                    tried_parents = true;
                }
                s => return Err(Error::Other(format!("MOVE {s}"))),
            }
        }
    }

    /// Writes a hidden scratch file, then tries a write and a delete whose conditions cannot hold.
    /// A server that carries either out ignores conditions.
    fn probe_conditions(&mut self) -> Result<bool> {
        let (status, _) = self.send("PUT", &self.url(PROBE), &[], b"probe\n")?;
        if !(200..=299).contains(&status) {
            return Err(Error::Other(format!("PUT {status}")));
        }
        let wrong = ("If-Match", "\"notes-probe-never\"");
        let results = [
            self.probe_status("PUT", wrong, b"wrong\n"),
            self.probe_status("PUT", ("If-None-Match", "*"), b"wrong\n"),
            self.probe_status("DELETE", wrong, b""),
        ];
        let _ = self.send("DELETE", &self.url(PROBE), &[], &[]);
        let mut honored = true;
        for r in results {
            honored &= r? == 412;
        }
        Ok(honored)
    }

    fn check_conditions_first(&mut self, on: bool) {
        self.check_first = on;
    }

    fn folders(&mut self, dir: &str) -> Result<Vec<String>> {
        let props = match self.propfind_folder(dir, "1") {
            Ok(p) => p,
            Err(Error::NotFound) => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let prefix = format!("{dir}/");
        Ok(props
            .into_iter()
            .filter(|p| p.dir)
            .filter_map(|p| p.rel.strip_prefix(&prefix).map(str::to_string))
            .collect())
    }

    fn delete_folder(&mut self, dir: &str) -> Result<()> {
        let (status, _) = self.send("DELETE", &self.folder_url(dir), &[], &[])?;
        match status {
            200..=299 | 404 => Ok(()),
            s => Err(Error::Other(format!("DELETE {s}"))),
        }
    }
}

impl WebDav {
    /// One `GET`: the content and the ETag header, if any.
    fn fetch(&self, path: &str) -> Result<(Vec<u8>, Option<String>)> {
        let (status, mut resp) = self.send("GET", &self.url(path), &[], &[])?;
        match status {
            200 => {}
            404 => return Err(Error::NotFound),
            s => return Err(Error::Other(format!("GET {s}"))),
        }
        let etag = etag_header(&resp);
        let data = resp
            .body_mut()
            .with_config()
            .limit(512 * 1024 * 1024)
            .read_to_vec()
            .map_err(|e| Error::Offline(e.to_string()))?;
        Ok((data, etag))
    }
}

/// Whether `rel` is a part file that no upload can still be writing.
fn stale_part(rel: &str) -> bool {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    let since = name
        .strip_prefix(PART)
        .and_then(|r| r.split('-').next())
        .and_then(|t| t.parse::<u64>().ok());
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    since.is_some_and(|t| now.saturating_sub(t) > PART_STALE)
}

/// Reads a `207 Multi-Status` reply.
fn parse_multistatus(xml: &str) -> Result<Vec<RawProp>> {
    let doc = roxmltree::Document::parse(xml)
        .map_err(|e| Error::Other(format!("bad PROPFIND reply: {e}")))?;
    let dav = |n: &roxmltree::Node, name: &str| {
        n.tag_name().name() == name && n.tag_name().namespace() == Some("DAV:")
    };
    let mut out = Vec::new();
    for resp in doc.descendants().filter(|n| dav(n, "response")) {
        let Some(href) = resp
            .descendants()
            .find(|n| dav(n, "href"))
            .and_then(|n| n.text())
        else {
            return Err(Error::Other("a reply entry has no href".into()));
        };
        // Only the properties the server found (status 200) count.
        let ok_props = resp.children().filter(|n| dav(n, "propstat")).filter(|ps| {
            ps.children()
                .find(|n| dav(n, "status"))
                .and_then(|n| n.text())
                .is_none_or(|s| s.contains(" 200"))
        });
        let mut prop = Prop {
            rel: String::new(),
            dir: false,
            etag: String::new(),
            size: 0,
            oc_id: false,
            ok: false,
        };
        let mut typed = false;
        for ps in ok_props {
            for n in ps.descendants() {
                if dav(&n, "resourcetype") {
                    typed = true;
                } else if dav(&n, "getetag") {
                    prop.etag = n.text().unwrap_or("").trim().to_string();
                } else if dav(&n, "getcontentlength") {
                    typed |= n.text().is_some_and(|t| !t.trim().is_empty());
                    prop.size = n.text().unwrap_or("0").trim().parse().unwrap_or(0);
                } else if dav(&n, "collection") {
                    prop.dir = true;
                } else if n.tag_name().name() == "id"
                    && n.tag_name().namespace() == Some("http://owncloud.org/ns")
                    && n.text().is_some_and(|t| !t.trim().is_empty())
                {
                    prop.oc_id = true;
                }
            }
        }
        prop.ok = typed && (prop.dir || !prop.etag.is_empty());
        // An href may be a full URL or a path.
        let path = match href.split_once("://") {
            Some((_, rest)) => rest.find('/').map_or("/", |i| &rest[i..]),
            None => href,
        };
        let path = percent_decode_str(path).decode_utf8_lossy().into_owned();
        out.push(RawProp {
            path: path.trim_end_matches('/').to_string(),
            prop,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nextcloud_style_reply_is_read() {
        let xml = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns">
 <d:response><d:href>/remote.php/dav/files/kit/My%20Notes/</d:href>
  <d:propstat><d:prop><d:getetag>"root1"</d:getetag><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  <d:propstat><d:prop><d:getcontentlength/></d:prop><d:status>HTTP/1.1 404 Not Found</d:status></d:propstat>
 </d:response>
 <d:response><d:href>https://cloud.example.test/remote.php/dav/files/kit/My%20Notes/Trip%20%26%20plan.md</d:href>
  <d:propstat><d:prop><d:getetag>"f1"</d:getetag><d:getcontentlength>42</d:getcontentlength><d:resourcetype/></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
 </d:response>
 <d:response><d:href>/remote.php/dav/files/kit/My%20Notes/Work/</d:href>
  <d:propstat><d:prop><d:getetag>"w1"</d:getetag><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
 </d:response>
</d:multistatus>"#;
        let w = WebDav::new(
            "https://cloud.example.test/remote.php/dav/files/kit/My%20Notes",
            "kit",
            "p",
        );
        let props = w.place("", "1", parse_multistatus(xml).unwrap()).unwrap();
        assert_eq!(
            props,
            vec![
                Prop {
                    rel: "".into(),
                    dir: true,
                    etag: "\"root1\"".into(),
                    size: 0,
                    oc_id: false,
                    ok: true,
                },
                Prop {
                    rel: "Trip & plan.md".into(),
                    dir: false,
                    etag: "\"f1\"".into(),
                    size: 42,
                    oc_id: false,
                    ok: true,
                },
                Prop {
                    rel: "Work".into(),
                    dir: true,
                    etag: "\"w1\"".into(),
                    size: 0,
                    oc_id: false,
                    ok: true,
                },
            ]
        );
    }

    #[test]
    fn a_reply_outside_the_folder_or_without_it_is_an_error() {
        let w = WebDav::new("https://files.example.test/dav/notes/", "u", "p");
        let entry = |href: &str, dir: bool| {
            format!(
                "<d:response><d:href>{href}</d:href><d:propstat><d:prop><d:getetag>\"e\"</d:getetag>{}</d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>",
                if dir {
                    "<d:resourcetype><d:collection/></d:resourcetype>"
                } else {
                    "<d:resourcetype/>"
                }
            )
        };
        let reply = |entries: &[String]| {
            parse_multistatus(&format!(
                "<?xml version=\"1.0\"?><d:multistatus xmlns:d=\"DAV:\">{}</d:multistatus>",
                entries.concat()
            ))
            .unwrap()
        };
        // An entry outside the folder.
        let r = reply(&[
            entry("/dav/notes/", true),
            entry("/dav/other/Plan.md", false),
        ]);
        assert!(w.place("", "1", r).is_err());
        // A subfolder's reply that leaves out the subfolder itself.
        let r = reply(&[entry("/dav/notes/Work/Plan.md", false)]);
        assert!(w.place("Work", "1", r).is_err());
        // The folder alone under another path: that path is learned.
        let r = reply(&[entry("/backend/vault/", true)]);
        assert_eq!(w.place("", "0", r).unwrap().len(), 1);
        assert_eq!(*w.base_path.borrow(), "/backend/vault/");
    }

    #[test]
    fn an_entry_without_its_properties_is_not_ok() {
        let xml = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:">
 <d:response><d:href>/n/Work/</d:href>
  <d:propstat><d:prop><d:getetag/><d:resourcetype/></d:prop><d:status>HTTP/1.1 403 Forbidden</d:status></d:propstat>
 </d:response>
 <d:response><d:href>/n/Shared/</d:href><d:status>HTTP/1.1 423 Locked</d:status></d:response>
 <d:response><d:href>/n/NoTag.md</d:href>
  <d:propstat><d:prop><d:getetag></d:getetag><d:getcontentlength>4</d:getcontentlength></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
 </d:response>
 <d:response><d:href>/n/Plan.md</d:href>
  <d:propstat><d:prop><d:getetag>"p"</d:getetag><d:getcontentlength>4</d:getcontentlength></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  <d:propstat><d:prop><d:resourcetype/></d:prop><d:status>HTTP/1.1 404 Not Found</d:status></d:propstat>
 </d:response>
</d:multistatus>"#;
        let ok: Vec<(String, bool)> = parse_multistatus(xml)
            .unwrap()
            .into_iter()
            .map(|r| (r.path, r.prop.ok))
            .collect();
        assert_eq!(
            ok,
            vec![
                ("/n/Work".to_string(), false),
                ("/n/Shared".to_string(), false),
                ("/n/NoTag.md".to_string(), false),
                ("/n/Plan.md".to_string(), true),
            ]
        );
    }

    #[test]
    fn plain_http_is_refused_except_to_this_computer() {
        assert!(is_plain_http("http://cloud.example.test/dav"));
        assert!(is_plain_http("http://192.168.1.4:8080/dav"));
        assert!(!is_plain_http("https://cloud.example.test/dav"));
        assert!(!is_plain_http("http://localhost:8080/dav"));
        assert!(!is_plain_http("http://127.0.0.1:18731/race"));
        assert!(!is_plain_http("http://[::1]:80/dav"));
        assert!(is_plain_http("http://127.example.test/dav"));
        assert!(is_plain_http("HTTP://cloud.example.test/dav"));
        assert!(is_plain_http(" Http://192.168.1.4/dav"));
        assert!(!is_plain_http("HTTPS://cloud.example.test/dav"));
    }

    #[test]
    fn a_name_or_password_inside_the_address_is_noticed() {
        assert!(has_userinfo("https://kit:hunter2@cloud.example.test/dav"));
        assert!(has_userinfo("https://kit@cloud.example.test"));
        assert!(!has_userinfo(
            "https://cloud.example.test/dav/files/kit@example.test/"
        ));
        assert!(!has_userinfo("https://cloud.example.test/dav"));
    }

    #[test]
    fn urls_escape_each_part() {
        let w = WebDav::new("https://files.example.test/dav/notes/", "u", "p");
        assert_eq!(
            w.url("Work/Trip & plan #2.md"),
            "https://files.example.test/dav/notes/Work/Trip%20%26%20plan%20%232.md"
        );
        assert_eq!(*w.base_path.borrow(), "/dav/notes/");
    }
}
