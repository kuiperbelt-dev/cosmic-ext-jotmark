//! Cards of other apps' things: pasting and dropping them into a note, following them, and passing on what the
//! person does with them. Nothing here talks on D-Bus where the window is drawn.

use cosmic_ext_log::{debug, warning};
use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

use cosmic::Application;
use cosmic::app::Task;
use cosmic::iced::clipboard::mime::{AllowedMimeTypes, AsMimeTypes};
use cosmic::iced::core::keyboard::{Key, Modifiers, key::Named};
use cosmic::iced::widget::text_editor::{Action, Content, Edit, Motion};
use cosmic::iced::{Subscription, event, keyboard};
use cosmic::widget::image::Handle;
use cosmic::widget::toaster::Toast;
use futures::stream::{Stream, StreamExt};
use scrap_core::{Card, Client, Fault, Input, Link, MIME, Update, When};
use tokio::sync::{OnceCell, Semaphore};
use tokio::time::Instant;

use super::card_offer::CardPaste;
use super::paste_card::{Added, Offer};
use super::{App, Message, Nav, Pane};
use crate::cards::{self, Heard, Status};
use crate::fl;

/// Changes to the cards that arrive together are written to the cache once.
const CACHE_AFTER: Duration = Duration::from_secs(2);

#[derive(Clone, Debug)]
pub enum ScrapMsg {
    Heard(Link, Heard),
    /// A card's progress bar is being dragged, to this position from 0 to 1.
    Seeking(Link, String, f64),
    /// The progress bar was let go.
    Seek,
    /// A check box, a choice or a button of a card was used.
    Use(Link, String, Input),
    /// The owner's answer to a use. The last number is how many cards it had sent before.
    Done(Link, u64, u64, Ran),
    /// The date field of a card was used: show the month of this day.
    Pick(Link, String, jiff1::civil::Date),
    /// The month before, or with `true` after.
    Month(bool),
    PickClose,
    /// A day of the month was chosen.
    Picked(Link, String, Option<When>),
    /// A countdown's words are due to change.
    Tick,
    /// A card's picture, or `None` when it cannot be decoded.
    Decoded(u64, Option<Handle>),
    /// The installed apps that speak of cards.
    Apps(Vec<scrap_core::App>),
    /// Whether the clipboard has something an app makes a card of.
    NothingForCard,
    /// Make a card of what was copied.
    Offered(Offer),
    /// What was just pasted can be a card: offer it.
    Offer(Box<CardPaste>, Offer),
    /// The button of that offer.
    MakeCard(Box<CardPaste>, Offer),
    /// An app's answer to that.
    Made(Box<CardPaste>, Added),
    /// An app's answer to that, with the copied plain text.
    Added(Added, String),
    /// Open the thing in its own app.
    Open(Link),
    /// Show all of the card, or only its line.
    Fold(Link),
    /// The activation token for opening it.
    Token(Link, Option<String>),
    Opened(bool),
    SaveCache(u64),
}

/// What became of a use.
#[derive(Clone, Debug)]
pub enum Ran {
    /// With the owner's card afterward, when it gave one.
    Done(Option<Card>),
    /// The owner is asking its person in its own window.
    Asking,
    Failed,
}

pub(super) fn msg(m: ScrapMsg) -> cosmic::Action<Message> {
    cosmic::Action::App(Message::Scrap(m))
}

/// The type of Markdown text (RFC 7763).
const MARKDOWN: &str = "text/markdown";

/// Copied note text, in every format offered, the richest first.
#[derive(Debug, PartialEq, Eq)]
pub struct Copied(Vec<(&'static str, String)>);

impl Copied {
    /// Without the card, for a link inside a line: pasted as a card it would get a line of its own.
    fn inside_a_line(mut self) -> Self {
        self.0.retain(|(kind, _)| *kind != MIME);
        self
    }
}

/// Whether the selection is whole lines.
fn whole_lines(content: &Content) -> bool {
    let cursor = content.cursor();
    let Some(other) = cursor.selection else {
        return false;
    };
    let (a, b) = (cursor.position, other);
    let (start, end) = if (a.line, a.column) <= (b.line, b.column) {
        (a, b)
    } else {
        (b, a)
    };
    start.column == 0
        && (end.column == 0
            || content
                .line(end.line)
                .is_none_or(|l| end.column >= l.text.len()))
}

impl AsMimeTypes for Copied {
    fn available(&self) -> Cow<'static, [String]> {
        self.0.iter().map(|(kind, _)| kind.to_string()).collect()
    }

    fn as_bytes(&self, mime_type: &str) -> Option<Cow<'static, [u8]>> {
        let (_, text) = self.0.iter().find(|(kind, _)| *kind == mime_type)?;
        Some(Cow::Owned(text.clone().into_bytes()))
    }
}

