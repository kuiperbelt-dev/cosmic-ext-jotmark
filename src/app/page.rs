//! The new editor in the window: what it sends, its clipboard, the dialog for a link, and the switch between the
//! editors.

use std::path::PathBuf;
use std::sync::Arc;

use crate::clip_read::{Found, TooSlow, read_data};
use cosmic::app::Task;
use cosmic::iced::advanced::widget::operation::{Focusable, Outcome};
use cosmic::iced::advanced::widget::{Id, Operation, operate};
use cosmic::iced::clipboard::mime::AllowedMimeTypes;
use cosmic::iced::{Point, Rectangle};
use cosmic_ext_markdown::clipboard::{self, Offer};
use cosmic_ext_markdown::{Action, CaretPlace, Clip, Command, Edit, EditLink, Formatted};
use notes_core::drawn_table;
use scrap_core::MIME;

use super::ScrapMsg;
use super::dialogs::{Keyboard, focus_dialog};
use super::images::MIMES;
use super::paste_card;
use super::scrap::{WithCards, cards_in};
use super::{App, ClipImage, MenuAction, Message, Nav, write_config};
use crate::caret::Caret;
use crate::rich::Link;
use crate::text::{Drawn, OnePage, drawn};

#[derive(Clone, Debug)]
pub enum PageMsg {
    /// An action from the editor.
    Do(Action),
    Caret(Option<CaretPlace>),
    Copied(Clip),
    Paste,
    /// The clipboard has text for the note, or nothing.
    Pasted(Option<Edit>),
    Open(Link),
    /// The picture in the line with this id was dragged to a width, or back to its own.
    SizePicture(u64, Option<u32>),
    EditLink(EditLink),
    LinkText(String),
    LinkAddress(String),
    LinkSave,
    LinkCancel,
    /// Something was dropped at a point of the window.
    Dropped(Dropped, Point),
    /// The same with the point in the editor, when it was over it.
    Landed(Dropped, Option<Point>),
    /// An action in the text of a deleted note, which is only read.
    Deleted(Action),
}

#[derive(Clone, Debug)]
pub enum Dropped {
    Card(Vec<u8>),
    Files(Vec<PathBuf>),
}

impl PageMsg {
    pub fn dropped(mime: &str, data: Vec<u8>, x: f64, y: f64) -> Message {
        let what = if mime == MIME {
            Dropped::Card(data)
        } else {
            Dropped::Files(super::paths_of_uri_list(&data))
        };
        Message::Page(PageMsg::Dropped(what, Point::new(x as f32, y as f32)))
    }
}

/// The dialog for a link.
pub struct LinkForm {
    pub link: EditLink,
    pub label: String,
    pub address: String,
    pub failed: bool,
}

/// Words as every program offers them, to tell copied text with a picture of itself from a picture.
struct Words;

impl TryFrom<(Vec<u8>, String)> for Words {
    type Error = ();

    fn try_from((bytes, _): (Vec<u8>, String)) -> Result<Self, ()> {
        let blank = bytes.iter().all(|b| b.is_ascii_whitespace() || *b == 0);
        (!blank).then_some(Words).ok_or(())
    }
}

impl AllowedMimeTypes for Words {
    fn allowed() -> std::borrow::Cow<'static, [String]> {
        let all = [
            clipboard::OWN,
            "text/plain;charset=utf-8",
            "UTF8_STRING",
            "text/plain",
        ];
        all.map(String::from).to_vec().into()
    }
}

struct CardBytes(Vec<u8>);

impl TryFrom<(Vec<u8>, String)> for CardBytes {
    type Error = ();

    fn try_from((bytes, _): (Vec<u8>, String)) -> Result<Self, ()> {
        Ok(CardBytes(bytes))
    }
}

impl AllowedMimeTypes for CardBytes {
    fn allowed() -> std::borrow::Cow<'static, [String]> {
        vec![MIME.to_string()].into()
    }
}

/// Goes on with what a read found, or says that the owner did not hand it over.
pub(super) fn on_found<T: Send + 'static>(
    read: cosmic::iced::Task<Found<T>>,
    then: impl Fn(Option<T>) -> cosmic::iced::Task<Message> + Send + 'static,
) -> cosmic::iced::Task<Message> {
    read.then(move |found| match found {
        Ok(found) => then(found),
        Err(TooSlow) => cosmic::iced::Task::done(Message::PasteSlow),
    })
}

