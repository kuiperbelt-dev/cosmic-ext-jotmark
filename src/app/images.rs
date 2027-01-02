//! Pictures in a note: pasting, dropping and choosing them into the vault's attachment folder, and decoding the
//! ones the open note shows.

use cosmic_ext_log::{debug, error, warning};
use std::path::PathBuf;
use std::sync::Arc;

use cosmic::app::Task;
use cosmic::iced::widget::text_editor::{Action, Edit};
use cosmic::widget::image::Handle;
use cosmic_ext_parts::transfer::{self, Given, Load, Wants};

use crate::clip_read::TooSlow;
use notes_core::blocks::is_image_name;

use super::dialogs::Keyboard;
use super::extras::Slow;
use super::page::on_found;
use super::unsaved::Why;
use super::{App, Message, ScrapMsg};
use crate::text::{OnePage, pictures_of};

/// The widest a picture is decoded for the note column; bigger ones are shrunk for drawing only.
const MAX_PX: u32 = 1400;

/// The longest time between the two presses of a double click.
const DOUBLE_CLICK: std::time::Duration = std::time::Duration::from_millis(300);

/// Says that a drag carries a picture of a note, so that Jotmark itself does not take it in again.
const PICTURE_MIME: &str = "application/x-jotmark-picture";

/// What a program gets that a picture of a note is dragged to. The file is read only when it is asked for.
pub(crate) fn picture_out(path: &std::path::Path) -> Load {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let ext = path.extension().unwrap_or_default().to_string_lossy();
    let ext = ext.to_ascii_lowercase();
    let mut out = Load::new(name.as_ref())
        .own(PICTURE_MIME, name.as_bytes())
        .named_file(path)
        .files(&[path.to_path_buf()])
        .text(name.as_ref());
    let ext = if ext == "jpeg" { "jpg" } else { &ext };
    if let Some((mime, _)) = MIMES.iter().find(|(_, e)| *e == ext) {
        out = out.own_file(*mime, path);
    }
    out
}

pub(super) const MIMES: [(&str, &str); 5] = [
    ("image/png", "png"),
    ("image/jpeg", "jpg"),
    ("image/webp", "webp"),
    ("image/gif", "gif"),
    ("image/bmp", "bmp"),
];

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

fn read_plain() -> cosmic::iced::Task<Message> {
    on_found(crate::clip_read::read(), |text| {
        cosmic::iced::Task::done(Message::PastedText(text))
    })
}

