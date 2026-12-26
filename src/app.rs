//! The window's state and its reaction to messages: the vault, the open note, autosave and the watcher.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local};
use cosmic::app::{Core, Task};
use cosmic::iced::Subscription;
use cosmic::iced::core::keyboard::{Key, Modifiers};
use cosmic::iced::event::{self, Event as IcedEvent};
use cosmic::iced::keyboard;
use cosmic::iced::widget::text_editor::{Action, Content, Cursor, Position};
use cosmic::widget::menu::{self, KeyBind};
use cosmic::widget::toaster::{Toast, ToastId, Toasts};
use cosmic::{Application, ApplicationExt, Element, widget};
use notes_core::markdown;
use notes_core::quick::Draft;
use notes_core::watch::Watcher;
use notes_core::{Document, Hit, SaveOutcome, Scope, Vault};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::editing::{self, replace_line};
use crate::fl;
use crate::history::{History, Kind};
use crate::keymap::keybinds;
use crate::listing::{self, Row};
use crate::menus::Menus;
use crate::popup::Popup;
use crate::rich::Link;
use crate::settings::{self, Config};
use crate::view;

#[cfg(test)]
mod dialog_tests;
mod dialogs;
mod extras;
#[cfg(test)]
mod focus_tests;
#[cfg(test)]
mod folder_tests;
mod folders;
mod images;
mod keep_import;
mod ops;
mod quick_key;
mod rename_tags;
mod sign_in;
#[cfg(test)]
mod sign_in_tests;
mod sync_ops;
#[cfg(test)]
mod sync_tests;
#[cfg(test)]
pub(crate) mod tests;
mod trash_view;
#[cfg(test)]
use dialogs::DIALOG_FOCUS;
use dialogs::focus_dialog;
pub(crate) use dialogs::starts_on;
pub use extras::Extras;
pub use folders::{FolderEdit, FolderMsg, MenuTarget, MoveWhat, Moving, NoteDrag};
pub use images::{ClipImage, paths_of_uri_list};
pub use keep_import::{ImportMsg, ImportState};
use ops::choose_vault;
pub use sign_in::SignIn;
pub use sync_ops::{Stop, SyncMsg, SyncUi};

pub const DEFAULT_SIZE: (f32, f32) = (1100.0, 720.0);
/// Typing must pause this long before the note is written.
pub const AUTOSAVE_AFTER: Duration = Duration::from_millis(1000);
/// File events that arrive together are handled together.
const FS_QUIET: Duration = Duration::from_millis(150);
/// Windows narrower than this show one pane at a time.
pub const NARROW_W: f32 = 760.0;

static FS_EVENTS: Mutex<Option<UnboundedReceiver<PathBuf>>> = Mutex::new(None);

/// What the command line asked for.
#[derive(Clone, Debug, Default)]
pub struct Flags {
    pub vault: PathBuf,
}

/// The one command a second start hands over; it only raises the window.
#[derive(Clone, Debug)]
pub struct Raise;

impl std::fmt::Display for Raise {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("raise")
    }
}

pub struct Cli {
    pub flags: Flags,
}

impl cosmic::app::CosmicFlags for Cli {
    type SubCommand = Raise;
    type Args = Vec<String>;

