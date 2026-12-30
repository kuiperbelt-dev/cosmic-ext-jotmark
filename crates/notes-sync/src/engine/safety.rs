//! What a run checks before it trusts a missing file as deleted, besides the folders' markers
//! ([`super::markers`]): that the server honors write conditions, that names line up, and that the
//! deletions are few enough to make without asking. Deletions on the server go to a trash folder
//! there.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::markers::Marker;
use super::{Engine, Error, Local, Report, Result, as_text, hash, now};
use crate::provider::{self, Cond, Listing, Provider, is_under, same_etag};
use crate::store::Base;

/// The hidden folder on the server that deleted files move to, one folder per run.
pub const SERVER_TRASH: &str = ".notes-trash";

/// Days a run's folder stays in [`SERVER_TRASH`].
pub const SERVER_TRASH_DAYS: i64 = 30;

/// Deletions on one side within this many seconds add up for the guard.
pub const DELETION_WINDOW: i64 = 24 * 3600;

/// How often (seconds) the server is asked again whether it honors write conditions.
pub const CONDITIONS_EVERY: i64 = 7 * 24 * 3600;

/// What one run knows about the server's marker and its own deletions.
#[derive(Default)]
pub(super) struct RunState {
    /// The server's marker and its revision, once read.
    pub(super) marker: Option<(Marker, String)>,
    /// The generation was raised before this run's first write on the server.
    pub(super) bumped: bool,
    /// The run made a full listing (not one kept from before).
    pub fresh_listing: bool,
    /// The order file's revision on the server as a full listing of this run saw it: `Some(None)` when it is
    /// not there, `None` when the run listed nothing anew.
    pub(super) order_there: Option<Option<String>>,
    /// Files that were gone here, and there, because the app had named them, see [`named`].
    pub(super) named_here: Named,
    pub(super) named_there: Named,
    /// How often a write or read of each path found the server's revision moved under it.
    changed: BTreeMap<String, usize>,
    /// This run's folder in the server trash.
    trash_dir: Option<String>,
    /// Folders here that a move from the server took a file out of.
    pub(super) emptied: BTreeSet<String>,
    /// The server refused `MOVE`: deletions are plain deletes this run.
    no_move: bool,
}

/// A name in Unicode composed form (NFC), as most servers store it.
fn nfc(s: &str) -> String {
    icu_normalizer::ComposingNormalizerBorrowed::new_nfc()
        .normalize(s)
        .into_owned()
}

/// Deletions a run would make, by path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Deletions {
    /// Gone here; the run would delete them on the server.
    pub remote: Vec<String>,
    /// Gone on the server; the run would move them to the trash here.
    pub local: Vec<String>,
}

impl Deletions {
    fn within(&self, allowed: &Deletions) -> bool {
        self.remote.iter().all(|p| allowed.remote.contains(p))
            && self.local.iter().all(|p| allowed.local.contains(p))
    }
}

/// How many deletions on one side a run makes without asking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guard {
    /// Up to this many always go through.
    pub most: usize,
    /// More than `most` go through only while they are at most this share of the synced files...
    pub percent: usize,
    /// ...and at most this many.
    pub ceiling: usize,
}

impl Default for Guard {
    fn default() -> Guard {
        Guard {
            most: 5,
            percent: 20,
            ceiling: 25,
        }
    }
}

impl Guard {
    /// Whether deleting `n` of `total` synced files needs a yes. A side that lost every file asks
    /// once that is more than one file.
    pub fn asks(&self, n: usize, total: usize, side_empty: bool) -> bool {
        (side_empty && n > 1)
            || (n > self.most && (n * 100 > total * self.percent || n > self.ceiling))
    }
}

/// Whether the deletions empty a folder that held more than one of them: a whole folder gone on
/// one side looks like a drive that is not mounted, not a tidy-up. `remaining(f)` says whether the
/// side still has a file in folder `f`.
fn empties_folder(deleted: &[String], remaining: impl Fn(&str) -> bool) -> bool {
    let mut folders = BTreeSet::new();
    for p in deleted {
        let mut f = p.as_str();
        while let Some((parent, _)) = f.rsplit_once('/') {
            folders.insert(parent);
            f = parent;
        }
    }
    folders
        .into_iter()
        .any(|f| deleted.iter().filter(|p| is_under(p, f)).count() > 1 && !remaining(f))
}

/// Notes with less text than this (in characters) can begin like another by chance: it is a word, or a list's first
/// sign.
const TELLING: usize = 10;

