//! The Quick Note window: a small floating window whose text becomes a note in "Quick Notes" when it closes.
//! It runs as its own process and writes only that one new file, so it can be open next to the main window.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use chrono::Local;
use cosmic::app::{Core, Task};
use cosmic::iced::widget::text_editor::{Action, Binding, Content, Edit, KeyPress, Status};
use cosmic::iced::{Length, Size, Subscription};
use cosmic::widget::{self, column, container, text};
use cosmic::{Application, ApplicationExt, Element, theme};
use notes_core::markdown;
use notes_core::quick::Draft;

use crate::app::clean;
use crate::app::unsaved::{RETRY_EVERY, Why};
use crate::app::{DIALOG_FOCUS, MenuAction, log, starts_on};
use crate::clip_read::Found;
use crate::editing;
use crate::fl;
use crate::highlight::{self, MarkdownHighlighter};
use crate::keymap::{self, Does, EditorKey};
use crate::pending::{Pastes, kept};
use crate::settings::Config;

/// A window of one size is one COSMIC floats, also on a tiled workspace.
const SIZE: (f32, f32) = (460.0, 340.0);

/// How long closing waits for a paste that is on its way.
const PASTE_WAIT: Duration = Duration::from_secs(2);
/// How long after the last change the draft is written.
const DRAFT_AFTER: Duration = Duration::from_millis(500);

#[derive(Clone, Debug)]
pub enum Message {
    Edit(Action),
    Paste,
    Pasted(Found<String>),
    Enter,
    ToggleChecklist,
    Indent {
        out: bool,
    },
    ToggleCheck,
    /// Keep the text as a draft, unless there was a newer change.
    Draft(u64),
    /// The window is up: give the text the keyboard.
    Focus,
    /// Save and close.
    Finish,
    /// The window is going away whatever happens next.
    Closed,
    /// The person wants the window gone.
    CloseAsked,
    /// The clipboard has not answered a paste that closing waits for.
    PasteOverdue,
    /// Try a refused save again.
    Retry,
    CopyText,
    CloseCancel,
    /// The question is drawn: give Cancel the keyboard.
    FocusCancel,
}

pub struct QuickNote {
    core: Core,
    vault: PathBuf,
    content: Content,
    editor_id: widget::Id,
    /// Why the last save did not work; cleared by typing.
    failed: Option<Why>,
    /// "Some text could not be saved" is up.
    ask: bool,
    /// The text so far, for when the process ends without closing the window.
    draft: Option<Draft>,
    changes: u64,
    /// What the clipboard was asked for and has not handed over yet.
    pastes: Pastes,
    /// Close when it has.
    finish: bool,
    /// The last paste was given up; cleared by typing.
    slow: bool,
}

/// Opens the window and returns when it closes.
pub fn run(vault: PathBuf) -> cosmic::iced::Result {
    let settings = cosmic::app::Settings::default()
        .exit_on_close(false)
        .size(Size::new(SIZE.0, SIZE.1))
        .resizable(None)
        .size_limits(
            cosmic::iced::Limits::NONE
                .min_width(SIZE.0)
                .max_width(SIZE.0)
                .min_height(SIZE.1)
                .max_height(SIZE.1),
        );
    cosmic::app::run::<QuickNote>(settings, vault)
}

impl QuickNote {
    /// Writes the note. An empty one writes nothing and counts as done.
    fn save(&mut self) -> bool {
        // Read now: the folder may have been renamed while the window was open.
        let config = Config::load();
        let folder = config.quick_folder(&self.vault);
        match notes_core::quick::save(&self.vault, folder, &self.content.text(), Local::now()) {
            Ok(saved) => {
                if saved.is_some() {
                    log("a quick note was saved");
                }
                self.content = Content::new();
                if let Some(d) = self.draft.take() {
                    d.discard();
                }
                true
            }
            Err(e) => {
                log("a quick note could not be saved");
                self.failed = Some(Why::of(&e));
                false
            }
        }
    }

    /// Writes the draft. Returns whether the text is safe.
    fn keep_draft(&mut self) -> bool {
        let text = self.content.text();
        if self.draft.is_none() {
            if text.trim().is_empty() {
                return true;
            }
            self.draft = drafts_dir().and_then(|d| Draft::new(&d, &self.vault).ok());
        }
        let kept = self.draft.as_mut().is_some_and(|d| d.write(&text).is_ok());
        if !kept {
            log("the draft of a quick note could not be written");
        }
        kept
    }

    /// The window cannot stay: text the notes folder refuses stays behind as a draft.
    fn rescue(&mut self) {
        if !self.save() {
            self.keep_draft();
        }
    }