    fn action(&self) -> Option<&Raise> {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Nav {
    All,
    Folder(String),
    Tag(String),
    /// The Recently deleted list.
    Trash,
    /// Notes whose sync stopped at a clash.
    Conflicts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MenuAction {
    NewNote,
    QuickNote,
    ImportKeep,
    Find,
    Pin,
    DeleteNote,
    ToggleSidebar,
    Undo,
    Redo,
    ToggleMarkdown,
    InsertLink,
    Rename,
    Paste,
    InsertImage,
    Checklist,
    Tags,
    Settings,
    Shortcuts,
    About,
    Quit,
    NewFolder,
    RenameFolder,
    DeleteFolder,
    MoveFolder,
    MoveNote,
}

/// What the context drawer shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Drawer {
    #[default]
    Settings,
    Shortcuts,
    About,
}

impl menu::Action for MenuAction {
    type Message = Message;

    fn message(&self) -> Message {
        Message::Menu(*self)
    }
}

#[derive(Clone, Debug)]
pub enum Message {
    Nav(Nav),
    /// The window got the keyboard focus.
    Focused,
    Search(String),
    SearchClear,
    Select(String),
    NewNote,
    /// An action from the editor widget.
    Edit(Action),
    /// Enter pressed in the editor.
    EditorEnter,
    ToggleChecklist,
    ToggleCheck,
    Pin,
    DeleteNote,
    Autosave(u64),
    Fs(Vec<PathBuf>),
    Key {
        key: Key,
        physical: keyboard::key::Physical,
        modifiers: Modifiers,
        /// A widget already used the key.
        captured: bool,
    },
    /// Flip the checkbox on this line of the note.
    ToggleItem(usize),
    /// Show the source with the caret on this line.
    EditAt(usize),
    Link(Link),
    CreateNote(String),
    ToggleMarkdown,
    Undo,
    Redo,
    PopupStep(bool),
    PopupAccept,
    PopupPick(usize),
    PopupClose,
    UndoTrash(String, String),
    ChooseVault,
    VaultChosen(Option<PathBuf>),
    CloseSettings,
    /// A link of the About page.
    OpenUrl(String),
    Resized(f32),
    Back,
    Menu(MenuAction),
    ToggleSidebar,
    CloseToast(ToastId),
    /// Undo pressed in a toast: the toast goes, then the undo happens.
    ToastUndo(ToastId, Box<Message>),
    Surface(cosmic::surface::Action),
    Closed,
    RenameInput(String),
    RenameSubmit,
    RenameCancel,
    UndoRename(u64),
    ToggleTags,
    TagInput(String),
    TagAdd,
    TagRemove(String),
    UndoTag(u64),
    PickImage,
    ImagePicked(Option<PathBuf>),
    /// The clipboard's image (bytes and file extension), or `None` when it holds no image.
    Pasted(Option<(Vec<u8>, String)>),
    PastedText(Option<String>),
    Dropped(Vec<PathBuf>),
    TrashSelect(String),
    TrashRestore,
    TrashPurge,
    TrashAskEmpty,
    /// The answer yes to "Delete for good?".
    TrashEmpty,
    TrashKeep,
    /// A dialog or the drawer is drawn: put the keyboard on its control.
    FocusDialog,
    /// Where the editor's caret is, or `None` when the editor does not have the keyboard.
    CaretMoved(Option<crate::caret::Caret>),
    /// Sync: the account, runs, merges and conflicts.
    Sync(SyncMsg),
    /// The Google Keep import dialog.
    Import(ImportMsg),
    /// Bind the Quick Note key.
    KeyInstall,
    /// Put back what the key did before.
    KeyRemove,
    /// Do not offer the Quick Note key again.
    KeyNotNow,
    /// Folders and moving notes.
    Folder(FolderMsg),
    /// An entry of a right-click menu.
    FromMenu(Box<Message>),
}

/// The note in the editor.
struct Open {
    rel: String,
    doc: Document,
    content: Content,
    /// Showing the Markdown text instead of the rich view.
    source: bool,
    history: History,
    /// The file text this computer last read or wrote.
    on_disk: String,
    dirty: bool,
}

/// Which pane a narrow window shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    List,
    Editor,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveState {
    Saved,
    Unsaved,
    Failed,
}

pub struct App {
    core: Core,
    pub(crate) menus: Menus,
    keybinds: HashMap<KeyBind, MenuAction>,
    toasts: Toasts<Message>,
    vault: Vault,
    watcher: Option<Watcher>,
    fs_tx: UnboundedSender<PathBuf>,
    config: Config,
    config_handle: Option<cosmic::cosmic_config::Config>,
    /// The user chose the Markdown view; notes open in it.
    markdown: bool,
    popup: Option<Popup>,
    pub(crate) narrow: bool,
    /// The window's width in logical pixels, as of the last resize.
    pub(crate) width: f32,
    pub(crate) pane: Pane,
    /// The search box has the keyboard, so Undo is not for the note.
    search_focused: bool,
    pub(crate) nav: Nav,
    pub(crate) query: String,
    pub(crate) rows: Vec<Row>,
    pub(crate) hits: Vec<Hit>,
    pub(crate) now: DateTime<Local>,
    /// Times of day are shown on a 24-hour clock.
    pub(crate) h24: bool,
    open: Option<Open>,
    pub(crate) sidebar_open: bool,
    save_gen: u64,
    pub(crate) save_failed: bool,
    pub(crate) search_id: widget::Id,
    pub(crate) editor_id: widget::Id,
    pub(crate) x: Extras,
    pub(crate) s: SyncUi,
}

/// Watches `root` and forwards the changed paths to `tx` from a thread that ends when the watcher is dropped.
fn start_watcher(root: &std::path::Path, tx: &UnboundedSender<PathBuf>) -> Option<Watcher> {
    match Watcher::start(root) {
        Ok((w, rx)) => {
            let tx = tx.clone();
            std::thread::spawn(move || {
                while let Ok(p) = rx.recv() {
                    if tx.send(p).is_err() {
                        break;
                    }
                }
            });
            Some(w)
        }
        Err(_) => {
            log("the notes folder cannot be watched");
            None
        }
    }
}

/// Whether a closed surface ends the app. libcosmic reports every surface that closes, popup menus included, so only
/// the main window counts. With no main window known, any close does.
pub fn closing_ends_app(
    closed: cosmic::iced::window::Id,
    main: Option<cosmic::iced::window::Id>,
) -> bool {
    main.is_none_or(|m| m == closed)
}

/// Fires once when the process is told to end (logging out, `kill`), which closes no window.
pub(crate) fn terminated() -> Subscription<()> {
    Subscription::run_with(1u8, |_| {
        futures::stream::once(async {
            use tokio::signal::unix::{SignalKind, signal};
            match signal(SignalKind::terminate()) {
                Ok(mut term) => {
                    term.recv().await;
                }
                Err(_) => std::future::pending().await,
            }
        })
    })
}

pub fn log(line: &str) {
    say!("{} {line}", crate::clock());
}

impl Application for App {
    type Executor = cosmic::executor::Default;
    type Flags = Cli;
    type Message = Message;
    const APP_ID: &'static str = crate::APP_ID;

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(mut core: Core, flags: Cli) -> (Self, Task<Message>) {
        crate::fl::init();
        core.set_header_title(String::new());
        let root = flags.flags.vault;
        // A folder that cannot be opened, such as one on a drive that is gone, leaves the window usable on
        // `~/Notes`, so another can be chosen.
        let (vault, fell_back) = match Vault::open(&root) {
            Ok(v) => (Ok(v), false),
            Err(_) => {
                log("the notes folder could not be opened");
                (Vault::open(&crate::default_vault()), true)
            }
        };
        let Ok(mut vault) = vault else {
            log("the default notes folder could not be opened either");
            std::process::exit(1);
        };
        vault.set_merger(sync_ops::merge_texts);
        if crate::quick::recover(vault.root()) {
            vault.rescan();
        }
        log(&format!("vault opened, {} notes", vault.len()));
        let (fs_tx, fs_rx) = unbounded_channel();
        *FS_EVENTS.lock().expect("events lock") = Some(fs_rx);
        let watcher = start_watcher(vault.root(), &fs_tx);
        let (menus, menu_actions) = Menus::new("notes-menu");
        let mut app = App {
            core,
            menus,
            keybinds: keybinds(),
            toasts: Toasts::new(Message::CloseToast),
            vault,
            watcher,
            fs_tx,
            config: Config::load(),
            config_handle: settings::handle(),
            markdown: false,
            popup: None,
            narrow: false,
            width: DEFAULT_SIZE.0,
            pane: Pane::List,
            search_focused: false,
            nav: Nav::All,
            query: String::new(),
            rows: Vec::new(),
            hits: Vec::new(),
            now: Local::now(),
            h24: crate::clock::from_env(),
            open: None,
            sidebar_open: true,
            save_gen: 0,
            save_failed: false,
            search_id: widget::Id::new("notes-search"),
            editor_id: widget::Id::new("notes-editor"),
            x: Extras::default(),
            s: SyncUi::default(),
        };
        app.find_quick_key(crate::keys::Setup::from_env().ok());
        app.refresh_list();
        if let Some(Row::Note(first)) = app.rows.iter().find(|r| matches!(r, Row::Note(_))).cloned()
        {
            app.open_note(&first);
        }
        let mut task = Task::batch([menu_actions, app.sync_init()]);
        if fell_back {
            let folder = app.vault.root().display().to_string();
            let toast = app
                .toasts
                .push(
                    Toast::new(fl!("vault-failed", folder = folder))
                        .duration(Duration::from_secs(15)),
                )
                .map(cosmic::Action::App);
            task = Task::batch([task, toast]);
        }
        if let Some(id) = app.core.main_window_id() {
            let title = app.set_window_title(crate::DISPLAY_NAME.to_string(), id);
            task = Task::batch([task, title]);
        }
        (app, task)
    }

    fn on_close_requested(&self, id: cosmic::iced::window::Id) -> Option<Message> {
        self.menus.closed(id);
        closing_ends_app(id, self.core.main_window_id()).then_some(Message::Closed)
    }

    fn header_start(&self) -> Vec<Element<'_, Message>> {
        view::header_start(self)
    }

    fn header_center(&self) -> Vec<Element<'_, Message>> {
        view::header_center(self)
    }