/// How many notes that were empty or had less than [`TELLING`] a side may lose in [`DELETION_WINDOW`] as named ones.
/// As many as [`Guard::most`] lets go anyway: enough for the few notes a day that a sync finds with one word in them,
/// and if they were deleted after all, five words are gone and not a folder of notes.
const SHORT_NAMED: usize = 5;

/// Files that are gone because the app has named them.
#[derive(Default)]
pub(super) struct Named {
    all: BTreeSet<String>,
    /// Those whose text said little, see [`SHORT_NAMED`].
    short: BTreeSet<String>,
}

impl Named {
    /// How many of the deleted files were deletions, and how many were named with little to show for it.
    pub(super) fn count(&self, deleted: &[String]) -> (usize, usize) {
        let named = deleted.iter().filter(|p| self.all.contains(*p)).count();
        let short = deleted.iter().filter(|p| self.short.contains(*p)).count();
        (deleted.len() - named, short)
    }
}

/// The files among `gone` that the app has named: a new note is `Untitled.md` until it has a title, and then is a new
/// file in the same folder that begins with the text last synced for the old one. Each needs a file of its own among
/// `new`, whose text `read` gives. Up to `short_left` may have had next to no text.
fn named(
    gone: &[String],
    bases: &BTreeMap<String, Base>,
    new: &[&String],
    mut short_left: usize,
    mut read: impl FnMut(&str) -> Result<Option<String>>,
) -> Result<Named> {
    let mut old: Vec<(&String, &str)> = gone
        .iter()
        .filter(|p| notes_core::is_untitled(p))
        .filter_map(|p| Some((p, bases.get(p)?.text.as_deref()?.trim_end())))
        .collect();
    // The longest first: a file that begins with it begins with the shorter ones too, and not the other way round.
    old.sort_by_key(|(_, text)| std::cmp::Reverse(text.len()));
    let mut out = Named::default();
    let mut texts: HashMap<&str, Option<String>> = HashMap::new();
    let mut taken = BTreeSet::new();
    for (p, text) in old {
        let short = text.chars().count() < TELLING;
        if short && short_left == 0 {
            continue;
        }
        for q in new.iter().filter(|q| folder_of(q) == folder_of(p)) {
            if taken.contains(q) {
                continue;
            }
            if !texts.contains_key(q.as_str()) {
                texts.insert(q, read(q)?);
            }
            if texts[q.as_str()]
                .as_ref()
                .is_some_and(|t| t.starts_with(text))
            {
                taken.insert(q);
                out.all.insert(p.clone());
                if short {
                    out.short.insert(p.clone());
                    short_left -= 1;
                }
                break;
            }
        }
    }
    Ok(out)
}

fn file_name(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

fn folder_of(p: &str) -> &str {
    p.rsplit_once('/').map_or("", |(f, _)| f)
}

/// A file that says nothing about which one it is.
fn is_blank(b: &Base) -> bool {
    b.size == 0 || b.text.as_ref().is_some_and(|t| t.trim().is_empty())
}

/// The new files of one side, by name and content.
type NewFiles<'a> = HashMap<(&'a str, &'a str), Vec<&'a str>>;

/// What `missing` files can be shown to be: each pairs with a new file of its name and content
/// only when neither could be any other. Where several fit, and for blank files, the folder
/// settles it: the pair whose neighbors went from the same folder to the same folder.
fn certain<'a>(missing: &[(&'a str, &'a Base)], new: &NewFiles<'a>) -> BTreeMap<&'a str, &'a str> {
    let fits: Vec<(&str, &str, bool)> = missing
        .iter()
        .flat_map(|(p, b)| {
            new.get(&(file_name(p), b.hash.as_str()))
                .into_iter()
                .flatten()
                .map(|q| (*p, *q, is_blank(b)))
        })
        .collect();
    let only_one = |fits: &[(&'a str, &'a str, bool)]| {
        let (mut of_p, mut of_q) = (HashMap::new(), HashMap::new());
        for (p, q, _) in fits {
            *of_p.entry(*p).or_insert(0) += 1;
            *of_q.entry(*q).or_insert(0) += 1;
        }
        fits.iter()
            .filter(|(p, q, _)| of_p[p] == 1 && of_q[q] == 1)
            .copied()
            .collect::<Vec<_>>()
    };
    let mut out: BTreeMap<&str, &str> = only_one(&fits)
        .into_iter()
        .filter(|(_, _, blank)| !blank)
        .map(|(p, q, _)| (p, q))
        .collect();
    let went: BTreeSet<(&str, &str)> = out
        .iter()
        .map(|(p, q)| (folder_of(p), folder_of(q)))
        .collect();
    let taken: BTreeSet<&str> = out.values().copied().collect();
    let by_folder: Vec<_> = fits
        .into_iter()
        .filter(|(p, q, _)| {
            !out.contains_key(p)
                && !taken.contains(q)
                && went.contains(&(folder_of(p), folder_of(q)))
        })
        .collect();
    out.extend(only_one(&by_folder).into_iter().map(|(p, q, _)| (p, q)));
    out
}

