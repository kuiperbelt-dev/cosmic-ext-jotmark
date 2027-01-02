//! The window's state and its reaction to messages: the vault, the open note, autosave and the watcher.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local};
use cosmic::app::{Core, Task};
use cosmic::iced::Subscription;
use cosmic::iced::core::keyboard::{Key, Modifiers};
use cosmic::iced::event::{self, Event as IcedEvent};
use cosmic::iced::keyboard;
use cosmic::iced::widget::text_editor::{Action, Content};
use cosmic::widget::menu::{self, KeyBind};
use cosmic::widget::toaster::{ToastId, Toasts};
use cosmic::{Application, ApplicationExt, Element, widget};
use cosmic_ext_log::{debug, info, warning};
use cosmic_ext_parts::drawer;
use cosmic_ext_parts::menus::Menus;
use cosmic_ext_parts::search;
use cosmic_ext_parts::transfer::Given;
use notes_core::markdown;
use notes_core::watch::Watcher;
use notes_core::{Hit, Scope, Vault};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::cli::Ask;
use crate::keymap::keybinds;
use crate::listing::{self, Row};
use crate::popup::Popup;
use crate::rich::Link;
use crate::settings::{self, Config};
use crate::text::{Look, NoteText};
use crate::view;

#[cfg(test)]
mod arriving_tests;
#[cfg(test)]
mod blank_tests;
#[cfg(test)]
mod bytes_tests;
mod card_layout;
mod card_offer;
mod color_ops;
mod desk;
#[cfg(test)]
mod dialog_tests;
mod dialogs;
mod drive;
#[cfg(test)]
mod drive_tests;
mod extras;
#[cfg(test)]
mod folder_tests;
mod folders;
mod images;
mod keep_import;
#[cfg(test)]
mod keyboard_tests;
mod landing;
mod last;
#[cfg(test)]
mod lock_tests;
#[cfg(test)]
mod naming_tests;
mod ops;
pub(crate) mod page;
#[cfg(test)]
mod page_tests;
mod paste_card;
pub(crate) use paste_card::uri_of;
#[cfg(test)]
mod paste_tests;
mod quick_key;
#[cfg(test)]
mod random_tests;
mod rename_tags;
pub(crate) mod scrap;
#[cfg(test)]
mod scrap_tests;
#[cfg(test)]
mod selection_tests;
mod sign_in;
#[cfg(test)]
mod sign_in_tests;
mod sort_ops;
mod sync_ops;
#[cfg(test)]
mod sync_tests;
#[cfg(test)]
pub(crate) mod tests;
mod trash_view;
#[cfg(test)]
mod undo_tests;
pub(crate) mod unsaved;
#[cfg(test)]
mod unsaved_tests;
pub use card_layout::CardPictures;
use desk::{Desk, Open};
pub(crate) use dialogs::DIALOG_FOCUS;
pub(crate) use dialogs::starts_on;
use dialogs::{Keyboard, closes_something, focus_dialog, leaves_the_keyboard};
pub use extras::Extras;
pub use folders::{
    FolderEdit, FolderMsg, MenuTarget, MoveWhat, Moving, NOTE_MIME, NoteDrag, NoteOut,
};
pub(crate) use images::picture_out;
pub use keep_import::{ImportMsg, ImportState, Previews};
pub use last::Gone;
use ops::choose_vault;
pub use page::{LinkForm, PageMsg};
pub use paste_card::{Added, Offer};
pub use scrap::{Ran, ScrapMsg};
pub use sign_in::SignIn;
pub use sync_ops::{Stop, SyncMsg, SyncUi, SyncWith};

pub const DEFAULT_SIZE: (f32, f32) = (1100.0, 720.0);
/// Typing must pause this long before the note is written.
pub const AUTOSAVE_AFTER: Duration = Duration::from_millis(1000);
const DOUBLE_CLICK: Duration = Duration::from_millis(500);
/// File events that arrive together are handled together.
const FS_QUIET: Duration = Duration::from_millis(150);
/// Windows narrower than this show one pane at a time.
pub const NARROW_W: f32 = 760.0;
/// The note list beside an editor: the drawer goes beside them while they keep this width.
pub const BESIDE_DRAWER_MIN: f32 = view::LIST_W + view::EDITOR_MIN + 10.0;

static FS_EVENTS: Mutex<Option<UnboundedReceiver<PathBuf>>> = Mutex::new(None);

/// What the command line asked for.
#[derive(Clone, Debug, Default)]
pub struct Flags {
    pub vault: PathBuf,
    pub ask: Option<Ask>,
}

pub struct Cli {
    pub flags: Flags,
}

impl cosmic::app::CosmicFlags for Cli {
    type SubCommand = Ask;
    type Args = Vec<String>;

    fn action(&self) -> Option<&Ask> {
        self.flags.ask.as_ref()
    }

