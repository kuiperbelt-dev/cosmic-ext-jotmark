//! Pictures in a note: pasting, dropping and choosing them into the vault's attachment folder, and decoding the
//! ones the open note shows.

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use cosmic::app::Task;
use cosmic::iced::clipboard::mime::AllowedMimeTypes;
use cosmic::iced::widget::text_editor::{Action, Edit, Motion};
use cosmic::widget::image::Handle;
use notes_core::blocks::{Block, blocks, is_image_name};

use super::{App, Message, log};
use crate::editing;
use crate::history::Kind;

/// The widest a picture is decoded for the note column; bigger ones are shrunk for drawing only.
const MAX_PX: u32 = 1400;

/// Picture bytes from the clipboard and the file extension their type implies.
pub struct ClipImage(pub Vec<u8>, pub String);

const MIMES: [(&str, &str); 5] = [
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

impl App {
    /// Decodes the pictures the open note shows that are not decoded yet.
    pub(super) fn load_images(&mut self) {
        let Some(o) = self.open.as_ref() else {
            self.x.images.clear();
            return;
        };
        self.load_images_of(&o.rel.clone(), &o.content.text());
    }

    /// The same for the note shown in the Recently deleted view, which has no editor.
    pub(super) fn load_trash_images(&mut self) {
        match self.trash_selected() {
            Some(t) => {
                let rel = notes_core::vault_join(&t.folder, &t.name);
                let body = t.body.clone();
                self.load_images_of(&rel, &body);
            }
            None => self.x.images.clear(),
        }
    }

    fn load_images_of(&mut self, rel: &str, body: &str) {
        self.x.images.clear();
        for b in blocks(body) {
            let Block::Image { target, .. } = b else {
                continue;
            };
            let Some(path) = self.vault.find_attachment(rel, &target) else {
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
                self.x.images.insert(target, h.clone());
            }
        }
    }

    pub(super) fn paste(&mut self) -> Task<Message> {
        if self.search_focused || self.open.is_none() {
            return Task::none();
        }
        cosmic::iced::clipboard::read_data::<ClipImage>()
            .map(|d| cosmic::Action::App(Message::Pasted(d.map(|c| (c.0, c.1)))))
    }

    pub(super) fn pasted(&mut self, d: Option<(Vec<u8>, String)>) -> Task<Message> {
        match d {
            Some((bytes, ext)) => self.add_pictures(vec![(None, bytes, ext)]),
            None => {
                cosmic::iced::clipboard::read().map(|t| cosmic::Action::App(Message::PastedText(t)))
            }
        }
    }

    /// Text from the clipboard goes into the source; the rich view takes only pictures.
    pub(super) fn pasted_text(&mut self, t: Option<String>) -> Task<Message> {
        match t {
            Some(t) if self.source_mode() && !t.is_empty() => {
                self.on_edit(Action::Edit(Edit::Paste(Arc::new(t))))
            }
            _ => Task::none(),
        }
    }

    pub(super) fn pick_image(&mut self) -> Task<Message> {
        if self.open.is_none() {
            return Task::none();
        }
        cosmic::task::future(async {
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
            Message::ImagePicked(r.ok().and_then(|resp| resp.url().to_file_path().ok()))
        })
    }

    pub(super) fn image_picked(&mut self, p: Option<PathBuf>) -> Task<Message> {
        match p {
            Some(p) => self.dropped(vec![p]),
            None => Task::none(),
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
        for (stem, bytes, ext) in pics {
            let saved = match stem {
                Some(s) => self.vault.add_attachment_named(&rel, &s, &bytes, &ext),
                None => self.vault.add_attachment(&rel, &bytes, &ext),
            };
            match saved {
                Ok(a) => lines.push(format!("![[{}]]", a.name)),
                Err(_) => {
                    log("saving a picture failed");
                    self.save_failed = true;
                }
            }
        }
        if lines.is_empty() {
            return Task::none();
        }
        log(&format!("{} pictures added", lines.len()));
        let Some(o) = self.open.as_mut() else {
            return Task::none();
        };
        o.history
            .record(Kind::Other, Instant::now(), || editing::snap(&o.content));
        if !o.source {
            o.content.perform(Action::Move(Motion::DocumentEnd));
        }
        let cur = o.content.cursor();
        let blank = o
            .content
            .line(cur.position.line)
            .is_none_or(|l| l.text.trim().is_empty());
        o.content.perform(Action::Move(Motion::End));
        if !blank {
            o.content.perform(Action::Edit(Edit::Enter));
        }
        for l in lines {
            o.content.perform(Action::Edit(Edit::Paste(Arc::new(l))));
            o.content.perform(Action::Edit(Edit::Enter));
        }
        o.dirty = true;
        self.load_images();
        self.schedule_save()
    }

    /// Whether the drop target should accept these types.
    pub fn drop_mimes() -> Vec<Cow<'static, str>> {
        vec![Cow::Borrowed("text/uri-list")]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_uri_list_gives_decoded_local_paths_and_skips_the_rest() {
        let data = b"# comment\r\nfile:///home/a/My%20pic.png\r\nhttps://example.org/x.png\r\nfile://localhost/tmp/b.jpg\r\n";
        assert_eq!(
            paths_of_uri_list(data),
            vec![
                PathBuf::from("/home/a/My pic.png"),
                PathBuf::from("/tmp/b.jpg")
            ]
        );
    }

    #[test]
    fn clipboard_types_map_to_extensions_and_others_are_refused() {
        let ok = ClipImage::try_from((vec![1], "image/jpeg".to_string()))
            .ok()
            .unwrap();
        assert_eq!(ok.1, "jpg");
        assert!(ClipImage::try_from((vec![1], "text/plain".to_string())).is_err());
    }
}