    fn header_end(&self) -> Vec<Element<'_, Message>> {
        view::header_end(self)
    }

    fn subscription(&self) -> Subscription<Message> {
        let timer = if self.s.engine.is_some() {
            cosmic::iced::time::every(crate::app::sync_ops::SYNC_EVERY)
                .map(|_| Message::Sync(SyncMsg::Tick))
        } else {
            Subscription::none()
        };
        Subscription::batch([
            timer,
            terminated().map(|()| Message::Closed),
            event::listen_with(|e, status, _| match e {
                IcedEvent::Keyboard(keyboard::Event::KeyPressed {
                    key,
                    physical_key,
                    modifiers,
                    ..
                }) => Some(Message::Key {
                    key,
                    physical: physical_key,
                    modifiers,
                    captured: status == event::Status::Captured,
                }),
                IcedEvent::Window(cosmic::iced::window::Event::Resized(size)) => {
                    Some(Message::Resized(size.width))
                }
                IcedEvent::Window(cosmic::iced::window::Event::Focused) => Some(Message::Focused),
                _ => None,
            }),
            Subscription::run_with(1u8, |_| {
                let rx = FS_EVENTS
                    .lock()
                    .expect("events lock")
                    .take()
                    .expect("the file receiver is set before the first subscription");
                futures::stream::unfold(rx, |mut rx| async move {
                    let first = rx.recv().await?;
                    let mut paths = vec![first];
                    loop {
                        match tokio::time::timeout(FS_QUIET, rx.recv()).await {
                            Ok(Some(p)) => paths.push(p),
                            Ok(None) => break,
                            Err(_) => break,
                        }
                    }
                    paths.sort();
                    paths.dedup();
                    Some((Message::Fs(paths), rx))
                })
            }),
        ])
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Nav(Nav::Trash) => return self.show_trash(),
            Message::Nav(Nav::Conflicts) => return self.show_conflicts(),
            Message::Nav(n) => {
                self.x.folder_edit = None;
                self.x.menu = None;
                if self.narrow {
                    self.sidebar_open = false;
                    self.pane = Pane::List;
                }
                self.save_now();
                self.query.clear();
                self.nav = n;
                self.refresh_list();
                self.select_first_if_none_visible();
            }
            Message::Search(q) => {
                self.search_focused = true;
                self.query = q;
                self.refresh_list();
            }
            Message::SearchClear => {
                self.query.clear();
                self.refresh_list();
            }
            Message::Select(rel) => {
                self.x.menu = None;
                self.select(&rel);
                self.search_focused = false;
                if self.narrow {
                    self.pane = Pane::Editor;
                }
            }
            Message::NewNote => return self.new_note(),
            Message::Edit(action) => return self.on_edit(action),
            Message::EditorEnter => return self.on_enter(),
            Message::ToggleItem(line) => {
                return self.edit_line(line, |l| {
                    markdown::toggle_check(l).unwrap_or_else(|| l.to_string())
                });
            }
            Message::EditAt(line) => {
                // The release that followed a click on a link in the same block is not a click on the text.
                if self
                    .x
                    .link_clicked
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(400))
                {
                    return Task::none();
                }
                return self.edit_at(line);
            }
            Message::Link(l) => {
                self.x.link_clicked = Some(Instant::now());
                return self.on_link(l);
            }
            Message::CreateNote(name) => return self.create_linked(&name),
            Message::ToggleMarkdown => self.toggle_markdown(),
            Message::Undo => return self.undo(false),
            Message::Redo => return self.undo(true),
            Message::PopupStep(down) => {
                if let Some(p) = self.popup.as_mut() {
                    p.step(down);
                }
            }
            Message::PopupAccept => return self.accept_popup(),
            Message::PopupPick(i) => {
                if let Some(p) = self.popup.as_mut() {
                    p.selected = i;
                }
                return self.accept_popup();
            }
            Message::PopupClose => self.popup = None,
            Message::UndoTrash(name, folder) => return self.untrash(&name, &folder),
            Message::ChooseVault => return choose_vault(),
            Message::VaultChosen(path) => {
                if let Some(p) = path {
                    self.switch_vault(p);
                    return self.sync_init();
                }
            }
            Message::CloseSettings => {
                self.core.set_show_context(false);
                return self.focus_editor();
            }
            Message::OpenUrl(url) => {
                let _ = std::process::Command::new("xdg-open").arg(url).spawn();
            }
            Message::Resized(w) => self.on_resized(w),
            Message::Focused => self.h24 = crate::clock::from_env(),
            Message::Back => self.pane = Pane::List,
            Message::ToggleChecklist => return self.edit_current_line(markdown::toggle_checklist),
            Message::ToggleCheck => {
                return self.edit_current_line(|l| {
                    markdown::toggle_check(l).unwrap_or_else(|| l.to_string())
                });
            }
            Message::Pin => {
                if let Some(o) = self.open.as_mut() {
                    let now = o.doc.pinned();
                    o.doc.set_pinned(!now);
                    o.dirty = true;
                    self.save_now();
                }
            }
            Message::DeleteNote => return self.delete_open(),
            Message::Autosave(gen_) => {
                if gen_ == self.save_gen {
                    self.save_now();
                    return self.schedule_sync();
                }
            }
            Message::Fs(paths) => return self.on_fs(paths),
            Message::Key {
                key,
                physical,
                modifiers,
                captured,
            } => {
                if key == Key::Named(cosmic::iced::core::keyboard::key::Named::Escape) {
                    return self.escape();
                }
                let action = crate::keymap::menu_action(&key, &physical, modifiers);
                if self.x.moving.is_some() {
                    use cosmic::iced::core::keyboard::key::Named;
                    match key {
                        Key::Named(Named::ArrowDown) => {
                            return self.on_folder(FolderMsg::Step(true));
                        }
                        Key::Named(Named::ArrowUp) => {
                            return self.on_folder(FolderMsg::Step(false));
                        }
                        _ => {}
                    }
                }
                // The notes behind a dialog are out of reach, for the keyboard as for the mouse.
                if self.dialog().is_some() && action != Some(MenuAction::Quit) {
                    return Task::none();
                }
                if let Some(a) = action {
                    return self.update(Message::Menu(a));
                }
                if !captured && modifiers.is_empty() {
                    return self.on_list_key(&key);
                }
            }
            Message::Menu(a) => match a {
                MenuAction::NewNote => return self.new_note(),
                MenuAction::QuickNote => self.open_quick_note(),
                MenuAction::ImportKeep => return self.open_import(),
                MenuAction::Find => {
                    self.search_focused = true;
                    return widget::text_input::focus(self.search_id.clone());
                }
                MenuAction::Undo => return self.undo(false),
                MenuAction::Redo => return self.undo(true),
                MenuAction::ToggleMarkdown => self.toggle_markdown(),
                MenuAction::InsertLink => return self.insert_link(),
                MenuAction::Rename => return self.rename_open(),
                MenuAction::Paste => return self.paste(),
                MenuAction::InsertImage => return self.pick_image(),
                MenuAction::Settings => {
                    self.refresh_quick_key();
                    return self.toggle_drawer(Drawer::Settings);
                }
                MenuAction::Shortcuts => return self.toggle_drawer(Drawer::Shortcuts),
                MenuAction::About => return self.toggle_drawer(Drawer::About),
                MenuAction::Checklist => {
                    return self.update(Message::ToggleChecklist);
                }
                MenuAction::Tags if self.open.is_some() => return self.toggle_tags(),
                MenuAction::Tags => {}
                MenuAction::Pin => return self.update(Message::Pin),
                MenuAction::DeleteNote => return self.delete_open(),
                MenuAction::ToggleSidebar => self.sidebar_open = !self.sidebar_open,
                MenuAction::Quit => return self.update(Message::Closed),
                MenuAction::NewFolder => {
                    let parent = self.chosen_folder();
                    return self.on_folder(FolderMsg::New(parent));
                }
                MenuAction::RenameFolder | MenuAction::DeleteFolder | MenuAction::MoveFolder => {
                    let folder = self.chosen_folder();
                    if !folder.is_empty() {
                        return self.on_folder(match a {
                            MenuAction::RenameFolder => FolderMsg::Rename(folder),
                            MenuAction::DeleteFolder => FolderMsg::Delete(folder),
                            _ => FolderMsg::AskMove(MoveWhat::Folder(folder)),
                        });
                    }
                }
                MenuAction::MoveNote => {
                    if let Some(rel) = self.open_rel().map(str::to_string) {
                        return self.on_folder(FolderMsg::AskMove(MoveWhat::Note(rel)));
                    }
                }
            },
            Message::ToggleSidebar => self.sidebar_open = !self.sidebar_open,
            Message::CloseToast(id) => self.toasts.remove(id),
            Message::ToastUndo(id, undo) => {
                self.toasts.remove(id);
                return self.update(*undo);
            }
            Message::Surface(a) => self.menus.send(a),
            Message::RenameInput(t) => {
                self.x.rename_input = Some(t);
                self.x.rename_error = None;
            }
            Message::RenameSubmit => return self.rename_submit(),
            Message::RenameCancel => return self.close_rename(),
            Message::UndoRename(n) => return self.undo_rename(n),
            Message::ToggleTags => return self.toggle_tags(),
            Message::TagInput(t) => self.x.tag_input = t,
            Message::TagAdd => return self.tag_add(),
            Message::TagRemove(t) => return self.tag_remove(&t),
            Message::UndoTag(n) => return self.undo_tag(n),
            Message::PickImage => return self.pick_image(),
            Message::ImagePicked(p) => return self.image_picked(p),
            Message::Pasted(d) => return self.pasted(d),
            Message::PastedText(t) => return self.pasted_text(t),
            Message::Dropped(paths) => return self.dropped(paths),
            Message::TrashSelect(n) => {
                self.x.trash_sel = Some(n);
                self.load_trash_images();
                if self.narrow {
                    self.pane = Pane::Editor;
                }
            }
            Message::TrashRestore => return self.trash_restore(),
            Message::TrashPurge => return self.ask_purge(false),
            Message::TrashAskEmpty => return self.ask_purge(true),
            Message::TrashEmpty => return self.trash_purge(),
            Message::TrashKeep => self.x.purge_ask = None,
            Message::FocusDialog => return self.focus_dialog_control(),
            Message::CaretMoved(at) => self.on_caret(at),
            Message::Sync(m) => return self.on_sync_message(m),
            Message::Import(m) => return self.on_import(m),
            Message::KeyInstall => return self.install_quick_key(),
            Message::KeyRemove => return self.remove_quick_key(),
            Message::KeyNotNow => self.answer_quick_key(),
            Message::Folder(m) => return self.on_folder(m),
            Message::FromMenu(m) => {
                self.x.menu = None;
                return self.update(*m);
            }
            Message::Closed => {
                self.popup = None;
                self.rescue();
                self.drop_blank_untitled();
                self.finish_removal(None);
                crate::leave::leave();
            }
        }
        Task::none()
    }

    fn context_drawer(&self) -> Option<cosmic::app::context_drawer::ContextDrawer<'_, Message>> {
        use cosmic::app::context_drawer;
        if !self.core.window.show_context {
            return None;
        }
        Some(match self.x.drawer {
            Drawer::Settings => {
                context_drawer::context_drawer(view::settings(self), Message::CloseSettings)
                    .title(fl!("settings-title"))
            }
            Drawer::Shortcuts => {
                context_drawer::context_drawer(crate::panels::shortcuts(), Message::CloseSettings)
                    .title(fl!("keyboard-shortcuts"))
            }
            Drawer::About => context_drawer::about(
                &self.x.about,
                |url| Message::OpenUrl(url.to_string()),
                Message::CloseSettings,
            ),
        })
    }

    fn dialog(&self) -> Option<Element<'_, Message>> {
        crate::panels::rename_dialog(self)
            .or_else(|| crate::panels::purge_dialog(self))
            .or_else(|| crate::sync_view::sign_in_dialog(self))
            .or_else(|| crate::sync_view::ask_dialog(self))
            .or_else(|| crate::import_view::dialog(self))
            .or_else(|| crate::folder_view::move_dialog(self))
    }

    fn view(&self) -> Element<'_, Message> {
        let content = widget::toaster(&self.toasts, view::content(self));
        crate::folder_view::menu_layer(self, content)
    }
}

