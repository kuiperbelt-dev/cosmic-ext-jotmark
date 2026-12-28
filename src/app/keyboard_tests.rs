//! Who has the keyboard after a button, a menu entry, a dialog or the drawer: whoever had it before.

use std::time::Duration;

use cosmic::iced::advanced::widget::operation::{Focusable, Outcome};
use cosmic::iced::advanced::widget::{Id, Operation};
use cosmic::iced::keyboard::key::{NativeCode, Physical};
use cosmic::iced::runtime::{Action as Asked, task};
use cosmic::iced::{Rectangle, Size};
use cosmic_ext_markdown::{Action, CaretPlace, Command, Edit};
use futures::StreamExt;
use futures::stream::{BoxStream, SelectAll};

use super::page_tests::{body, open};
use super::tests::{KITCHEN, app, read};
use super::*;
use cosmic::iced::core::keyboard::key::Named;

const PLAN: &str = "Garden/Plan.md";

struct Field(bool);

impl Focusable for Field {
    fn is_focused(&self) -> bool {
        self.0
    }
    fn focus(&mut self) {
        self.0 = true;
    }
    fn unfocus(&mut self) {
        self.0 = false;
    }
}

/// The window as far as the keyboard goes: it carries out what the app asks for and tells the app where the caret is.
struct Desk {
    app: App,
    dir: tempfile::TempDir,
    fields: Vec<(Id, Field)>,
    /// What comes later: saves, and the ends of toasts.
    later: SelectAll<BoxStream<'static, Asked<cosmic::Action<Message>>>>,
    /// Its clock stands still, and jumps to what is waited for.
    wait: tokio::runtime::Runtime,
}

impl Desk {
    fn new(new_editor: bool) -> Desk {
        let (dir, mut app) = app();
        app.use_editor(new_editor);
        let ids = [
            &app.editor_id,
            &app.search_id,
            &app.x.rename_id,
            &app.x.tag_id,
            &app.x.folder_id,
            &app.x.move_id,
            &app.x.link_text_id,
            &app.x.link_address_id,
            &DIALOG_FOCUS,
        ];
        let fields = ids.map(|id| (id.clone(), Field(false))).into();
        let wait = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build();
        Desk {
            app,
            dir,
            fields,
            later: SelectAll::new(),
            wait: wait.unwrap(),
        }
    }

    fn has(&self) -> Option<&Id> {
        self.fields.iter().find(|(_, f)| f.0).map(|(id, _)| id)
    }

    fn in_note(&self) -> bool {
        self.has() == Some(&self.app.editor_id)
    }

    /// The message, and all that comes of it at once.
    fn send(&mut self, m: Message) {
        let task = self.app.update(m);
        self.tell_caret();
        let Some(mut asked) = task::into_stream(task) else {
            return;
        };
        loop {
            let next =
                async { tokio::time::timeout(Duration::from_millis(90), asked.next()).await };
            match self.wait.block_on(next) {
                Ok(Some(what)) => self.carry_out(what),
                Ok(None) => return,
                Err(_) => return self.later.push(asked),
            }
        }
    }

    fn carry_out(&mut self, what: Asked<cosmic::Action<Message>>) {
        match what {
            Asked::Widget(mut op) => loop {
                for (id, f) in &mut self.fields {
                    op.focusable(Some(id), Rectangle::with_size(Size::ZERO), f);
                }
                match op.finish() {
                    Outcome::Chain(next) => op = next,
                    _ => break,
                }
            },
            Asked::Output(cosmic::Action::App(m)) => self.send(m),
            _ => {}
        }
        self.tell_caret();
    }

    fn tell_caret(&mut self) {
        let at = self.in_note().then_some(CaretPlace {
            x: 0.0,
            top: 0.0,
            bottom: 20.0,
            area: Size::new(500.0, 400.0),
        });
        if at.is_some() != self.app.x.caret.is_some() {
            let _ = self.app.update(if self.app.new_editor() {
                Message::Page(PageMsg::Caret(at))
            } else {
                Message::CaretMoved(at.map(|at| crate::caret::Caret {
                    x: at.x,
                    top: at.top,
                    bottom: at.bottom,
                    area: at.area,
                }))
            });
        }
    }

    fn give(&mut self, id: Option<Id>) {
        for (i, f) in &mut self.fields {
            f.0 = Some(&*i) == id.as_ref();
        }
        self.tell_caret();
    }

    /// A press on something outside the text takes the keyboard from it, before the message comes.
    fn click(&mut self, m: Message) {
        self.give(None);
        self.send(m);
    }

    /// A key: the text takes it while it has the keyboard, else the window sees it.
    fn key(&mut self, key: Named) {
        let captured = self.has().is_some();
        if self.in_note() && self.app.new_editor() && key == Named::Delete {
            self.send(Message::Page(PageMsg::Do(Action::Edit(Edit::Delete))));
        }
        self.send(Message::Key {
            key: Key::Named(key),
            physical: Physical::Unidentified(NativeCode::Unidentified),
            modifiers: Modifiers::empty(),
            captured,
        });
    }

    fn menu(&mut self, a: MenuAction) {
        self.click(Message::Menu(a));
    }
}

