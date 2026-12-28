//! The clipboard: what is put on it when something is copied, and what is taken from it.
//!
//! Copied Markdown is there under a type of its own beside `text/markdown`. Other programs offer `text/markdown` too, but
//! made by their own rules, with backslashes and line breaks that nobody wrote. What stands under the own type comes from
//! an editor like this one and goes in as it is; of all others the HTML is read.

use std::borrow::Cow;
use std::sync::Arc;

use cosmic::iced::Task;
use cosmic::iced::advanced::Clipboard;
use cosmic::iced::advanced::clipboard::Kind;
use cosmic::iced::clipboard::mime::{AllowedMimeTypes, AsMimeTypes, ClipboardStoreData, Error};
use cosmic::iced::clipboard::{read_data, write_data};
use markdown_text::{Clip, Edit, Formatted};

/// Markdown out of an editor like this one.
pub const OWN: &str = "application/x-cosmic-ext-markdown";
const MARKDOWN: &str = "text/markdown";
const HTML: &str = "text/html";
const PLAIN: [&str; 5] = [
    "text/plain;charset=utf-8",
    "UTF8_STRING",
    "text/plain",
    "TEXT",
    "STRING",
];

/// What is offered to other programs: a [`Clip`] as Markdown, HTML and plain text, and what the app adds to it.
#[derive(Clone, Debug)]
pub struct Offer(Vec<(Cow<'static, str>, Arc<[u8]>)>);

impl From<Clip> for Offer {
    fn from(clip: Clip) -> Self {
        let markdown: Arc<[u8]> = clip.markdown.into_bytes().into();
        let plain: Arc<[u8]> = clip.plain.into_bytes().into();
        let mut all = vec![(OWN.into(), markdown.clone())];
        if !clip.html.is_empty() {
            all.push((HTML.into(), clip.html.into_bytes().into()));
        }
        all.push((MARKDOWN.into(), markdown));
        all.extend(PLAIN.map(|t| (t.into(), plain.clone())));
        Offer(all)
    }
}

impl Offer {
    /// Adds a format, or takes the place of the one with the same type.
    pub fn with(mut self, mime: impl Into<Cow<'static, str>>, data: impl Into<Arc<[u8]>>) -> Self {
        let mime = mime.into();
        self.0.retain(|(m, _)| *m != mime);
        self.0.push((mime, data.into()));
        self
    }

    /// Puts it on the clipboard.
    pub fn write<Message: 'static>(self) -> Task<Message> {
        write_data(self)
    }
}

impl AsMimeTypes for Offer {
    fn available(&self) -> Cow<'static, [String]> {
        self.0.iter().map(|(m, _)| m.to_string()).collect()
    }

    fn as_bytes(&self, mime: &str) -> Option<Cow<'static, [u8]>> {
        let (_, data) = self.0.iter().find(|(m, _)| m == mime)?;
        Some(data.to_vec().into())
    }
}

/// Some programs put a NUL behind their text.
fn text(data: Vec<u8>) -> String {
    let text = String::from_utf8(data);
    let text = text.unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
    if text.contains('\0') {
        text.replace('\0', "")
    } else {
        text
    }
}

/// Markdown that another program made is taken only when it offers nothing else.
fn plain_types() -> Vec<String> {
    PLAIN
        .into_iter()
        .chain([MARKDOWN])
        .map(String::from)
        .collect()
}

/// A paste as an edit, from the ways to read some types. `None` when there is no text.
fn edit(own: Option<Vec<u8>>, html: Option<Vec<u8>>, plain: Option<Vec<u8>>) -> Option<Edit> {
    if let Some(own) = own {
        return Some(Edit::Paste(Arc::new(text(own))));
    }
    let plain = plain.map(text).unwrap_or_default();
    match html {
        Some(html) => Some(Edit::PasteFormatted(Arc::new(Formatted { html, plain }))),
        None => (!plain.is_empty()).then(|| Edit::Paste(Arc::new(plain))),
    }
}

pub(crate) fn write_to(clipboard: &mut dyn Clipboard, clip: Clip) {
    clipboard.write_data(
        Kind::Standard,
        ClipboardStoreData(Box::new(Offer::from(clip))),
    );
}

/// `formatted` is false for a paste as plain text.
pub(crate) fn read_from(clipboard: &dyn Clipboard, formatted: bool) -> Option<Edit> {
    let read = |types: Vec<String>| {
        clipboard
            .read_data(Kind::Standard, types)
            .map(|(data, _)| data)
    };
    let own = formatted.then(|| read(vec![OWN.into()])).flatten();
    if own.is_some() {
        return edit(own, None, None);
    }
    let html = formatted.then(|| read(vec![HTML.into()])).flatten();
    edit(None, html, read(plain_types()))
}

/// One read of the clipboard, by what it asks for.
struct Data<const KIND: usize>(Vec<u8>);

impl<const KIND: usize> TryFrom<(Vec<u8>, String)> for Data<KIND> {
    type Error = Error;

    fn try_from((data, _): (Vec<u8>, String)) -> Result<Self, Error> {
        Ok(Data(data))
    }
}

impl<const KIND: usize> AllowedMimeTypes for Data<KIND> {
    fn allowed() -> Cow<'static, [String]> {
        match KIND {
            0 => vec![OWN.into()].into(),
            1 => vec![HTML.into()].into(),
            _ => plain_types().into(),
        }
    }
}

/// What a paste would be, for an app that looks at the clipboard first: see [`Editor::on_paste`](crate::Editor::on_paste).
/// The answer is `None` when there is no text.
pub fn read() -> Task<Option<Edit>> {
    read_data::<Data<0>>().then(|own| match own {
        Some(own) => Task::done(edit(Some(own.0), None, None)),
        None => read_data::<Data<1>>().then(|html| {
            read_data::<Data<2>>().map(move |plain| {
                let html = html.as_ref().map(|h| h.0.clone());
                edit(None, html, plain.map(|p| p.0))
            })
        }),
    })
}

/// The same for a paste as plain text.
pub fn read_plain() -> Task<Option<Edit>> {
    read_data::<Data<2>>().map(|plain| edit(None, None, plain.map(|p| p.0)))
}
