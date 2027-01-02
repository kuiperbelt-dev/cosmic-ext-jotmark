//! A folder of notes in Google Drive as a remote, over [`google_drive`].
//!
//! Drive lets two files in one folder share a name. A listing keeps the name for the one created
//! first (the lowest id on a tie) and renames each other one on Drive to `Name (1).md` and up, so
//! every file has a path of its own and none is left out. Folders that share a name read as one,
//! and new files go into the oldest. A `/` in a name becomes `-`.
//!
//! Each write looks at the file just before it. A save by someone else that lands after that look
//! is found in the file's revisions afterwards and put next to the note as a conflict copy.
//!
//! The date of a note goes in the private property `written`, as `<RFC 3339> <md5Checksum of that
//! content>`, and counts while the checksum fits. Drive's `modifiedTime` stays its own.
//!
//! Deleting moves to Drive's trash, so there is no [`SERVER_TRASH`] folder. Google Docs and
//! shortcuts are passed over.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::SystemTime;

use google_drive::{Client, File, Urls, md5_hex, older};
use google_signin::Session;
use icu_normalizer::{ComposingNormalizerBorrowed, DecomposingNormalizerBorrowed};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::{Value, json};

use crate::engine::SERVER_TRASH;
use crate::provider::{
    Cond, Entry, Error, Listing, Provider, Result, is_listed, is_synced, parse_time, rfc3339,
};

/// The private mark of the sync folder, by which it is found under any name.
const MARK: (&str, &str) = ("jotmark", "root");
/// The private property that holds a file's date.
const WRITTEN: &str = "written";
/// How far up a file's folders are followed.
const DEEPEST: usize = 100;

impl From<google_drive::Error> for Error {
    fn from(e: google_drive::Error) -> Error {
        match e {
            google_drive::Error::Offline(why) => Error::Offline(why),
            google_drive::Error::Auth => Error::Auth,
            google_drive::Error::NotFound => Error::NotFound,
            google_drive::Error::Full => Error::Full,
            google_drive::Error::Other(why) => Error::Other(why),
        }
    }
}

pub struct Drive {
    client: Client,
    /// Ids by path, of the files last seen.
    ids: HashMap<String, String>,
    /// `md5Checksum` and date by id, of the files of the last full listing.
    dates: HashMap<String, (String, Option<SystemTime>)>,
    /// The content last read of each hidden file, with its `md5Checksum`.
    hidden: HashMap<String, (String, Vec<u8>)>,
    /// Folder ids by path, found in this run.
    folders: HashMap<String, Vec<String>>,
    /// Drive said the storage is full: no more content goes up until the next listing.
    full: bool,
}

/// When the content of `f` was last written: what `written` says of this content, else (saved by
/// another program, or without the property) Drive's `modifiedTime`.
fn date(f: &File) -> Option<SystemTime> {
    let ours = f
        .props
        .get(WRITTEN)
        .and_then(Value::as_str)
        .and_then(|w| w.split_once(' '))
        .filter(|(_, md5)| !f.md5.is_empty() && *md5 == f.md5)
        .and_then(|(t, _)| parse_time(t));
    ours.or_else(|| parse_time(&f.modified))
}

/// The properties that say `data` was last written at `modified`.
fn written(modified: SystemTime, data: &[u8]) -> Value {
    json!({ WRITTEN: format!("{} {}", rfc3339(modified), md5_hex(data)) })
}

fn oldest_first(files: &mut [File]) {
    files.sort_by(older);
}

/// The type a file's content is sent as.
fn mime(path: &str) -> &'static str {
    let ext = path.rsplit_once('.').map_or("", |(_, e)| e);
    match ext.to_ascii_lowercase().as_str() {
        "md" => "text/markdown",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

fn encode(s: &str) -> String {
    utf8_percent_encode(s, NON_ALPHANUMERIC).to_string()
}

fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

/// The first of `stem (1).ext`, `stem (2).ext` that is not in `used`.
fn free_name(name: &str, used: &BTreeSet<String>) -> String {
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => name.split_at(i),
        _ => (name, ""),
    };
    (1..)
        .map(|n| format!("{stem} ({n}){ext}"))
        .find(|c| !used.contains(c))
        .unwrap_or_default()
}

