//! The notes held in memory: the one in the editor, and those that wait because they could not be saved. Only
//! [`Desk`] can put another note in the editor, so one with unsaved text is never dropped by being replaced.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use notes_core::Document;
use notes_core::folders::moved;

use super::unsaved::Why;
use crate::keep_place::Place;
use crate::pending::Pastes;
use crate::text::{Left, Look, NoteText};

/// A note as it is being edited.
pub(super) struct Open {
    pub rel: String,
    pub doc: Document,
    pub text: NoteText,
    /// The file text this computer last read or wrote.
    pub on_disk: String,
    pub dirty: bool,
    /// Text from an earlier run that found its folder empty: it is written once there are notes again.
    pub held: bool,
    /// Made with New in this run: its file is named after its first line, also without a `#`, once that line is
    /// finished or the note is left.
    pub made: bool,
    /// Why the last save did not work.
    pub refused: Option<Why>,
    /// The file in the state folder that holds the unsaved text.
    pub rescue: Option<PathBuf>,
    /// The pastes into this note that have not come yet.
    pub pastes: Pastes,
}

impl Open {
    /// `text` as read from the file of `rel`.
    pub fn new(rel: &str, text: String, look: Look) -> Open {
        let doc = Document::parse(&text);
        Open {
            rel: rel.to_string(),
            text: NoteText::new(&doc, look),
            doc,
            on_disk: text,
            dirty: false,
            held: false,
            made: false,
            refused: None,
            rescue: None,
            pastes: Pastes::default(),
        }
    }

    /// The text of the file as saving would write it.
    pub fn rendered(&mut self) -> String {
        self.text.write_to(&mut self.doc);
        self.doc.render()
    }

    /// Takes frontmatter that was typed at the start of the text out of it, as reading the file again would. What is
    /// pinned or tagged after that goes into it.
    pub fn read_front(&mut self) {
        let text = self.rendered();
        let doc = Document::parse(&text);
        if doc.front() != self.doc.front() {
            self.doc = doc;
            self.text.change_from_outside(&self.doc);
        }
    }

    /// The file holds `text` now, from another program or another device.
    pub fn take_over(&mut self, text: String) {
        self.doc = Document::parse(&text);
        self.text.change_from_outside(&self.doc);
        self.on_disk = text;
    }
}

/// How many notes keep their steps of undo while others are open. All keep their caret and their place.
const RESTING: usize = 20;

#[derive(Default)]
pub(super) struct Desk {
    open: Option<Open>,
    /// Notes that are not in the editor and hold text their files do not.
    waiting: Vec<Open>,
    /// Notes that were open in the new editor and hold what their files do, the last one left at the end.
    resting: Vec<Open>,
    /// The notes made with New in this run.
    made: HashSet<String>,
    /// Those of them that have not held any text yet.
    blank: HashSet<String>,
    /// Caret and scroll place of the notes that were open in the new editor and rest no more.
    left: HashMap<String, Left>,
    /// How far each note shown since the start was scrolled when it was left.
    places: RefCell<HashMap<String, Place>>,
}

impl Desk {
    /// The note in the editor.
    pub fn get(&self) -> Option<&Open> {
        self.open.as_ref()
    }

    /// How far the note `rel` is scrolled; a note not shown before is at its top.
    pub fn place(&self, rel: &str) -> Place {
        let mut places = self.places.borrow_mut();
        places.entry(rel.to_string()).or_default().clone()
    }

    pub fn get_mut(&mut self) -> Option<&mut Open> {
        self.open.as_mut()
    }

    /// Puts `next` into the editor. A note with unsaved text that leaves it waits.
    pub fn put(&mut self, mut next: Option<Open>) {
        if let Some(o) = &mut next {
            o.made |= self.made.contains(&o.rel);
        }
        if let Some(o) = &mut next
            && let Some(page) = o.text.one_mut()
            && let Some(place) = self.left.remove(&o.rel)
        {
            page.come_back(place);
        }
        let Some(old) = std::mem::replace(&mut self.open, next) else {
            return;
        };
        if old.dirty {
            self.waiting.push(old);
        } else if old.text.one().is_some() {
            self.resting.retain(|o| o.rel != old.rel);
            self.resting.push(old);
            if self.resting.len() > RESTING {
                let gone = self.resting.remove(0);
                self.leave(gone);
            }
        }
    }

    /// Remembers that the note `rel` was made with New.
    pub fn made(&mut self, rel: &str) {
        self.made.insert(rel.to_string());
        self.blank.insert(rel.to_string());
    }

    /// Looks whether a note that was made in this run holds text now.
    pub fn see_text(&mut self) {
        if let Some(o) = &self.open
            && self.blank.contains(&o.rel)
            && !o.text.body().trim().is_empty()
        {
            self.blank.remove(&o.rel);
        }
    }

