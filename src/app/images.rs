//! Pictures in a note: pasting, dropping and choosing them into the vault's attachment folder, and decoding the
//! ones the open note shows.

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::Arc;

use cosmic::app::Task;
use cosmic::iced::clipboard::mime::AllowedMimeTypes;
use cosmic::iced::widget::text_editor::{Action, Edit};
use cosmic::widget::image::Handle;

use crate::clip_read::read_data;
use notes_core::blocks::is_image_name;

use super::dialogs::Keyboard;
use super::extras::Slow;
use super::page::on_found;
use super::unsaved::Why;
use super::{App, Message, log};
use crate::text::{OnePage, pictures_of};

/// The widest a picture is decoded for the note column; bigger ones are shrunk for drawing only.
const MAX_PX: u32 = 1400;

/// Picture bytes from the clipboard and the file extension their type implies.
pub struct ClipImage(pub Vec<u8>, pub String);

pub(super) const MIMES: [(&str, &str); 5] = [
    ("image/png", "png"),
    ("image/jpeg", "jpg"),
    ("image/webp", "webp"),
    ("image/gif", "gif"),
    ("image/bmp", "bmp"),
];

impl AllowedMimeTypes for ClipImage {
    fn allowed() -> Cow<'static, [String]> {
        Cow::Owned(MIMES.iter().map(|(m, _)| m.to_string()).collect())
    }
}

impl TryFrom<(Vec<u8>, String)> for ClipImage {
    type Error = ();

    fn try_from((bytes, mime): (Vec<u8>, String)) -> Result<Self, ()> {
        let ext = MIMES.iter().find(|(m, _)| *m == mime).ok_or(())?.1;
        Ok(ClipImage(bytes, ext.to_string()))
    }
}