impl App {
    pub fn keybinds_ref(&self) -> &HashMap<KeyBind, MenuAction> {
        &self.keybinds
    }

    pub fn core_ref(&self) -> &Core {
        &self.core
    }

    pub fn vault(&self) -> &Vault {
        &self.vault
    }

    pub fn open_rel(&self) -> Option<&str> {
        self.open.as_ref().map(|o| o.rel.as_str())
    }

    pub fn open_content(&self) -> Option<&Content> {
        self.open.as_ref().map(|o| &o.content)
    }

    pub fn open_pinned(&self) -> bool {
        self.open.as_ref().is_some_and(|o| o.doc.pinned())
    }

    pub fn save_state(&self) -> SaveState {
        if self.save_failed {
            SaveState::Failed
        } else if self.open.as_ref().is_some_and(|o| o.dirty) {
            SaveState::Unsaved
        } else {
            SaveState::Saved
        }
    }

    /// Checked and total checklist items of the open note, from what is in the editor now.
    pub fn open_checklist(&self) -> markdown::Checklist {
        self.open
            .as_ref()
            .map(|o| markdown::checklist(&o.content.text()))
            .unwrap_or_default()
    }

    pub fn open_modified(&self) -> Option<DateTime<Local>> {
        let o = self.open.as_ref()?;
        self.vault.note(&o.rel).map(|n| n.modified_local())
    }