/// The files here that no base and no server file knows.
fn new_here<'a>(
    bases: &BTreeMap<String, Base>,
    local: &'a BTreeMap<String, Local>,
    listing: &Listing,
    skip: &dyn Fn(&str) -> bool,
) -> NewFiles<'a> {
    let mut out = NewFiles::new();
    for (q, l) in local {
        if !bases.contains_key(q) && !listing.files.contains_key(q) && !skip(q) {
            out.entry((file_name(q), l.hash.as_str()))
                .or_default()
                .push(q);
        }
    }
    out
}

/// Local renames: a base whose file is gone here but still there, and a new local file with its
/// content. A copy changed on the server pairs only with a file of the same name (a move) that
/// can be no other, so the change never lands in the wrong file. An unchanged one pairs with any
/// file of its content.
pub(super) fn rename_pairs(
    bases: &BTreeMap<String, Base>,
    local: &BTreeMap<String, Local>,
    listing: &Listing,
    skip: &dyn Fn(&str) -> bool,
) -> Vec<(String, String)> {
    let missing: Vec<(&str, &Base)> = bases
        .iter()
        .filter(|(p, _)| !skip(p) && !local.contains_key(*p) && listing.files.contains_key(*p))
        .map(|(p, b)| (p.as_str(), b))
        .collect();
    let mut pairs = certain(&missing, &new_here(bases, local, listing, skip));
    let mut taken: BTreeSet<&str> = pairs.values().copied().collect();
    for (p, b) in &missing {
        if pairs.contains_key(p) || !same_etag(&listing.files[*p].etag, &b.etag) {
            continue;
        }
        let found = local.iter().find(|(q, l)| {
            l.hash == b.hash
                && !bases.contains_key(*q)
                && !listing.files.contains_key(*q)
                && !taken.contains(q.as_str())
                && !skip(q)
        });
        if let Some((q, _)) = found {
            taken.insert(q);
            pairs.insert(p, q);
        }
    }
    pairs
        .into_iter()
        .map(|(p, q)| (p.to_string(), q.to_string()))
        .collect()
}

/// A file the server moved: its path at the last sync, its path here, and its path there.
pub(super) struct Moved {
    pub(super) base: String,
    pub(super) here: String,
    pub(super) there: String,
}

impl<P: Provider> Engine<P> {
    /// Files moved on the server: a base whose file is gone there, and the new server file of the
    /// same name and content that can be no other. The file here is the base's, or, when it was
    /// renamed here too, the new local file that can be no other.
    pub(super) fn moved_there(
        &mut self,
        bases: &BTreeMap<String, Base>,
        local: &BTreeMap<String, Local>,
        listing: &Listing,
        skip: &dyn Fn(&str) -> bool,
    ) -> Result<Vec<Moved>> {
        let missing: Vec<(&str, &Base)> = bases
            .iter()
            .filter(|(p, _)| !skip(p) && !listing.files.contains_key(*p))
            .map(|(p, b)| (p.as_str(), b))
            .collect();
        let wanted: BTreeSet<(&str, u64)> = missing
            .iter()
            .map(|(p, b)| (file_name(p), b.size))
            .collect();
        // What the new server files of a wanted name and size hold.
        let mut held: Vec<(&String, String)> = Vec::new();
        for (q, e) in &listing.files {
            if bases.contains_key(q)
                || local.contains_key(q)
                || skip(q)
                || !wanted.contains(&(file_name(q), e.size))
            {
                continue;
            }
            match self.remote.get(q) {
                Ok((data, _)) => held.push((q, hash(&data))),
                Err(provider::Error::NotFound) => {}
                Err(e) => return Err(e.into()),
            }
        }
        let mut new_there = NewFiles::new();
        for (q, h) in &held {
            new_there.entry((file_name(q), h)).or_default().push(q);
        }
        let there = certain(&missing, &new_there);
        let gone: Vec<(&str, &Base)> = missing
            .iter()
            .filter(|(p, _)| !local.contains_key(*p))
            .copied()
            .collect();
        let renamed = certain(&gone, &new_here(bases, local, listing, skip));
        Ok(there
            .into_iter()
            .filter_map(|(base, there)| {
                let here = if local.contains_key(base) {
                    base
                } else {
                    renamed.get(base).copied()?
                };
                Some(Moved {
                    base: base.to_string(),
                    here: here.to_string(),
                    there: there.to_string(),
                })
            })
            .collect())
    }

