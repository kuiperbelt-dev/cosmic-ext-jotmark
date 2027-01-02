//! The new editor's widgets: the text, the row of buttons over it, its menus and the dialog for a link.

use cosmic::iced::{Alignment, Padding};
use cosmic::widget::menu::Item;
use cosmic::widget::{button, column, container, icon, row, text, text_input};
use cosmic::{Application, Element, theme};
use cosmic_ext_markdown::{
    Action, Binding, Command, EditKind, Editor, Embedded, KeyPress, Line, LineKind, Status,
};

use crate::app::{App, MenuAction, Message, PageMsg, starts_on};
use crate::fl;
use crate::keymap::{self, Does, EditorKey, PopupKey};
use crate::text::{Drawn, OnePage, drawn};
use crate::{card_view, rich};

/// Room for the scroll bar.
const BAR: f32 = 12.0;

impl MenuAction {
    /// The words for what only the new editor does.
    pub fn label(self) -> String {
        match self {
            MenuAction::Format(c) => match c {
                Command::Bold => fl!("format-bold"),
                Command::Italic => fl!("format-italic"),
                Command::Strikethrough => fl!("format-strikethrough"),
                Command::Code => fl!("format-code"),
                Command::Link => fl!("format-link"),
                Command::Heading1 => fl!("format-heading1"),
                Command::Heading2 => fl!("format-heading2"),
                Command::Heading3 => fl!("format-heading3"),
                Command::BulletList => fl!("format-bullet-list"),
                Command::NumberedList => fl!("format-numbered-list"),
                Command::CheckList => fl!("checklist"),
                Command::Quote => fl!("format-quote"),
                Command::Indent => fl!("format-indent"),
                Command::Outdent => fl!("format-outdent"),
                Command::AddRow => fl!("table-add-row"),
                Command::AddColumn => fl!("table-add-column"),
                Command::DeleteRow => fl!("table-delete-row"),
                Command::DeleteColumn => fl!("table-delete-column"),
                Command::InsertTable => fl!("table-insert"),
            },
            MenuAction::Cut => fl!("cut"),
            MenuAction::Copy => fl!("copy"),
            MenuAction::CopyMarkdown => fl!("copy-markdown"),
            MenuAction::PasteCard => fl!("paste-as-card"),
            MenuAction::SelectAll => fl!("select-all"),
            _ => String::new(),
        }
    }
}

/// Room between two lines, as in the drawn note: little in a list, more before a heading. An empty line has its own.
fn gaps(above: &Line, below: &Line) -> f32 {
    let blank = |l: &Line| l.kind() == LineKind::Text && l.text().trim().is_empty();
    let sp = theme::spacing();
    match (above.kind(), below.kind()) {
        _ if blank(above) || blank(below) => 0.0,
        (LineKind::Item(_), LineKind::Item(_)) => sp.space_xxxs.into(),
        (_, LineKind::Heading(_)) => sp.space_m.into(),
        _ => sp.space_xs.into(),
    }
}

/// What a key does while the text has the keyboard. The keys of the menus are for the window, which sees them too.
fn on_key(press: KeyPress, popup_open: bool) -> Option<Binding<Message>> {
    if !matches!(press.status, Status::Focused { .. }) {
        return None;
    }
    let (key, mods) = (&press.key, press.modifiers);
    if popup_open
        && let Some(Does::Popup(k)) = keymap::find(key, mods, |d| matches!(d, Does::Popup(_)))
    {
        return Some(Binding::Custom(match k {
            PopupKey::Up => Message::PopupStep(false),
            PopupKey::Down => Message::PopupStep(true),
            PopupKey::Accept => Message::PopupAccept,
            PopupKey::Close => Message::PopupClose,
        }));
    }
    let check = |d| d == Does::Editor(EditorKey::ToggleCheck);
    if keymap::find(key, mods, check).is_some() {
        return Some(Binding::Custom(Message::ToggleCheck));
    }
    if keymap::menu_action(key, &press.physical_key, mods).is_some() {
        return Some(Binding::Sequence(Vec::new()));
    }
    match keymap::writing_action(key, &press.physical_key, mods) {
        Some(MenuAction::Format(c)) => Some(Binding::Action(Action::Format(c))),
        Some(MenuAction::CopyMarkdown) => Some(Binding::CopySource),
        _ => Binding::from_key_press(press),
    }
}

fn element<'a>(app: &'a App, e: &Embedded, live: bool) -> Element<'a, Message> {
    let id = e.id;
    match drawn(&e.text) {
        Some(Drawn::Picture { target, alt, width }) => {
            let image = app.x.images.get(&target);
            let on_size = move |width| Message::Page(PageMsg::SizePicture(id, width));
            let (on_size, out) = (live.then_some(on_size), app.things(live).out);
            // The text selects from the picture until the drag starts. Nothing stays selected, so that the next key typed
            // does not replace the picture.
            let unselect = Message::Page(PageMsg::Do(Action::ClearSelection));
            rich::picture(image, &alt, width, on_size, &target, out, Some(unselect))
        }
        Some(Drawn::Card { link, title }) => card_view::view(&link, &title, None, app.things(live)),
        None => text::body(e.text.clone()).into(),
    }
}