    fn scope(&self) -> Scope {
        match &self.nav {
            Nav::All => Scope::All,
            Nav::Folder(f) => Scope::Folder(f.clone()),
            Nav::Tag(t) => Scope::Tag(t.clone()),
            Nav::Trash | Nav::Conflicts => Scope::All,
        }
    }

    /// Rebuilds the rows of the list from the vault, for the current folder or search.
    pub(crate) fn refresh_list(&mut self) {
        self.now = Local::now();
        self.x.trash_count = self.vault.trash_count();
        if self.query.trim().is_empty() {
            self.hits.clear();
            let notes = self.vault.list(&self.scope());
            self.rows = listing::rows(&notes, self.now);
        } else {
            self.hits = self.vault.search(&self.query);
            self.rows = self.hits.iter().map(|h| Row::Note(h.rel.clone())).collect();
        }
    }

    fn select_first_if_none_visible(&mut self) {
        if matches!(self.nav, Nav::Trash | Nav::Conflicts) {
            return;
        }
        let visible = self
            .open_rel()
            .is_some_and(|r| self.rows.iter().any(|x| *x == Row::Note(r.to_string())));
        if !visible {
            let first = self.rows.iter().find_map(|r| match r {
                Row::Note(n) => Some(n.clone()),
                _ => None,
            });
            match first {
                Some(rel) => self.open_note(&rel),
                None => self.open = None,
            }
        }
    }