    /// Lets the next run make these deletions even though they are more than the guard allows.
    pub fn allow_deletions(&mut self, d: Deletions) {
        self.allowed = Some(d);
    }

    /// Keeps the files a run wanted to delete: forgets their bases, so the next run copies each
    /// back to the side that lost it.
    pub fn keep_files(&mut self, d: &Deletions) -> Result<()> {
        let paths: Vec<String> = d.remote.iter().chain(&d.local).cloned().collect();
        self.store.atomically(|s| {
            for p in &paths {
                s.remove_base(p)?;
            }
            Ok(())
        })?;
        Ok(())
    }

    /// Deletes a file on the server by moving it into this run's folder of the server trash, or
    /// with a plain delete where the server does not offer `MOVE`.
    pub(super) fn remove_remote(&mut self, p: &str, etag: &str) -> provider::Result<()> {
        if !self.run.no_move {
            let dir = match &self.run.trash_dir {
                Some(d) => d.clone(),
                None => {
                    // The date leads, for pruning; the rest only has to differ between runs.
                    let d = format!(
                        "{} {}",
                        chrono::Local::now().format("%Y-%m-%d %H%M%S"),
                        &self.new_id()[..8]
                    );
                    self.run.trash_dir = Some(d.clone());
                    d
                }
            };
            match self
                .remote
                .rename(p, &format!("{SERVER_TRASH}/{dir}/{p}"), etag)
            {
                Ok(_) | Err(provider::Error::NotFound) => return Ok(()),
                Err(provider::Error::Unsupported) => self.run.no_move = true,
                Err(e) => return Err(e),
            }
        }
        self.remote.delete(p, &Cond::Match(etag.to_string()))
    }