/// A note's text as it looks in every window.
pub fn written<M: Clone + 'static>(note: &OnePage) -> Editor<'_, M> {
    let editor = Editor::new(&note.content)
        .padding(Padding::ZERO.right(BAR))
        .first_line_is_title(true);
    if note.content.document().is_as_text() {
        editor
    } else {
        editor.gaps(gaps)
    }
}

fn plain<'a>(app: &'a App, note: &'a OnePage, live: bool) -> Editor<'a, Message> {
    written(note)
        .on_link(|l| Message::Page(PageMsg::Open(l.into())))
        .embed(move |e| element(app, &e, live))
}

/// The open note.
pub fn editor<'a>(app: &'a App, note: &'a OnePage) -> Element<'a, Message> {
    let popup_open = app.popup().is_some_and(|p| !p.choices.is_empty());
    let dialog = app.dialog().is_some();
    // It lies over everything in the window.
    let bubble = !(popup_open || dialog || app.x.drawer.is_some() || app.x.menu.is_some());
    let words = |w: String| if bubble { w } else { String::new() };
    let editor = plain(app, note, true);
    let editor = if app.card_open() {
        editor
            .height(cosmic::iced::Length::Shrink)
            .min_height(crate::note_cards::LARGE_LEAST)
    } else {
        editor
    };
    editor
        .id(app.editor_id.clone())
        .on_action(|a| Message::Page(PageMsg::Do(a)))
        .on_caret(|at| Message::Page(PageMsg::Caret(at)))
        .on_copy(|clip| Message::Page(PageMsg::Copied(clip)))
        .on_paste(Message::Page(PageMsg::Paste))
        .on_edit_link(|l| Message::Page(PageMsg::EditLink(l)))
        .link_bubble(words(fl!("link-open")), words(fl!("link-edit")))
        .key_binding(move |press| on_key(press, popup_open))
        // The keyboard stays with what is behind a dialog.
        .read_only(dialog)
        .into()
}

/// A note that can only be read.
pub fn read_only<'a>(app: &'a App, note: &'a OnePage) -> Element<'a, Message> {
    plain(app, note, false)
        .on_action(|a| Message::Page(PageMsg::Deleted(a)))
        .read_only(true)
        .into()
}

fn own_icon(svg: &'static [u8]) -> icon::Handle {
    icon::from_svg_bytes(svg).symbolic(true)
}

fn command_icon(c: Command) -> icon::Handle {
    let named = |name: &str| icon::from_name(name).handle();
    match c {
        Command::Italic => named("format-text-italic-symbolic"),
        Command::Strikethrough => named("format-text-strikethrough-symbolic"),
        Command::Indent => named("format-indent-more-symbolic"),
        Command::Outdent => named("format-indent-less-symbolic"),
        // No icon theme of the desktop has these, or they stand for something else in this window.
        Command::Heading1 | Command::Heading2 | Command::Heading3 => {
            own_icon(include_bytes!("../res/icons/heading-symbolic.svg"))
        }
        Command::BulletList => own_icon(include_bytes!("../res/icons/bullet-list-symbolic.svg")),
        Command::NumberedList => {
            own_icon(include_bytes!("../res/icons/numbered-list-symbolic.svg"))
        }
        Command::Quote => own_icon(include_bytes!("../res/icons/quote-symbolic.svg")),
        Command::Link => own_icon(include_bytes!("../res/icons/web-link-symbolic.svg")),
        _ => named("format-text-bold-symbolic"),
    }
}

/// The commands that have a button, those that a narrow pane leaves out last. The check list has one in the row above.
const BUTTONS: [Command; 10] = [
    Command::Bold,
    Command::Italic,
    Command::Heading2,
    Command::BulletList,
    Command::NumberedList,
    Command::Link,
    Command::Strikethrough,
    Command::Quote,
    Command::Outdent,
    Command::Indent,
];

/// How many buttons `pitch` apart fit in `room`.
fn fitting(room: f32, pitch: f32) -> usize {
    ((room / pitch).max(0.0) as usize).min(BUTTONS.len())
}

pub fn format_bar<'a>(app: &App, note: &OnePage) -> Element<'a, Message> {
    let sp = theme::spacing();
    let formats = note.formats();
    let placed = note.is_placed();
    let side = if app.narrow { sp.space_xxs } else { sp.space_s };
    let pane = if app.narrow {
        app.room()
    } else {
        app.editor_width()
    };
    let pitch = 16.0 + 2.0 * f32::from(sp.space_xxs) + f32::from(sp.space_xxxs);
    let count = fitting(pane - 2.0 * f32::from(side), pitch);
    let mut all = row::with_capacity(count)
        .spacing(sp.space_xxxs)
        .align_y(Alignment::Center);
    for c in BUTTONS.into_iter().take(count) {
        let action = MenuAction::Format(c);
        let on = placed && formats.is_on(c);
        let can = !placed || formats.can(c);
        all = all.push(
            button::icon(command_icon(c))
                .class(crate::view::lit(on))
                .tooltip(action.label())
                .on_press_maybe(can.then_some(Message::Menu(action))),
        );
    }
    container(all).padding([0, side, sp.space_xxs, side]).into()
}

