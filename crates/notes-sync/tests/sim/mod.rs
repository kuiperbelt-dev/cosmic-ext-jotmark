//! The random two-device run, shared by the in-memory and WebDAV simulations.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use notes_sync::engine::Error;
use notes_sync::{Engine, Provider, Store};

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

#[derive(Debug, Default)]
pub struct Totals {
    pub merged: usize,
    pub conflicts: usize,
    pub stopped: usize,
    pub dropped: usize,
    pub renamed: usize,
    pub trashed: usize,
    /// Runs the deletion guard stopped.
    pub asked: usize,
}

impl Totals {
    pub fn add(&mut self, o: Totals) {
        self.merged += o.merged;
        self.conflicts += o.conflicts;
        self.stopped += o.stopped;
        self.dropped += o.dropped;
        self.renamed += o.renamed;
        self.trashed += o.trashed;
        self.asked += o.asked;
    }
}

struct Device<P: Provider> {
    _dir: tempfile::TempDir,
    vault: PathBuf,
    db: PathBuf,
    engine: Engine<P>,
}

impl<P: Provider> Device<P> {
    fn new(remote: P) -> Device<P> {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("vault");
        fs::create_dir_all(&vault).unwrap();
        let db = dir.path().join("sync.db");
        let engine = Engine::new(&vault, Store::open(&db).unwrap(), remote);
        Device {
            _dir: dir,
            vault,
            db,
            engine,
        }
    }

    fn notes(&self) -> Vec<String> {
        let mut v: Vec<String> = all_files(&self.vault, "", false).into_keys().collect();
        v.sort();
        v
    }
}

/// Files below `dir` with their text; dot folders only when `dots`.
pub fn all_files(dir: &Path, rel: &str, dots: bool) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Ok(rd) = fs::read_dir(dir) else {
        return out;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') && !(dots && name == ".trash") {
            continue;
        }
        let r = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        if e.file_type().unwrap().is_dir() {
            out.extend(all_files(&e.path(), &r, dots));
        } else {
            out.insert(
                r,
                String::from_utf8_lossy(&fs::read(e.path()).unwrap()).into_owned(),
            );
        }
    }
    out
}