/// Whether a note can hold any of it.
pub(super) fn fits(what: &Given) -> bool {
    match what {
        Given::Files(paths) => paths.iter().any(|p| {
            is_image_name(&p.to_string_lossy()) || super::paste_card::offer_for(p).is_some()
        }),
        Given::File { ext, .. } => is_image_name(&format!(".{ext}")),
        what => *what != Given::Nothing,
    }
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
        self.x.images_of = rel.to_string();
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
                        warning!("picture-unreadable", "a picture could not be decoded");
                        continue;
                    }
                }
            }
            if let Some(h) = self.x.img_cache.get(&path) {
                self.x.images.insert(target.clone(), h.clone());
            }
        }
    }

    /// A click on a picture in the rich view edits its line, once no second click has come.
    pub(super) fn picture_clicked(&mut self, line: usize) -> Task<Message> {
        self.x.picture_clicks = self.x.picture_clicks.wrapping_add(1);
        let click = self.x.picture_clicks;
        let rel = self.open_rel().unwrap_or_default().to_string();
        cosmic::task::future(async move {
            tokio::time::sleep(DOUBLE_CLICK).await;
            Message::PictureEdit(click, rel, line)
        })
    }

    pub(super) fn picture_edit(&mut self, click: u32, rel: &str, line: usize) -> Task<Message> {
        if click != self.x.picture_clicks || self.open_rel().unwrap_or_default() != rel {
            return Task::none();
        }
        self.edit_at(line)
    }

    /// Shows the file of a picture in the previewer, else in whatever the desktop opens it with.
    pub(super) fn open_picture(&mut self, target: &str) -> Task<Message> {
        self.x.picture_clicks = self.x.picture_clicks.wrapping_add(1);
        let Some(path) = self.vault.find_attachment(&self.x.images_of, target) else {
            return self.small_failure(crate::fl!("image-missing", name = target));
        };
        cosmic::iced::Task::future(
            async move { (!crate::previewer::show(&path).await).then_some(path) },
        )
        .then(|path| match path {
            Some(path) => cosmic::iced::Task::done(cosmic::Action::App(Message::OpenUrl(
                path.to_string_lossy().into_owned(),
            ))),
            None => cosmic::iced::Task::none(),
        })
    }

    /// Pastes into the open note. With none open, what the clipboard has begins one.
    pub(super) fn paste(&mut self) -> Task<Message> {
        if self.keyboard == Keyboard::Search {
            return Task::none();
        }
        if self.desk.get().is_none() || self.note_hidden() {
            return self.paste_new();
        }
        let Some(id) = self.begin_paste() else {
            return Task::none();
        };
        let read = if self.has_page() {
            super::page::read_clipboard(true, super::page::read_text)
        } else {
            // The rich view takes only pictures, unless a card is being typed after.
            let writes = self.source_mode() || self.writes_on();
            super::page::read_clipboard(writes, read_plain)
        };
        arriving(id, read)
    }

    /// Reads the clipboard for a new note. It is made only once there is something for it.
    fn paste_new(&mut self) -> Task<Message> {
        if self.trash_or_conflicts() {
            return Task::none();
        }
        transfer::paste(App::drops(), |got| {
            cosmic::Action::App(match got {
                Ok(what) => Message::NewFromPaste(what),
                Err(_) => Message::PasteSlow,
            })
        })
    }

    pub(super) fn new_from_paste(&mut self, what: Given) -> Task<Message> {
        if !fits(&what) {
            return self.small_failure(crate::fl!("paste-nothing"));
        }
        self.new_note_with(|app| match what {
            // A paste keeps the looks of text, and a card as it is.
            Given::Own { .. } | Given::Text(_) | Given::Links(_) if app.has_page() => app.paste(),
            what => app.put_dropped(what),
        })
    }

    /// Makes a note and has `put` fill it.
    fn new_note_with(&mut self, put: impl FnOnce(&mut App) -> Task<Message>) -> Task<Message> {
        let made = self.new_note();
        // Without a new note the open one must not get it.
        if !self.desk.never_written() {
            return made;
        }
        Task::batch([made, put(self)])
    }

    /// "Paste as Card": whatever is selected on the clipboard, wherever the caret is.
    pub(super) fn paste_as_card(&mut self) -> Task<Message> {
        let Some(id) = self.begin_paste() else {
            return Task::none();
        };
        let read = super::paste_card::read_offer(true).map(|offer| match offer {
            Err(TooSlow) => Message::PasteSlow,
            Ok(Some(offer)) => Message::Scrap(ScrapMsg::Offered(offer)),
            Ok(None) => Message::Scrap(ScrapMsg::NothingForCard),
        });
        arriving(
            id,
            super::paste_card::file_or(read).map(cosmic::Action::App),
        )
    }

    pub(super) fn pasted(&mut self, (bytes, ext): (Vec<u8>, String)) -> Task<Message> {
        self.add_pictures(vec![(None, bytes, ext)])
    }

    pub(super) fn paste_too_slow(&mut self) -> Task<Message> {
        self.small_failure(crate::fl!("paste-too-slow"))
    }

    /// Text from the clipboard goes into the source; the rich view takes only pictures.
    pub(super) fn pasted_text(&mut self, t: Option<String>) -> Task<Message> {
        match t.map(super::scrap::clean) {
            Some(t) if !t.is_empty() && self.has_page() => self.paste_text(t),
            Some(t) if !t.is_empty() && self.writes_on() => {
                self.go_on(Action::Edit(Edit::Paste(Arc::new(t))))
            }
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

    /// Copies the picture files into the attachment folder and links them, and asks for a card of each file that an
    /// app speaks for.
    pub(super) fn dropped(&mut self, paths: Vec<PathBuf>) -> Task<Message> {
        let mut tasks = self.cards_of_files(&paths);
        let pics: Vec<_> = paths
            .iter()
            .filter(|p| is_image_name(&p.to_string_lossy()))
            .filter_map(|p| {
                let bytes = std::fs::read(p).ok()?;
                let stem = p.file_stem()?.to_string_lossy().into_owned();
                let ext = p.extension()?.to_string_lossy().into_owned();
                Some((Some(stem), bytes, ext))
            })
            .collect();
        if pics.is_empty() && tasks.is_empty() {
            return self.small_failure(crate::fl!("drop-not-usable"));
        }
        tasks.push(self.add_pictures(pics));
        Task::batch(tasks)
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
                    error!("picture-failed", "saving a picture failed");
                    refused = Some(Why::of(&e));
                }
            }
        }
        let said = refused.map_or_else(Task::none, |why| self.say_refused(&why));
        if lines.is_empty() {
            return said;
        }
        debug!("notes", "{} pictures added", lines.len());
        let save = self.change(|t| {
            t.add_pictures(lines);
            true
        });
        self.load_images();
        Task::batch([said, save])
    }

    /// What was dragged in: a card, files, a picture or text.
    pub(super) fn put_dropped(&mut self, what: Given) -> Task<Message> {
        match what {
            // The one format of our own that [`App::drops`] names is a card.
            Given::Own { bytes, .. } => self.put_card(&bytes),
            Given::Files(paths) => self.dropped(paths),
            Given::File { stem, ext, bytes } if is_image_name(&format!(".{ext}")) => {
                self.add_pictures(vec![(stem, bytes, ext.to_string())])
            }
            // A web address is text: nothing is fetched.
            Given::Links(links) => self.put_dropped(Given::Text(links.join("\n"))),
            Given::Text(text) if self.has_page() => self.paste_text(text),
            Given::Text(text) => self.change(|t| {
                t.add_pictures(vec![text]);
                true
            }),
            Given::File { .. } | Given::Nothing => {
                self.small_failure(crate::fl!("drop-not-usable"))
            }
        }
    }

    /// Something was let go over the notes: it begins a new one. Nothing is made for what no note can hold.
    pub(super) fn new_from_drop(&mut self, what: Given) -> Task<Message> {
        if !fits(&what) {
            return self.small_failure(crate::fl!("drop-not-usable"));
        }
        self.new_note_with(|app| app.put_dropped(what))
    }

    /// What the drop areas take.
    pub fn drops() -> Wants {
        // A note or a picture dragged out of Jotmark is not a drop on its own note or cards.
        let wants = Wants::new().own(scrap_core::MIME).files().pictures().text();
        wants.not(super::NOTE_MIME).not(PICTURE_MIME)
    }
}