/// Reads the best of what the clipboard has: a card, Markdown with cards, one value another app makes a card of
/// (when `for_card`), text with its looks, a picture.
pub(super) fn read_clipboard(for_card: bool) -> Task<Message> {
    let read = on_found(read_data::<CardBytes>(), move |card| {
        if let Some(CardBytes(bytes)) = card {
            return cosmic::iced::Task::done(Message::PastedCard(bytes));
        }
        on_found(read_data::<WithCards>(), move |markdown| {
            if let Some(WithCards(markdown)) = markdown {
                return cosmic::iced::Task::done(Message::PastedText(Some(markdown)));
            }
            if !for_card {
                return read_words_or_picture(read_text);
            }
            paste_card::read_offer(false).then(|offer| match offer {
                Err(TooSlow) => cosmic::iced::Task::done(Message::PasteSlow),
                Ok(Some(offer)) if paste_card::one_value(&offer.text) => {
                    cosmic::iced::Task::done(Message::Scrap(ScrapMsg::Offered(offer)))
                }
                Ok(_) => read_words_or_picture(read_text),
            })
        })
    });
    paste_card::file_or(read).map(cosmic::Action::App)
}

/// Takes `text` when the clipboard has words, else its picture.
pub(super) fn read_words_or_picture(
    text: fn() -> cosmic::iced::Task<Message>,
) -> cosmic::iced::Task<Message> {
    on_found(read_data::<Words>(), move |words| {
        if words.is_some() {
            return text();
        }
        on_found(read_data::<ClipImage>(), move |picture| match picture {
            Some(ClipImage(bytes, ext)) => cosmic::iced::Task::done(Message::Pasted((bytes, ext))),
            None => text(),
        })
    })
}

/// What one read for the editor's paste asks for: its own Markdown, HTML, or plain text.
struct Raw<const KIND: usize>(Vec<u8>);

impl<const KIND: usize> TryFrom<(Vec<u8>, String)> for Raw<KIND> {
    type Error = ();

    fn try_from((bytes, _): (Vec<u8>, String)) -> Result<Self, ()> {
        Ok(Raw(bytes))
    }
}

impl<const KIND: usize> AllowedMimeTypes for Raw<KIND> {
    fn allowed() -> std::borrow::Cow<'static, [String]> {
        let types: &[&str] = match KIND {
            0 => &[clipboard::OWN],
            1 => &["text/html"],
            // Markdown that another program made is taken only when it offers nothing else.
            _ => &[
                "text/plain;charset=utf-8",
                "UTF8_STRING",
                "text/plain",
                "TEXT",
                "STRING",
                "text/markdown",
            ],
        };
        types
            .iter()
            .map(|t| t.to_string())
            .collect::<Vec<_>>()
            .into()
    }
}

/// The edit that a paste of the clipboard's text is, as `cosmic_ext_markdown::clipboard::read` makes it. The
/// component reads through the toolkit, on the window's thread, which cannot wait for a slow owner.
fn text_edit(own: Option<Vec<u8>>, html: Option<Vec<u8>>, plain: Option<Vec<u8>>) -> Option<Edit> {
    // Some programs put a NUL behind their text.
    let text = |data: Vec<u8>| String::from_utf8_lossy(&data).replace('\0', "");
    if let Some(own) = own {
        return Some(Edit::Paste(Arc::new(text(own))));
    }
    let plain = plain.map(text).unwrap_or_default();
    match html {
        Some(html) => Some(Edit::PasteFormatted(Arc::new(Formatted { html, plain }))),
        // Without HTML in it `OnePage` looks for drawn tables, where the text goes into no code.
        None if drawn_table::to_markdown(&plain).is_some() => {
            let html = Vec::new();
            Some(Edit::PasteFormatted(Arc::new(Formatted { html, plain })))
        }
        None => (!plain.is_empty()).then(|| Edit::Paste(Arc::new(plain))),
    }
}

fn read_text() -> cosmic::iced::Task<Message> {
    let done = |edit| cosmic::iced::Task::done(Message::Page(PageMsg::Pasted(edit)));
    on_found(read_data::<Raw<0>>(), move |own| {
        if let Some(Raw(own)) = own {
            return done(text_edit(Some(own), None, None));
        }
        on_found(read_data::<Raw<1>>(), move |html| {
            let html = html.map(|h| h.0);
            on_found(read_data::<Raw<2>>(), move |plain| {
                done(text_edit(None, html.clone(), plain.map(|p| p.0)))
            })
        })
    })
}

/// Finds where the editor is in the window.
struct Bounds {
    editor: Id,
    found: Option<Rectangle>,
}

impl Operation<Rectangle> for Bounds {
    fn traverse(&mut self, on: &mut dyn FnMut(&mut dyn Operation<Rectangle>)) {
        on(self);
    }

    fn focusable(&mut self, id: Option<&Id>, bounds: Rectangle, _: &mut dyn Focusable) {
        if id == Some(&self.editor) {
            self.found = Some(bounds);
        }
    }

    fn finish(&self) -> Outcome<Rectangle> {
        self.found.map_or(Outcome::None, Outcome::Some)
    }
}