/// The cards on lines of their own in `text`: the line, the link as written there, and the card.
pub(super) fn cards_in(text: &str, cards: &cards::Cards) -> Vec<(usize, String, Card)> {
    let blocks = notes_core::blocks::blocks(text).into_iter();
    blocks
        .filter_map(|b| {
            let notes_core::Block::Scrap { line, url, title } = b else {
                return None;
            };
            let link: Link = url.parse().ok()?;
            let shown = cards.shown(&link).card;
            let card = shown.unwrap_or_else(|| Card::new(Some(link), title));
            Some((line, url, card))
        })
        .collect()
}

/// The formats for selected note text with cards in it: the card itself when its line is all that is selected, the
/// Markdown for notes, and for everyone else text with each card written out in place of its link. `None` when no
/// card is selected as a whole line.
pub fn copied(selected: &str, cards: &cards::Cards, h24: bool) -> Option<Copied> {
    let mut lines: Vec<String> = selected.split('\n').map(str::to_string).collect();
    let mut whole = Vec::new();
    for (line, _, card) in cards_in(selected, cards) {
        if let Some(l) = lines.get_mut(line) {
            *l = card.to_text(h24);
            whole.push(card);
        }
    }
    let mut formats = Vec::new();
    if let [card] = whole.as_slice()
        && !selected.starts_with('\n')
        && selected.lines().count() == 1
        && let Ok(json) = card.write()
    {
        formats.push((MIME, json));
    }
    if whole.is_empty() {
        return None;
    }
    formats.push((MARKDOWN, selected.to_string()));
    let text = lines.join("\n");
    for kind in ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING"] {
        formats.push((kind, text.clone()));
    }
    Some(Copied(formats))
}

/// Markdown from the clipboard that has a card in it. Without one the plain text is taken: what word processors and
/// other editors offer as Markdown is the text with their own escapes and line breaks.
#[derive(Debug, PartialEq, Eq)]
pub struct WithCards(pub String);

impl AllowedMimeTypes for WithCards {
    fn allowed() -> Cow<'static, [String]> {
        Cow::Owned(vec![MARKDOWN.to_string()])
    }
}

impl TryFrom<(Vec<u8>, String)> for WithCards {
    type Error = ();

    fn try_from((bytes, _): (Vec<u8>, String)) -> Result<Self, ()> {
        let text = clean(String::from_utf8(bytes).map_err(|_| ())?);
        let has_card = notes_core::blocks::blocks(&text).iter().any(
            |b| matches!(b, notes_core::Block::Scrap { url, .. } if url.parse::<Link>().is_ok()),
        );
        has_card.then_some(WithCards(text)).ok_or(())
    }
}

/// Clipboard text as a note file holds it.
pub fn clean(text: String) -> String {
    if text.contains(['\r', '\0']) {
        text.replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\0', "")
    } else {
        text
    }
}

/// What a pasted or dropped card puts into a note. It is untrusted: only its link and its title are taken.
#[derive(Debug, PartialEq, Eq)]
pub enum Pasted {
    /// A thing: one line that links to it.
    Line(String),
    /// A card without a link is only text.
    Text(String),
}

pub fn pasted_card(bytes: &[u8], h24: bool) -> Option<Pasted> {
    let card = Card::read(bytes).ok()?;
    Some(match &card.link {
        Some(link) => Pasted::Line(notes_core::blocks::scrap_line(
            &card.headline(),
            &link.to_string(),
        )),
        None => Pasted::Text(card.to_text(h24)),
    })
}

pub(super) async fn client() -> Result<Client, ()> {
    static CLIENT: OnceCell<Client> = OnceCell::const_new();
    CLIENT
        .get_or_try_init(|| async {
            zbus::Connection::session()
                .await
                .map(Client::new)
                .map_err(|_| ())
        })
        .await
        .cloned()
}

/// The least time between two cards of one thing. An app may send them faster than anybody can read; the watch
/// keeps the newest meanwhile.
const CARD_PAUSE: Duration = Duration::from_millis(250);

