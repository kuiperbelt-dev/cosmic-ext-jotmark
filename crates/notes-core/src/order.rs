//! The person's own order of notes: `.jotmark-order` in the notes folder, one path per line. It is the only thing
//! that holds the order, so losing it loses nothing else. A dot file is no note, here or in Obsidian, and sync takes
//! this one along.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::Path;

use crate::vault::write_atomic;

/// The file's name, directly in the notes folder.
pub const FILE: &str = ".jotmark-order";

/// Paths below the notes folder, top first, each once. A path may name a note that is not there: a deleted note
/// that comes back keeps its place.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Order(Vec<String>);

impl Order {
    /// Reads a file's text. Lines that name no note and lines that come twice are skipped.
    pub fn parse(text: &str) -> Order {
        let mut seen = HashSet::new();
        let lines = text.lines().map(|l| l.trim_start_matches('\u{feff}'));
        Order(
            lines
                .filter(|l| {
                    l.ends_with(".md") && l.split('/').all(|p| !p.is_empty() && !p.starts_with('.'))
                })
                .filter(|l| seen.insert(*l))
                .map(str::to_string)
                .collect(),
        )
    }

    pub fn text(&self) -> String {
        self.0.iter().map(|l| format!("{l}\n")).collect()
    }

    /// The order of the folder `root`, or `None` when it has no order file that can be read.
    pub fn load(root: &Path) -> Option<Order> {
        let bytes = fs::read(root.join(FILE)).ok()?;
        Some(Order::parse(&String::from_utf8_lossy(&bytes)))
    }

    pub fn save(&self, root: &Path) -> io::Result<()> {
        write_atomic(&root.join(FILE), &self.text())
    }

    /// Where each path stands, the top being 0.
    pub fn places(&self) -> HashMap<&str, usize> {
        self.0
            .iter()
            .enumerate()
            .map(|(i, l)| (l.as_str(), i))
            .collect()
    }

    /// Puts those of `notes` that have no place yet on top, in the order given. Returns whether there were any.
    pub fn add_new<'a>(&mut self, notes: impl IntoIterator<Item = &'a str>) -> bool {
        let new: Vec<String> = {
            let places = self.places();
            let unknown = notes.into_iter().filter(|n| !places.contains_key(n));
            unknown.map(str::to_string).collect()
        };
        let any = !new.is_empty();
        self.0.splice(0..0, new);
        any
    }

    pub fn put_on_top(&mut self, rel: &str) {
        self.0.retain(|l| l != rel);
        self.0.insert(0, rel.to_string());
    }

    /// Puts `rel` right before `target`, or right after it. Nothing changes when either has no place.
    pub fn place(&mut self, rel: &str, target: &str, after: bool) {
        let has = |name: &str| self.0.iter().any(|l| l == name);
        if rel == target || !has(rel) || !has(target) {
            return;
        }
        self.0.retain(|l| l != rel);
        let at = self.0.iter().position(|l| l == target).unwrap_or(0);
        self.0.insert(at + usize::from(after), rel.to_string());
    }

    /// The note or folder `from` is now `to`: it keeps its place.
    pub fn rename(&mut self, from: &str, to: &str) {
        let moved = |l: &str| {
            let rest = l.strip_prefix(from)?;
            (rest.is_empty() || rest.starts_with('/')).then(|| format!("{to}{rest}"))
        };
        let new: HashSet<String> = self.0.iter().filter_map(|l| moved(l)).collect();
        // A line left from a note that had the new name gives way.
        self.0.retain(|l| moved(l).is_some() || !new.contains(l));
        for line in &mut self.0 {
            if let Some(to) = moved(line) {
                *line = to;
            }
        }
    }

    /// Joins two orders that were changed apart: one side's order, with what only the other has put in behind
    /// the note it followed there. `base` is what both started from. The order of `ours` is taken only when it
    /// moved notes that `base` had; otherwise, and without a `base`, that of `theirs`.
    pub fn merge(base: Option<&Order>, ours: &Order, theirs: &Order) -> Order {
        let ours_moved = base.is_some_and(|base| {
            let (was, is) = (base.places(), ours.places());
            let before: Vec<&String> = base
                .0
                .iter()
                .filter(|l| is.contains_key(l.as_str()))
                .collect();
            let now = ours.0.iter().filter(|l| was.contains_key(l.as_str()));
            !now.eq(before)
        });
        let (one, other) = if ours_moved {
            (ours, theirs)
        } else {
            (theirs, ours)
        };
        let have = one.places();
        // What only the other side has, by the line of this side that it follows there.
        let mut behind: HashMap<Option<&str>, Vec<&String>> = HashMap::new();
        let mut last = None;
        for line in &other.0 {
            if have.contains_key(line.as_str()) {
                last = Some(line.as_str());
            } else {
                behind.entry(last).or_default().push(line);
            }
        }
        let mut out: Vec<String> = Vec::with_capacity(one.0.len());
        out.extend(behind.remove(&None).into_iter().flatten().cloned());
        for line in &one.0 {
            out.push(line.clone());
            out.extend(
                behind
                    .remove(&Some(line.as_str()))
                    .into_iter()
                    .flatten()
                    .cloned(),
            );
        }
        Order(out)
    }
}

/// Changes the order file of `root`, if there is one. The order is not worth failing what moved a note, so a file
/// that cannot be written stays as it is.
pub(crate) fn update(root: &Path, change: impl FnOnce(&mut Order)) {
    let Some(mut order) = Order::load(root) else {
        return;
    };
    let before = order.clone();
    change(&mut order);
    if order != before {
        let _ = order.save(root);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::{Scope, Vault};

    #[test]
    fn the_order_file_is_read_merged_and_follows_renames() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("Home")).unwrap();
        for n in ["a.md", "b.md", "Home/c.md"] {
            fs::write(root.join(n), "text").unwrap();
        }
        fs::write(
            root.join(FILE),
            "Home/c.md\r\n\nnot a note\n../x.md\nb.md\nHome/c.md\na.md\n",
        )
        .unwrap();
        let mut vault = Vault::open(root).unwrap();
        assert_eq!(
            vault.list(&Scope::All).len(),
            3,
            "the order file is no note"
        );

        // A renamed folder and a renamed note keep their places.
        vault.rename_folder("Home", "House").unwrap();
        vault.rename("b.md", "beta").unwrap();
        let text = fs::read_to_string(root.join(FILE)).unwrap();
        assert_eq!(text, "House/c.md\nbeta.md\na.md\n");

        let order = |t: &str| Order::parse(t);
        let base = order("a.md\nb.md\nc.md\n");
        // This side only got a new note, the other moved one: the other's order stands.
        let merged = Order::merge(
            Some(&base),
            &order("n.md\na.md\nb.md\nc.md\n"),
            &order("c.md\na.md\nb.md\n"),
        );
        assert_eq!(merged.text(), "n.md\nc.md\na.md\nb.md\n");
        // Both moved: this side's order, with what only the other has.
        let merged = Order::merge(
            Some(&base),
            &order("b.md\na.md\nc.md\n"),
            &order("c.md\nm.md\na.md\nb.md\n"),
        );
        assert_eq!(merged.text(), "b.md\na.md\nc.md\nm.md\n");
    }
}
