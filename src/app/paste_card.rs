//! Pasting something another app can make a card of: a clipboard type that an installed app accepts, such as a
//! copied spreadsheet cell. "Paste as Card" goes by what the apps declare. An ordinary paste asks another app only
//! for a type that points at a thing that exists already, so that it never makes one.

use cosmic_ext_parts::transfer::paths_of_uri_list;
use std::borrow::Cow;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use cosmic::app::Task;
use cosmic::iced::clipboard::mime::AllowedMimeTypes;
use cosmic::widget::toaster::Toast;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_encode};
use scrap_core::{Card, Client, Fault, Formats, Link, same_type};

use super::scrap::{ScrapMsg, client, msg};
use super::{App, Message};
use crate::clip_read::Found;
use crate::fl;

/// The clipboard types an installed app makes a card of, each with the app's id.
static ACCEPTED: RwLock<Vec<(String, String)>> = RwLock::new(Vec::new());

/// Types that name a thing where it is, such as the link to copied spreadsheet cells. A card of one only shows it.
const POINTERS: [&str; 1] = ["application/x-openoffice-link"];

/// Types that a paste into a note already has a use for. A card is never made of them: text is on every clipboard,
/// and pasting it must not make something in another app.
fn ordinary(kind: &str) -> bool {
    const TEXT: [&str; 7] = [
        "text/plain",
        "text/html",
        "text/markdown",
        "text/uri-list",
        "UTF8_STRING",
        "STRING",
        "TEXT",
    ];
    TEXT.iter().any(|t| same_type(kind, t))
        || same_type(kind, scrap_core::MIME)
        || kind.starts_with("image/")
}

/// What the apps accept that a card can be made of, the first app winning a type.
fn accepted_of(apps: &[scrap_core::App]) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = Vec::new();
    for app in apps {
        for kind in &app.accepts {
            if !ordinary(kind) && !all.iter().any(|(k, _)| same_type(k, kind)) {
                all.push((kind.clone(), app.id.clone()));
            }
        }
    }
    all
}

/// One clipboard entry of an accepted type, under the name it is offered with. With `ASKED` the person asked for a
/// card; without, only the types that point at a thing are read.
struct Foreign<const ASKED: bool> {
    kind: String,
    data: Vec<u8>,
}

impl<const ASKED: bool> AllowedMimeTypes for Foreign<ASKED> {
    fn allowed() -> Cow<'static, [String]> {
        let all = ACCEPTED.read().unwrap_or_else(|e| e.into_inner());
        // Whatever parameters the type is offered with, see vendor/smithay-clipboard.
        all.iter()
            .filter(|(kind, _)| ASKED || POINTERS.iter().any(|p| same_type(kind, p)))
            .map(|(kind, _)| format!("{kind};*"))
            .collect()
    }
}

impl<const ASKED: bool> TryFrom<(Vec<u8>, String)> for Foreign<ASKED> {
    type Error = ();

    fn try_from((data, kind): (Vec<u8>, String)) -> Result<Self, ()> {
        Ok(Foreign { kind, data })
    }
}

/// The mark of copied cells: a text document offers the same link type for copied words, and no table format.
struct Cells;

impl AllowedMimeTypes for Cells {
    fn allowed() -> Cow<'static, [String]> {
        Cow::Owned(vec!["application/x-openoffice-sylk;*".into()])
    }
}

impl TryFrom<(Vec<u8>, String)> for Cells {
    type Error = ();

    fn try_from(_: (Vec<u8>, String)) -> Result<Self, ()> {
        Ok(Cells)
    }
}

/// What to offer a card of after an ordinary paste: copied cells that an app accepts.
pub(super) fn read_cells_offer() -> cosmic::iced::Task<Found<Offer>> {
    if Foreign::<false>::allowed().is_empty() {
        return cosmic::iced::Task::done(Ok(None));
    }
    crate::clip_read::read_data::<Cells>().then(|cells| match cells {
        Ok(Some(Cells)) => read_offer(false),
        Ok(None) => cosmic::iced::Task::done(Ok(None)),
        Err(slow) => cosmic::iced::Task::done(Err(slow)),
    })
}

