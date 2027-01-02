//! The card layout in the window's state: which layout is up, the large card, and the small pictures of the cards.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use cosmic::app::Task;
use cosmic::widget::image::Handle;
use cosmic_ext_log::warning;

use super::dialogs::Keyboard;
use super::{App, MenuAction, Message, Nav, Pane, write_config};
use crate::note_cards;

/// The most small pictures that are kept.
const KEPT: usize = 100;
/// The most that are read at once.
const AT_ONCE: usize = 2;
/// The size a picture is cut to for its card.
const SMALL: (u32, u32) = (480, 256);

/// The small pictures of the cards, read away from the window's thread.
#[derive(Default)]
pub struct CardPictures {
    /// By note folder and name. `None` for a picture that is not there or cannot be read.
    ready: HashMap<u64, Option<Handle>>,
    /// The file names of `ready` and `reading`.
    names: HashMap<u64, OsString>,
    /// Keys whose file changed since its reading began. The card keeps the picture it has until the new one is read.
    stale: HashSet<u64>,
    /// The keys of `ready`, the longest unused first.
    used: Vec<u64>,
    reading: HashSet<u64>,
    /// The notes whose cards are built.
    shown: Vec<String>,
    /// The state of the notes the pictures were last asked for.
    revision: u64,
    /// Goes up with every picture that arrives.
    pub changes: u64,
    /// Goes up when the notes folder is another one.
    epoch: u64,
}

fn key(rel: &str, target: &str) -> u64 {
    let folder = rel.rsplit_once('/').map_or("", |(folder, _)| folder);
    let mut h = DefaultHasher::new();
    (folder, target).hash(&mut h);
    h.finish()
}

impl CardPictures {
    /// What is known of the picture `target` of the note `rel`: nothing yet, none, or the picture.
    pub fn get(&self, rel: &str, target: &str) -> Option<&Option<Handle>> {
        self.ready.get(&key(rel, target))
    }

    pub(super) fn clear(&mut self) {
        *self = CardPictures {
            changes: self.changes + 1,
            epoch: self.epoch + 1,
            ..CardPictures::default()
        };
    }

    fn put(&mut self, key: u64, picture: Option<Handle>, wanted: &[u64]) {
        self.ready.insert(key, picture);
        self.used.retain(|k| *k != key);
        self.used.push(key);
        self.changes += 1;
        let mut i = 0;
        while self.ready.len() > KEPT && i < self.used.len() {
            if wanted.contains(&self.used[i]) {
                i += 1;
            } else {
                let old = self.used.remove(i);
                self.ready.remove(&old);
                self.stale.remove(&old);
                if !self.reading.contains(&old) {
                    self.names.remove(&old);
                }
            }
        }
    }

    /// Files in the notes folder changed: their pictures are read again, and those that were not there are looked for,
    /// unless only notes changed.
    fn files_changed(&mut self, paths: &[PathBuf]) {
        let others = paths
            .iter()
            .any(|p| p.extension().is_none_or(|e| !e.eq_ignore_ascii_case("md")));
        for (key, name) in &self.names {
            let missing = others && matches!(self.ready.get(key), Some(None));
            if missing
                || paths
                    .iter()
                    .any(|p| p.file_name() == Some(name.as_os_str()))
            {
                self.stale.insert(*key);
            }
        }
    }
}

/// A picture cut to the size of a card's, from a file of any size.
fn small(path: &Path) -> Option<Handle> {
    let mut reader = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(256 << 20);
    reader.limits(limits);
    let img = reader.decode().ok()?;
    let img = img.resize_to_fill(SMALL.0, SMALL.1, image::imageops::FilterType::Triangle);
    let rgba = img.to_rgba8();
    Some(Handle::from_rgba(
        rgba.width(),
        rgba.height(),
        rgba.into_raw(),
    ))
}

/// Whether a menu entry works on the text of the open note.
fn writes(action: MenuAction) -> bool {
    use MenuAction as M;
    matches!(
        action,
        M::PasteCard
            | M::Redo
            | M::InsertLink
            | M::InsertImage
            | M::Checklist
            | M::Color
            | M::Format(_)
            | M::Cut
            | M::Copy
            | M::CopyMarkdown
            | M::SelectAll
            | M::ShowFormatted
            | M::ToggleMarkdown
    )
}

impl App {
    /// Whether cards are the chosen layout.
    pub(crate) fn cards_shown_chosen(&self) -> bool {
        self.config.cards
    }

    /// Whether My order is the chosen order.
    pub(crate) fn mine_chosen(&self) -> bool {
        self.config.my_order
    }

    /// Whether notes are on show as cards. Recently deleted and Conflicts are lists in either layout.
    pub(crate) fn cards_view(&self) -> bool {
        self.config.cards && !matches!(self.nav, Nav::Trash | Nav::Conflicts)
    }