/// Everything a watch of `link` says, until it cannot go on.
pub fn follow(client: Client, link: Link) -> impl Stream<Item = Heard> {
    enum State {
        Start(Client, Link),
        /// With the time before which no other card is taken.
        On(Box<scrap_core::Watch>, Instant),
        Over,
    }
    futures::stream::unfold(State::Start(client, link), |state| async move {
        let (mut watch, not_before) = match state {
            State::Start(client, link) => match client.watch(&link).await {
                Ok(watch) => (Box::new(watch), Instant::now()),
                Err(e) => {
                    let status = match e {
                        Fault::NotFound(_) => Status::Gone,
                        _ => Status::Away,
                    };
                    return Some((Heard::Failed(status), State::Over));
                }
            },
            State::On(watch, not_before) => (watch, not_before),
            State::Over => return None,
        };
        tokio::time::sleep_until(not_before).await;
        let update = watch.next().await;
        let on = State::On(watch, Instant::now() + CARD_PAUSE);
        Some(match update {
            Some(Update::Card(card)) => (Heard::Card(card), on),
            Some(Update::Gone) => (Heard::Gone, on),
            Some(Update::Away) => (Heard::Away, on),
            None => (Heard::Failed(Status::Away), State::Over),
        })
    })
}

/// Passes a use on to the owner and asks for its card afterward.
pub async fn perform(
    client: Client,
    link: Link,
    action: String,
    input: Input,
    seq: u64,
    told: u64,
) -> ScrapMsg {
    let ran = match client.run(&link, &action, &input).await {
        Ok(()) => Ran::Done(client.info(&link).await.ok()),
        Err(Fault::Waiting(_)) => Ran::Asking,
        Err(_) => Ran::Failed,
    };
    ScrapMsg::Done(link, seq, told, ran)
}

/// The most a card's picture is decoded to, twice the size it is drawn at.
const PICTURE_MAX: (u32, u32) = (640, 320);

/// Unpacking a picture takes memory, and a note can show many cards.
static DECODING: Semaphore = Semaphore::const_new(2);

/// Runs `work` on a thread of its own, at most two at once.
pub(super) async fn in_turn<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let _turn = DECODING.acquire().await.ok()?;
    tokio::task::spawn_blocking(work).await.ok()
}

/// A card's picture, which is untrusted: a small file can claim a huge size.
pub(super) fn decode_picture(bytes: &[u8]) -> Option<Handle> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(16 << 20);
    reader.limits(limits);
    let mut img = reader.decode().ok()?;
    if img.width() > PICTURE_MAX.0 || img.height() > PICTURE_MAX.1 {
        img = img.thumbnail(PICTURE_MAX.0, PICTURE_MAX.1);
    }
    let rgba = img.to_rgba8();
    Some(Handle::from_rgba(
        rgba.width(),
        rgba.height(),
        rgba.into_raw(),
    ))
}

fn tick_at(second: &i64) -> impl Stream<Item = Message> + use<> {
    let at = *second;
    futures::stream::once(async move {
        let wait = jiff::Timestamp::from_second(at)
            .map(|at| at.duration_since(jiff::Timestamp::now()))
            .ok()
            .and_then(|d| Duration::try_from(d).ok())
            .unwrap_or_default();
        // A little late, so that the words have changed when they are written again.
        tokio::time::sleep(wait + Duration::from_millis(50)).await;
        Message::Scrap(ScrapMsg::Tick)
    })
}

fn watch_of((link, _): &(Link, u32)) -> impl Stream<Item = Message> + use<> {
    let link = link.clone();
    futures::stream::once(async move {
        match client().await {
            Ok(c) => follow(c, link.clone()).left_stream(),
            Err(()) => futures::stream::iter([Heard::Failed(Status::Away)]).right_stream(),
        }
        .map(move |h| Message::Scrap(ScrapMsg::Heard(link.clone(), h)))
    })
    .flatten()
}

impl App {
    /// One watch for each thing the open note shows.
    pub(super) fn thing_watches(&self) -> Subscription<Message> {
        let watches =
            self.x.wanted.iter().map(|link| {
                Subscription::run_with((link.clone(), self.x.cards.epoch(link)), watch_of)
            });
        let tick = self
            .cards_on_screen()
            .then(|| {
                self.x
                    .cards
                    .next_tick(&self.x.wanted, jiff::Timestamp::now())
            })
            .flatten()
            .map(|at| Subscription::run_with(at.as_second(), tick_at));
        Subscription::batch(watches.chain(tick))
    }