    fn open_note(&mut self, rel: &str) {
        self.popup = None;
        match self.vault.read(rel) {
            Ok(text) => {
                log(&format!("note opened, {} bytes", text.len()));
                let doc = Document::parse(&text);
                let body = doc.body_lf();
                let source = self.markdown || body.trim().is_empty();
                let content = Content::with_text(&body);
                self.open = Some(Open {
                    rel: rel.to_string(),
                    doc,
                    content,
                    source,
                    history: History::default(),
                    on_disk: text,
                    dirty: false,
                });
                self.save_failed = false;
                self.load_images();
            }
            Err(_) => {
                log("a note could not be read");
                self.open = None;
            }
        }
    }

    fn new_note(&mut self) -> Task<Message> {
        self.save_now();
        self.drop_blank_untitled();
        let folder = self.chosen_folder();
        match self.vault.create(&folder, "") {
            Ok(rel) => {
                self.query.clear();
                self.refresh_list();
                self.open_note(&rel);
                widget::text_input::focus(self.editor_id.clone())
            }
            Err(_) => {
                self.save_failed = true;
                Task::none()
            }
        }
    }

    /// An `Untitled` note that was never typed into is removed when the user moves on.
    fn drop_blank_untitled(&mut self) {
        let Some(o) = &self.open else { return };
        if !o.dirty && self.vault.remove_if_blank(&o.rel) {
            self.open = None;
            self.refresh_list();
        }
    }