    fn changed(&mut self) -> Task<Message> {
        self.changes += 1;
        let n = self.changes;
        Task::future(async move {
            tokio::time::sleep(DRAFT_AFTER).await;
            cosmic::Action::App(Message::Draft(n))
        })
    }
}

/// When the desktop goes away the window ends without being closed.
impl Drop for QuickNote {
    fn drop(&mut self) {
        self.rescue();
    }
}

pub(crate) fn drafts_dir() -> Option<PathBuf> {
    Some(crate::state_dir()?.join("drafts"))
}

/// Saves the quick notes an earlier window could not. Returns whether there were any.
pub fn recover(vault: &std::path::Path) -> bool {
    let config = Config::load();
    let folder = config.quick_folder(vault);
    let n = drafts_dir().map_or(0, |d| {
        notes_core::quick::recover(&d, vault, folder, Local::now())
    });
    if n > 0 {
        log(&format!("{n} quick notes left behind were saved"));
    }
    n > 0
}

fn key_binding(kp: KeyPress) -> Option<Binding<Message>> {
    let find = |wanted: fn(Does) -> bool| keymap::find(&kp.key, kp.modifiers, wanted);
    if find(|d| d == Does::QuickClose).is_some() {
        return Some(Binding::Custom(Message::Finish));
    }
    // The editor is asked about every key, also while something else has the keyboard.
    if !matches!(kp.status, Status::Focused { .. }) {
        return None;
    }
    if let Some(Does::Editor(k)) = find(|d| matches!(d, Does::Editor(_))) {
        return Some(Binding::Custom(match k {
            EditorKey::ToggleCheck => Message::ToggleCheck,
            EditorKey::Continue => Message::Enter,
            EditorKey::Indent => Message::Indent { out: false },
            EditorKey::Outdent => Message::Indent { out: true },
        }));
    }
    match find(|d| d == Does::Menu(MenuAction::Checklist)) {
        Some(_) => Some(Binding::Custom(Message::ToggleChecklist)),
        None => match keymap::editing(kp)? {
            Binding::Paste => Some(Binding::Custom(Message::Paste)),
            other => Some(other),
        },
    }
}

impl Application for QuickNote {
    type Executor = cosmic::executor::Default;
    type Flags = PathBuf;
    type Message = Message;
    const APP_ID: &'static str = crate::APP_ID;

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(mut core: Core, vault: PathBuf) -> (Self, Task<Message>) {
        crate::fl::init();
        core.set_header_title(fl!("quick-note"));
        core.window.show_maximize = false;
        core.window.show_minimize = false;
        let mut config = Config::load();
        if config.make_first_folder(&vault)
            && let Some(h) = crate::settings::handle()
        {
            use cosmic::cosmic_config::CosmicConfigEntry;
            let _ = config.write_entry(&h);
        }
        recover(&vault);
        let editor_id = widget::Id::new("notes-quick-editor");
        let focus = widget::text_input::focus(editor_id.clone());
        let mut app = QuickNote {
            core,
            vault,
            content: Content::new(),
            editor_id,
            failed: None,
            ask: false,
            draft: None,
            changes: 0,
            pastes: Pastes::default(),
            finish: false,
            slow: false,
        };
        let task = match app.core.main_window_id() {
            Some(id) => Task::batch([focus, app.set_window_title(fl!("quick-note"), id)]),
            None => focus,
        };
        (app, task)
    }

    fn on_escape(&mut self) -> Task<Message> {
        if self.ask {
            return self.update(Message::CloseCancel);
        }
        Task::none()
    }

    fn on_app_exit(&mut self) -> Option<Message> {
        Some(Message::CloseAsked)
    }

    fn on_close_requested(&self, id: cosmic::iced::window::Id) -> Option<Message> {
        crate::app::closing_ends_app(id, self.core.main_window_id()).then_some(Message::Closed)
    }

    fn subscription(&self) -> Subscription<Message> {
        // Focus asked for before the window exists goes nowhere.
        let shown = cosmic::iced::event::listen_with(|e, _, _| {
            use cosmic::iced::window::Event;
            matches!(
                e,
                cosmic::iced::Event::Window(Event::Opened { .. } | Event::Focused)
            )
            .then_some(Message::Focus)
        });
        let killed = crate::app::terminated().map(|()| Message::Closed);
        let close = cosmic::iced::event::listen_with(|e, _, _| {
            matches!(
                e,
                cosmic::iced::Event::Window(cosmic::iced::window::Event::CloseRequested)
            )
            .then_some(Message::CloseAsked)
        });
        let retry = if self.failed.is_some() {
            cosmic::iced::time::every(RETRY_EVERY).map(|_| Message::Retry)
        } else {
            Subscription::none()
        };
        Subscription::batch([shown, killed, close, retry])
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        self.on_message(message)
    }