/// Runs `steps` random actions on two devices sharing one remote. `make` gives each device its
/// provider; `drop_in(n)` makes the remote fail its `n`th call from now; `heal` ends any failure.
pub fn run<P: Provider>(
    seed: u64,
    steps: usize,
    make: impl Fn() -> P,
    drop_in: impl Fn(usize),
    heal: impl Fn(),
) -> Totals {
    let mut rng = Rng::new(seed);
    let mut devs = [Device::new(make()), Device::new(make())];
    let mut totals = Totals::default();
    let mut seq = 0u32;
    let mut written: BTreeSet<String> = BTreeSet::new();
    let mut removed: BTreeSet<String> = BTreeSet::new();
    let names = [
        "Plan.md",
        "Trip.md",
        "Shop.md",
        "Work/Notes.md",
        "Work/Todo.md",
    ];
    let mut token = |side: usize| {
        seq += 1;
        format!("t{side}-{seq}")
    };
    for _ in 0..steps {
        let side = rng.below(2);
        let d = &mut devs[side];
        let notes = d.notes();
        match rng.below(10) {
            // Edit a line of a note: replace it, add one, remove one, or flip its box.
            0..=3 if !notes.is_empty() => {
                let path = d.vault.join(&notes[rng.below(notes.len())]);
                let text = fs::read_to_string(&path).unwrap_or_default();
                let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
                let i = rng.below(lines.len() + 1);
                match rng.below(4) {
                    0 if i < lines.len() => {
                        let t = token(side);
                        let old = std::mem::replace(&mut lines[i], format!("- [ ] {t}"));
                        removed.extend(tokens_in(&old));
                        written.insert(t);
                    }
                    1 if i < lines.len() => {
                        let old = lines.remove(i);
                        removed.extend(tokens_in(&old));
                    }
                    2 if i < lines.len() => {
                        lines[i] = if lines[i].starts_with("- [ ] ") {
                            lines[i].replacen("- [ ] ", "- [x] ", 1)
                        } else {
                            lines[i].replacen("- [x] ", "- [ ] ", 1)
                        };
                    }
                    _ => {
                        let t = token(side);
                        lines.insert(i, format!("- [ ] {t}"));
                        written.insert(t);
                    }
                }
                let mut out = lines.join("\n");
                out.push('\n');
                fs::write(&path, out).unwrap();
            }
            // A new note.
            4 => {
                let name = names[rng.below(names.len())];
                let path = d.vault.join(name);
                if !path.exists() {
                    fs::create_dir_all(path.parent().unwrap()).unwrap();
                    let t = token(side);
                    fs::write(&path, format!("- [ ] {t}\n")).unwrap();
                    written.insert(t);
                }
            }
            // Delete a note to the trash, as the app does.
            5 if !notes.is_empty() => {
                notes_core::trash::trash_file(&d.vault, &notes[rng.below(notes.len())]).unwrap();
            }
            // Rename a note.
            6 if !notes.is_empty() => {
                let from = &notes[rng.below(notes.len())];
                let to = names[rng.below(names.len())];
                let dest = d.vault.join(to);
                if !dest.exists() {
                    fs::create_dir_all(dest.parent().unwrap()).unwrap();
                    fs::rename(d.vault.join(from), dest).unwrap();
                }
            }
            // Sync, sometimes cut short by a dropped connection or a stop.
            _ => {
                let fault = rng.below(4);
                if fault == 1 {
                    drop_in(rng.below(6));
                } else if fault == 2 {
                    d.engine.stop_after = Some(rng.below(12));
                }
                let mut result = d.engine.sync();
                if let Err(Error::Deletions(asked)) = result {
                    // The user says yes to the deletions the guard asks about.
                    totals.asked += 1;
                    d.engine.allow_deletions(asked);
                    result = d.engine.sync();
                }
                match result {
                    Ok(r) => {
                        totals.merged += r.merged.len();
                        totals.conflicts += r.conflicts.len();
                        totals.renamed += r.renamed.len();
                        totals.trashed += r.trashed.len();
                    }
                    Err(Error::Stopped) => totals.stopped += 1,
                    Err(Error::Remote(notes_sync::provider::Error::Offline(_))) => {
                        totals.dropped += 1
                    }
                    Err(e) => panic!("seed {seed}: {e}"),
                }
                heal();
                if d.engine.stop_after.take().is_some() {
                    // Start again from the database, as after a crash.
                    let remote = std::mem::replace(
                        &mut d.engine,
                        Engine::new(&d.vault, Store::in_memory().unwrap(), make()),
                    );
                    d.engine = Engine::new(&d.vault, Store::open(&d.db).unwrap(), remote.remote);
                }
            }
        }
    }
    heal();
    for i in [0, 1, 0, 1] {
        let e = &mut devs[i].engine;
        let mut result = e.sync();
        if let Err(Error::Deletions(asked)) = result {
            e.allow_deletions(asked);
            result = e.sync();
        }
        result.unwrap_or_else(|e| panic!("seed {seed}: final sync: {e}"));
    }
    let a = all_files(&devs[0].vault, "", false);
    let b = all_files(&devs[1].vault, "", false);
    assert_eq!(a, b, "seed {seed}: the devices differ");
    let mut everywhere = String::new();
    for d in &devs {
        for t in all_files(&d.vault, "", true).values() {
            everywhere.push_str(t);
            everywhere.push('\n');
        }
    }
    let present: BTreeSet<String> = tokens_in(&everywhere).into_iter().collect();
    for t in written.difference(&removed) {
        assert!(present.contains(t), "seed {seed}: lost {t}");
    }
    totals
}

fn tokens_in(text: &str) -> Vec<String> {
    text.split_whitespace()
        .filter(|w| {
            w.starts_with('t')
                && w[1..].contains('-')
                && w[1..2].chars().all(|c| c.is_ascii_digit())
        })
        .map(str::to_string)
        .collect()
}