    /// Whether the notes and the open note take turns in one place.
    pub(crate) fn paged(&self) -> bool {
        self.narrow || self.cards_view()
    }

    /// Whether the open note is large over the cards.
    pub(crate) fn card_open(&self) -> bool {
        self.cards_view() && !self.narrow && self.pane == Pane::Editor && self.open_rel().is_some()
    }

    /// Whether the open note is only marked among the cards, with no text to work in.
    pub(crate) fn note_hidden(&self) -> bool {
        self.cards_view() && self.pane != Pane::Editor
    }

    /// Whether `message` is for the text of a note that is not on show.
    pub(super) fn for_hidden_text(&self, message: &Message) -> bool {
        self.note_hidden()
            && match message {
                Message::Menu(a) => writes(*a),
                Message::ToggleChecklist | Message::ToggleMarkdown => true,
                _ => false,
            }
    }

    /// Whether the list has no note to show.
    pub(crate) fn listed_nothing(&self) -> bool {
        !self
            .rows
            .iter()
            .any(|r| matches!(r, crate::listing::Row::Note(_)))
    }

    /// Leaves the large card, or the page of a note, for the notes. What was typed is saved as when another note is
    /// opened.
    pub(super) fn close_card(&mut self) -> Task<Message> {
        if self.pane != Pane::Editor {
            return Task::none();
        }
        self.save_now();
        self.name_left();
        self.drop_blank_untitled();
        self.popup = None;
        self.x.tags_open = false;
        self.x.colors_open = false;
        self.x.caret = None;
        self.pane = Pane::List;
        self.keyboard = Keyboard::List;
        self.focus_list()
    }

    /// Chooses the list or the cards, and remembers it.
    pub(super) fn set_layout(&mut self, cards: bool) -> Task<Message> {
        if self.config.cards == cards {
            return Task::none();
        }
        let off = self.close_card();
        self.config.cards = cards;
        write_config(&self.config, self.config_handle.as_ref());
        self.pane = Pane::List;
        if !cards {
            self.select_first_if_none_visible();
        }
        Task::batch([off, super::reveal_soon()])
    }

    /// The cards of these notes are built: their pictures are read.
    pub(super) fn cards_shown(&mut self, notes: Vec<String>) -> Task<Message> {
        self.x.card_pictures.shown = notes;
        self.read_card_pictures()
    }

    pub(super) fn card_picture(
        &mut self,
        epoch: u64,
        key: u64,
        picture: Option<Handle>,
    ) -> Task<Message> {
        if epoch != self.x.card_pictures.epoch {
            return Task::none();
        }
        let wanted: Vec<u64> = self.wanted_pictures().into_iter().map(|w| w.0).collect();
        self.x.card_pictures.reading.remove(&key);
        self.x.card_pictures.put(key, picture, &wanted);
        self.read_card_pictures()
    }

    /// The notes changed: a card on show may have another picture than before.
    pub(super) fn look_at_card_pictures(&mut self) -> Task<Message> {
        let revision = self.vault.revision();
        if !self.cards_view() || self.x.card_pictures.revision == revision {
            return Task::none();
        }
        self.x.card_pictures.revision = revision;
        self.read_card_pictures()
    }

    pub(super) fn picture_files_changed(&mut self, paths: &[PathBuf]) -> Task<Message> {
        self.x.card_pictures.files_changed(paths);
        self.read_card_pictures()
    }

    /// The pictures of the built cards: key, note and name.
    fn wanted_pictures(&self) -> Vec<(u64, String, String)> {
        let shown = self.x.card_pictures.shown.iter();
        shown
            .filter_map(|rel| {
                let note = self.vault.note(rel)?;
                let target = note_cards::preview(note.body(), &note.title).picture?;
                Some((key(rel, &target), rel.clone(), target))
            })
            .collect()
    }

    fn read_card_pictures(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        for (key, rel, target) in self.wanted_pictures() {
            let pictures = &mut self.x.card_pictures;
            if pictures.reading.len() >= AT_ONCE {
                break;
            }
            let known = pictures.ready.contains_key(&key) && !pictures.stale.contains(&key);
            if known || !pictures.reading.insert(key) {
                continue;
            }
            pictures.stale.remove(&key);
            if let Some(name) = Path::new(&target).file_name() {
                pictures.names.insert(key, name.to_owned());
            }
            let epoch = pictures.epoch;
            let search = self.vault.attachment_search(&rel, &target);
            tasks.push(Task::future(async move {
                let read = tokio::task::spawn_blocking(move || {
                    let picture = small(&search?.find()?);
                    if picture.is_none() {
                        warning!("picture-failed", "a picture could not be decoded");
                    }
                    picture
                });
                cosmic::Action::App(Message::CardPicture(epoch, key, read.await.ok().flatten()))
            }));
        }
        Task::batch(tasks)
    }
}