    fn args(&self) -> Vec<&str> {
        self.flags
            .ask
            .iter()
            .flat_map(|a| a.args())
            .map(String::as_str)
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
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
    ShowFormatted,
    ToggleMarkdown,
    InsertLink,
    Rename,
    Paste,
    InsertImage,
    Checklist,
    Color,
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
    /// A command of the new editor.
    Format(cosmic_ext_markdown::Command),
    Cut,
    Copy,
    CopyMarkdown,
    SelectAll,
    /// A card of what is on the clipboard, made by an app that accepts it.
    PasteCard,
    ListView,
    CardsView,
    NewestFirst,
    MyOrder,
}

/// What the context drawer shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drawer {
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
    /// The search box of a narrow window is drawn: put the keyboard in it.
    FocusSearch,
    Select(String),
    NewNote,
    /// An action from the editor widget.
    Edit(Action),
    /// Enter pressed in the editor.
    EditorEnter,
    ToggleChecklist,
    ToggleCheck,
    /// Tab or Shift+Tab in the editor.
    Indent {
        out: bool,
    },
    Pin,
    DeleteNote,
    Autosave(u64),
    /// Try again on the page of a missing notes folder: whatever folder is there now is taken.
    RetryFolder,
    /// Look, unasked, whether the missing notes folder is back.
    LookForFolder,
    /// Scroll the list to the open note.
    Reveal,
    /// How far the list has to be scrolled for that.
    ScrollList(f32),
    Fs(Vec<PathBuf>),
    Key {
        key: Key,
        physical: keyboard::key::Physical,
        modifiers: Modifiers,
        /// A widget already used the key.
        captured: bool,
    },
    /// Copy the selected Markdown text, or cut it.
    CopyText {
        cut: bool,
    },
    /// Text typed that no widget took.
    Typed(String),
    /// Flip the checkbox on this line of the note.
    ToggleItem(usize),
    /// Show the source with the caret on this line.
    EditAt(usize),
    /// A picture in the rich view was clicked once or for the first time of two.
    PictureClicked(usize),
    /// The time for a second click on a picture is up: the count of the click, its note and line.
    PictureEdit(u32, String, usize),
    OpenPicture(String),
    Link(Link),
    CreateNote(String),
    ToggleMarkdown,
    Undo,
    Redo,
    PopupStep(bool),
    PopupAccept,
    PopupPick(usize),
    PopupClose,
    /// Brings back deleted notes, the first deleted first.
    UndoTrash(Vec<Gone>),
    ChooseVault,
    VaultChosen(Option<PathBuf>),
    CloseSettings,
    /// A link of the About page.
    OpenUrl(String),
    Resized(f32),
    Back,
    Menu(MenuAction),
    ToggleSidebar,
    /// The cross of a toast, pressed.
    CloseToast(ToastId),
    /// The time of a toast is up: the toast, and which notes folder's it is.
    ToastExpired(u32, ToastId),
    /// Undo pressed in a toast: the toast goes, then the undo happens.
    ToastUndo(ToastId, Box<Message>),
    Surface(cosmic::surface::Action<Message>),
    Closed,
    /// The person wants the window gone.
    CloseAsked,
    /// Try the notes that could not be saved again.
    RetrySave,
    /// Try again on the line about text that waits.
    RetryAsked,
    CopyUnsaved,
    FocusEditor,
    QuitCancel,
    RenameInput(String),
    RenameSubmit,
    RenameCancel,
    UndoRename(u64),
    Color(crate::colors::ColorMsg),
    ToggleTags,
    /// Ask for the tags of the marked note, without opening it.
    AskTags,
    /// Switch one tag of it on or off.
    TagSwitch(String),
    TagsDone,
    TagInput(String),
    TagAdd,
    TagRemove(String),
    UndoTag(u64),
    PickImage,
    /// The note a picture was asked for, and the file chosen.
    ImagePicked(String, Option<PathBuf>),
    /// The clipboard's picture that has no name, as bytes and file extension.
    Pasted((Vec<u8>, String)),
    /// The clipboard's card: another app's thing.
    PastedCard(Vec<u8>),
    Scrap(ScrapMsg),
    PastedText(Option<String>),
    /// The clipboard's owner stopped handing over what was to be pasted.
    PasteSlow,
    /// What the paste of this number has come to.
    Arrived(u64, Box<Message>),
    Dropped(Given),
    /// Let go over the cards or the list.
    NewFromDrop(Given),
    /// What the clipboard holds, pasted with no note open.
    NewFromPaste(Given),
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
    /// The new editor.
    Page(PageMsg),
    /// The switch for the new editor.
    NewEditor(bool),
    /// Cards, or the list.
    Layout(bool),
    /// My order with `true`, or newest first.
    Order(bool),
    /// A dragged note was let go among the notes.
    SortDrop(Option<NoteDrag>),
    /// The drag is over, wherever it ended.
    SortEnd,
    /// A dragged note came to or left an edge of the page: -1 the upper, 1 the lower, 0 neither.
    SortEdge(i8),
    /// Time to scroll on under a note held at an edge.
    SortScroll,
    /// Beside the large card, or its close button.
    CloseCard,
    /// The notes whose cards are built.
    CardsShown(Vec<String>),
    /// A small picture: the folder it is of, its key, and the picture.
    CardPicture(u64, u64, Option<cosmic::widget::image::Handle>),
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
    pub(crate) menus: Menus<Message>,
    keybinds: HashMap<KeyBind, MenuAction>,
    toasts: Toasts<Message>,
    vault: Vault,
    watcher: Option<Watcher>,
    fs_tx: UnboundedSender<PathBuf>,
    config: Config,
    config_handle: Option<cosmic::cosmic_config::Config>,
    /// The notes folder is not there; the window says so and nothing is read or written.
    missing: bool,
    /// The user chose the Markdown view; notes open in it.
    markdown: bool,
    popup: Option<Popup>,
    pub(crate) narrow: bool,
    /// The window's width in logical pixels, as of the last resize.
    pub(crate) width: f32,
    pub(crate) pane: Pane,
    keyboard: Keyboard,
    /// How often the list was refreshed.
    list_seq: u64,
    /// The search box of a narrow window was asked for.
    search_open: bool,
    pub(crate) nav: Nav,
    pub(crate) query: String,
    pub(crate) rows: Vec<Row>,
    pub(crate) hits: Vec<Hit>,
    pub(crate) now: DateTime<Local>,
    /// Times of day are shown on a 24-hour clock.
    pub(crate) h24: bool,
    /// The day a calendar's week begins with.
    pub(crate) week_start: jiff1::civil::Weekday,
    desk: Desk,
    pub(crate) sidebar_open: bool,
    save_gen: u64,
    pub(crate) search_id: widget::Id,
    pub(crate) editor_id: widget::Id,
    /// The note list, and the row of the open note in it.
    pub(crate) list_id: widget::Id,
    pub(crate) selected_row_id: widget::Id,
    pub(crate) x: Extras,
    pub(crate) s: SyncUi,
}

/// Watches `root` and forwards the changed paths to `tx` from a thread that ends when the watcher is dropped.
/// What a note is called that has only a picture, or only several.
pub(crate) fn picture_titles() -> [String; 2] {
    [crate::fl!("title-picture"), crate::fl!("title-pictures")]
}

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
            warning!("watch-failed", "the notes folder cannot be watched");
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

fn write_config(config: &Config, handle: Option<&cosmic::cosmic_config::Config>) {
    if let Some(h) = handle {
        use cosmic::cosmic_config::CosmicConfigEntry;
        let _ = config.write_entry(h);
    }
}

/// Scrolls the list to the open note, once the list with it in is drawn.
fn reveal_soon() -> Task<Message> {
    Task::future(async {
        tokio::time::sleep(Duration::from_millis(30)).await;
        cosmic::Action::App(Message::Reveal)
    })
}