    /// Whether the open note is on show with its cards drawn.
    fn cards_on_screen(&self) -> bool {
        !(matches!(self.nav, Nav::Trash | Nav::Conflicts)
            || (self.paged() && self.pane != Pane::Editor)
            || self.source_mode())
    }

    /// Decodes the pictures of the shown cards that are new, away from the window's thread.
    pub(super) fn decode_pictures(&mut self) -> Task<Message> {
        let new = self.x.cards.new_pictures(&self.x.wanted);
        Task::batch(new.into_iter().map(|(key, picture)| {
            Task::future(async move {
                let decoded = in_turn(move || decode_picture(picture.bytes())).await;
                msg(ScrapMsg::Decoded(key, decoded.flatten()))
            })
        }))
    }

    /// Follows the links the open note holds now.
    pub(super) fn want_things(&mut self) -> Task<Message> {
        let wanted = self.desk.get().map(|o| o.text.things()).unwrap_or_default();
        if wanted != self.x.wanted {
            debug!("notes", "{} things followed", wanted.len());
            for link in self.x.wanted.iter().filter(|l| !wanted.contains(l)) {
                self.x.cards.unwatched(link);
            }
            self.x.wanted = wanted;
            return self.decode_pictures();
        }
        Task::none()
    }

    fn schedule_cache(&mut self) -> Task<Message> {
        self.x.cache_gen += 1;
        let n = self.x.cache_gen;
        Task::future(async move {
            tokio::time::sleep(CACHE_AFTER).await;
            msg(ScrapMsg::SaveCache(n))
        })
    }

    /// Writes the cache now, when it is behind.
    pub(super) fn save_cards(&mut self) {
        if !self.x.cards.dirty {
            return;
        }
        let Some(path) = cards::cache_path() else {
            return;
        };
        match cards::store(&path, &self.x.cards.to_cache()) {
            Ok(()) => self.x.cards.dirty = false,
            Err(_) => warning!("cards-not-kept", "the cards could not be kept"),
        }
    }

    pub(super) fn small_failure(&mut self, text: String) -> Task<Message> {
        #[cfg(test)]
        self.x.said.push(text.clone());
        self.timed_toast(Toast::new(text).duration(Duration::from_secs(5)))
    }

