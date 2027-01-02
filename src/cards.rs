//! Other apps' things in notes: what each link shows now, and the last cards, kept for the next start.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;

use cosmic::widget::calendar::CalendarModel;
use cosmic::widget::image::Handle;
use jiff::Timestamp;
use notes_core::Block;
use scrap_core::{Card, Input, Link, Part, Picture, State};
use serde::{Deserialize, Serialize};

/// The most things of one note that are followed live.
pub const WATCH_MAX: usize = 50;
/// The most cards the cache file holds, and their total size.
pub const CACHE_MAX: usize = 200;
pub const CACHE_BYTES: usize = 2 * 1024 * 1024;

/// How current what a link shows is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    /// The app has not answered yet.
    #[default]
    Waiting,
    /// The app is there and says when the thing changes. Only now do the controls work.
    Live,
    /// The app is not running or did not answer.
    Away,
    /// The app no longer has the thing.
    Gone,
}

/// What a watch said.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    Card(Card),
    Gone,
    Away,
    /// The watch could not start, or ended. It is tried again when asked for anew.
    Failed(Status),
}

#[derive(Default)]
struct Thing {
    /// The last card the owner sent.
    card: Option<Card>,
    status: Status,
    /// Changes the person made that the owner has not yet confirmed, by action, each with its number.
    pending: Vec<(String, Input, u64)>,
    /// The watch failed; the next [`Cards::retry`] starts it again.
    failed: bool,
    /// Goes up to start a new watch for the same link.
    epoch: u32,
    /// How many cards the owner has sent.
    told: u64,
    /// The owner is asking its person about a change. The next card it sends ends this.
    asking: bool,
}

/// What to draw for one link.
#[derive(Debug, PartialEq)]
pub struct Shown {
    pub status: Status,
    /// The card with the unconfirmed changes applied.
    pub card: Option<Card>,
    /// The owner is asking its person about a change.
    pub asking: bool,
}

/// The small month that is open at a card's date field.
#[derive(Clone, Debug)]
pub struct Picking {
    pub link: Link,
    pub action: String,
    pub model: CalendarModel,
}

#[derive(Default)]
pub struct Cards {
    /// The names of the installed apps that have cards, by app ID.
    pub apps: HashMap<String, String>,
    things: HashMap<Link, Thing>,
    /// Links with a cached card, the least recently heard of first.
    recent: Vec<Link>,
    /// The cards that show all their parts. The others are one line.
    unfolded: HashSet<Link>,
    seq: u64,
    /// The decoded pictures of cards by [`picture_key`]; `None` while one is being decoded or when it cannot be.
    pub pictures: HashMap<u64, Option<Handle>>,
    pub picking: Option<Picking>,
    /// The progress bar being dragged: its card, its action and where the pointer has it.
    pub seeking: Option<(Link, String, f64)>,
    /// Goes up with every card that reads differently, for what is drawn from them outside the note.
    pub changes: u64,
    /// The cache file is behind.
    pub dirty: bool,
}

impl Cards {
    pub fn unfolded(&self, link: &Link) -> bool {
        self.unfolded.contains(link)
    }

    /// Shows all of a card, or only its line again.
    pub fn fold(&mut self, link: &Link) {
        if !self.unfolded.remove(link) {
            self.unfolded.insert(link.clone());
        }
    }

