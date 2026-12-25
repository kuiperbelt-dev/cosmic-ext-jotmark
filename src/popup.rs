//! The `[[` popup: which notes it offers for what has been typed.

use notes_core::links;

/// How many entries the popup shows.
pub const MAX: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// An existing note: its title and the folder it is in.
    Note { title: String, folder: String },
    /// "New note" with the typed text as its name.
    New(String),
}

impl Choice {
    /// The text that goes between `[[` and `]]`.
    pub fn target(&self) -> &str {
        match self {
            Choice::Note { title, .. } => title,
            Choice::New(t) => t,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Popup {
    /// Byte column of the `[[` on the caret's line.
    pub start: usize,
    pub query: String,
    pub choices: Vec<Choice>,
    pub selected: usize,
}

/// `notes` are `(title, folder)` in the order to prefer for an empty query. The last choice is always
/// "new note" when something is typed and no note has exactly that title.
pub fn choices(query: &str, notes: Vec<(String, String)>) -> Vec<Choice> {
    let exact = notes.iter().any(|(t, _)| t.eq_ignore_ascii_case(query));
    let items = notes
        .into_iter()
        .map(|(t, f)| {
            (
                t.clone(),
                Choice::Note {
                    title: t,
                    folder: f,
                },
            )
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
    pub fn new(start: usize, query: &str, notes: Vec<(String, String)>) -> Popup {
        Popup {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn notes() -> Vec<(String, String)> {
        vec![
            ("Paint colors".into(), "Home".into()),
            ("Garden plan".into(), "Garden".into()),
            ("Paint samples from the store".into(), "Home".into()),
        ]
    }

    #[test]
    fn typed_letters_filter_fuzzily_and_offer_a_new_note_last() {
        let c = choices("pai", notes());
        assert_eq!(
            c,
            vec![
                Choice::Note {
                    title: "Paint colors".into(),
                    folder: "Home".into()
                },
                Choice::Note {
                    title: "Paint samples from the store".into(),
                    folder: "Home".into()
                },
                Choice::New("pai".into()),
            ]
        );
    }

    #[test]
    fn an_exact_title_offers_no_new_note_and_nothing_typed_lists_notes_in_order() {
        let c = choices("garden plan", notes());
        assert_eq!(c.len(), 1);
        assert!(matches!(&c[0], Choice::Note { title, .. } if title == "Garden plan"));
        let all = choices("", notes());
        assert_eq!(all.len(), 3);
        assert!(all.iter().all(|c| matches!(c, Choice::Note { .. })));
    }

    #[test]
    fn the_list_is_capped_and_keeps_room_for_new() {
        let many: Vec<(String, String)> = (0..20)
            .map(|i| (format!("Note {i}"), String::new()))
            .collect();
        let c = choices("no", many);
        assert_eq!(c.len(), MAX);
        assert_eq!(c.last(), Some(&Choice::New("no".into())));
    }

    #[test]
    fn stepping_wraps() {
        let mut p = Popup::new(0, "pai", notes());
        assert_eq!(p.selected, 0);
        p.step(false);
        assert_eq!(p.selected, 2);
        p.step(true);
        assert_eq!(p.selected, 0);
    }
}
