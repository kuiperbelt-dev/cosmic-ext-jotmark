//! The base copy of each note: the last text this computer and the other side agreed on.
//!
//! A three-way merge needs it. The vault records it when it reads or writes a note and asks for
//! it before overwriting, so a store that outlives the process (a database per account) can be
//! plugged in without changing the vault. [`MemoryBase`] keeps it for the length of the run.

use std::collections::HashMap;

pub trait BaseStore {
    /// The base text recorded for a note path (relative to the vault), if any.
    fn get(&self, rel: &str) -> Option<String>;
    /// Records `text` as the new base of `rel`.
    fn set(&mut self, rel: &str, text: &str);
    /// Forgets the base of `rel`, after a delete.
    fn remove(&mut self, rel: &str);
    /// Moves the base after a rename.
    fn rename(&mut self, from: &str, to: &str) {
        if let Some(t) = self.get(from) {
            self.remove(from);
            self.set(to, &t);
        }
    }
}

#[derive(Default)]
pub struct MemoryBase(HashMap<String, String>);

impl BaseStore for MemoryBase {
    fn get(&self, rel: &str) -> Option<String> {
        self.0.get(rel).cloned()
    }
    fn set(&mut self, rel: &str, text: &str) {
        self.0.insert(rel.to_string(), text.to_string());
    }
    fn remove(&mut self, rel: &str) {
        self.0.remove(rel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rename_moves_the_base() {
        let mut b = MemoryBase::default();
        b.set("a.md", "one");
        b.rename("a.md", "b.md");
        assert_eq!(b.get("a.md"), None);
        assert_eq!(b.get("b.md"), Some("one".into()));
    }
}