impl Drive {
    /// `name` is the folder in My Drive, and `folder` its id when it was found before; keep what
    /// [`Drive::folder_id`] says after a run.
    pub fn new(session: Session, urls: Urls, name: &str, folder: Option<String>) -> Drive {
        Drive {
            client: Client::new(session, urls, MARK, name, folder),
            ids: HashMap::new(),
            dates: HashMap::new(),
            hidden: HashMap::new(),
            folders: HashMap::new(),
            full: false,
        }
    }

    pub fn folder_id(&self) -> Option<&str> {
        self.client.folder_id()
    }

    /// The ids of the synced files by path. Keep them with [`Drive::folder_id`] and give them back
    /// with [`Drive::set_ids`]: a file a listing leaves out is then still asked about by its id.
    pub fn ids(&self) -> &HashMap<String, String> {
        &self.ids
    }

    pub fn set_ids(&mut self, ids: HashMap<String, String>) {
        self.ids = ids;
    }

    /// Forgets what was found about folders, so that it is looked up anew.
    fn forget_folders(&mut self) {
        self.folders.clear();
        self.client.recheck();
    }

    fn meta(&mut self, id: &str) -> Result<File> {
        Ok(self.client.meta(id)?)
    }

    fn change(&mut self, id: &str, query: &str, what: &Value) -> Result<File> {
        Ok(self.client.change(id, query, what)?)
    }

    fn children(&mut self, parents: &[String], names: &[String]) -> Result<Vec<File>> {
        Ok(self.client.children(parents, names)?)
    }

    /// The ids of the folders at `dir`, oldest first; with `make`, missing ones are made.
    fn folder_ids(&mut self, dir: &str, make: bool) -> Result<Vec<String>> {
        if self.client.take_lost() {
            self.folders.clear();
        }
        let Some(root) = self.client.folder(make)? else {
            return Ok(Vec::new());
        };
        let mut ids = vec![root];
        let mut at = String::new();
        for part in dir.split('/').filter(|p| !p.is_empty()) {
            at = join(&at, part);
            if let Some(known) = self.folders.get(&at) {
                ids = known.clone();
                continue;
            }
            let names = [part.to_string()];
            let mut found = self.children(&ids, &names)?;
            found.retain(|f| f.is_folder() && f.name == part);
            if found.is_empty() {
                if !make {
                    return Ok(Vec::new());
                }
                let parent = ids[0].clone();
                let made = self.client.make_folder(&parent, part)?;
                found = self.children(&ids, &names)?;
                found.retain(|f| f.is_folder() && f.name == part);
                if found.is_empty() {
                    ids = vec![made];
                    self.folders.insert(at.clone(), ids.clone());
                    continue;
                }
            }
            ids = found.into_iter().map(|f| f.id).collect();
            self.folders.insert(at.clone(), ids.clone());
        }
        Ok(ids)
    }

    /// The files at `path` now, oldest first. A name written in another Unicode form counts when
    /// none matches as written.
    fn lookup(&mut self, path: &str) -> Result<Vec<File>> {
        let (dir, name) = split(path);
        // A file in the trashed sync folder is itself trashed, so the folder needs no look of
        // its own for a file right in it.
        let parents = match self.client.folder_id() {
            Some(id) if dir.is_empty() => vec![id.to_string()],
            _ => self.folder_ids(dir, false)?,
        };
        if let Some(id) = self.ids.get(path).cloned() {
            match self.meta(&id) {
                Ok(f)
                    if !f.trashed
                        && f.is_content()
                        && f.name == name
                        && parents.contains(&f.parent) =>
                {
                    return Ok(vec![f]);
                }
                Ok(_) | Err(Error::NotFound) => {
                    self.ids.remove(path);
                }
                Err(e) => return Err(e),
            }
        }
        // Looked for by name, the folders have to be known to be there.
        let parents = self.folder_ids(dir, false)?;
        let mut names = vec![name.to_string()];
        for other in [
            ComposingNormalizerBorrowed::new_nfc()
                .normalize(name)
                .into_owned(),
            DecomposingNormalizerBorrowed::new_nfd()
                .normalize(name)
                .into_owned(),
        ] {
            if !names.contains(&other) {
                names.push(other);
            }
        }
        let mut found = self.children(&parents, &names)?;
        found.retain(|f| f.is_content() && names.contains(&f.name));
        if found.iter().any(|f| f.name == name) {
            found.retain(|f| f.name == name);
        }
        if let Some(f) = found.first() {
            self.ids.insert(path.to_string(), f.id.clone());
        }
        Ok(found)
    }