fn entry(action: MenuAction, can: bool) -> Item<MenuAction, String> {
    if can {
        Item::Button(action.label(), None, action)
    } else {
        Item::ButtonDisabled(action.label(), None, action)
    }
}

/// "Paste as Card", gray until the clipboard has something an app makes a card of.
pub fn paste_card_entry(app: &App) -> Item<MenuAction, String> {
    let note = app.open_rel().is_some() && !app.trash_or_conflicts();
    entry(MenuAction::PasteCard, note)
}

/// The entries of the Edit menu for the clipboard, with a line below them.
pub fn clipboard_menu(app: &App) -> Vec<Item<MenuAction, String>> {
    let note = app.page();
    let selected = note.is_some_and(|n| n.content.document().selection().is_some());
    // With no note open a paste begins one.
    let paste = if note.is_some() || (app.open_rel().is_none() && !app.trash_or_conflicts()) {
        Item::Button(fl!("paste"), None, MenuAction::Paste)
    } else {
        Item::ButtonDisabled(fl!("paste"), None, MenuAction::Paste)
    };
    vec![
        entry(MenuAction::Cut, selected),
        entry(MenuAction::Copy, selected),
        entry(MenuAction::CopyMarkdown, selected),
        paste,
        paste_card_entry(app),
        entry(MenuAction::SelectAll, note.is_some() && app.works_in_note()),
        Item::Divider,
    ]
}

pub fn format_menu(app: &App) -> Vec<Item<MenuAction, String>> {
    let note = app.page();
    let mut all = Vec::with_capacity(Command::TEXT.len() + 5);
    for &c in Command::TEXT {
        if matches!(c, Command::Heading1 | Command::BulletList | Command::Indent) {
            all.push(Item::Divider);
        }
        // It is the same as with the other editor, with its key.
        let action = if c == Command::CheckList {
            MenuAction::Checklist
        } else {
            MenuAction::Format(c)
        };
        let label = MenuAction::Format(c).label();
        let (can, on) = note.map_or((false, false), |n| {
            let formats = n.formats();
            let placed = n.is_placed();
            (!placed || formats.can(c), placed && formats.is_on(c))
        });
        all.push(if !can {
            Item::ButtonDisabled(label, None, action)
        } else if matches!(c, Command::Indent | Command::Outdent | Command::Link) {
            Item::Button(label, None, action)
        } else {
            Item::CheckBox(label, None, on, action)
        });
    }
    // Before the note was clicked, a new table goes to its end.
    let can = |c| {
        let new = c == Command::InsertTable;
        note.is_some_and(|n| n.formats().can(c) || (new && !n.is_placed()))
    };
    let table = Command::TABLE.iter();
    let table = table.map(|c| entry(MenuAction::Format(*c), can(*c)));
    all.push(Item::Divider);
    all.push(Item::Folder(fl!("table"), table.collect()));
    all
}

pub fn link_dialog(app: &App) -> Option<Element<'_, Message>> {
    let form = app.x.link.as_ref()?;
    let send = |m: PageMsg| Message::Page(m);
    let title = match form.link.kind {
        EditKind::New => fl!("link-add-title"),
        EditKind::Web | EditKind::Note => fl!("link-edit-title"),
    };
    let leads_to = match form.link.kind {
        EditKind::Note => fl!("link-note"),
        EditKind::Web | EditKind::New => fl!("link-address"),
    };
    // The line is there with nothing on it, so an error moves nothing.
    let error = if form.failed {
        fl!("link-failed")
    } else {
        " ".to_string()
    };
    let fields = column::with_capacity(3)
        .spacing(theme::spacing().space_xs)
        .push(
            text_input("", form.label.as_str())
                .label(fl!("link-text"))
                .id(app.x.link_text_id.clone())
                .on_input(move |t| send(PageMsg::LinkText(t)))
                .on_submit(move |_| send(PageMsg::LinkSave)),
        )
        .push(
            text_input("", form.address.as_str())
                .label(leads_to)
                .id(app.x.link_address_id.clone())
                .on_input(move |t| send(PageMsg::LinkAddress(t)))
                .on_submit(move |_| send(PageMsg::LinkSave)),
        )
        .push(text::caption(error).class(theme::Text::Custom(|t| {
            cosmic::iced::widget::text::Style {
                color: Some(t.cosmic().destructive_text_color().into()),
                ..Default::default()
            }
        })));
    Some(
        cosmic::widget::dialog()
            .title(title)
            .control(fields)
            .primary_action(starts_on(
                button::suggested(fl!("link-save")).on_press(send(PageMsg::LinkSave)),
            ))
            .secondary_action(button::standard(fl!("cancel")).on_press(send(PageMsg::LinkCancel)))
            .into(),
    )
}