/// What the clipboard has for another app to make a card of.
#[derive(Clone, Debug)]
pub struct Offer {
    pub app: String,
    pub formats: Formats,
    /// The plain text of the same clipboard.
    pub text: String,
}

/// Reads what the clipboard offers to an accepting app, if anything. `asked` is for "Paste as Card".
pub(super) fn read_offer(asked: bool) -> cosmic::iced::Task<Found<Offer>> {
    if asked {
        offer_of::<true>()
    } else {
        offer_of::<false>()
    }
}

fn offer_of<const ASKED: bool>() -> cosmic::iced::Task<Found<Offer>> {
    if Foreign::<ASKED>::allowed().is_empty() {
        return cosmic::iced::Task::done(Ok(None));
    }
    crate::clip_read::read_data::<Foreign<ASKED>>().then(|found| {
        let Foreign { kind, data } = match found {
            Ok(Some(found)) => found,
            Ok(None) => return cosmic::iced::Task::done(Ok(None)),
            Err(slow) => return cosmic::iced::Task::done(Err(slow)),
        };
        let app = ACCEPTED
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|(k, _)| same_type(k, &kind))
            .map(|(_, app)| app.clone());
        crate::clip_read::read().map(move |text| {
            let text = text?.unwrap_or_default();
            let mut formats = Formats::new();
            formats.insert(kind.clone(), data.clone());
            if !text.is_empty() {
                formats.insert("text/plain;charset=utf-8".into(), text.clone().into_bytes());
            }
            Ok(app.clone().map(|app| Offer { app, formats, text }))
        })
    })
}

/// Looks for the installed apps again, away from the window's thread.
pub(super) fn scan_apps() -> Task<Message> {
    Task::future(async {
        let apps = tokio::task::spawn_blocking(scrap_core::apps::installed)
            .await
            .unwrap_or_default();
        msg(ScrapMsg::Apps(apps))
    })
}

/// The files a card can point at, by the ending of the name, each with its type.
const FILES: [(&str, &str); 8] = [
    ("mp3", "audio/mpeg"),
    ("flac", "audio/flac"),
    ("ogg", "audio/ogg"),
    ("opus", "audio/opus"),
    ("m4a", "audio/mp4"),
    ("wav", "audio/x-wav"),
    ("mid", "audio/midi"),
    ("midi", "audio/midi"),
];

pub(crate) fn uri_of(path: &Path) -> String {
    const PLAIN: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'/')
        .remove(b'.')
        .remove(b'-')
        .remove(b'_')
        .remove(b'~');
    let path = percent_encode(path.as_os_str().as_bytes(), PLAIN);
    format!("file://{path}")
}

/// The list of copied files, as a file manager offers it.
struct Copied(Vec<u8>);

impl AllowedMimeTypes for Copied {
    fn allowed() -> Cow<'static, [String]> {
        Cow::Owned(vec!["text/uri-list".into()])
    }
}

impl TryFrom<(Vec<u8>, String)> for Copied {
    type Error = ();

    fn try_from((data, _): (Vec<u8>, String)) -> Result<Self, ()> {
        Ok(Copied(data))
    }
}

/// What to ask of which app for a list that names one file of a kind it speaks for. The card only points at the
/// file, so this makes nothing new, and any paste may ask.
fn file_offer(list: Vec<u8>) -> Option<Offer> {
    let [path] = <[_; 1]>::try_from(paths_of_uri_list(&list)).ok()?;
    offer_for(&path)
}

/// What to ask of which app for a card of this file.
pub(super) fn offer_for(path: &Path) -> Option<Offer> {
    let ending = path.extension()?.to_str()?;
    let (_, kind) = FILES.iter().find(|(e, _)| ending.eq_ignore_ascii_case(e))?;
    let accepted = ACCEPTED.read().unwrap_or_else(|e| e.into_inner());
    let (_, app) = accepted.iter().find(|(k, _)| same_type(k, kind))?;
    Some(Offer {
        app: app.clone(),
        formats: Formats::from([(
            "text/uri-list".into(),
            format!("{}\r\n", uri_of(path)).into_bytes(),
        )]),
        text: path.to_string_lossy().into_owned(),
    })
}