    /// The file at `path` when it still has the revision `etag`.
    fn unchanged(&mut self, path: &str, etag: &str) -> Result<Option<File>> {
        match self.lookup(path)?.into_iter().next() {
            None => Ok(None),
            Some(f) if f.md5 == etag => Ok(Some(f)),
            Some(_) => Err(Error::Changed),
        }
    }

    fn download(&mut self, id: &str) -> Result<Vec<u8>> {
        Ok(self.client.download(id)?)
    }

    /// Sends `data` as the content of the file `id`, or of a new file `what` describes. `look`
    /// runs once Drive is ready to take the content, as near the write as can be.
    fn upload(
        &mut self,
        id: Option<&str>,
        path: &str,
        what: &Value,
        data: &[u8],
        look: impl FnOnce(&mut Drive) -> Result<()>,
    ) -> Result<File> {
        let upload = self.client.begin_upload(id, what)?;
        look(self)?;
        Ok(self.client.finish_upload(upload, mime(path), data)?)
    }

    fn create(
        &mut self,
        parent: &str,
        path: &str,
        data: &[u8],
        look: bool,
        modified: Option<SystemTime>,
    ) -> Result<File> {
        let name = split(path).1;
        let mut what = json!({ "name": name, "parents": [parent] });
        if mime(path) != "application/octet-stream" {
            what["mimeType"] = json!(mime(path));
        }
        if let Some(t) = modified {
            what["appProperties"] = written(t, data);
        }
        self.upload(None, path, &what, data, |d| {
            if look && !d.lookup(path)?.is_empty() {
                return Err(Error::Changed);
            }
            Ok(())
        })
    }

    /// After writing over `path`: content someone saved in between becomes a conflict copy.
    fn keep_overwritten(&mut self, path: &str, ours: &File, expected: &str) -> Result<()> {
        let Some(lost) = self.client.overwritten(ours, expected)? else {
            return Ok(());
        };
        let (dir, _) = split(path);
        let parents = self.folder_ids(dir, false)?;
        let used: BTreeSet<String> = self
            .children(&parents, &[])?
            .into_iter()
            .map(|f| join(dir, &f.name))
            .collect();
        let day = chrono::Local::now().format("%Y-%m-%d").to_string();
        let copy = notes_core::conflict_rel(path, &day, |r| used.contains(r));
        self.create(
            &ours.parent,
            &copy,
            &lost.data,
            false,
            parse_time(&lost.modified),
        )?;
        Ok(())
    }