/// The files a `text/uri-list` drop names, as paths.
pub fn paths_of_uri_list(data: &[u8]) -> Vec<PathBuf> {
    String::from_utf8_lossy(data)
        .lines()
        .filter_map(|l| l.trim().strip_prefix("file://"))
        .map(|p| PathBuf::from(percent_decode(p.strip_prefix("localhost").unwrap_or(p))))
        .collect()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |x: u8| (x as char).to_digit(16);
        match (
            b[i],
            b.get(i + 1).and_then(|c| hex(*c)),
            b.get(i + 2).and_then(|c| hex(*c)),
        ) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (c, _, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn decode(path: &std::path::Path) -> Option<Handle> {
    let mut img = image::open(path).ok()?;
    if img.width() > MAX_PX {
        img = img.resize(MAX_PX, u32::MAX, image::imageops::FilterType::Triangle);
    }
    let rgba = img.to_rgba8();
    Some(Handle::from_rgba(
        rgba.width(),
        rgba.height(),
        rgba.into_raw(),
    ))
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

fn read_plain() -> cosmic::iced::Task<Message> {
    on_found(crate::clip_read::read(), |text| {
        cosmic::iced::Task::done(Message::PastedText(text))
    })
}

/// What the clipboard reads end in, as the arrival of the paste `id`.
pub(super) fn arriving(id: u64, read: Task<Message>) -> Task<Message> {
    read.map(move |action| match action {
        cosmic::Action::App(message) => {
            cosmic::Action::App(Message::Arrived(id, Box::new(message)))
        }
        other => other,
    })
}

impl App {
    /// Decodes the pictures the open note shows that are not decoded yet.
    pub(super) fn load_images(&mut self) {
        let Some(o) = self.desk.get() else {
            self.x.images.clear();
            return;
        };
        let targets = o.text.pictures();
        self.load_images_of(&o.rel.clone(), &targets);
        self.x.pictures = targets;
    }

    /// The same for the note shown in the Recently deleted view, which has no editor.
    pub(super) fn load_trash_images(&mut self) {
        match self.trash_selected() {
            Some(t) => {
                let rel = notes_core::vault_join(&t.folder, &t.name);
                let page = self.config.new_editor.then(|| OnePage::new(&t.body, false));
                let targets = pictures_of(&t.body);
                self.x.trash_text = page;
                self.load_images_of(&rel, &targets);
            }
            None => {
                self.x.trash_text = None;
                self.x.images.clear();
            }
        }
    }

    /// Decodes the pictures again if the open note names others now.
    pub(super) fn follow_pictures(&mut self) {
        let now = self.desk.get().map(|o| o.text.pictures());
        if now.unwrap_or_default() != self.x.pictures {
            self.load_images();
        }
    }

    fn load_images_of(&mut self, rel: &str, targets: &[String]) {
        self.x.images.clear();
        for target in targets {
            let Some(path) = self.vault.find_attachment(rel, target) else {
                continue;
            };
            if !self.x.img_cache.contains_key(&path) {
                match decode(&path) {
                    Some(h) => {
                        self.x.img_cache.insert(path.clone(), h);
                    }
                    None => {
                        log("a picture could not be decoded");
                        continue;
                    }
                }
            }
            if let Some(h) = self.x.img_cache.get(&path) {
                self.x.images.insert(target.clone(), h.clone());
            }
        }
    }

    pub(super) fn paste(&mut self) -> Task<Message> {
        if self.keyboard == Keyboard::Search || self.desk.get().is_none() {
            return Task::none();
        }
        let Some(id) = self.begin_paste() else {
            return Task::none();
        };
        if self.has_page() {
            return arriving(id, super::page::read_clipboard());
        }
        // Text wins over a picture of it, where text can be written. The rich view takes only pictures.
        let read = if self.source_mode() {
            super::page::read_words_or_picture(read_plain)
        } else {
            on_found(read_data::<ClipImage>(), |picture| match picture {
                Some(ClipImage(bytes, ext)) => {
                    cosmic::iced::Task::done(Message::Pasted((bytes, ext)))
                }
                None => read_plain(),
            })
        };
        arriving(id, read.map(cosmic::Action::App))
    }

    pub(super) fn pasted(&mut self, (bytes, ext): (Vec<u8>, String)) -> Task<Message> {
        self.add_pictures(vec![(None, bytes, ext)])
    }

    pub(super) fn paste_too_slow(&mut self) -> Task<Message> {
        self.small_failure(crate::fl!("paste-too-slow"))
    }

    /// Text from the clipboard goes into the source; the rich view takes only pictures.
    pub(super) fn pasted_text(&mut self, t: Option<String>) -> Task<Message> {
        match t.map(clean) {
            Some(t) if !t.is_empty() && self.has_page() => self.paste_text(t),
            Some(t) if self.source_mode() && !t.is_empty() => {
                self.on_edit(Action::Edit(Edit::Paste(Arc::new(t))))
            }
            _ => Task::none(),
        }
    }

    pub(super) fn pick_image(&mut self) -> Task<Message> {
        // Saving first: a new note takes its name from its title then, not while the chooser is up.
        self.save_now();
        self.name_left();
        let Some(rel) = self.open_rel().map(str::to_string) else {
            return Task::none();
        };
        self.begin(Slow::Picture, &rel);
        cosmic::task::future(async move {
            use cosmic::dialog::file_chooser;
            let mut filter = file_chooser::FileFilter::new(&crate::fl!("images"));
            for (m, _) in MIMES {
                filter = filter.mimetype(m);
            }
            let r = file_chooser::open::Dialog::new()
                .title(crate::fl!("insert-image"))
                .filter(filter)
                .open_file()
                .await;
            let path = r.ok().and_then(|resp| resp.url().to_file_path().ok());
            Message::ImagePicked(rel, path)
        })
    }

    /// A picture chosen for a note that is no longer the open one goes nowhere.
    pub(super) fn image_picked(&mut self, rel: &str, p: Option<PathBuf>) -> Task<Message> {
        let rel = self.end(Slow::Picture, rel);
        match p.filter(|_| self.open_rel() == Some(rel.as_str())) {
            Some(p) => Task::batch([self.dropped(vec![p]), self.give_back()]),
            None => self.give_back(),
        }
    }

    /// Copies the picture files into the attachment folder and links them.
    pub(super) fn dropped(&mut self, paths: Vec<PathBuf>) -> Task<Message> {
        let pics = paths
            .iter()
            .filter(|p| is_image_name(&p.to_string_lossy()))
            .filter_map(|p| {
                let bytes = std::fs::read(p).ok()?;
                let stem = p.file_stem()?.to_string_lossy().into_owned();
                let ext = p.extension()?.to_string_lossy().into_owned();
                Some((Some(stem), bytes, ext))
            })
            .collect();
        self.add_pictures(pics)
    }

    /// Saves each picture (named `Pasted image DATE` when it has no name) and puts one `![[name]]` line per picture
    /// at the caret, or at the end of the note in the rich view, as one undo step.
    fn add_pictures(&mut self, pics: Vec<(Option<String>, Vec<u8>, String)>) -> Task<Message> {
        let Some(rel) = self.open_rel().map(str::to_string) else {
            return Task::none();
        };
        let mut lines = Vec::new();
        let mut refused = None;
        for (stem, bytes, ext) in pics {
            let saved = match stem {
                Some(s) => self.vault.add_attachment_named(&rel, &s, &bytes, &ext),
                None => self.vault.add_attachment(&rel, &bytes, &ext),
            };
            match saved {
                Ok(a) => lines.push(format!("![[{}]]", a.name)),
                Err(e) => {
                    log("saving a picture failed");
                    refused = Some(Why::of(&e));
                }
            }
        }
        let said = refused.map_or_else(Task::none, |why| self.say_refused(&why));
        if lines.is_empty() {
            return said;
        }
        log(&format!("{} pictures added", lines.len()));
        let save = self.change(|t| {
            t.add_pictures(lines);
            true
        });
        self.load_images();
        Task::batch([said, save])
    }

    /// Whether the drop target should accept these types.
    pub fn drop_mimes() -> Vec<Cow<'static, str>> {
        vec![Cow::Borrowed("text/uri-list")]
    }
}