/// A point of the window as one of the editor. Beside the text it is the nearest end of the line there.
fn in_editor(editor: Rectangle, at: Point) -> Option<Point> {
    let y = at.y - editor.y;
    let x = (at.x - editor.x).clamp(0.0, editor.width);
    (0.0..=editor.height).contains(&y).then_some(Point { x, y })
}

impl App {
    /// Whether the new editor is the one in use.
    pub fn new_editor(&self) -> bool {
        self.config.new_editor
    }

    pub(crate) fn page(&self) -> Option<&OnePage> {
        self.desk
            .get()
            .filter(|_| !matches!(self.nav, Nav::Trash | Nav::Conflicts))?
            .text
            .one()
    }

    fn page_mut(&mut self) -> Option<&mut OnePage> {
        self.desk.get_mut()?.text.one_mut()
    }

    #[cfg(test)]
    pub(super) fn page_mut_for_tests(&mut self) -> &mut OnePage {
        self.page_mut().expect("a note in the new editor")
    }

    /// Whether a note is open in the new editor.
    pub(super) fn has_page(&self) -> bool {
        self.page().is_some()
    }

    /// Whether the new editor has the keyboard.
    pub(super) fn writes_in_page(&self) -> bool {
        self.has_page() && self.x.caret.is_some()
    }

    pub(super) fn on_page(&mut self, m: PageMsg) -> Task<Message> {
        match m {
            PageMsg::Do(Action::Scroll(by)) => {
                if let Some(t) = self.page_mut() {
                    t.perform(Action::Scroll(by));
                }
            }
            PageMsg::Do(action) => {
                self.keyboard = Keyboard::Note;
                let typed = matches!(
                    action,
                    Action::Edit(Edit::Insert(_) | Edit::Backspace | Edit::Delete)
                );
                let save = self.change(|t| t.one_mut().is_some_and(|t| t.perform(action)));
                self.refresh_popup(typed);
                self.follow_pictures();
                return save;
            }
            PageMsg::Caret(at) => {
                // The keyboard comes to the text. A note that takes the place of another while the text has it, as
                // through a link, was only opened.
                if at.is_some()
                    && self.x.caret.is_none()
                    && let Some(t) = self.page_mut()
                {
                    t.place();
                }
                self.on_caret(at.map(|at| Caret {
                    x: at.x,
                    top: at.top,
                    bottom: at.bottom,
                    area: at.area,
                }));
            }
            PageMsg::Copied(clip) => {
                return self.to_copy(clip).write();
            }
            PageMsg::Paste => return self.paste(),
            PageMsg::Pasted(edit) => {
                let Some(edit) = edit else {
                    return Task::none();
                };
                return self.edit_page(|t| t.perform(Action::Edit(edit)));
            }
            PageMsg::Open(link) => return self.on_link(link),
            PageMsg::SizePicture(id, width) => {
                return self.edit_page(|t| t.size_picture(id, width));
            }
            PageMsg::EditLink(link) => {
                self.popup = None;
                self.x.link = Some(LinkForm {
                    label: link.label.clone(),
                    address: link.address.clone(),
                    link,
                    failed: false,
                });
                return focus_dialog();
            }
            PageMsg::LinkText(label) => {
                if let Some(f) = &mut self.x.link {
                    f.label = label;
                }
            }
            PageMsg::LinkAddress(address) => {
                if let Some(f) = &mut self.x.link {
                    f.address = address;
                }
            }
            PageMsg::LinkCancel => {
                self.x.link = None;
            }
            PageMsg::LinkSave => {
                let Some(mut form) = self.x.link.take() else {
                    return Task::none();
                };
                let mut done = false;
                let save = self.edit_page(|t| {
                    let before = t.content.document().edits();
                    done = t.set_link(&form.link, &form.label, &form.address);
                    t.content.document().edits() != before
                });
                if !done {
                    form.failed = true;
                    self.x.link = Some(form);
                    return save;
                }
                return Task::batch([save, self.focus_editor()]);
            }
            PageMsg::Dropped(what, at) => {
                // The answer comes only when the editor is there.
                return operate(Bounds {
                    editor: self.editor_id.clone(),
                    found: None,
                })
                .map(move |editor| {
                    let at = in_editor(editor, at);
                    cosmic::Action::App(Message::Page(PageMsg::Landed(what.clone(), at)))
                });
            }
            PageMsg::Landed(what, at) => {
                if let Some(Point { x, y }) = at
                    && let Some(t) = self.page_mut()
                {
                    t.go_to_point(x, y);
                    self.keyboard = Keyboard::Note;
                }
                let put = match what {
                    Dropped::Card(bytes) => self.put_card(&bytes),
                    Dropped::Files(paths) => self.dropped(paths),
                };
                return Task::batch([put, self.give_back()]);
            }
            PageMsg::Deleted(action) => {
                if let Some(t) = &mut self.x.trash_text {
                    t.perform(action);
                }
            }
        }
        Task::none()
    }