    /// Whether the open note was made in this run and never held any text, so that it can go without a trace.
    pub fn never_written(&self) -> bool {
        let open = self.open.as_ref();
        open.is_some_and(|o| !o.dirty && self.blank.contains(&o.rel))
    }

    /// Keeps of a note only where it was left.
    fn leave(&mut self, o: Open) {
        if let Some(page) = o.text.one() {
            self.left.insert(o.rel, page.leave());
        }
    }

    /// Puts the note `rel` back into the editor as it was left, with `text`, which its file holds now.
    pub fn wake(&mut self, rel: &str, text: &str) -> bool {
        // The open note is read again from its file, and its place kept.
        if self.open.as_ref().is_some_and(|o| o.rel == rel) {
            self.put(None);
        }
        let Some(i) = self.resting.iter().position(|o| o.rel == rel) else {
            return false;
        };
        let mut o = self.resting.remove(i);
        if o.on_disk != text {
            o.take_over(text.to_string());
        } else {
            o.read_front();
        }
        self.put(Some(o));
        true
    }

    /// Forgets the resting notes that are not `there` any more: another note may get the name.
    pub fn forget_gone(&mut self, there: impl Fn(&str) -> bool) {
        self.resting.retain(|o| there(&o.rel));
        self.left.retain(|rel, _| there(rel));
        self.made.retain(|rel| there(rel));
        self.blank.retain(|rel| there(rel));
    }

    /// Shows every note in the editor that `look` says.
    pub fn change_editor(&mut self, new_editor: bool, markdown: bool) {
        for o in std::mem::take(&mut self.resting) {
            self.leave(o);
        }
        for o in self.all_mut() {
            let look = Look {
                one_page: new_editor,
                markdown,
            };
            o.text = o.text.moved_to(&o.doc, o.dirty, look);
        }
    }

    /// Puts the note `rel` into the editor from memory, when memory holds text its file does not.
    pub fn bring_back(&mut self, rel: &str) -> bool {
        if self.open.as_ref().is_some_and(|o| o.rel == rel && o.dirty) {
            return true;
        }
        let Some(i) = self.waiting.iter().position(|o| o.rel == rel) else {
            return false;
        };
        let mut o = self.waiting.remove(i);
        o.text.settle();
        self.put(Some(o));
        true
    }

    /// Takes the note out of the editor, for one whose file is gone on purpose or holds all its text.
    pub fn take(&mut self) -> Option<Open> {
        self.open.take()
    }

    /// Takes in a note that waits, from an earlier run.
    pub fn keep_waiting(&mut self, o: Open) {
        self.waiting.push(o);
    }

    /// Forgets every note, once their unsaved text is kept somewhere else.
    pub fn clear(&mut self) {
        self.open = None;
        self.waiting.clear();
        self.resting.clear();
        self.left.clear();
        self.made.clear();
        self.blank.clear();
        self.places.get_mut().clear();
    }

    /// The paste is over, whichever note waits for it.
    pub fn forget_paste(&mut self, id: u64) {
        let held = self.open.iter_mut().chain(&mut self.waiting);
        for o in held.chain(&mut self.resting) {
            o.pastes.take(id);
        }
    }

    /// Every note held, the one in the editor first.
    pub fn all_mut(&mut self) -> impl Iterator<Item = &mut Open> {
        self.open.iter_mut().chain(self.waiting.iter_mut())
    }

    /// Drops the waiting notes that have been saved.
    pub fn release(&mut self) {
        self.waiting.retain(|o| o.dirty);
    }

    /// The notes whose text is not in their files and could not be put there.
    pub fn unsaved(&self) -> impl Iterator<Item = &Open> {
        self.open
            .iter()
            .filter(|o| o.dirty && o.refused.is_some())
            .chain(self.waiting.iter())
    }

    /// Follows a note or folder that moved from `from` to `to`.
    pub fn moved(&mut self, from: &str, to: &str) {
        let resting = self.resting.iter_mut();
        for o in self.open.iter_mut().chain(&mut self.waiting).chain(resting) {
            o.rel = moved(&o.rel, from, to);
        }
        for set in [&mut self.made, &mut self.blank] {
            *set = std::mem::take(set)
                .into_iter()
                .map(|rel| moved(&rel, from, to))
                .collect();
        }
        self.left = std::mem::take(&mut self.left)
            .into_iter()
            .map(|(rel, at)| (moved(&rel, from, to), at))
            .collect();
        let places = self.places.get_mut();
        *places = std::mem::take(places)
            .into_iter()
            .map(|(rel, at)| (moved(&rel, from, to), at))
            .collect();
    }
}