    fn dialog(&self) -> Option<Element<'_, Message>> {
        self.ask.then(|| {
            widget::dialog()
                .title(fl!("unsaved-title"))
                .primary_action(
                    widget::button::suggested(fl!("copy-text")).on_press(Message::CopyText),
                )
                .secondary_action(starts_on(
                    widget::button::standard(fl!("cancel")).on_press(Message::CloseCancel),
                ))
                .tertiary_action(
                    widget::button::destructive(fl!("quit-anyway")).on_press(Message::Closed),
                )
                .into()
        })
    }

    fn view(&self) -> Element<'_, Message> {
        let sp = theme::spacing();
        let editor = cosmic::iced::widget::text_editor(&self.content)
            .id(self.editor_id.clone())
            .placeholder(fl!("quick-note-placeholder"))
            .on_action(Message::Edit)
            .key_binding(key_binding)
            .highlight_with::<MarkdownHighlighter>((), highlight::format)
            .style(crate::view::editor_style)
            .height(Length::Fill);
        let note = if let Some(why) = &self.failed {
            let line = why.line();
            text::caption(fl!(
                "quick-note-failed",
                why = line,
                app = crate::DISPLAY_NAME
            ))
        } else if self.slow {
            text::caption(fl!("paste-too-slow"))
        } else {
            text::caption(fl!("quick-note-hint")).class(theme::Text::Custom(crate::view::muted))
        };
        container(
            column::with_capacity(2)
                .spacing(sp.space_xxs)
                .push(editor)
                .push(note),
        )
        .padding([0, sp.space_xs, sp.space_xs, sp.space_xs])
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }
}