type Case = (&'static str, fn(&mut Desk));

/// What a person does in passing: a button, an entry of a menu, or something that opens and is closed again.
fn in_passing() -> Vec<Case> {
    vec![
        ("the pin", |d| d.click(Message::Pin)),
        ("Pin in the menu", |d| d.menu(MenuAction::Pin)),
        ("Settings, closed", |d| {
            d.menu(MenuAction::Settings);
            assert_eq!(d.has(), None);
            d.click(Message::CloseSettings);
        }),
        ("About, Escape", |d| {
            d.menu(MenuAction::About);
            d.key(Named::Escape);
        }),
        ("the sidebar", |d| {
            d.click(Message::ToggleSidebar);
            d.menu(MenuAction::ToggleSidebar);
        }),
        ("Rename, canceled", |d| {
            d.menu(MenuAction::Rename);
            assert_eq!(d.has(), Some(&d.app.x.rename_id));
            d.click(Message::RenameCancel);
        }),
        ("Rename, Escape", |d| {
            d.menu(MenuAction::Rename);
            d.key(Named::Escape);
        }),
        ("Rename", |d| {
            d.menu(MenuAction::Rename);
            d.send(Message::RenameSubmit);
        }),
        ("Move to, canceled", |d| {
            d.menu(MenuAction::MoveNote);
            assert_eq!(d.has(), Some(&d.app.x.move_id));
            d.click(Message::Folder(FolderMsg::Cancel));
        }),
        ("a new folder, Escape", |d| {
            d.menu(MenuAction::NewFolder);
            d.key(Named::Escape);
        }),
        ("the tags", |d| {
            d.click(Message::ToggleTags);
            assert_eq!(d.has(), Some(&d.app.x.tag_id));
            d.click(Message::ToggleTags);
        }),
        ("the import", |d| {
            d.menu(MenuAction::ImportKeep);
            assert_eq!(d.has(), Some(&*DIALOG_FOCUS));
            d.click(Message::Import(ImportMsg::Close));
        }),
        ("undo", |d| d.menu(MenuAction::Undo)),
    ]
}

/// Those that only the new editor has.
fn of_the_new_editor() -> Vec<Case> {
    vec![
        ("Markdown", |d| {
            d.click(Message::ToggleMarkdown);
            d.menu(MenuAction::ToggleMarkdown);
        }),
        ("Copy", |d| d.menu(MenuAction::Copy)),
        ("a link, canceled", |d| {
            d.menu(MenuAction::Format(Command::Link));
            assert_eq!(d.has(), Some(&d.app.x.link_text_id));
            d.click(Message::Page(PageMsg::LinkCancel));
        }),
    ]
}

#[test]
fn someone_in_the_list_goes_on_there_and_changes_no_text() {
    for new_editor in [true, false] {
        let mut all = in_passing();
        if new_editor {
            all.extend(of_the_new_editor());
        }
        for (what, passing) in all {
            let mut d = Desk::new(new_editor);
            if !new_editor {
                // The view that takes keys.
                let _ = d.app.update(Message::ToggleMarkdown);
            }
            d.click(Message::Select(PLAN.into()));
            let before = body(&d.app);
            passing(&mut d);
            assert_eq!(d.has(), None, "{new_editor}: {what}");
            assert_eq!(d.app.open_rel(), Some(PLAN), "{what}");
            // The note may be the first of the list or the last.
            d.key(Named::ArrowDown);
            if d.app.open_rel() == Some(PLAN) {
                d.key(Named::ArrowUp);
            }
            assert_ne!(
                d.app.open_rel(),
                Some(PLAN),
                "{what}: the list has the arrows"
            );
            open(&mut d.app, PLAN);
            assert_eq!(body(&d.app), before, "{what}");
        }
    }
}

#[test]
fn pin_down_and_delete_in_the_list_delete_the_next_note_and_no_line() {
    let mut d = Desk::new(true);
    d.click(Message::Select("Home/Paint colors.md".into()));
    d.click(Message::Pin);
    // It is pinned now: Kitchen or Paint colors first, then Plan.
    for _ in 0..3 {
        if d.app.open_rel() != Some(PLAN) {
            d.key(Named::ArrowDown);
        }
    }
    assert_eq!(d.app.open_rel(), Some(PLAN));
    d.key(Named::Delete);
    assert!(!d.dir.path().join(PLAN).exists());
    assert_eq!(read(&d.dir, "Home/Kitchen.md"), KITCHEN);
    assert_eq!(
        read(&d.dir, "Home/Paint colors.md"),
        "---\npinned: true\n---\n# Paint colors\n"
    );
}

#[test]
fn select_all_is_for_the_text_only_when_the_person_is_in_it() {
    let selected = |d: &Desk| {
        d.app
            .page()
            .unwrap()
            .content
            .document()
            .selection()
            .is_some()
    };
    let mut d = Desk::new(true);
    d.click(Message::Select(PLAN.into()));
    d.menu(MenuAction::SelectAll);
    assert!(!selected(&d), "from the list");
    d.give(Some(d.app.search_id.clone()));
    d.send(Message::Search("Plan".into()));
    d.menu(MenuAction::SelectAll);
    assert!(!selected(&d), "from the search");
    d.give(Some(d.app.editor_id.clone()));
    d.menu(MenuAction::SelectAll);
    assert!(selected(&d) && d.in_note());
}