    pub(super) fn on_thing(&mut self, m: ScrapMsg) -> Task<Message> {
        match m {
            ScrapMsg::Heard(link, heard) => {
                let was = self.x.cards.dirty;
                self.x.cards.heard(&link, heard);
                let pictures = self.decode_pictures();
                if self.x.cards.dirty && !was {
                    return Task::batch([pictures, self.schedule_cache()]);
                }
                return pictures;
            }
            ScrapMsg::Seeking(link, action, to) => self.x.cards.seeking = Some((link, action, to)),
            ScrapMsg::Seek => {
                if let Some((link, action, to)) = self.x.cards.seeking.take() {
                    self.x.bar_let_go = Some(std::time::Instant::now());
                    return self.on_thing(ScrapMsg::Use(link, action, Input::Seek(to)));
                }
            }
            ScrapMsg::Use(link, action, input) => {
                let told = self.x.cards.told(&link);
                let Some(seq) = self.x.cards.change(&link, &action, &input) else {
                    return Task::none();
                };
                return Task::future(async move {
                    msg(match client().await {
                        Ok(c) => perform(c, link, action, input, seq, told).await,
                        Err(()) => ScrapMsg::Done(link, seq, told, Ran::Failed),
                    })
                });
            }
            ScrapMsg::Done(link, seq, told, ran) => {
                let was = self.x.cards.dirty;
                let failed = matches!(ran, Ran::Failed);
                match ran {
                    Ran::Done(card) => self.x.cards.settle(&link, seq, card),
                    Ran::Asking => self.x.cards.asking(&link, seq, told),
                    Ran::Failed => {
                        warning!("thing-failed", "a thing could not be changed");
                        self.x.cards.settle(&link, seq, None);
                    }
                }
                let pictures = self.decode_pictures();
                let save = if self.x.cards.dirty && !was {
                    self.schedule_cache()
                } else {
                    Task::none()
                };
                let said = if failed {
                    self.small_failure(fl!("scrap-change-failed"))
                } else {
                    Task::none()
                };
                return Task::batch([pictures, save, said]);
            }
            ScrapMsg::Pick(link, action, day) => {
                use cosmic::widget::calendar::CalendarModel;
                let same = self
                    .x
                    .cards
                    .picking
                    .as_ref()
                    .is_some_and(|p| p.link == link && p.action == action);
                // The field's own button closes what it opened.
                let opens = !same && crate::card_view::month_shows(day);
                self.x.cards.picking = opens.then(|| crate::cards::Picking {
                    link,
                    action,
                    model: CalendarModel::new(day, day),
                });
            }
            ScrapMsg::Month(next) => {
                if let Some(p) = &mut self.x.cards.picking {
                    let mut turned = p.model;
                    if next {
                        turned.show_next_month();
                    } else {
                        turned.show_prev_month();
                    }
                    if crate::card_view::month_shows(turned.visible) {
                        p.model = turned;
                    }
                }
            }
            ScrapMsg::PickClose => self.x.cards.picking = None,
            ScrapMsg::Picked(link, action, when) => {
                self.x.cards.picking = None;
                if let Some(when) = when {
                    return self.on_thing(ScrapMsg::Use(link, action, Input::Pick(when)));
                }
            }
            // Drawing again writes the words for the time that is left.
            ScrapMsg::Tick => {}
            ScrapMsg::Decoded(key, handle) => {
                if let Some(slot) = self.x.cards.pictures.get_mut(&key) {
                    *slot = handle;
                }
            }
            ScrapMsg::Apps(apps) => self.apps_found(&apps),
            ScrapMsg::NothingForCard => return self.small_failure(fl!("scrap-nothing")),
            // It comes as the arrival of a paste.
            ScrapMsg::Offered(_) => {}
            ScrapMsg::Added(added, text) => return self.card_added(added, text),
            ScrapMsg::Offer(pasted, offer) => return self.offer_card(*pasted, offer),
            ScrapMsg::MakeCard(pasted, offer) => return self.make_card(*pasted, offer),
            ScrapMsg::Made(pasted, added) => return self.card_made(*pasted, added),
            ScrapMsg::Fold(link) => self.x.cards.fold(&link),
            // A bar was let go over the card's name.
            ScrapMsg::Open(_) if self.ends_a_drag() => {}
            ScrapMsg::Open(link) => {
                use cosmic::iced::platform_specific::shell::commands::activation;
                return activation::request_token(
                    Some(crate::APP_ID.to_string()),
                    self.core.main_window_id(),
                )
                .map(move |token| msg(ScrapMsg::Token(link.clone(), token)));
            }
            ScrapMsg::Token(link, token) => {
                return Task::future(async move {
                    let opened = match client().await {
                        Ok(c) => c.show(&link, token.as_deref()).await.is_ok(),
                        Err(()) => false,
                    };
                    msg(ScrapMsg::Opened(opened))
                });
            }
            ScrapMsg::Opened(true) => {}
            ScrapMsg::Opened(false) => {
                warning!("thing-failed", "a thing could not be opened");
                return self.small_failure(fl!("scrap-open-failed"));
            }
            ScrapMsg::SaveCache(n) => {
                if n == self.x.cache_gen {
                    self.save_cards();
                }
            }
        }
        Task::none()
    }

    /// Whether a button release that arrives now ends a drag of a card's progress bar, and so is no click on
    /// what lies under the pointer.
    pub(super) fn ends_a_drag(&self) -> bool {
        self.x.cards.seeking.is_some()
            || self
                .x
                .bar_let_go
                .is_some_and(|t| t.elapsed() < Duration::from_millis(100))
    }