    /// The whole tree below the sync folder, giving files that share a path names of their own.
    fn tree(&mut self) -> Result<(BTreeMap<String, Entry>, Vec<String>)> {
        let Some(root) = self.client.folder(false)? else {
            return Err(Error::NotFound);
        };
        let mut all = self.client.search("trashed = false")?;
        oldest_first(&mut all);
        let mut inside: HashMap<String, Vec<File>> = HashMap::new();
        for f in all {
            inside.entry(f.parent.clone()).or_default().push(f);
        }
        self.dates.clear();
        let mut files = BTreeMap::new();
        let mut unlisted = Vec::new();
        let mut ids_now = HashMap::new();
        let mut dirs = HashMap::new();
        let mut queue = vec![(String::new(), vec![root])];
        while let Some((dir, ids)) = queue.pop() {
            for id in &ids {
                dirs.insert(id.clone(), dir.clone());
            }
            let mut kids: Vec<File> = ids
                .iter()
                .flat_map(|id| inside.remove(id).unwrap_or_default())
                .filter(|f| f.is_folder() || f.is_content())
                .collect();
            oldest_first(&mut kids);
            for f in kids.iter_mut().filter(|f| f.name.contains('/')) {
                let name = f.name.replace('/', "-");
                self.change(&f.id, "", &json!({ "name": name }))?;
                f.name = name;
            }
            let mut used: BTreeSet<String> = kids.iter().map(|f| f.name.clone()).collect();
            let mut taken = BTreeSet::new();
            let mut folders: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for f in kids {
                let mut path = join(&dir, &f.name);
                if f.is_folder() {
                    if is_synced(&path) {
                        folders.entry(path).or_default().push(f.id);
                    }
                    continue;
                }
                if !is_listed(&path) {
                    continue;
                }
                if !taken.insert(f.name.clone()) {
                    let name = free_name(&f.name, &used);
                    match self.change(&f.id, "", &json!({ "name": name })) {
                        Ok(_) => {}
                        Err(e @ (Error::Offline(_) | Error::Auth)) => return Err(e),
                        Err(_) => {
                            unlisted.push(path);
                            continue;
                        }
                    }
                    path = join(&dir, &name);
                    used.insert(name.clone());
                    taken.insert(name);
                }
                if f.md5.is_empty() {
                    unlisted.push(path);
                    continue;
                }
                self.dates.insert(f.id.clone(), (f.md5.clone(), date(&f)));
                ids_now.insert(path.clone(), f.id);
                files.insert(
                    path,
                    Entry {
                        etag: f.md5,
                        size: f.size,
                    },
                );
            }
            queue.extend(folders);
        }
        self.ask_for_missing(&dirs, &mut files, &mut unlisted, &mut ids_now)?;
        self.ids = ids_now;
        // A path that could not be told apart is neither listed nor taken as gone.
        for p in &unlisted {
            files.remove(p);
        }
        Ok((files, unlisted))
    }

    /// A listing can leave a file out, so each known file it lacks is asked for by its id: it is
    /// gone only when Drive says it is not there, is trashed or is outside the sync folder.
    /// `dirs` holds the listed folders by id.
    fn ask_for_missing(
        &mut self,
        dirs: &HashMap<String, String>,
        files: &mut BTreeMap<String, Entry>,
        unlisted: &mut Vec<String>,
        ids_now: &mut HashMap<String, String>,
    ) -> Result<()> {
        let listed: BTreeSet<&String> = ids_now.values().collect();
        let missing: Vec<(String, String)> = self
            .ids
            .iter()
            .filter(|(path, id)| is_listed(path) && !listed.contains(id))
            .map(|(path, id)| (path.clone(), id.clone()))
            .collect();
        // The hidden files are not listed: their ids stay.
        for (path, id) in &self.ids {
            if !is_listed(path) {
                ids_now.insert(path.clone(), id.clone());
            }
        }
        for (was, id) in missing {
            let found = self.meta(&id).and_then(|f| {
                if f.trashed {
                    return Ok(None);
                }
                let dir = self.dir_of(&f.parent, dirs)?;
                Ok(dir.map(|dir| (join(&dir, &f.name), f)))
            });
            match found {
                Ok(Some((path, f))) if is_listed(&path) => {
                    if files.contains_key(&path) || f.md5.is_empty() {
                        unlisted.push(path.clone());
                    } else {
                        let entry = Entry {
                            etag: f.md5,
                            size: f.size,
                        };
                        files.insert(path.clone(), entry);
                    }
                    ids_now.insert(path, id);
                }
                Ok(_) | Err(Error::NotFound) => {}
                Err(e @ (Error::Offline(_) | Error::Auth)) => return Err(e),
                Err(_) => {
                    unlisted.push(was.clone());
                    ids_now.insert(was, id);
                }
            }
        }
        for p in unlisted.iter() {
            files.remove(p);
        }
        Ok(())
    }