impl QuickNote {
    fn on_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Edit(a) => {
                let edit = a.is_edit();
                self.content.perform(a);
                if edit {
                    self.failed = None;
                    self.slow = false;
                    return self.changed();
                }
            }
            Message::Paste => {
                let selected = editing::span(&self.content);
                self.pastes.add(0, self.content.text(), Some(selected));
                return crate::clip_read::read().map(|t| cosmic::Action::App(Message::Pasted(t)));
            }
            Message::Pasted(text) => {
                self.slow = text.is_err();
                let text = text.ok().flatten().map(clean).filter(|t| !t.is_empty());
                let edit = self.put_in(text);
                if std::mem::take(&mut self.finish) {
                    return self.update(Message::Finish);
                }
                return edit;
            }
            Message::Enter => {
                editing::enter_in(&mut self.content);
                return self.changed();
            }
            Message::Indent { out } => {
                if editing::indent(&mut self.content, out) {
                    return self.changed();
                }
            }
            Message::ToggleChecklist => {
                self.on_line(markdown::toggle_checklist);
                return self.changed();
            }
            Message::ToggleCheck => {
                self.on_line(|l| markdown::toggle_check(l).unwrap_or_else(|| l.to_string()));
                return self.changed();
            }
            Message::Draft(n) => {
                if n == self.changes {
                    self.keep_draft();
                }
            }
            Message::Focus if !self.ask => {
                return widget::text_input::focus(self.editor_id.clone());
            }
            Message::Focus => {}
            // Finishing was asked for, so the window closes once the folder takes the text.
            Message::Retry => {
                if self.failed.is_some() && self.save() {
                    crate::leave::leave();
                }
            }
            Message::Finish | Message::CloseAsked if !self.pastes.is_empty() => {
                self.finish = true;
                return Task::future(async {
                    tokio::time::sleep(PASTE_WAIT).await;
                    cosmic::Action::App(Message::PasteOverdue)
                });
            }
            Message::CloseAsked => {
                if self.save() || self.keep_draft() {
                    crate::leave::leave();
                } else {
                    self.ask = true;
                    return Task::future(async {
                        tokio::time::sleep(Duration::from_millis(60)).await;
                        cosmic::Action::App(Message::FocusCancel)
                    });
                }
            }
            // The clipboard's owner may never answer: the window closes with the text it has.
            Message::PasteOverdue if !self.pastes.is_empty() => {
                self.pastes = Pastes::default();
                self.finish = false;
                return self.update(Message::Finish);
            }
            Message::PasteOverdue => {}
            Message::FocusCancel => return widget::button::focus(DIALOG_FOCUS.clone()),
            Message::CopyText => return cosmic::iced::clipboard::write(self.content.text()),
            Message::CloseCancel => {
                self.ask = false;
                return widget::text_input::focus(self.editor_id.clone());
            }
            // Escape, while the question is up, answers it.
            Message::Finish if self.ask => return self.update(Message::CloseCancel),
            Message::Finish => {
                if self.save() {
                    crate::leave::leave();
                }
            }
            Message::Closed => {
                self.rescue();
                crate::leave::leave();
            }
        }
        Task::none()
    }

    /// Puts what was copied where it was asked for. Keys typed right after Ctrl+V follow it, and a selection made
    /// since stays.
    fn put_in(&mut self, text: Option<String>) -> Task<Message> {
        let user = editing::span(&self.content);
        let before = self.content.text();
        let (Some(paste), Some(text)) = (self.pastes.take(0), text) else {
            return Task::none();
        };
        let (place, keep) = paste.place(&before, user);
        editing::select(&mut self.content, place);
        self.content
            .perform(Action::Edit(Edit::Paste(Arc::new(text))));
        let after = self.content.text();
        if keep {
            let kept = kept(user, place, before.len(), after.len());
            editing::select(&mut self.content, kept);
        }
        let caret = editing::span(&self.content);
        self.pastes.go_on(&after, caret);
        self.failed = None;
        self.changed()
    }

    fn on_line(&mut self, f: impl Fn(&str) -> String) {
        let line = self.content.cursor().position.line;
        let old = self
            .content
            .line(line)
            .map(|l| l.text.to_string())
            .unwrap_or_default();
        let new = f(&old);
        if new != old {
            editing::replace_line(&mut self.content, line, &new);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(vault: &std::path::Path) -> QuickNote {
        crate::app::tests::isolate();
        QuickNote::init(Core::default(), vault.to_path_buf()).0
    }

    fn typed(a: &mut QuickNote, s: &str) {
        for c in s.chars() {
            let _ = a.update(Message::Edit(Action::Edit(Edit::Insert(c))));
        }
    }

    fn files(dir: &std::path::Path) -> usize {
        std::fs::read_dir(dir.join("Quick Notes")).map_or(0, |d| d.count())
    }

    #[test]
    fn closing_saves_the_text_once() {
        let d = tempfile::tempdir().expect("tempdir");
        let mut a = app(d.path());
        typed(&mut a, "Ring Sam");
        let _ = a.update(Message::Finish);
        // The window closing after that must not write it again.
        let _ = a.update(Message::Closed);
        assert_eq!(files(d.path()), 1);
        assert_eq!(
            std::fs::read_to_string(d.path().join("Quick Notes/Ring Sam.md")).expect("note"),
            "Ring Sam\n"
        );
    }

    #[test]
    fn closing_right_after_a_paste_waits_for_the_text() {
        let d = tempfile::tempdir().expect("tempdir");
        let mut a = app(d.path());
        typed(&mut a, "Ring ");
        let _ = a.update(Message::Paste);
        let _ = a.update(Message::Finish);
        assert_eq!(files(d.path()), 0);
        let _ = a.update(Message::Pasted(Ok(Some("Sam".into()))));
        assert_eq!(
            std::fs::read_to_string(d.path().join("Quick Notes/Ring Sam.md")).expect("note"),
            "Ring Sam\n"
        );
    }

    #[test]
    fn text_the_folder_refuses_stays_in_the_window_and_is_saved_once_the_folder_is_back() {
        let d = tempfile::tempdir().expect("tempdir");
        // A file where the folder should be: nothing can be written below it.
        std::fs::write(d.path().join("vault"), "").expect("write");
        let mut a = app(&d.path().join("vault"));
        typed(&mut a, "Do not lose me");
        let _ = a.update(Message::Finish);
        assert!(a.failed.is_some());
        assert_eq!(a.content.text().trim_end(), "Do not lose me");
        let _ = a.update(Message::Closed);
        drop(a);
        std::fs::remove_file(d.path().join("vault")).expect("remove");
        std::fs::create_dir(d.path().join("vault")).expect("the folder is back");
        let _next = app(&d.path().join("vault"));
        assert!(
            d.path()
                .join("vault/Quick Notes/Do not lose me.md")
                .is_file()
        );
    }

    #[test]
    fn a_window_that_ends_without_closing_saves_its_text() {
        let d = tempfile::tempdir().expect("tempdir");
        let mut a = app(d.path());
        typed(&mut a, "Logging out");
        drop(a);
        assert!(d.path().join("Quick Notes/Logging out.md").is_file());
    }

    #[test]
    fn a_window_that_crashes_leaves_a_draft_the_main_window_saves() {
        let d = tempfile::tempdir().expect("tempdir");
        let mut a = app(d.path());
        typed(&mut a, "Before the crash");
        let _ = a.update(Message::Draft(a.changes));
        // Only the lock goes, as when the process is killed.
        a.content = Content::new();
        a.draft = None;
        let flags = crate::app::Cli {
            flags: crate::app::Flags {
                vault: d.path().to_path_buf(),
            },
        };
        let (main, _) = crate::app::App::init(Core::default(), flags);
        assert!(
            main.vault()
                .note("Quick Notes/Before the crash.md")
                .is_some()
        );
    }
}