    /// What cards are drawn from.
    pub(crate) fn things(&self, live: bool) -> crate::rich::Things<'_> {
        crate::rich::Things {
            cards: &self.x.cards,
            h24: self.h24,
            live,
            week_start: self.week_start,
            out: crate::rich::Out {
                window: self.core.main_window_id(),
                vault: &self.vault,
                rel: &self.x.images_of,
            },
        }
    }

    /// Copies the text selected in the Markdown view, and takes it out when `cut`.
    pub(super) fn copy_text(&mut self, cut: bool) -> Task<Message> {
        let Some(content) = self.open_content() else {
            return Task::none();
        };
        let Some(selected) = content.selection() else {
            return Task::none();
        };
        let whole = whole_lines(content);
        let write = match copied(&selected, &self.x.cards, self.h24) {
            Some(formats) if !whole => cosmic::iced::clipboard::write_data(formats.inside_a_line()),
            Some(formats) => cosmic::iced::clipboard::write_data(formats),
            None => cosmic::iced::clipboard::write(selected),
        };
        if cut {
            Task::batch([write, self.on_edit(Action::Edit(Edit::Delete))])
        } else {
            write
        }
    }

    /// Puts a pasted or dropped card into the open note.
    pub(super) fn put_card(&mut self, bytes: &[u8]) -> Task<Message> {
        match pasted_card(bytes, self.h24) {
            Some(Pasted::Line(line)) => self.insert_own_line(&line),
            Some(Pasted::Text(text)) => self.pasted_text(Some(text)),
            None => Task::none(),
        }
    }

    /// Inserts `line` on a line of its own where the person writes, as one undo step.
    pub(super) fn insert_own_line(&mut self, line: &str) -> Task<Message> {
        let markdown = self.markdown;
        let save = self.change(|t| {
            t.add_card(line, markdown);
            true
        });
        self.popup = None;
        self.load_images();
        save
    }

    /// Goes on typing after a pasted card.
    pub(super) fn type_on(&mut self, text: &str) -> Task<Message> {
        let edit = match text {
            "\r" | "\n" => Edit::Enter,
            "\u{8}" => Edit::Backspace,
            _ => Edit::Paste(Arc::new(text.to_string())),
        };
        self.go_on(Action::Edit(edit))
    }

    /// Whether a card was just pasted into the note on screen, so that what is typed goes on in its text.
    pub(super) fn writes_on(&self) -> bool {
        self.desk
            .get()
            .and_then(|o| o.text.two())
            .is_some_and(|t| t.typing)
            && !matches!(self.nav, Nav::Trash | Nav::Conflicts)
            && !(self.paged() && self.pane != Pane::Editor)
    }

    pub(super) fn go_on(&mut self, action: Action) -> Task<Message> {
        // A dialog or the drawer has the keyboard.
        if !self.writes_on() || self.dialog().is_some() || self.x.drawer.is_some() {
            return Task::none();
        }
        if let Some(o) = self.desk.get_mut() {
            o.text.show_for_writing();
        }
        Task::batch([
            self.on_edit(action),
            cosmic::widget::text_input::focus(self.editor_id.clone()),
        ])
    }
}

/// What a key that types nothing does to the text.
pub(super) fn caret_key(key: &Key, modifiers: Modifiers) -> Option<Action> {
    if !modifiers.is_empty() {
        return None;
    }
    let Key::Named(key) = key else { return None };
    Some(match key {
        Named::ArrowUp => Action::Move(Motion::Up),
        Named::ArrowDown => Action::Move(Motion::Down),
        Named::ArrowLeft => Action::Move(Motion::Left),
        Named::ArrowRight => Action::Move(Motion::Right),
        Named::Home => Action::Move(Motion::Home),
        Named::End => Action::Move(Motion::End),
        Named::Delete => Action::Edit(Edit::Delete),
        _ => return None,
    })
}

/// The text of a key press that no widget took and that is not a shortcut.
pub(super) fn typed(e: &cosmic::iced::Event, status: event::Status) -> Option<String> {
    match e {
        cosmic::iced::Event::Keyboard(keyboard::Event::KeyPressed {
            text: Some(text),
            modifiers,
            ..
        }) if status == event::Status::Ignored
            && !modifiers.control()
            && !modifiers.alt()
            && !modifiers.logo() =>
        {
            let kept = !text.chars().any(char::is_control)
                || matches!(text.as_str(), "\r" | "\n" | "\u{8}");
            kept.then(|| text.to_string())
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_link_and_the_title_of_a_pasted_card_are_taken() {
        let json = br#"{"card":1,"link":"scrap://org.example.Todo/milk","title":"Buy [2] milk",
            "parts":[{"component":"Text","text":"ignored"}]}"#;
        assert_eq!(
            pasted_card(json, false),
            Some(Pasted::Line(
                r"[Buy \[2\] milk](scrap://org.example.Todo/milk)".into()
            ))
        );
        let no_link = br#"{"card":1,"title":"Eggs","parts":[{"component":"Fact","label":"Count","value":"6"}]}"#;
        assert_eq!(
            pasted_card(no_link, false),
            Some(Pasted::Text("Eggs".into()))
        );
        assert_eq!(pasted_card(b"not a card", false), None);
        assert_eq!(pasted_card(br#"{"card":2,"title":"x"}"#, false), None);
    }
}