/// Asks for a card of the copied file when an app speaks for its kind, else goes on with `rest`.
pub(super) fn file_or(rest: cosmic::iced::Task<Message>) -> cosmic::iced::Task<Message> {
    let speaks = ACCEPTED
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|(kind, _)| FILES.iter().any(|(_, k)| same_type(k, kind)));
    if !speaks {
        return rest;
    }
    let rest = std::sync::Mutex::new(Some(rest));
    crate::clip_read::read_data::<Copied>().then(move |found| {
        match found.map(|list| list.and_then(|Copied(list)| file_offer(list))) {
            Err(_) => cosmic::iced::Task::done(Message::PasteSlow),
            Ok(Some(offer)) => cosmic::iced::Task::done(Message::Scrap(ScrapMsg::Offered(offer))),
            Ok(None) => rest
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take()
                .unwrap_or_else(cosmic::iced::Task::none),
        }
    })
}

/// What became of asking an app for a card: the thing's link and card, or why not, in the app's words when it
/// refused.
pub type Added = Result<(Link, Card), Option<String>>;

pub(super) async fn add(client: Client, app: String, formats: Formats) -> Added {
    let link = client.add(&app, &formats).await.map_err(|e| match e {
        Fault::Refused(why) | Fault::Failed(why) if !why.is_empty() => Some(why),
        _ => None,
    })?;
    let card = client.info(&link).await.map_err(|_| None)?;
    Ok((link, card))
}

impl App {
    pub(super) fn apps_found(&mut self, apps: &[scrap_core::App]) {
        *ACCEPTED.write().unwrap_or_else(|e| e.into_inner()) = accepted_of(apps);
        self.x.cards.apps = apps
            .iter()
            .map(|a| (a.id.clone(), a.name.clone()))
            .collect();
    }

    /// Asks for a card of each dropped file that an app speaks for.
    pub(super) fn cards_of_files(&mut self, paths: &[PathBuf]) -> Vec<Task<Message>> {
        let offers: Vec<_> = paths.iter().filter_map(|p| offer_for(p)).collect();
        offers
            .into_iter()
            .filter_map(|offer| {
                let id = self.begin_paste()?;
                Some(self.ask_for_card(offer, id))
            })
            .collect()
    }

    /// Asks the app for a card of what was copied, for the paste `id`.
    pub(super) fn ask_for_card(&mut self, offer: Offer, id: u64) -> Task<Message> {
        let ask = Task::future(async move {
            let added = match client().await {
                Ok(c) => add(c, offer.app, offer.formats).await,
                Err(()) => Err(None),
            };
            msg(ScrapMsg::Added(added, offer.text))
        });
        super::images::arriving(id, ask)
    }

    /// Puts the new card where the person writes. Without one the plain text is pasted, so nothing is lost.
    pub(super) fn card_added(&mut self, added: Added, text: String) -> Task<Message> {
        match added {
            Ok((link, card)) => {
                let line = notes_core::blocks::scrap_line(&card.headline(), &link.to_string());
                self.insert_own_line(&line)
            }
            Err(why) => {
                let text = text.trim_end_matches(['\r', '\n']).to_string();
                let pasted = self.pasted_text(Some(text));
                let said = why.unwrap_or_else(|| fl!("scrap-add-failed"));
                let toast = Toast::new(said).duration(std::time::Duration::from_secs(5));
                Task::batch([pasted, self.timed_toast(toast)])
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, accepts: &[&str]) -> scrap_core::App {
        scrap_core::App {
            id: id.into(),
            name: id.into(),
            has: Vec::new(),
            accepts: accepts.iter().map(|a| a.to_string()).collect(),
        }
    }

    #[test]
    fn text_and_pictures_never_make_a_card_of_their_own_accord() {
        let apps = [
            app(
                "a.Todo",
                &["text/calendar", "text/plain;charset=utf-8", "image/png"],
            ),
            app(
                "b.Files",
                &["text/uri-list", "Text/Calendar", "application/x-thing"],
            ),
        ];
        let want = |k: &str, a: &str| (k.to_string(), a.to_string());
        assert_eq!(
            accepted_of(&apps),
            [
                want("text/calendar", "a.Todo"),
                want("application/x-thing", "b.Files")
            ]
        );
    }
}