    fn schedule_save(&mut self) -> Task<Message> {
        self.save_gen += 1;
        let gen_ = self.save_gen;
        Task::future(async move {
            tokio::time::sleep(AUTOSAVE_AFTER).await;
            cosmic::Action::App(Message::Autosave(gen_))
        })
    }

    /// Applies a change to the line the cursor is on.
    fn edit_current_line(&mut self, f: impl Fn(&str) -> String) -> Task<Message> {
        let Some(line) = self.open.as_ref().map(|o| o.content.cursor().position.line) else {
            return Task::none();
        };
        self.edit_line(line, f)
    }

    /// Applies a change to one line of the note, as one undo step.
    pub(crate) fn edit_line(&mut self, line: usize, f: impl Fn(&str) -> String) -> Task<Message> {
        let Some(o) = self.open.as_mut() else {
            return Task::none();
        };
        let old = o
            .content
            .line(line)
            .map(|l| l.text.to_string())
            .unwrap_or_default();
        let new = f(&old);
        if new == old {
            return Task::none();
        }
        o.history
            .record(Kind::Other, Instant::now(), || editing::snap(&o.content));
        replace_line(&mut o.content, line, &new);
        o.dirty = true;
        self.schedule_save()
    }

    /// The window cannot stay: text the notes folder refuses is kept as a draft, which the next start saves as a
    /// quick note.
    fn rescue(&mut self) {
        self.save_now();
        let Some(o) = self.open.as_mut().filter(|o| o.dirty) else {
            return;
        };
        let kept = crate::quick::drafts_dir()
            .and_then(|d| Draft::new(&d, self.vault.root()).ok())
            .is_some_and(|mut d| d.write(&o.content.text()).is_ok());
        if kept {
            o.dirty = false;
        } else {
            log("the unsaved text could not be kept");
        }
    }