/// A Delete key that is held down deletes one note, not one after another. So does Enter: held on the trash
/// button, its repeats would go on to the list and open the next note.
fn held_delete(key: &Key, repeat: bool) -> bool {
    use cosmic::iced::core::keyboard::key::Named;
    repeat && matches!(key, Key::Named(Named::Delete | Named::Enter))
}

/// What still works while the notes folder is missing: nothing that reads or writes notes.
fn without_a_folder(message: &Message) -> bool {
    matches!(
        message,
        Message::RetryFolder
            | Message::LookForFolder
            | Message::ChooseVault
            | Message::VaultChosen(_)
            | Message::Resized(_)
            | Message::Focused
            | Message::Key { .. }
            | Message::Menu(
                MenuAction::Settings
                    | MenuAction::Shortcuts
                    | MenuAction::About
                    | MenuAction::Quit
                    | MenuAction::ToggleSidebar
            )
            | Message::CloseSettings
            | Message::OpenUrl(_)
            | Message::CloseAsked
            | Message::Closed
            | Message::QuitCancel
            | Message::CopyUnsaved
            | Message::Surface(_)
            | Message::CloseToast(_)
            | Message::ToastExpired(..)
            | Message::FocusDialog
            | Message::FromMenu(_)
            | Message::KeyInstall
            | Message::KeyRemove
    )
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
        // There is no navigation bar, and no margin kept for one.
        core.nav_bar_set_toggled(false);
        let root = flags.flags.vault;
        let mut config = Config::load();
        let config_handle = settings::handle();
        if config.make_first_folder(&root) {
            write_config(&config, config_handle.as_ref());
        }
        // A folder that is not there, such as one on a drive that is not connected, is said to be missing.
        let (mut vault, missing) = match Vault::open_existing(&root) {
            Ok(v) => (v, false),
            Err(_) => {
                warning!("notes-folder-missing", "the notes folder is missing");
                (Vault::absent(&root), true)
            }
        };
        vault.set_merger(sync_ops::merge_texts);
        vault.set_first_line_titles(config.new_editor);
        vault.set_picture_titles(picture_titles());
        // A quick note in an empty folder would make the folder look like the one held text waits for.
        let holds = vault.is_empty() && unsaved::has_kept(vault.root());
        if !missing && !holds && crate::quick::recover(vault.root()) {
            vault.rescan();
        }
        debug!("notes", "vault opened, {} notes", vault.len());
        let (fs_tx, fs_rx) = unbounded_channel();
        *FS_EVENTS.lock().expect("events lock") = Some(fs_rx);
        let watcher = (!missing)
            .then(|| start_watcher(vault.root(), &fs_tx))
            .flatten();
        let (menus, menu_actions) = Menus::new("notes-menu");
        let mut app = App {
            core,
            menus,
            keybinds: keybinds(config.new_editor),
            toasts: Toasts::new(Message::CloseToast),
            vault,
            watcher,
            fs_tx,
            config,
            config_handle,
            missing,
            markdown: false,
            popup: None,
            narrow: false,
            width: DEFAULT_SIZE.0,
            pane: Pane::List,
            keyboard: Keyboard::default(),
            list_seq: 0,
            search_open: false,
            nav: Nav::All,
            query: String::new(),
            rows: Vec::new(),
            hits: Vec::new(),
            now: Local::now(),
            h24: crate::clock::from_env(),
            week_start: crate::clock::week_start_from_env(),
            desk: Desk::default(),
            sidebar_open: true,
            save_gen: 0,
            search_id: widget::Id::new("notes-search"),
            editor_id: widget::Id::new("notes-editor"),
            list_id: widget::Id::new("notes-list"),
            selected_row_id: widget::Id::new("notes-selected"),
            x: Extras::default(),
            s: SyncUi::default(),
        };
        app.x.text_kept = missing && unsaved::has_kept(app.vault.root());
        app.find_quick_key(crate::keys::Setup::from_env().ok());
        if !missing {
            app.take_in_kept();
        }
        app.refresh_list();
        if let Some(Row::Note(first)) = app.rows.iter().find(|r| matches!(r, Row::Note(_))).cloned()
        {
            app.open_note(&first);
        }
        let pictures = app.want_things();
        let sync = if missing {
            Task::none()
        } else {
            app.sync_init()
        };
        let asked = flags
            .flags
            .ask
            .map_or_else(Task::none, |a| app.show_asked(a));
        let mut task = Task::batch([menu_actions, sync, pictures, asked, paste_card::scan_apps()]);
        if let Some(id) = app.core.main_window_id() {
            let title = app.set_window_title(crate::DISPLAY_NAME.to_string(), id);
            task = Task::batch([task, title]);
        }
        (app, task)
    }

    fn on_app_exit(&mut self) -> Option<Message> {
        Some(Message::CloseAsked)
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

    fn dbus_activation(&mut self, msg: cosmic::dbus_activation::Message) -> Task<Message> {
        let cosmic::dbus_activation::Details::ActivateAction { action, args } = msg.msg else {
            return Task::none();
        };
        Ask::read(&action, &args).map_or_else(Task::none, |a| self.show_asked(a))
    }

    fn subscription(&self) -> Subscription<Message> {
        let timer = if self.s.engine.is_some() {
            cosmic::iced::time::every(crate::app::sync_ops::SYNC_EVERY)
                .map(|_| Message::Sync(SyncMsg::Tick))
        } else {
            Subscription::none()
        };
        let retry = if self.desk.unsaved().next().is_some() {
            cosmic::iced::time::every(unsaved::RETRY_EVERY).map(|_| Message::RetrySave)
        } else {
            Subscription::none()
        };
        // The window manager's close. The app's own close button goes through `on_app_exit`.
        // A drive that is connected, or a folder that is put back, is taken up without being asked.
        let look = if self.missing {
            cosmic::iced::time::every(unsaved::RETRY_EVERY).map(|_| Message::LookForFolder)
        } else {
            Subscription::none()
        };
        let scroll = if self.x.sort_edge != 0 {
            cosmic::iced::time::every(Duration::from_millis(16)).map(|_| Message::SortScroll)
        } else {
            Subscription::none()
        };
        let close = event::listen_with(|e, _, _| {
            matches!(
                e,
                IcedEvent::Window(cosmic::iced::window::Event::CloseRequested)
            )
            .then_some(Message::CloseAsked)
        });
        Subscription::batch([
            self.thing_watches(),
            self.export_looks(),
            timer,
            retry,
            look,
            scroll,
            close,
            terminated().map(|()| Message::Closed),
            event::listen_with(|e, status, _| match e {
                IcedEvent::Keyboard(keyboard::Event::KeyPressed {
                    key,
                    physical_key,
                    modifiers,
                    repeat,
                    ..
                }) if !held_delete(&key, repeat) => Some(Message::Key {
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
            event::listen_with(|e, status, _| scrap::typed(&e, status).map(Message::Typed)),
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
        // A note opened by anything but a click on its row may be out of the list's view.
        let clicked = matches!(message, Message::Select(_));
        let before = self.open_rel().map(str::to_string);
        let leaves = leaves_the_keyboard(&message);
        let closes = closes_something(&message) && self.something_is_open();
        let mut task = self.on_message(message);
        if leaves || (closes && !self.something_is_open()) {
            task = Task::batch([task, self.give_back()]);
        }
        // Any message can change which note is open or what it says.
        task = Task::batch([task, self.want_things(), self.look_at_card_pictures()]);
        self.desk.see_text();
        // While names are offered, what is typed belongs to the name.
        let naming = self.popup.is_some();
        if let Some(t) = self.desk.get_mut().and_then(|o| o.text.one_mut()) {
            t.set_completing(naming);
        }
        if !clicked && self.open_rel() != before.as_deref() {
            task = Task::batch([task, reveal_soon()]);
        }
        task
    }

    fn dialog(&self) -> Option<Element<'_, Message>> {
        crate::panels::unsaved_dialog(self)
            .or_else(|| crate::page_view::link_dialog(self))
            .or_else(|| crate::panels::rename_dialog(self))
            .or_else(|| crate::panels::tags_dialog(self))
            .or_else(|| crate::colors::dialog(self))
            .or_else(|| crate::panels::purge_dialog(self))
            .or_else(|| crate::sync_view::sign_in_dialog(self))
            .or_else(|| crate::sync_view::ask_dialog(self))
            .or_else(|| crate::import_view::dialog(self))
            .or_else(|| crate::folder_view::move_dialog(self))
    }

    fn view(&self) -> Element<'_, Message> {
        let content = widget::toaster(&self.toasts, view::content(self));
        drawer::with(
            crate::folder_view::menu_layer(self, content),
            self.x.drawer.map(|d| view::drawer(self, d)),
            drawer::place(self.width, BESIDE_DRAWER_MIN),
        )
    }
}

impl App {
    fn on_message(&mut self, message: Message) -> Task<Message> {
        if self.missing && !without_a_folder(&message) {
            return Task::none();
        }
        if self.for_hidden_text(&message) {
            return Task::none();
        }
        match message {
            Message::RetryFolder => return self.retry_folder(true),
            Message::LookForFolder => return self.retry_folder(false),
            Message::Reveal => {
                return crate::reveal::find(
                    self.list_id.clone(),
                    self.selected_row_id.clone(),
                    |y| cosmic::Action::App(Message::ScrollList(y)),
                );
            }
            Message::ScrollList(y) => return crate::reveal::scroll(self.list_id.clone(), y),
            Message::Nav(Nav::Trash) => return self.show_trash(),
            Message::Nav(Nav::Conflicts) => return self.show_conflicts(),
            Message::Nav(n) => {
                self.x.folder_edit = None;
                self.x.menu = None;
                if self.narrow {
                    self.sidebar_open = false;
                }
                let off = if self.cards_view() {
                    self.close_card()
                } else {
                    self.pane = Pane::List;
                    Task::none()
                };
                self.keyboard = Keyboard::List;
                self.save_now();
                self.name_left();
                self.query.clear();
                self.nav = n;
                self.refresh_list();
                self.select_first_if_none_visible();
                return off;
            }
            Message::Search(q) => {
                // The results are under the large card.
                if self.card_open() {
                    let _ = self.close_card();
                }
                self.keyboard = Keyboard::Search;
                self.query = q;
                self.refresh_list();
            }
            Message::SearchClear => {
                // The cross of an empty box closes the box of a narrow window.
                if self.query.is_empty() {
                    self.search_open = false;
                }
                self.query.clear();
                self.refresh_list();
            }
            Message::FocusSearch => return self.focus_search(),
            Message::Select(rel) if self.open_rel() == Some(rel.as_str()) => {
                // The row of the open note: it stays, blank or not, and the keyboard goes to its text.
                self.x.menu = None;
                self.show_editor();
                return self.focus_editor_soon();
            }
            Message::Select(rel) => {
                self.x.menu = None;
                self.select(&rel);
                self.keyboard = Keyboard::List;
                if self.paged() {
                    self.pane = Pane::Editor;
                }
            }
            Message::NewNote => return self.new_note(),
            Message::RetrySave => return self.retry_unsaved(),
            Message::RetryAsked => return self.retry_asked(),
            // It comes a moment after it was asked for, when the person can be somewhere else.
            Message::FocusEditor => {
                if self.keyboard == Keyboard::Note && self.dialog().is_none() {
                    return self.focus_editor();
                }
            }
            Message::CloseAsked => {
                if self.keep_unsaved() {
                    return self.on_message(Message::Closed);
                }
                self.popup = None;
                self.x.quit_ask = true;
                return focus_dialog();
            }
            Message::CopyUnsaved => {
                return cosmic::iced::clipboard::write(self.unsaved_text());
            }
            Message::QuitCancel => self.x.quit_ask = false,
            Message::Edit(action) => {
                if let Some(o) = self.desk.get_mut() {
                    o.text.settle();
                }
                return self.on_edit(action);
            }
            Message::CopyText { cut } => return self.copy_text(cut),
            Message::Typed(text) => return self.type_on(&text),
            Message::EditorEnter => return self.on_enter(),
            Message::Page(m) => return self.on_page(m),
            Message::NewEditor(on) => return self.switch_editor(on),
            Message::ToggleItem(line) => {
                return self.change(|t| t.toggle_item(line));
            }
            Message::EditAt(_) | Message::PictureClicked(_) if self.ends_a_drag() => {}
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
            Message::PictureClicked(line) => return self.picture_clicked(line),
            Message::PictureEdit(click, rel, line) => return self.picture_edit(click, &rel, line),
            Message::OpenPicture(target) => return self.open_picture(&target),
            Message::Link(l) => {
                self.x.link_clicked = Some(Instant::now());
                return self.on_link(l);
            }
            Message::CreateNote(name) => return self.create_linked(&name),
            Message::ToggleMarkdown => {
                self.toggle_markdown();
                // In the other editor the Markdown is where text is typed.
                if !self.has_page() {
                    return self.focus_editor();
                }
            }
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
            Message::UndoTrash(notes) => return self.untrash(&notes),
            Message::ChooseVault => return choose_vault(),
            Message::VaultChosen(path) => {
                if let Some(p) = path {
                    self.switch_vault(p);
                    return self.sync_init();
                }
            }
            Message::CloseSettings => self.x.drawer = None,
            Message::OpenUrl(url) => {
                let _ = std::process::Command::new("xdg-open").arg(url).spawn();
            }
            Message::Resized(w) => self.on_resized(w),
            Message::Focused => {
                self.h24 = crate::clock::from_env();
                self.week_start = crate::clock::week_start_from_env();
                self.x.cards.retry();
                let apps = paste_card::scan_apps();
                if self.missing {
                    return Task::batch([apps, self.retry_folder(false)]);
                }
                self.look_for_folder();
                return Task::batch([apps, self.retry_unsaved()]);
            }
            Message::Back | Message::CloseCard => {
                if self.cards_view() {
                    return self.close_card();
                }
                self.pane = Pane::List;
            }
            Message::Layout(cards) => return self.set_layout(cards),
            Message::Order(mine) => return self.set_order(mine),
            Message::SortDrop(note) => return self.sort_drop(note),
            Message::SortEnd => self.drag_ended(),
            Message::SortEdge(edge) => self.x.sort_edge = edge,
            Message::SortScroll => return self.sort_scroll(),
            Message::CardsShown(notes) => return self.cards_shown(notes),
            Message::CardPicture(epoch, key, picture) => {
                return self.card_picture(epoch, key, picture);
            }
            Message::Indent { out } => return self.indent(out),
            Message::ToggleChecklist => return self.checklist_item(),
            Message::ToggleCheck => {
                return self.change(NoteText::toggle_check);
            }
            Message::Pin => {
                if let Some(o) = self.desk.get_mut() {
                    o.read_front();
                    let now = o.doc.pinned();
                    o.doc.set_pinned(!now);
                    self.save_marks();
                }
            }
            // The second click of a double click would take the note that has just moved up.
            Message::DeleteNote => {
                // Every press counts, so presses that keep coming, as a held Enter does, delete one note.
                let again = self
                    .x
                    .delete_clicked
                    .replace(Instant::now())
                    .is_some_and(|t| t.elapsed() < DOUBLE_CLICK);
                if again {
                    return Task::none();
                }
                // The button gives up the keyboard: a held Enter would press it again.
                let off = self.focus_list();
                return Task::batch([off, self.delete_open()]);
            }
            Message::Autosave(gen_) => {
                if gen_ == self.save_gen {
                    self.save_now();
                    return self.schedule_sync();
                }
            }
            Message::Fs(paths) => {
                let task = self.on_fs(paths.clone());
                return Task::batch([task, self.picture_files_changed(&paths)]);
            }
            Message::Key {
                key,
                physical,
                modifiers,
                captured,
            } => {
                if key == Key::Named(cosmic::iced::core::keyboard::key::Named::Escape) {
                    return self.escape(captured);
                }
                if modifiers.is_empty() && self.searching() {
                    use cosmic::iced::core::keyboard::key::Named;
                    match key {
                        Key::Named(Named::Enter) => return self.open_first_result(true),
                        Key::Named(Named::ArrowDown) => return self.open_first_result(false),
                        _ => {}
                    }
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
                // Ctrl+V in a field of the window is for that field.
                if action == Some(MenuAction::Paste)
                    && captured
                    && (self.has_page() && !self.writes_in_page()
                        || self.desk.get().is_none()
                        || self.note_hidden())
                {
                    return Task::none();
                }
                if let Some(a) = action {
                    return self.on_message(Message::Menu(a));
                }
                // After a pasted card the keys belong to the text and not to the note list.
                if !captured && self.writes_on() {
                    return match scrap::caret_key(&key, modifiers) {
                        Some(action) => self.go_on(action),
                        None => Task::none(),
                    };
                }
                if !captured {
                    return self.on_list_key(&key, modifiers);
                }
            }
            Message::Menu(a) => match a {
                MenuAction::NewNote => return self.new_note(),
                MenuAction::QuickNote => self.open_quick_note(),
                MenuAction::ImportKeep => return self.open_import(),
                MenuAction::Find => return self.open_search(),
                MenuAction::Undo => return self.undo(false),
                MenuAction::Redo => return self.undo(true),
                MenuAction::ToggleMarkdown => return self.on_message(Message::ToggleMarkdown),
                MenuAction::ShowFormatted => {
                    if self.source_mode() {
                        return self.on_message(Message::ToggleMarkdown);
                    }
                }
                MenuAction::InsertLink => return self.insert_link(),
                MenuAction::Rename => return self.rename_open(),
                MenuAction::Paste => return self.paste(),
                MenuAction::PasteCard => return self.paste_as_card(),
                MenuAction::InsertImage => return self.pick_image(),
                MenuAction::Settings => {
                    self.refresh_quick_key();
                    return self.toggle_drawer(Drawer::Settings);
                }
                MenuAction::Shortcuts => return self.toggle_drawer(Drawer::Shortcuts),
                MenuAction::About => return self.toggle_drawer(Drawer::About),
                MenuAction::Checklist => {
                    return self.on_message(Message::ToggleChecklist);
                }
                MenuAction::Tags if self.note_hidden() => return self.ask_tags(),
                MenuAction::Tags if self.desk.get().is_some() => return self.toggle_tags(),
                MenuAction::Tags => {}
                MenuAction::Color if self.desk.get().is_some() => {
                    return self.on_color(crate::colors::ColorMsg::Strip);
                }
                MenuAction::Color => {}
                MenuAction::Pin => return self.on_message(Message::Pin),
                // The next note comes up, and no key that was meant for this one goes into it.
                MenuAction::DeleteNote => {
                    let off = self.focus_list();
                    return Task::batch([off, self.delete_open()]);
                }
                MenuAction::ToggleSidebar => self.sidebar_open = !self.sidebar_open,
                MenuAction::ListView => return self.set_layout(false),
                MenuAction::CardsView => return self.set_layout(true),
                MenuAction::NewestFirst => return self.set_order(false),
                MenuAction::MyOrder => return self.set_order(true),
                MenuAction::Quit => return self.on_message(Message::CloseAsked),
                MenuAction::Format(_)
                | MenuAction::Cut
                | MenuAction::Copy
                | MenuAction::CopyMarkdown
                | MenuAction::SelectAll => return self.on_page_menu(a),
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
            Message::CloseToast(id) => self.toast_gone(id),
            Message::ToastExpired(of, id) => {
                if of == self.x.toasts_of {
                    self.toast_gone(id);
                }
            }
            Message::ToastUndo(id, undo) => {
                self.toast_gone(id);
                return self.on_message(*undo);
            }
            Message::Surface(a) => self.menus.send(a),
            Message::RenameInput(t) => {
                self.x.rename_input = Some(t);
                self.x.rename_error = None;
            }
            Message::RenameSubmit => return self.rename_submit(),
            Message::RenameCancel => self.x.rename_input = None,
            Message::UndoRename(n) => return self.undo_rename(n),
            Message::Color(m) => return self.on_color(m),
            Message::ToggleTags => return self.toggle_tags(),
            Message::AskTags => return self.ask_tags(),
            Message::TagSwitch(t) => self.tag_switch(t),
            Message::TagsDone => self.x.tags_ask = None,
            Message::TagInput(t) => self.x.tag_input = t,
            Message::TagAdd => return self.tag_add(),
            Message::TagRemove(t) => return self.tag_remove(&t),
            Message::UndoTag(n) => return self.undo_tag(n),
            Message::PickImage => return self.pick_image(),
            Message::ImagePicked(rel, p) => return self.image_picked(&rel, p),
            Message::Pasted(d) => return self.pasted(d),
            Message::PastedText(t) => return self.pasted_text(t),
            Message::PastedCard(bytes) => return self.put_card(&bytes),
            Message::PasteSlow => return self.paste_too_slow(),
            Message::Arrived(id, what) => return self.arrived(id, *what),
            Message::Scrap(m) => return self.on_thing(m),
            Message::Dropped(what) => return self.put_dropped(what),
            Message::NewFromDrop(what) => return self.new_from_drop(what),
            Message::NewFromPaste(what) => return self.new_from_paste(what),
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
                return self.on_message(*m);
            }
            Message::Closed => {
                self.finish();
                crate::leave::leave();
            }
        }
        Task::none()
    }

    /// The width the panes have: the window's, less a drawer that stands beside them.
    pub(crate) fn room(&self) -> f32 {
        drawer::content_room(self.width, BESIDE_DRAWER_MIN, self.x.drawer.is_some())
    }

    /// Whether the sidebar stands beside the panes of a wide window.
    pub(crate) fn sidebar_shown(&self) -> bool {
        view::sidebar_fits(self.sidebar_open, self.width, self.room())
    }

    /// The width of the editor pane of a wide window.
    pub(crate) fn editor_width(&self) -> f32 {
        if self.card_open() {
            let margin = 2.0 * f32::from(cosmic::theme::spacing().space_xl);
            return (self.room() - margin).min(crate::note_cards::LARGE_W);
        }
        let sidebar = if self.sidebar_shown() {
            view::SIDEBAR_W
        } else {
            0.0
        };
        self.room() - sidebar - view::LIST_W
    }

    /// Where the search is now. Text in the box keeps it open.
    pub(crate) fn search_form(&self) -> search::Form {
        search::form(self.width, self.search_open || !self.query.is_empty())
    }

    /// Ctrl+F. A narrow window opens its box over the list, which has to be drawn before it can take the keyboard.
    pub(super) fn open_search(&mut self) -> Task<Message> {
        if self.card_open() {
            let _ = self.close_card();
        }
        self.keyboard = Keyboard::Search;
        if matches!(self.search_form(), search::Form::Header(_)) {
            return self.focus_search();
        }
        self.search_open = true;
        self.x.drawer = None;
        if self.narrow {
            self.pane = Pane::List;
            self.sidebar_open = false;
        }
        Task::future(async {
            tokio::time::sleep(Duration::from_millis(30)).await;
            cosmic::Action::App(Message::FocusSearch)
        })
    }

    /// Gives the search box the keyboard with what it holds selected, so that typing replaces it.
    fn focus_search(&self) -> Task<Message> {
        Task::batch([
            widget::text_input::focus(self.search_id.clone()),
            widget::text_input::select_all(self.search_id.clone()),
        ])
    }

    /// Whether a search has results and its box has the keyboard.
    fn searching(&self) -> bool {
        self.keyboard == Keyboard::Search
            && self.x.caret.is_none()
            && !self.query.trim().is_empty()
            && self.dialog().is_none()
    }

    /// Enter or Down in the search box: the first result, and the keyboard goes to the list.
    fn open_first_result(&mut self, show: bool) -> Task<Message> {
        let Some(first) = self.listed().into_iter().next() else {
            return Task::none();
        };
        self.select(&first);
        if show {
            self.show_editor();
        }
        self.focus_list()
    }

    pub fn keybinds_ref(&self) -> &HashMap<KeyBind, MenuAction> {
        &self.keybinds
    }

    pub fn core_ref(&self) -> &Core {
        &self.core
    }

    pub(crate) fn folder_missing(&self) -> bool {
        self.missing
    }

    /// Whether typed text waits for the missing folder.
    pub(crate) fn text_kept(&self) -> bool {
        self.x.text_kept
    }

    /// Notices that the notes folder has gone, or that another one is in its place. While the folder is simply gone
    /// and text waits to be saved, the window keeps showing it, with the line that says why. Another folder is not
    /// written to until the person says so, so the text is put aside first. Returns whether the folder is now said
    /// to be missing.
    fn look_for_folder(&mut self) -> bool {
        if self.vault.is_there() {
            return false;
        }
        let swapped = self.vault.root().is_dir();
        let kept = if swapped {
            self.keep_unsaved()
        } else {
            self.save_state() == SaveState::Saved
        };
        if !kept {
            return false;
        }
        self.x.folder_before = self.vault.folder_id().filter(|_| swapped);
        warning!("notes-folder-missing", "the notes folder is missing");
        let root = self.vault.root().to_path_buf();
        self.x.text_kept = unsaved::has_kept(&root);
        self.x.notes_before = self
            .vault
            .list(&Scope::All)
            .iter()
            .map(|n| (n.rel.clone(), n.body().to_string()))
            .collect();
        self.missing = true;
        self.watcher = None;
        self.vault = Vault::absent(&root);
        self.desk.clear();
        self.popup = None;
        self.x.folder_edit = None;
        self.x.moving = None;
        self.x.menu = None;
        self.s = SyncUi::default();
        self.nav = Nav::All;
        self.query.clear();
        self.refresh_list();
        true
    }

    /// Opens the missing folder once it is there. Unless the person asked, a folder that took the place of the
    /// open one is left alone until that one is back.
    fn retry_folder(&mut self, asked: bool) -> Task<Message> {
        let root = self.vault.root().to_path_buf();
        let wanted = self.x.folder_before.filter(|_| !asked);
        // A drive that is mounted again can give the same folder another number.
        if wanted.is_some_and(|id| Vault::id_of(&root) != Some(id))
            && !unsaved::same_notes(&root, &self.x.notes_before)
        {
            return Task::none();
        }
        if self.missing && self.open_folder_at(&root) {
            info!("notes-folder-back", "The notes folder is back");
            return self.sync_init();
        }
        Task::none()
    }

    pub fn vault(&self) -> &Vault {
        &self.vault
    }

    pub fn open_rel(&self) -> Option<&str> {
        self.desk.get().map(|o| o.rel.as_str())
    }

    /// The text of the open note.
    pub fn open_text(&self) -> Option<&NoteText> {
        self.desk.get().map(|o| &o.text)
    }

    /// How far the open note is scrolled where it is drawn.
    pub(crate) fn open_place(&self) -> crate::keep_place::Place {
        self.open_rel()
            .map(|rel| self.desk.place(rel))
            .unwrap_or_default()
    }

    pub fn open_content(&self) -> Option<&Content> {
        Some(&self.desk.get()?.text.two()?.content)
    }

    pub fn open_pinned(&self) -> bool {
        self.desk.get().is_some_and(|o| o.doc.pinned())
    }

    pub fn save_state(&self) -> SaveState {
        if self.desk.unsaved().next().is_some() {
            SaveState::Failed
        } else if self.desk.get().is_some_and(|o| o.dirty) {
            SaveState::Unsaved
        } else {
            SaveState::Saved
        }
    }

    /// Checked and total checklist items of the open note, from what is in the editor now.
    pub fn open_checklist(&self) -> markdown::Checklist {
        self.desk
            .get()
            .map(|o| o.text.checklist())
            .unwrap_or_default()
    }

    pub fn open_modified(&self) -> Option<DateTime<Local>> {
        let o = self.desk.get()?;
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
        self.list_seq += 1;
        let vault = &self.vault;
        self.desk.forget_gone(|rel| vault.note(rel).is_some());
        self.now = Local::now();
        self.x.trash_count = self.vault.trash_count();
        let copies: Vec<String> = self.conflict_copies().map(str::to_string).collect();
        if self.query.trim().is_empty() {
            self.hits.clear();
            let scope = self.scope();
            let mine = self.sort_listed(&scope);
            let mut notes = self.vault.list(&scope);
            let notes: Vec<_> = match &mine {
                Some(mine) => {
                    let listed = |rel: &String| {
                        let note = self.vault.note(rel)?;
                        (!copies.contains(rel)).then_some(note)
                    };
                    mine.iter().filter_map(listed).collect()
                }
                None => {
                    notes.retain(|n| !copies.contains(&n.rel));
                    notes
                }
            };
            self.rows = match &mine {
                Some(_) => listing::own_rows(&notes),
                None => listing::rows(&notes, self.now),
            };
            if self.nav == Nav::All {
                let gone: Vec<Row> = self
                    .desk
                    .unsaved()
                    .filter(|o| self.vault.note(&o.rel).is_none())
                    .map(|o| Row::Note(o.rel.clone()))
                    .collect();
                self.rows.splice(0..0, gone);
            }
        } else {
            self.hits = self.vault.search(&self.query);
            self.hits.retain(|h| !copies.contains(&h.rel));
            self.rows = self.hits.iter().map(|h| Row::Note(h.rel.clone())).collect();
        }
    }

    /// A number that changes with everything the rows of the list show.
    pub(crate) fn list_key(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        // The rows, what was found and the time are read when the list is refreshed.
        (self.vault.revision(), self.list_seq, self.h24).hash(&mut h);
        self.x.cards.changes.hash(&mut h);
        (self.config.cards, self.x.card_pictures.changes).hash(&mut h);
        (self.open_rel(), &self.nav, self.query.trim().is_empty()).hash(&mut h);
        for o in self.desk.unsaved() {
            o.rel.hash(&mut h);
        }
        for c in &self.s.conflicts {
            c.path.hash(&mut h);
        }
        if self.s.status.is_some() {
            self.s.pending.hash(&mut h);
        }
        let look = (cosmic::theme::spacing(), cosmic::font::default());
        format!("{look:?}").hash(&mut h);
        h.finish()
    }

    /// The notes of the list, top to bottom.
    pub(super) fn listed(&self) -> Vec<String> {
        self.rows
            .iter()
            .filter_map(|r| match r {
                Row::Note(n) => Some(n.clone()),
                _ => None,
            })
            .collect()
    }

    /// Where the open note stands in the list.
    pub(super) fn place_of_open(&self) -> Option<usize> {
        let open = self.open_rel()?;
        self.listed().iter().position(|n| n == open)
    }

    /// The files holding the other version of a note whose clash is not settled. They are compared in Conflicts
    /// and stay out of the note lists until then.
    pub(crate) fn conflict_copies(&self) -> impl Iterator<Item = &str> {
        self.s
            .conflicts
            .iter()
            .filter_map(|c| c.copy.as_deref())
            .filter(|c| self.vault.note(c).is_some())
    }

    fn select_first_if_none_visible(&mut self) {
        self.select_near(None);
    }

    /// Opens another note when the open one is not in the list: the one that now stands at `place`, else the first.
    pub(super) fn select_near(&mut self, place: Option<usize>) {
        if matches!(self.nav, Nav::Trash | Nav::Conflicts) {
            return;
        }
        if self.place_of_open().is_none() {
            let notes = self.listed();
            let at = place.unwrap_or(0).min(notes.len().saturating_sub(1));
            match notes.get(at).cloned() {
                Some(rel) => self.open_note(&rel),
                None => {
                    self.name_left();
                    self.desk.put(None);
                }
            }
        }
    }

    fn open_note(&mut self, rel: &str) {
        if self.open_rel() != Some(rel) {
            self.name_left();
        }
        self.popup = None;
        if !self.desk.bring_back(rel) {
            match self.vault.read(rel) {
                Ok(text) => {
                    debug!("notes", "note opened, {} bytes", text.len());
                    if !self.desk.wake(rel, &text) {
                        self.desk.put(Some(Open::new(rel, text, self.look())));
                    }
                }
                Err(_) => {
                    warning!("read-failed", "a note could not be read");
                    self.desk.put(None);
                    return;
                }
            }
        }
        // A note that was left in the one view comes back in the one that is chosen now.
        if let Some(o) = self.desk.get_mut().filter(|o| o.text.one().is_some()) {
            o.text.show_markdown(self.markdown);
        }
        self.x.cards.retry();
        self.load_images();
    }

    /// A narrow window shows one pane at a time: this puts the editor in view.
    pub(super) fn show_editor(&mut self) {
        if self.keyboard == Keyboard::Search {
            self.keyboard = Keyboard::List;
        }
        self.pane = Pane::Editor;
        if self.narrow {
            self.sidebar_open = false;
            self.x.drawer = None;
        }
    }

    fn new_note(&mut self) -> Task<Message> {
        if self.look_for_folder() {
            return Task::none();
        }
        self.save_now();
        self.name_left();
        self.drop_blank_untitled();
        let folder = self.chosen_folder();
        match self.vault.create(&folder, "") {
            Ok(rel) => {
                self.desk.made(&rel);
                self.query.clear();
                if matches!(self.nav, Nav::Trash | Nav::Conflicts) {
                    self.nav = Nav::All;
                }
                self.refresh_list();
                self.open_note(&rel);
                self.show_editor();
                self.focus_editor_soon()
            }
            Err(e) => self.say_refused(&unsaved::Why::of(&e)),
        }
    }

    /// Gives the editor the keyboard, now and once more after it has been drawn: a pane that was not in view takes
    /// no focus before that.
    fn focus_editor_soon(&mut self) -> Task<Message> {
        self.keyboard = Keyboard::Note;
        Task::batch([
            widget::text_input::focus(self.editor_id.clone()),
            Task::future(async {
                tokio::time::sleep(Duration::from_millis(60)).await;
                cosmic::Action::App(Message::FocusEditor)
            }),
        ])
    }

    /// An `Untitled` note that was never typed into is removed when the user moves on.
    /// The window is closed: everything is written.
    fn finish(&mut self) {
        self.popup = None;
        self.keep_unsaved();
        self.name_left();
        self.drop_blank_untitled();
        self.finish_removal(None);
        self.save_cards();
    }

    /// A note that was made in this run and never written in goes without a trace when it is left. One that was emptied
    /// stays.
    fn drop_blank_untitled(&mut self) {
        self.desk.see_text();
        let Some(o) = self.desk.get() else { return };
        if self.desk.never_written() && self.vault.remove_if_blank(&o.rel) {
            self.desk.take();
            self.refresh_list();
        }
    }

    fn schedule_save(&mut self) -> Task<Message> {
        // Ctrl+Z is for the text again once it has been changed.
        self.x.last = None;
        self.save_gen += 1;
        let gen_ = self.save_gen;
        Task::future(async move {
            tokio::time::sleep(AUTOSAVE_AFTER).await;
            cosmic::Action::App(Message::Autosave(gen_))
        })
    }

    /// How notes are opened now.
    fn look(&self) -> Look {
        Look {
            one_page: self.config.new_editor,
            markdown: self.markdown,
        }
    }

    /// Changes the text of the open note, and saves it soon if `f` says that it did. Every edit goes through here.
    pub(super) fn change(&mut self, f: impl FnOnce(&mut NoteText) -> bool) -> Task<Message> {
        let Some(o) = self.desk.get_mut() else {
            return Task::none();
        };
        if !f(&mut o.text) {
            return Task::none();
        }
        o.dirty = true;
        self.follow_card_offer();
        self.schedule_save()
    }

    /// Makes the cursor's line a checklist item, or takes its box away, and leaves the keyboard in the text.
    fn checklist_item(&mut self) -> Task<Message> {
        let save = self.change(NoteText::checklist_command);
        self.popup = None;
        Task::batch([save, self.focus_editor()])
    }

    /// Files changed under the vault: update the index, the list, and the editor if its note changed outside.
    fn on_fs(&mut self, paths: Vec<PathBuf>) -> Task<Message> {
        let mut changed: Vec<String> = Vec::new();
        // Events from a folder that is not the one opened say nothing about its notes.
        if !self.vault.is_there() {
            self.look_for_folder();
            return Task::none();
        }
        let order = self.vault.root().join(notes_core::order::FILE);
        let reordered = self.config.my_order && paths.contains(&order);
        let were = self.bodies_at(&paths);
        for p in &paths {
            changed.extend(self.vault.sync_path(p));
        }
        self.follow_moves(&were, &changed);
        if self.look_for_folder() {
            return Task::none();
        }
        if changed.is_empty() {
            if reordered {
                self.refresh_list();
            }
            return Task::none();
        }
        debug!("notes", "{} notes changed outside", changed.len());
        if let Some(o) = self.desk.get_mut()
            && changed.contains(&o.rel)
            && !o.dirty
        {
            if self.vault.note(&o.rel).is_some() {
                if let Ok(text) = self.vault.read(&o.rel)
                    && text != o.on_disk
                {
                    // It names a place in the text that goes.
                    self.popup = None;
                    o.take_over(text);
                }
            } else {
                self.desk.put(None);
                if self.cards_view() {
                    self.pane = Pane::List;
                }
            }
        }
        self.load_images();
        self.refresh_list();
        // A note being written stays in the editor when its file goes.
        if !self.desk.get().is_some_and(|o| o.dirty) {
            self.select_first_if_none_visible();
        }
        Task::none()
    }
}

/// When the desktop goes away the window ends without being closed.
impl Drop for App {
    fn drop(&mut self) {
        self.keep_unsaved();
    }
}