    /// Drops folders older than [`SERVER_TRASH_DAYS`] from the server trash, once a day. A
    /// failure waits for the next day.
    pub(super) fn prune_server_trash(&mut self) -> Result<()> {
        let today = super::today();
        if self.store.meta("trash_pruned")?.as_deref() == Some(today.as_str()) {
            return Ok(());
        }
        let cutoff = (chrono::Local::now() - chrono::Duration::days(SERVER_TRASH_DAYS))
            .format("%Y-%m-%d")
            .to_string();
        let Ok(folders) = self.remote.folders(SERVER_TRASH) else {
            return Ok(());
        };
        for f in folders {
            let day = f.get(..10).unwrap_or("");
            if chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").is_ok() && day < cutoff.as_str() {
                let _ = self.remote.delete_folder(&format!("{SERVER_TRASH}/{f}"));
            }
        }
        self.store.set_meta("trash_pruned", Some(&today))?;
        Ok(())
    }

    /// The server's answer for `p` moved under the run: list again. A second time in one run,
    /// `p` is reported and left for the next run, so a server whose revisions never hold still
    /// shows as files that did not sync rather than as synced.
    pub(super) fn changed_there(&mut self, p: &str, report: &mut Report, relist: &mut bool) {
        *relist = true;
        let n = self.run.changed.entry(p.to_string()).or_default();
        *n += 1;
        if *n >= 2 && !report.failed.iter().any(|(q, _)| q == p) {
            report.failed.push((
                p.to_string(),
                "server error: a new revision on every read".into(),
            ));
        }
    }

    /// Whether a write or read of `p` already found the server's revision moved this run.
    fn refused_this_run(&self, p: &str) -> bool {
        self.run.changed.contains_key(p)
    }

    /// Lines the listing up with the local names. A server name that is a local name in another
    /// Unicode form (NFC against NFD) is taken as that file. Local names that differ only in case,
    /// where the server kept only some of them, are reported and left alone: the server cannot
    /// hold both, and the one it lacks would otherwise read as deleted there.
    pub(super) fn align_names(
        &self,
        bases: &BTreeMap<String, Base>,
        local: &BTreeMap<String, Local>,
        listing: &mut Listing,
        report: &mut Report,
    ) {
        let mut local_forms: HashMap<String, Vec<&String>> = HashMap::new();
        for l in local.keys().filter(|l| !listing.files.contains_key(*l)) {
            local_forms.entry(nfc(l)).or_default().push(l);
        }
        let mut remote_forms: HashMap<String, Vec<&String>> = HashMap::new();
        for r in listing.files.keys() {
            remote_forms.entry(nfc(r)).or_default().push(r);
        }
        let moves: Vec<(String, String)> = listing
            .files
            .keys()
            .filter(|r| !local.contains_key(*r))
            .filter_map(|r| {
                let key = nfc(r);
                match (local_forms.get(&key)?.as_slice(), remote_forms[&key].len()) {
                    ([l], 1) if *l != r => Some((r.clone(), (*l).clone())),
                    _ => None,
                }
            })
            .collect();
        for (r, l) in moves {
            if let Some(e) = listing.files.remove(&r) {
                listing.files.insert(l, e);
            }
        }

        let mut folded: BTreeMap<String, Vec<&String>> = BTreeMap::new();
        for l in local.keys() {
            folded.entry(nfc(l).to_lowercase()).or_default().push(l);
        }
        for names in folded.values().filter(|n| n.len() > 1) {
            let there = names
                .iter()
                .filter(|n| listing.files.contains_key(**n))
                .count();
            let lost = names.iter().any(|n| {
                !listing.files.contains_key(*n)
                    && (bases.contains_key(*n) || self.refused_this_run(n))
            });
            if there > 0 && lost {
                let why = if names.iter().all(|n| nfc(n) == nfc(names[0])) {
                    "another note has the same name written another way, and the server keeps one"
                } else {
                    "another note's name differs only in case, and the server keeps one"
                };
                for n in names {
                    if !report.failed.iter().any(|(q, _)| q == *n) {
                        report.failed.push(((*n).clone(), why.into()));
                    }
                }
            }
        }
    }

    fn window(&self, side: &str) -> Result<usize> {
        let v = self
            .store
            .meta(&format!("window_{side}"))?
            .unwrap_or_default();
        let mut parts = v.split_whitespace().map(|x| x.parse::<i64>().unwrap_or(0));
        let (start, count) = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
        Ok(if now() - start < DELETION_WINDOW {
            count as usize
        } else {
            0
        })
    }

    /// How many more notes with next to no text may count as named on this side, see [`SHORT_NAMED`].
    fn short_left(&self, side: &str, this_run: &Named) -> Result<usize> {
        let used = self.window(side)? + this_run.short.len();
        Ok(SHORT_NAMED.saturating_sub(used))
    }

    /// Adds a run's deletions on each side to the rolling counts; a yes from the user starts them
    /// again.
    pub(super) fn note_deletions(&self, report: &Report, said_yes: bool) -> Result<()> {
        let (remote, short_remote) = self.run.named_here.count(&report.deleted_remote);
        let (local, short_local) = self.run.named_there.count(&report.trashed);
        for (side, n) in [
            ("remote", remote),
            ("local", local),
            ("short_remote", short_remote),
            ("short_local", short_local),
        ] {
            let key = format!("window_{side}");
            if said_yes {
                self.store.set_meta(&key, None)?;
                continue;
            }
            if n == 0 {
                continue;
            }
            let v = self.store.meta(&key)?.unwrap_or_default();
            let start = v
                .split_whitespace()
                .next()
                .and_then(|x| x.parse::<i64>().ok())
                .filter(|s| now() - s < DELETION_WINDOW)
                .unwrap_or_else(now);
            let total = self.window(side)? + n;
            self.store
                .set_meta(&key, Some(&format!("{start} {total}")))?;
        }
        Ok(())
    }

    /// Asks the remote once whether it honors write conditions, and has it check them itself when
    /// it does not.
    pub(super) fn check_conditions(&mut self) -> Result<()> {
        // A proxy put in front of the server later can change the answer: ask again now and then.
        let fresh = super::markers::meta_num(self.store.meta("conditions_at")?)
            .is_some_and(|t| now() - t < CONDITIONS_EVERY);
        let known = self.store.meta("conditions")?.filter(|_| fresh);
        let honored = match known.as_deref() {
            Some(v) => v == "honored",
            None => match self.remote.probe_conditions() {
                Ok(ok) => {
                    self.store
                        .set_meta("conditions", Some(if ok { "honored" } else { "ignored" }))?;
                    self.store
                        .set_meta("conditions_at", Some(&now().to_string()))?;
                    ok
                }
                Err(e @ (provider::Error::Offline(_) | provider::Error::Auth)) => {
                    return Err(e.into());
                }
                // Unknown: check each write this run and ask again next run.
                Err(_) => false,
            },
        };
        self.remote.check_conditions_first(!honored);
        Ok(())
    }

    /// Stops the run when it would delete more on one side than the guard allows, unless the user
    /// said yes to exactly these.
    pub(super) fn check_deletions(
        &mut self,
        bases: &BTreeMap<String, Base>,
        local: &BTreeMap<String, Local>,
        listing: &Listing,
        renames: &[(String, String)],
        skip: &dyn Fn(&str) -> bool,
    ) -> Result<()> {
        let mut d = Deletions::default();
        for (p, b) in bases {
            if skip(p) {
                continue;
            }
            let here = local.get(p);
            let there = listing.files.get(p);
            // A file with the same content under a new name here is a rename, not a deletion.
            if here.is_none()
                && there.is_some_and(|e| same_etag(&e.etag, &b.etag))
                && !renames.iter().any(|(from, _)| from == p)
            {
                d.remote.push(p.clone());
            }
            if there.is_none()
                && here.is_some_and(|l| l.hash == b.hash)
                && !renames.iter().any(|(from, _)| from == p)
            {
                d.local.push(p.clone());
            }
        }
        // Looked at in an earlier pass, when their new files were still new.
        d.remote.retain(|p| !self.run.named_here.all.contains(p));
        d.local.retain(|p| !self.run.named_there.all.contains(p));
        let came = |q: &str| renames.iter().any(|(_, to)| to == q);
        let is_new = |q: &str| q.ends_with(".md") && !bases.contains_key(q) && !came(q);
        let new: Vec<&String> = local
            .keys()
            .filter(|q| is_new(q) && !listing.files.contains_key(*q))
            .collect();
        let left = self.short_left("short_remote", &self.run.named_here)?;
        let here = named(&d.remote, bases, &new, left, |q| {
            Ok(self.read_local(q).and_then(|data| as_text(q, &data)))
        })?;
        let new: Vec<&String> = listing
            .files
            .keys()
            .filter(|q| is_new(q) && !local.contains_key(*q))
            .collect();
        let left = self.short_left("short_local", &self.run.named_there)?;
        let there = named(&d.local, bases, &new, left, |q| match self.remote.get(q) {
            Ok((data, _)) => Ok(as_text(q, &data)),
            Err(e @ (provider::Error::Offline(_) | provider::Error::Auth)) => Err(e.into()),
            // It proves nothing then.
            Err(_) => Ok(None),
        })?;
        d.remote.retain(|p| !here.all.contains(p));
        d.local.retain(|p| !there.all.contains(p));
        for (run, now) in [
            (&mut self.run.named_here, here),
            (&mut self.run.named_there, there),
        ] {
            run.all.extend(now.all);
            run.short.extend(now.short);
        }
        let total = bases.len();
        // Deletions earlier in the window count with this run's, so a slow leak asks too.
        let side_asks = |n: usize, window: usize, empty: bool| {
            n > 0 && (self.guard.asks(n, total, empty) || self.guard.asks(n + window, total, false))
        };
        let asks = side_asks(d.remote.len(), self.window("remote")?, local.is_empty())
            || empties_folder(&d.remote, |f| local.keys().any(|k| is_under(k, f)))
            || side_asks(
                d.local.len(),
                self.window("local")?,
                listing.files.is_empty(),
            )
            || empties_folder(&d.local, |f| listing.files.keys().any(|k| is_under(k, f)));
        if asks && !self.allowed.as_ref().is_some_and(|a| d.within(a)) {
            return Err(Error::Deletions(d));
        }
        Ok(())
    }
}

/// Turns a failure that belongs to one file into a line of the report, so the run goes on. Being
/// offline, a refused sign-in and database errors still stop the run.
pub(super) fn per_file(report: &mut Report, p: &str, r: Result<bool>) -> Result<bool> {
    match r {
        Err(Error::Remote(e))
            if !matches!(e, provider::Error::Offline(_) | provider::Error::Auth) =>
        {
            report.failed.push((p.to_string(), e.to_string()));
            Ok(false)
        }
        Err(Error::Io(e)) => {
            report.failed.push((p.to_string(), e.to_string()));
            Ok(false)
        }
        other => other,
    }
}