    /// Whose thing a card is, by its app's own .desktop file and never by what the card says. The library has
    /// checked that the link on a card is one the app that sent it answers for; after a rename it has the new ID.
    pub fn app_name<'a>(&'a self, link: &'a Link, card: &'a Card) -> &'a str {
        let id = card.link.as_ref().unwrap_or(link).app();
        self.apps.get(id).map_or(id, String::as_str)
    }

    pub fn shown(&self, link: &Link) -> Shown {
        let Some(t) = self.things.get(link) else {
            return Shown {
                status: Status::Waiting,
                card: None,
                asking: false,
            };
        };
        let mut card = t.card.clone();
        if let Some(card) = card.as_mut() {
            for (action, input, _) in &t.pending {
                apply(card, action, input);
            }
        }
        Shown {
            status: t.status,
            card,
            asking: t.asking,
        }
    }

    /// The note list's preview of `body` when it is a card's line: the card as last heard of, where `preview`
    /// is the text written at the paste.
    pub fn preview(&self, body: &str, preview: &str) -> Option<String> {
        if !body.contains("](scrap://") {
            return None;
        }
        let lines: Vec<&str> = body.lines().collect();
        let url = notes_core::blocks::blocks(body)
            .into_iter()
            .find_map(|b| match b {
                Block::Scrap { line, url, .. }
                    if notes_core::markdown::preview(lines.get(line)?, "") == preview =>
                {
                    Some(url)
                }
                _ => None,
            })?;
        let card = self.shown(&url.parse().ok()?).card?;
        Some(card.headline())
    }

    /// Where the pointer has this card's progress bar, while it is dragged.
    pub fn dragged(&self, link: &Link, action: &str) -> Option<f64> {
        let (of, id, to) = self.seeking.as_ref()?;
        (of == link && id == action).then_some(*to)
    }

    /// Ends a drag whose card no longer has that bar: its release will not come.
    fn end_drag(&mut self, link: &Link) {
        let lost = self.seeking.as_ref().is_some_and(|(of, id, to)| {
            of == link
                && !self.things.get(link).is_some_and(|t| {
                    t.status == Status::Live
                        && t.card
                            .as_ref()
                            .is_some_and(|c| c.offers(id, &Input::Seek(*to)))
                })
        });
        if lost {
            self.seeking = None;
        }
    }

    pub fn heard(&mut self, link: &Link, heard: Heard) {
        let t = self.things.entry(link.clone()).or_default();
        match heard {
            Heard::Card(card) => {
                t.status = Status::Live;
                t.told += 1;
                t.asking = false;
                t.pending
                    .retain(|(action, input, _)| !agrees(&card, action, input));
                self.put(link, card);
            }
            Heard::Gone => self.gone(link),
            Heard::Away => {
                t.status = Status::Away;
                t.asking = false;
                t.pending.clear();
            }
            Heard::Failed(status) => {
                t.failed = true;
                t.asking = false;
                t.pending.clear();
                if status == Status::Gone {
                    self.gone(link);
                } else {
                    t.status = status;
                }
            }
        }
        self.end_drag(link);
    }

    fn put(&mut self, link: &Link, card: Card) {
        let t = self.things.entry(link.clone()).or_default();
        if t.card.as_ref() != Some(&card) {
            self.dirty = true;
            self.changes += 1;
        }
        t.card = Some(card);
        self.recent.retain(|l| l != link);
        self.recent.push(link.clone());
        while self.recent.len() > CACHE_MAX {
            let old = self.recent.remove(0);
            if let Some(t) = self.things.get_mut(&old) {
                t.card = None;
            }
        }
    }

    fn gone(&mut self, link: &Link) {
        let t = self.things.entry(link.clone()).or_default();
        t.status = Status::Gone;
        t.asking = false;
        t.pending.clear();
        self.dirty |= t.card.take().is_some();
        self.recent.retain(|l| l != link);
    }

    /// The person used a check box or a choice: it shows at once. `None` when the card does not take that now,
    /// otherwise the number to settle the change with.
    pub fn change(&mut self, link: &Link, action: &str, input: &Input) -> Option<u64> {
        let t = self.things.get_mut(link)?;
        if t.status != Status::Live || !t.card.as_ref()?.offers(action, input) {
            return None;
        }
        self.seq += 1;
        if *input != Input::Press {
            t.pending.retain(|(a, _, _)| a != action);
            t.pending
                .push((action.to_string(), input.clone(), self.seq));
        }
        Some(self.seq)
    }

    /// The owner answered the change `seq`: with its card after it, or `None` when it did not do it. Either way the
    /// owner's card is what shows from now.
    pub fn settle(&mut self, link: &Link, seq: u64, card: Option<Card>) {
        let Some(t) = self.things.get_mut(link) else {
            return;
        };
        let newest = !t.pending.iter().any(|(_, _, n)| *n > seq);
        t.pending.retain(|(_, _, n)| *n != seq);
        // An older answer must not undo what a later click shows.
        if let Some(card) = card
            && newest
            && t.status == Status::Live
        {
            self.put(link, card);
        }
    }

    /// How many cards the owner of `link` has sent, to tell whether one came since.
    pub fn told(&self, link: &Link) -> u64 {
        self.things.get(link).map_or(0, |t| t.told)
    }

    /// The owner answered the change `seq` by asking its person. Nothing has changed yet. `told` is from before the
    /// change: a card sent since then already says how it ended.
    pub fn asking(&mut self, link: &Link, seq: u64, told: u64) {
        if let Some(t) = self.things.get_mut(link) {
            t.pending.retain(|(_, _, n)| *n != seq);
            t.asking = t.status == Status::Live && t.told == told;
        }
    }

    /// The pictures of these links' cards that have not been decoded yet, and drops those no longer shown.
    pub fn new_pictures(&mut self, links: &[Link]) -> Vec<(u64, Picture)> {
        let mut wanted = HashMap::new();
        for card in links
            .iter()
            .filter_map(|l| self.things.get(l)?.card.as_ref())
        {
            for part in &card.parts {
                if let Part::Image { data, .. } = part {
                    wanted.insert(picture_key(data), data);
                }
            }
        }
        self.pictures.retain(|k, _| wanted.contains_key(k));
        let new: Vec<(u64, Picture)> = wanted
            .into_iter()
            .filter(|(k, _)| !self.pictures.contains_key(k))
            .map(|(k, p)| (k, p.clone()))
            .collect();
        for (k, _) in &new {
            self.pictures.insert(*k, None);
        }
        new
    }

    /// When the words of a countdown on one of these cards next change: the time left is written in whole minutes,
    /// rounded up. `None` when none of the cards shows its parts and counts down.
    pub fn next_tick(&self, links: &[Link], now: Timestamp) -> Option<Timestamp> {
        links
            .iter()
            .filter(|l| self.unfolded.contains(*l))
            .filter_map(|l| self.things.get(l)?.card.as_ref())
            .flat_map(|c| &c.parts)
            .filter_map(|p| match p {
                Part::Progress {
                    ends: Some(end),
                    state: State::Running,
                    ..
                } => Some(*end),
                _ => None,
            })
            .filter_map(|end| {
                let left = end.as_second() - now.as_second();
                let next = end.as_second() - (left - 1) / 60 * 60;
                (left > 0).then(|| Timestamp::from_second(next).ok())?
            })
            .min()
    }

    /// The link is no longer followed: its card stays, and its controls wait for the next answer.
    pub fn unwatched(&mut self, link: &Link) {
        if let Some(t) = self.things.get_mut(link)
            && t.status == Status::Live
        {
            t.status = Status::Waiting;
            t.asking = false;
            t.pending.clear();
        }
        self.end_drag(link);
    }

    /// Which watch of this link is wanted now.
    pub fn epoch(&self, link: &Link) -> u32 {
        self.things.get(link).map_or(0, |t| t.epoch)
    }

    /// Lets every failed watch start once more.
    pub fn retry(&mut self) {
        for t in self.things.values_mut().filter(|t| t.failed) {
            t.failed = false;
            t.epoch += 1;
        }
    }

    /// The cache file's text: the cards, least recently heard of first, within [`CACHE_BYTES`].
    pub fn to_cache(&self) -> String {
        let mut size = 0;
        let mut cards: Vec<String> = self
            .recent
            .iter()
            .rev()
            .filter_map(|l| self.things.get(l)?.card.as_ref()?.write().ok())
            .take_while(|json| {
                size += json.len();
                size <= CACHE_BYTES
            })
            .collect();
        cards.reverse();
        serde_json::to_string(&Cache { cards }).unwrap_or_default()
    }

    /// The cards of a cache file. Whatever cannot be read is left out.
    pub fn from_cache(text: &str) -> Cards {
        let mut cards = Cards::default();
        let cache: Cache = serde_json::from_str(text).unwrap_or_default();
        for json in cache.cards {
            let Ok(card) = Card::read(json.as_bytes()) else {
                continue;
            };
            if let Some(link) = card.link.clone() {
                cards.put(&link, card);
            }
        }
        cards.dirty = false;
        cards
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Cache {
    /// Each card as JSON text.
    cards: Vec<String>,
}

fn apply(card: &mut Card, action: &str, input: &Input) {
    for part in &mut card.parts {
        if part.id() != Some(action) {
            continue;
        }
        match (part, input) {
            (Part::CheckBox { value, .. }, Input::Check(b)) => *value = *b,
            (Part::ChoicePicker { value, .. }, Input::Choose(c)) => value.clone_from(c),
            (Part::DateTimeInput { value, .. }, Input::Pick(w)) => value.clone_from(w),
            (Part::Progress { value, .. }, Input::Seek(to)) => *value = Some(*to),
            _ => {}
        }
    }
}

fn agrees(card: &Card, action: &str, input: &Input) -> bool {
    card.parts.iter().any(|p| match (p, input) {
        (Part::CheckBox { id, value, .. }, Input::Check(b)) => id == action && value == b,
        (Part::ChoicePicker { id, value, .. }, Input::Choose(c)) => id == action && value == c,
        (Part::DateTimeInput { id, value, .. }, Input::Pick(w)) => id == action && value == w,
        _ => false,
    })
}

/// What a picture's decoded form is kept under.
pub fn picture_key(picture: &Picture) -> u64 {
    let mut h = DefaultHasher::new();
    picture.bytes().hash(&mut h);
    h.finish()
}

/// The cache file, in the cache folder and never in a notes folder.
pub fn cache_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
    Some(base.join(env!("CARGO_PKG_NAME")).join("cards.json"))
}