    /// Changes the text in the new editor, and has the window follow: the names for a link, and the pictures.
    fn edit_page(&mut self, f: impl FnOnce(&mut OnePage) -> bool) -> Task<Message> {
        let save = self.change(|t| t.one_mut().is_some_and(f));
        self.refresh_popup(false);
        self.follow_pictures();
        save
    }

    /// Text from the clipboard or a card, as Markdown.
    pub(super) fn paste_text(&mut self, text: String) -> Task<Message> {
        self.edit_page(|t| t.perform(Action::Edit(Edit::Paste(Arc::new(text)))))
    }

    /// An entry of the Edit or Format menu, or a button for it.
    pub(super) fn on_page_menu(&mut self, action: MenuAction) -> Task<Message> {
        if !self.has_page() {
            return Task::none();
        }
        match action {
            MenuAction::Format(Command::Link) => {
                let link = self.page_mut().and_then(OnePage::link_to_edit);
                match link {
                    Some(link) => self.on_page(PageMsg::EditLink(link)),
                    None => Task::none(),
                }
            }
            MenuAction::Format(c) => {
                let save = self.edit_page(|t| t.format(c));
                Task::batch([save, self.focus_editor()])
            }
            MenuAction::SelectAll if self.works_in_note() => {
                self.edit_page(|t| t.perform(Action::SelectAll))
            }
            MenuAction::Cut | MenuAction::Copy | MenuAction::CopyMarkdown => {
                let Some(clip) = self.page().and_then(OnePage::clip) else {
                    return Task::none();
                };
                let offer = if action == MenuAction::CopyMarkdown {
                    Offer::from(clip.as_source())
                } else {
                    self.to_copy(clip)
                };
                let cut = if action == MenuAction::Cut {
                    self.edit_page(|t| t.perform(Action::Edit(Edit::Delete)))
                } else {
                    Task::none()
                };
                Task::batch([offer.write(), cut])
            }
            _ => Task::none(),
        }
    }

    /// What is copied, in every format: with the cards written out for other apps, the card itself when it is all
    /// that is selected, and the picture when that is.
    pub(super) fn to_copy(&self, clip: Clip) -> Offer {
        let whole = self.page().is_some_and(OnePage::selects_whole_lines);
        let markdown = clip.markdown.clone();
        let mut plain: Vec<String> = clip.plain.split('\n').map(String::from).collect();
        let cards = cards_in(&markdown, &self.x.cards);
        let written: Vec<&str> = markdown.split('\n').collect();
        let mut from = 0;
        for (line, _, card) in &cards {
            // The plain text has a line for each card, in the same order. Another line can end in the same words.
            let words = written.get(*line).and_then(|l| crate::text::plain_line(l));
            let Some(place) = words.and_then(|w| plain[from..].iter().position(|l| *l == w)) else {
                continue;
            };
            plain[from + place] = card.to_text(self.h24);
            from += place + 1;
        }
        let mut offer = Offer::from(Clip {
            plain: plain.join("\n"),
            ..clip
        });
        let line = markdown.trim_end_matches('\n');
        if !whole || line.contains('\n') || line.is_empty() {
            return offer;
        }
        if let [(_, _, card)] = cards.as_slice()
            && let Ok(json) = card.write()
        {
            offer = offer.with(MIME, json.into_bytes());
        }
        if let Some(Drawn::Picture { target, .. }) = drawn(line)
            && let Some(path) = self
                .open_rel()
                .and_then(|rel| self.vault.find_attachment(rel, &target))
            && let Some(ext) = path.extension().and_then(|e| e.to_str())
            && let Some((mime, _)) = MIMES.iter().find(|(_, e)| e.eq_ignore_ascii_case(ext))
            && let Ok(bytes) = std::fs::read(&path)
        {
            offer = offer.with(*mime, bytes);
        }
        offer
    }

    /// The switch in the settings.
    pub(super) fn switch_editor(&mut self, on: bool) -> Task<Message> {
        if self.config.new_editor != on {
            self.use_editor(on);
            write_config(&self.config, self.config_handle.as_ref());
        }
        Task::none()
    }

    /// Shows the notes in the other editor. What was typed goes along, saved or not.
    pub(super) fn use_editor(&mut self, new: bool) {
        self.config.new_editor = new;
        self.keybinds = crate::keymap::keybinds(new);
        self.desk.change_editor(new, self.markdown);
        self.vault.set_first_line_titles(new);
        self.refresh_list();
        self.popup = None;
        self.x.caret = None;
        self.x.link = None;
        if self.nav == Nav::Trash {
            self.load_trash_images();
        } else {
            self.load_images();
        }
    }
}