    /// The path of the folder `id` below the sync folder, `None` when it is not below it or is
    /// trashed. A folder the listing left out is followed upwards.
    fn dir_of(&mut self, id: &str, dirs: &HashMap<String, String>) -> Result<Option<String>> {
        let mut id = id.to_string();
        let mut names: Vec<String> = Vec::new();
        for _ in 0..DEEPEST {
            if let Some(dir) = dirs.get(&id) {
                let below = names.iter().rev().fold(dir.clone(), |d, n| join(&d, n));
                return Ok(Some(below));
            }
            if id.is_empty() {
                return Ok(None);
            }
            match self.meta(&id) {
                Ok(f) if f.is_folder() && !f.trashed => {
                    names.push(f.name);
                    id = f.parent;
                }
                Ok(_) | Err(Error::NotFound) => return Ok(None),
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }
}

impl Drive {
    /// The write behind `put`.
    fn write(
        &mut self,
        path: &str,
        data: &[u8],
        cond: &Cond,
        modified: Option<SystemTime>,
    ) -> Result<File> {
        Ok(match cond {
            Cond::Absent => {
                // The one look for a file of this name is the one just before the upload.
                let parent = self.folder_ids(split(path).0, true)?.swap_remove(0);
                self.create(&parent, path, data, true, modified)?
            }
            Cond::Match(etag) => {
                let Some(f) = self.unchanged(path, etag)? else {
                    return Err(Error::Changed);
                };
                let what = match modified {
                    Some(t) => json!({ "appProperties": written(t, data) }),
                    None => json!({}),
                };
                let written = self.upload(Some(&f.id), path, &what, data, |d| {
                    match d.unchanged(path, etag)? {
                        Some(now) if now.id == f.id => Ok(()),
                        _ => Err(Error::Changed),
                    }
                })?;
                if is_synced(path) {
                    // The write is done either way. A copy that cannot be made leaves the
                    // overwritten content in Drive's version history.
                    if let Err(e) = self.keep_overwritten(path, &written, etag) {
                        cosmic_ext_log::warning!(
                            "sync",
                            "Drive: an overwritten version got no copy: {e}"
                        );
                    }
                }
                written
            }
        })
    }
}

impl Provider for Drive {
    fn state(&self) -> Option<String> {
        Some(json!({ "folder": self.client.folder_id(), "ids": self.ids }).to_string())
    }

    fn restore(&mut self, state: &str) {
        let v: Value = serde_json::from_str(state).unwrap_or_default();
        if let Some(folder) = v["folder"].as_str() {
            self.client.set_folder_id(folder);
        }
        if let Ok(ids) = serde_json::from_value(v["ids"].clone()) {
            self.ids = ids;
        }
    }

    fn file_state(&self, path: &str) -> Option<String> {
        Some(self.ids.get(path).cloned().unwrap_or_default())
    }

    fn restore_file(&mut self, path: &str, id: &str) {
        if id.is_empty() {
            self.ids.remove(path);
        } else {
            self.ids.insert(path.to_string(), id.to_string());
        }
    }

    fn secret(&self) -> Option<String> {
        Some(self.client.session().refresh_token().to_string())
    }

    fn list(&mut self, token: Option<&str>) -> Result<Option<Listing>> {
        self.full = false;
        if let Some(t) = token {
            match self.client.changed(t).map_err(Error::from) {
                Ok(false) => return Ok(None),
                Ok(true) => {}
                Err(e @ (Error::Offline(_) | Error::Auth)) => return Err(e),
                // A token Drive no longer takes: list in full.
                Err(_) => {}
            }
        }
        // Taken before the listing, so a change made while it runs shows next time.
        let start = self.client.start_token()?;
        self.forget_folders();
        let (files, unlisted) = self.tree()?;
        Ok(Some(Listing {
            files,
            token: start.filter(|_| unlisted.is_empty()),
            unlisted,
        }))
    }

    fn get(&mut self, path: &str) -> Result<(Vec<u8>, String)> {
        // The markers are hidden files and are always looked up anew.
        if is_synced(path)
            && let Some(id) = self.ids.get(path).cloned()
        {
            match self.download(&id) {
                Ok(data) => {
                    let etag = md5_hex(&data);
                    return Ok((data, etag));
                }
                Err(Error::NotFound) => {
                    self.ids.remove(path);
                }
                Err(e) => return Err(e),
            }
        }
        let Some(f) = self.lookup(path)?.into_iter().next() else {
            return Err(Error::NotFound);
        };
        if let Some((md5, data)) = self.hidden.get(path)
            && *md5 == f.md5
        {
            return Ok((data.clone(), md5.clone()));
        }
        let data = self.download(&f.id)?;
        let etag = md5_hex(&data);
        if !is_synced(path) {
            self.hidden
                .insert(path.to_string(), (etag.clone(), data.clone()));
        }
        Ok((data, etag))
    }

    fn get_dated(&mut self, path: &str) -> Result<(Vec<u8>, String, Option<SystemTime>)> {
        let (data, etag) = self.get(path)?;
        // A listing tells the date; without one, or for a newer content, the file is asked.
        let date = match self.ids.get(path).cloned() {
            None => None,
            Some(id) => match self.dates.get(&id) {
                Some((md5, date)) if *md5 == etag => *date,
                _ => self
                    .meta(&id)
                    .ok()
                    .filter(|f| f.md5 == etag)
                    .and_then(|f| date(&f)),
            },
        };
        Ok((data, etag, date))
    }

    fn put(&mut self, path: &str, data: &[u8], cond: &Cond) -> Result<String> {
        self.put_dated(path, data, cond, None)
    }

    fn put_dated(
        &mut self,
        path: &str,
        data: &[u8],
        cond: &Cond,
        modified: Option<SystemTime>,
    ) -> Result<String> {
        if self.full {
            return Err(Error::Full);
        }
        let written = self.write(path, data, cond, modified);
        self.full = matches!(written, Err(Error::Full));
        let written = written?;
        // A file made inside a folder that was trashed meanwhile is in the trash with it.
        if written.trashed {
            self.forget_folders();
            return Err(Error::Changed);
        }
        self.ids.insert(path.to_string(), written.id);
        Ok(written.md5)
    }

    fn delete(&mut self, path: &str, cond: &Cond) -> Result<()> {
        let found = match cond {
            Cond::Match(etag) => self.unchanged(path, etag)?,
            Cond::Absent => match self.lookup(path)?.is_empty() {
                true => None,
                false => return Err(Error::Changed),
            },
        };
        let Some(f) = found else {
            return Ok(());
        };
        let trashed = self.change(&f.id, "", &json!({ "trashed": true }))?;
        // Saved between the look and the move: it comes back out of the trash.
        if trashed.md5 != f.md5 {
            self.change(&f.id, "", &json!({ "trashed": false }))?;
            return Err(Error::Changed);
        }
        self.ids.remove(path);
        Ok(())
    }

    fn rename(&mut self, from: &str, to: &str, etag: &str) -> Result<String> {
        // Deleted files go to Drive's own trash, through `delete`.
        if to.split('/').next() == Some(SERVER_TRASH) {
            return Err(Error::Unsupported);
        }
        let Some(f) = self.unchanged(from, etag)? else {
            return Err(Error::NotFound);
        };
        if !self.lookup(to)?.is_empty() {
            return Err(Error::Changed);
        }
        // A file must not be moved into a folder that was trashed since it was found.
        self.forget_folders();
        let (dir, name) = split(to);
        let parent = self.folder_ids(dir, true)?.swap_remove(0);
        let query = if parent == f.parent {
            String::new()
        } else {
            format!(
                "&addParents={}&removeParents={}",
                encode(&parent),
                encode(&f.parent)
            )
        };
        let moved = self.change(&f.id, &query, &json!({ "name": name }))?;
        self.ids.remove(from);
        self.ids.insert(to.to_string(), f.id);
        Ok(moved.md5)
    }

    /// The engine calls this at the start of every run.
    fn check_conditions_first(&mut self, _on: bool) {
        self.forget_folders();
    }

    fn probe_conditions(&mut self) -> Result<bool> {
        Ok(false)
    }

    fn folders(&mut self, dir: &str) -> Result<Vec<String>> {
        let ids = self.folder_ids(dir, false)?;
        let mut names: Vec<String> = self
            .children(&ids, &[])?
            .into_iter()
            .filter(File::is_folder)
            .map(|f| f.name)
            .collect();
        names.sort();
        names.dedup();
        Ok(names)
    }

    fn delete_folder(&mut self, dir: &str) -> Result<()> {
        if dir.is_empty() {
            return Err(Error::Unsupported);
        }
        for id in self.folder_ids(dir, false)? {
            self.change(&id, "", &json!({ "trashed": true }))?;
        }
        Ok(())
    }
}