    /// Writes the open note if it changed.
    fn save_now(&mut self) {
        let Some(o) = self.open.as_mut() else { return };
        if !o.dirty {
            return;
        }
        let mut body = o.content.text();
        if !body.is_empty() && !body.ends_with('\n') {
            body.push('\n');
        }
        o.doc.set_body(&body);
        let text = o.doc.render();
        match self.vault.save(&o.rel, &text) {
            Ok(outcome) => {
                o.on_disk = text;
                o.dirty = false;
                self.save_failed = false;
                if let SaveOutcome::Merged(merged) = &outcome {
                    log("a note changed outside while it was open; both changes were merged");
                    let line = o.content.cursor().position.line;
                    self.popup = None;
                    o.doc = Document::parse(merged);
                    o.content = Content::with_text(&o.doc.body_lf());
                    o.history = History::default();
                    let last = o.content.line_count().saturating_sub(1);
                    o.content.move_to(Cursor {
                        position: Position {
                            line: line.min(last),
                            column: 0,
                        },
                        selection: None,
                    });
                    o.on_disk = merged.clone();
                }
                if let SaveOutcome::SavedWithConflictCopy(copy) = outcome {
                    let name = copy.rsplit('/').next().unwrap_or(&copy).to_string();
                    log(
                        "a note changed in another program while it was open; the other version was kept",
                    );
                    let _ = self.toasts.push(
                        Toast::new(fl!("changed-outside", name = name))
                            .duration(Duration::from_secs(8)),
                    );
                }
                if let Ok(Some(new)) = self.vault.name_after_title(&o.rel) {
                    o.rel = new;
                }
                self.refresh_list();
            }
            Err(_) => {
                log("saving failed");
                self.save_failed = true;
            }
        }
    }

    /// Files changed under the vault: update the index, the list, and the editor if its note changed outside.
    fn on_fs(&mut self, paths: Vec<PathBuf>) -> Task<Message> {
        let mut changed: Vec<String> = Vec::new();
        for p in &paths {
            changed.extend(self.vault.sync_path(p));
        }
        if changed.is_empty() {
            return Task::none();
        }
        log(&format!("{} notes changed outside", changed.len()));
        if let Some(o) = self.open.as_mut()
            && changed.contains(&o.rel)
            && !o.dirty
        {
            if self.vault.note(&o.rel).is_some() {
                if let Ok(text) = self.vault.read(&o.rel)
                    && text != o.on_disk
                {
                    let cur = o.content.cursor();
                    // It names a place in the text that goes.
                    self.popup = None;
                    o.doc = Document::parse(&text);
                    o.history = History::default();
                    o.content = Content::with_text(&o.doc.body_lf());
                    let last = o.content.line_count().saturating_sub(1);
                    o.content.move_to(Cursor {
                        position: Position {
                            line: cur.position.line.min(last),
                            column: 0,
                        },
                        selection: None,
                    });
                    o.on_disk = text;
                }
            } else {
                self.open = None;
            }
        }
        self.load_images();
        self.refresh_list();
        self.select_first_if_none_visible();
        Task::none()
    }
}

/// When the desktop goes away the window ends without being closed.
impl Drop for App {
    fn drop(&mut self) {
        self.rescue();
    }
}
