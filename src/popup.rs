//! The `[[` popup: which notes it offers for what has been typed.

use notes_core::links;

/// How many entries the popup shows.
pub const MAX: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// An existing note: its title, the folder it is in and its path.
    Note {
        title: String,
        folder: String,
        rel: String,
    },
    /// "New note" with the typed text as its name.
    New(String),
}

impl Choice {
    /// The name that is shown.
    pub fn name(&self) -> &str {
        match self {
            Choice::Note { title, .. } => title,
            Choice::New(t) => t,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Popup {
    /// The line of the note that the link is in.
    pub line: usize,
    /// Byte column of the `[[` on the caret's line.
    pub start: usize,
    pub query: String,
    pub choices: Vec<Choice>,
    pub selected: usize,
}

/// `notes` are `(title, path)` in the order to prefer for an empty query. The last choice is always
/// "new note" when something is typed and no note has exactly that title.
pub fn choices(query: &str, notes: Vec<(String, String)>) -> Vec<Choice> {
    let exact = notes.iter().any(|(t, _)| t.eq_ignore_ascii_case(query));
    let items = notes
        .into_iter()
        .map(|(title, rel)| {
            let folder = notes_core::folder_of(&rel).to_string();
            (title.clone(), Choice::Note { title, folder, rel })
        })
        .collect();
    let mut out = links::rank(query, items, MAX);
    if !query.trim().is_empty() && !exact {
        out.truncate(MAX - 1);
        out.push(Choice::New(query.trim().to_string()));
    }
    out
}

impl Popup {
    pub fn new((line, start): (usize, usize), query: &str, notes: Vec<(String, String)>) -> Popup {
        Popup {
            line,
            start,
            query: query.to_string(),
            choices: choices(query, notes),
            selected: 0,
        }
    }

    pub fn step(&mut self, down: bool) {
        let n = self.choices.len();
        if n == 0 {
            return;
        }
        self.selected = if down {
            (self.selected + 1) % n
        } else {
            (self.selected + n - 1) % n
        };
    }

    pub fn current(&self) -> Option<&Choice> {
        self.choices.get(self.selected)
    }
}