pub fn load() -> Cards {
    cache_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|t| Cards::from_cache(&t))
        .unwrap_or_default()
}

/// Writes the cache through a temporary file, so that a stopped write leaves the old one.
pub fn store(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    let dir = path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(dir)?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, path)
}

/// The links of the things a note shows, each once, at most [`WATCH_MAX`].
pub fn links_of(body: &str) -> Vec<Link> {
    let blocks = notes_core::blocks::blocks(body).into_iter();
    to_watch(blocks.filter_map(|b| match b {
        Block::Scrap { url, .. } => url.parse().ok(),
        _ => None,
    }))
}

/// The links to follow of those in a note: each once, and not too many.
pub fn to_watch(links: impl IntoIterator<Item = Link>) -> Vec<Link> {
    let mut out: Vec<Link> = Vec::new();
    for link in links {
        if !out.contains(&link) {
            out.push(link);
            if out.len() == WATCH_MAX {
                break;
            }
        }
    }
    out
}

/// The text to insert at a caret so that `line` stands on a line of its own, given what stands before and after the
/// caret on its line.
pub fn own_line(before: &str, line: &str, after: &str) -> String {
    let mut out = String::new();
    if !before.trim().is_empty() {
        out.push('\n');
    }
    out.push_str(line);
    if !after.trim().is_empty() {
        out.push('\n');
    }
    out
}
