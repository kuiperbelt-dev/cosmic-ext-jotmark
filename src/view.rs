//! The widgets: header, sidebar, note list and editor, built from `App`'s state.

use cosmic::iced::advanced::text::{Ellipsize, EllipsizeHeightLimit};
use cosmic::iced::alignment::Vertical;
use cosmic::iced::clipboard::dnd::DndAction;
use cosmic::iced::core::text::Wrapping;
use cosmic::iced::widget::text_editor::{Binding, KeyPress, Status};
use cosmic::iced::{Alignment, Length};
use cosmic::widget::menu::{Item, ItemHeight, ItemWidth};
use cosmic::widget::{self, button, column, container, icon, row, text};
use cosmic::{Element, theme};
use cosmic_ext_parts::named::alone;
use cosmic_ext_parts::transfer::{self, Wants};
use cosmic_ext_parts::{drawer, empty, search, sidebar};
use notes_core::Group;

use crate::app::{App, Drawer, FolderMsg, MenuAction, MenuTarget, Message, Nav, NoteOut, Pane};
use crate::caret::{CaretProbe, popup_place};
use crate::fl;
use crate::highlight::{self, MarkdownHighlighter};
use crate::keymap::{self, Does, EditorKey, PopupKey};
use crate::listing::{self, Heading, Row, Stamp};
use crate::rich;

pub const SIDEBAR_W: f32 = 220.0;
pub const LIST_W: f32 = 290.0;
/// The narrowest editor the sidebar or the drawer may leave.
pub(crate) const EDITOR_MIN: f32 = 360.0;
/// The editor's text column never gets wider than this.
const TEXT_W: f32 = 680.0;

pub(crate) fn muted(t: &cosmic::Theme) -> cosmic::iced::widget::text::Style {
    cosmic::iced::widget::text::Style {
        color: Some(t.cosmic().palette.neutral_8.into()),
        ..Default::default()
    }
}

pub(crate) fn one_line<'a>(t: widget::Text<'a, cosmic::Theme>) -> widget::Text<'a, cosmic::Theme> {
    t.wrapping(Wrapping::None)
        .ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)))
}

// ---- header

pub fn header_start(app: &App) -> Vec<Element<'_, Message>> {
    let has_note = app.open_rel().is_some();
    // The text of a note that is only marked among the cards is out of reach.
    let has_text = has_note && !app.note_hidden();
    let text_item = |label: String, action: MenuAction| {
        if has_text {
            Item::Button(label, None, action)
        } else {
            Item::ButtonDisabled(label, None, action)
        }
    };
    let note_item = |label: String, action: MenuAction| {
        if has_note {
            Item::Button(label, None, action)
        } else {
            Item::ButtonDisabled(label, None, action)
        }
    };
    let file = vec![
        Item::Button(fl!("new-note"), None, MenuAction::NewNote),
        Item::Button(fl!("new-folder"), None, MenuAction::NewFolder),
        Item::Button(fl!("quick-note"), None, MenuAction::QuickNote),
        Item::Button(fl!("import-keep"), None, MenuAction::ImportKeep),
        Item::Divider,
        Item::Button(fl!("quit"), None, MenuAction::Quit),
    ];
    let history_item = |label: String, on: bool, action: MenuAction| {
        if on {
            Item::Button(label, None, action)
        } else {
            Item::ButtonDisabled(label, None, action)
        }
    };
    let in_folder = !app.chosen_folder().is_empty();
    let folder_item = |label: String, action: MenuAction| {
        if in_folder {
            Item::Button(label, None, action)
        } else {
            Item::ButtonDisabled(label, None, action)
        }
    };
    let mut edit = vec![
        history_item(fl!("undo"), app.can_undo(), MenuAction::Undo),
        history_item(fl!("redo"), app.can_redo(), MenuAction::Redo),
        Item::Divider,
        text_item(fl!("insert-link"), MenuAction::InsertLink),
        text_item(fl!("insert-image"), MenuAction::InsertImage),
        text_item(fl!("checklist"), MenuAction::Checklist),
        text_item(fl!("menu-tags"), MenuAction::Tags),
        text_item(fl!("menu-color"), MenuAction::Color),
        note_item(fl!("pin"), MenuAction::Pin),
        note_item(fl!("menu-rename"), MenuAction::Rename),
        note_item(fl!("move-to"), MenuAction::MoveNote),
        note_item(fl!("delete-note"), MenuAction::DeleteNote),
        Item::Divider,
        folder_item(fl!("folder-rename"), MenuAction::RenameFolder),
        folder_item(fl!("folder-move"), MenuAction::MoveFolder),
        folder_item(fl!("folder-delete"), MenuAction::DeleteFolder),
        Item::Divider,
        Item::Button(fl!("find"), None, MenuAction::Find),
    ];
    let mut trees = vec![(fl!("menu-file"), file)];
    if app.new_editor() {
        // The checklist is in the Format menu.
        edit.retain(|e| {
            !matches!(
                e,
                Item::Button(_, _, MenuAction::Checklist)
                    | Item::ButtonDisabled(_, _, MenuAction::Checklist)
            )
        });
        edit.splice(3..3, crate::page_view::clipboard_menu(app));
        trees.push((fl!("menu-edit"), edit));
        trees.push((fl!("menu-format"), crate::page_view::format_menu(app)));
    } else {
        edit.splice(
            3..3,
            [crate::page_view::paste_card_entry(app), Item::Divider],
        );
        trees.push((fl!("menu-edit"), edit));
    }
    trees.push((
        fl!("menu-view"),
        view_menu(
            app.new_editor(),
            has_text,
            app.source_mode(),
            app.sidebar_open,
            (app.cards_shown_chosen(), app.mine_chosen()),
        ),
    ));
    vec![
        widget::nav_bar_toggle()
            .active(app.sidebar_open)
            .on_toggle(Message::ToggleSidebar)
            .into(),
        widget::responsive_menu_bar()
            .item_height(ItemHeight::Dynamic(40))
            .item_width(ItemWidth::Uniform(280))
            .into_element(
                app.core_ref(),
                app.keybinds_ref(),
                app.menus.id(),
                Message::Surface,
                trees,
            ),
    ]
}

pub(crate) fn view_menu(
    new_editor: bool,
    has_note: bool,
    markdown_on: bool,
    sidebar_on: bool,
    (cards_on, my_order): (bool, bool),
) -> Vec<Item<MenuAction, String>> {
    let view = |label, on, action| {
        if has_note {
            Item::CheckBox(label, None, on, action)
        } else {
            Item::ButtonDisabled(label, None, action)
        }
    };
    // The new editor has two views of a note, and the menu names both.
    let formatted = new_editor.then(|| {
        view(
            fl!("view-formatted"),
            !markdown_on,
            MenuAction::ShowFormatted,
        )
    });
    let mut all: Vec<_> = formatted.into_iter().collect();
    all.extend([
        view(fl!("markdown"), markdown_on, MenuAction::ToggleMarkdown),
        Item::Divider,
        Item::CheckBox(fl!("layout-list"), None, !cards_on, MenuAction::ListView),
        Item::CheckBox(fl!("layout-cards"), None, cards_on, MenuAction::CardsView),
        Item::Divider,
        Item::CheckBox(
            fl!("order-newest"),
            None,
            !my_order,
            MenuAction::NewestFirst,
        ),
        Item::CheckBox(fl!("order-mine"), None, my_order, MenuAction::MyOrder),
        Item::Divider,
        Item::CheckBox(
            fl!("toggle-sidebar"),
            None,
            sidebar_on,
            MenuAction::ToggleSidebar,
        ),
        Item::Divider,
        Item::Button(fl!("settings"), None, MenuAction::Settings),
        Item::Button(fl!("menu-shortcuts"), None, MenuAction::Shortcuts),
        Item::Divider,
        Item::Button(
            fl!("about", app = crate::DISPLAY_NAME),
            None,
            MenuAction::About,
        ),
    ]);
    all
}

/// The search box in the form the window has room for.
fn search_box(app: &App, form: search::Form) -> Element<'_, Message> {
    search::field(
        form,
        app.search_id.clone(),
        fl!("search-placeholder"),
        app.query.as_str(),
        Message::Search,
        Message::SearchClear,
    )
}

pub fn header_center(app: &App) -> Vec<Element<'_, Message>> {
    match app.search_form() {
        form @ search::Form::Header(_) => vec![search_box(app, form)],
        search::Form::Button | search::Form::Line => Vec::new(),
    }
}

/// The right end of the header: the magnifier of a narrow window.
pub fn header_end(app: &App) -> Vec<Element<'static, Message>> {
    let mut v = Vec::with_capacity(1);
    // It stays while the box is open, so the header keeps its places. Over a note the back button's pane has no list
    // to search, and the menus need the room.
    let narrow = !matches!(app.search_form(), search::Form::Header(_));
    if narrow && !(app.narrow && app.pane == Pane::Editor) {
        v.push(search::magnifier(
            fl!("search-tip"),
            Message::Menu(MenuAction::Find),
        ));
    }
    v
}

// ---- layout

/// Whether the sidebar stands beside the panes: an open drawer beside them may leave it no room.
pub(crate) fn sidebar_fits(open: bool, window_w: f32, room: f32) -> bool {
    open && (room >= window_w || room >= SIDEBAR_W + LIST_W + EDITOR_MIN)
}

/// A notes folder with nothing in it: the list and the editor give way to the first step.
fn nothing_yet(app: &App) -> bool {
    app.nav == Nav::All
        && app.query.trim().is_empty()
        && app.open_rel().is_none()
        && app.vault().is_empty()
        && app.not_saved_line().is_none()
}

fn first_note_page(app: &App) -> Element<'_, Message> {
    let mut col = column::with_capacity(2);
    if app.offers_quick_key() {
        col = col.push(crate::panels::quick_key_offer());
    }
    let page = col
        .push(empty_list(app))
        .width(Length::Fill)
        .height(Length::Fill);
    takes_drops(app, page.into())
}

/// In place of the notes while their folder is not there.
fn missing_page(app: &App) -> Element<'_, Message> {
    let mut line = app.vault_root().display().to_string();
    if app.text_kept() {
        line = format!("{line}\n{}", fl!("unsaved-kept"));
    }
    empty::page("folder-symbolic", fl!("folder-missing"))
        .line(line)
        .buttons([
            (fl!("folder-choose"), Message::ChooseVault),
            (fl!("try-again"), Message::RetryFolder),
        ])
        .view()
}

pub fn content(app: &App) -> Element<'_, Message> {
    if app.folder_missing() {
        return missing_page(app);
    }
    let sp = theme::spacing();
    let mut r = row::with_capacity(3)
        .spacing(sp.space_xxs)
        .height(Length::Fill);
    if app.narrow {
        // One pane at a time: the folders when asked for, else the list or the note.
        r = if app.sidebar_open {
            r.push(sidebar(app))
        } else if nothing_yet(app) {
            r.push(first_note_page(app))
        } else if app.pane == Pane::Editor {
            r.push(editor_pane(app))
        } else if app.cards_view() {
            r.push(crate::note_cards::page(app))
        } else {
            r.push(
                container(note_list(app))
                    .width(Length::Fill)
                    .height(Length::Fill),
            )
        };
    } else {
        if app.sidebar_shown() {
            r = r.push(
                container(sidebar(app))
                    .width(Length::Fixed(SIDEBAR_W))
                    .height(Length::Fill),
            );
        }
        r = if nothing_yet(app) {
            r.push(first_note_page(app))
        } else if app.cards_view() {
            r.push(crate::note_cards::page(app))
        } else {
            r.push(
                container(note_list(app))
                    .width(Length::Fixed(LIST_W))
                    .height(Length::Fill),
            )
            .push(
                // The line stands above the note, so the sidebar and the list do not move when it comes and goes.
                column::with_capacity(2)
                    .push_maybe(app.not_saved_line().map(not_saved))
                    .push(editor_pane(app))
                    .width(Length::Fill)
                    .height(Length::Fill),
            )
        };
    }
    let form = app.search_form();
    let list_seen = !app.narrow || (!app.sidebar_open && app.pane == Pane::List);
    let line = (form == search::Form::Line && list_seen)
        .then(|| container(search_box(app, form)).padding([sp.space_xxs, sp.space_xxs]));
    // Among cards the page stays where it is in the window's tree, so it keeps its scroll place.
    let r: Element<'_, Message> = if app.card_open() {
        let note = column::with_capacity(2)
            .push_maybe(app.not_saved_line().map(not_saved))
            .push(editor_pane(app));
        crate::note_cards::large(r.into(), note.into())
    } else if app.cards_view() && !app.narrow {
        cosmic::iced::widget::stack![r].into()
    } else {
        r.into()
    };
    let col = column::with_capacity(3)
        .push_maybe(
            app.narrow
                .then(|| app.not_saved_line())
                .flatten()
                .map(not_saved),
        )
        .push_maybe(line)
        .push(r);
    container(col)
        .padding([0, sp.space_xxs, sp.space_xxs, sp.space_xxs])
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// The line that stays while text is waiting to be saved.
pub(crate) fn not_saved<'a>(line: String) -> Element<'a, Message> {
    let sp = theme::spacing();
    row::with_capacity(3)
        .spacing(sp.space_xs)
        .align_y(Alignment::Center)
        .padding([sp.space_xxs, sp.space_s])
        .push(icon::from_name("dialog-warning-symbolic").size(16))
        .push(text::body(line).width(Length::Fill))
        .push(button::standard(fl!("try-again")).on_press(Message::RetryAsked))
        .into()
}

// ---- sidebar

fn nav_item<'a>(
    icon_name: &'static str,
    label: String,
    count: usize,
    nav: Nav,
    current: &Nav,
    searching: bool,
) -> Element<'a, Message> {
    let open = *current == nav && !searching;
    sidebar::row(label, Message::Nav(nav))
        .icon(icon_name)
        .count(count)
        .open(open)
        .into()
}

fn sidebar(app: &App) -> Element<'_, Message> {
    let sp = theme::spacing();
    let searching = !app.query.trim().is_empty();
    let vault = app.vault();
    let mut rows: Vec<Element<'_, Message>> = Vec::with_capacity(16);
    rows.push(crate::folder_view::all_notes(app));
    if !app.s.conflicts.is_empty() {
        rows.push(nav_item(
            "dialog-warning-symbolic",
            fl!("conflicts"),
            app.s.conflicts.len(),
            Nav::Conflicts,
            &app.nav,
            searching,
        ));
    }
    rows.push(crate::folder_view::heading(app));
    rows.extend(crate::folder_view::tree(app));
    let tags = vault.tags();
    if !tags.is_empty() {
        rows.push(sidebar::heading(fl!("tags")));
        let mut chips: Vec<Element<'_, Message>> = Vec::with_capacity(tags.len());
        for (t, _) in tags {
            let nav = Nav::Tag(t.clone());
            let selected = app.nav == nav && !searching;
            let label = format!("#{t}");
            let chip = if selected {
                button::suggested(label)
            } else {
                button::standard(label)
            }
            .on_press(Message::Nav(nav));
            chips.push(chip.into());
        }
        let line = widget::flex_row(chips).spacing(sp.space_xxs);
        rows.push(container(line).padding([0, sp.space_s]).into());
    }
    rows.push(nav_item(
        "edit-delete-symbolic",
        fl!("recently-deleted"),
        app.x.trash_count,
        Nav::Trash,
        &app.nav,
        searching,
    ));
    let status = crate::sync_view::state_line(app);
    sidebar::panel(rows, Some(status), Length::Fill, false)
}

// ---- note list

fn heading_label(h: Heading) -> String {
    match h {
        Heading::Rest => String::new(),
        Heading::Pinned => fl!("pinned"),
        Heading::Group(Group::Pinned) => fl!("pinned"),
        Heading::Group(Group::Today) => fl!("group-today"),
        Heading::Group(Group::Yesterday) => fl!("group-yesterday"),
        Heading::Group(Group::Week) => fl!("group-week"),
        Heading::Group(Group::Month) => fl!("group-month"),
        Heading::Group(Group::Earlier { year, month }) => listing::month_name(year, month),
    }
}

fn list_title(app: &App) -> String {
    if !app.query.trim().is_empty() {
        return fl!("search-results");
    }
    match &app.nav {
        Nav::All => fl!("all-notes"),
        Nav::Folder(f) => f.rsplit('/').next().unwrap_or(f).to_string(),
        Nav::Tag(t) => format!("#{t}"),
        Nav::Trash => fl!("recently-deleted"),
        Nav::Conflicts => fl!("conflicts"),
    }
}

/// The height of a line of the list's title.
const TITLE_LINE: f32 = 30.0;

/// The row over the notes: where you are, the choice of layout and New.
pub(crate) fn list_head(app: &App) -> Element<'_, Message> {
    let sp = theme::spacing();
    // A list without notes offers the first one in its middle.
    let offered = app.listed_nothing() && app.query.trim().is_empty();
    let new = button::standard(fl!("new-button"))
        .leading_icon(icon::from_name("list-add-symbolic").size(16))
        .on_press_maybe((!app.folder_missing()).then_some(Message::NewNote));
    let head = row::with_capacity(3)
        .align_y(Alignment::Center)
        .spacing(sp.space_xs)
        .push(one_line(text::title4(list_title(app))).width(Length::Fill))
        .push(crate::note_cards::switches(
            app.cards_shown_chosen(),
            app.mine_chosen(),
        ))
        .push_maybe((!offered).then_some(new));
    container(head)
        .padding([0, sp.space_s])
        .center_y(Length::Fixed(TITLE_LINE + 2.0 * f32::from(sp.space_xs)))
        .into()
}

fn note_list(app: &App) -> Element<'_, Message> {
    if app.nav == Nav::Trash {
        return crate::panels::trash_list(app);
    }
    if app.nav == Nav::Conflicts {
        return crate::sync_view::conflict_list(app);
    }
    let sp = theme::spacing();
    let head = list_head(app);
    let mut top = column::with_capacity(2).spacing(sp.space_xxxs);
    if app.offers_quick_key() {
        top = top.push(crate::panels::quick_key_offer());
    }
    let below: Element<'_, Message> = if app.listed_nothing() {
        // The page stands in the middle of what is left, which a list that scrolls has no measure of.
        top.push(empty_list(app)).height(Length::Fill).into()
    } else {
        let rows = crate::kept::kept(app.list_key(), || note_rows(app));
        let list = widget::scrollable(top.push(rows))
            .id(app.list_id.clone())
            .height(Length::Fill);
        crate::sorting::area(list)
    };
    let list = column::with_capacity(2)
        .spacing(sp.space_xxxs)
        .push(head)
        .push(below);
    takes_drops(app, list.into())
}

/// The cards or the list: what another program lets go over them begins a new note.
pub fn takes_drops<'a>(app: &App, notes: Element<'a, Message>) -> Element<'a, Message> {
    // Under a large card the cards still have their place in the window, and would be asked before the card.
    let wants = if app.card_open() {
        Wants::new()
    } else {
        App::drops()
    };
    transfer::area(notes, wants, Message::NewFromDrop)
}

/// So many rows make one [`crate::kept::Stretch`].
const STRETCH: usize = 50;

/// The rows of the note list. What they read is in [`App::list_key`].
fn note_rows(app: &App) -> Element<'static, Message> {
    let sp = theme::spacing();
    let mut rows: Vec<Element<'static, Message>> = Vec::with_capacity(app.rows.len());
    for r in &app.rows {
        match r {
            Row::Heading(h) => rows.push(heading_row(*h)),
            Row::Note(rel) => {
                if let Some(e) = note_row(app, rel) {
                    // Every row is wrapped, so that selecting one does not change the shape of its widgets.
                    let mut row = container(e);
                    if app.open_rel() == Some(rel) {
                        row = row.id(app.selected_row_id.clone());
                    }
                    rows.push(row.into());
                }
            }
        }
    }
    let mut col = column::with_capacity(rows.len() / STRETCH + 1).spacing(sp.space_xxxs);
    let mut rows = rows.into_iter().peekable();
    while rows.peek().is_some() {
        let some = column::with_children(rows.by_ref().take(STRETCH)).spacing(sp.space_xxxs);
        col = col.push(crate::kept::stretch(some));
    }
    col.into()
}

/// The heading over the notes of a time, or over the pinned ones.
pub(crate) fn heading_row(h: Heading) -> Element<'static, Message> {
    let sp = theme::spacing();
    if h == Heading::Rest {
        return container(widget::divider::horizontal::default())
            .padding([sp.space_xxs, sp.space_s])
            .into();
    }
    let mut line = row::with_capacity(2)
        .spacing(sp.space_xxs)
        .align_y(Alignment::Center);
    if matches!(h, Heading::Pinned) {
        line = line.push(icon::from_name("pin-symbolic").size(12));
    }
    line = line.push(text::caption_heading(heading_label(h)).class(theme::Text::Custom(muted)));
    container(line)
        .padding([sp.space_s, sp.space_s, sp.space_xxs, sp.space_s])
        .into()
}

/// The folder a row names: none for the folder that is open, and what is below it for its subfolders. Outside a
/// folder, and in search results, the whole path.
pub(crate) fn row_folder<'a>(nav: &Nav, searching: bool, folder: &'a str) -> &'a str {
    match nav {
        Nav::Folder(open) if !searching => folder
            .strip_prefix(open.as_str())
            .map_or(folder, |below| below.trim_start_matches('/')),
        _ => folder,
    }
}

/// What an empty list says, and the next step it offers.
pub(crate) fn empty_list(app: &App) -> Element<'_, Message> {
    if !app.query.trim().is_empty() {
        return empty::page("system-search-symbolic", fl!("no-results")).view();
    }
    let new = (fl!("new-note"), Message::NewNote);
    let page = empty::page("text-x-generic-symbolic", fl!("no-notes"));
    if !app.vault().is_empty() {
        return page.buttons([new]).view();
    }
    let import = (fl!("import-keep"), Message::Menu(MenuAction::ImportKeep));
    page.buttons([new, import]).view()
}

/// A row of a list, with the theme's corners.
pub(crate) fn list_item() -> theme::Button {
    theme::Button::ListItem(theme::active().cosmic().radius_s())
}

/// What lies over the marked note.
pub(crate) fn selected_tint(t: &cosmic::Theme) -> cosmic::iced::Color {
    let mut c: cosmic::iced::Color = t.cosmic().accent.base.into();
    c.a = t.cosmic().small_widget_divider().alpha;
    c
}

pub(crate) fn row_button(selected: bool) -> theme::Button {
    use cosmic::widget::button::{Catalog, Style};
    let base = list_item;
    let tint = move |t: &cosmic::Theme, mut s: Style| {
        if selected {
            s.background = Some(cosmic::iced::Background::Color(selected_tint(t)));
        }
        s
    };
    theme::Button::Custom {
        active: Box::new(move |f, t| tint(t, t.active(f, false, &base()))),
        disabled: Box::new(move |t| t.disabled(&base())),
        hovered: Box::new(move |f, t| tint(t, t.hovered(f, false, &base()))),
        pressed: Box::new(move |f, t| tint(t, t.pressed(f, false, &base()))),
    }
}

fn note_row(app: &App, rel: &str) -> Option<Element<'static, Message>> {
    let sp = theme::spacing();
    let Some(note) = app.vault().note(rel) else {
        return app.is_unsaved(rel).then(|| gone_row(app, rel));
    };
    let selected = app.open_rel() == Some(rel);
    let when = match listing::stamp(note.modified_local(), app.now, app.h24) {
        Stamp::Time(t) | Stamp::Date(t) => t,
        Stamp::Yesterday => fl!("group-yesterday"),
    };
    let snippet = app
        .hits
        .iter()
        .find(|h| h.rel == rel)
        .map(|h| h.snippet.clone())
        .unwrap_or_else(|| {
            let card = app.x.cards.preview(note.body(), &note.preview);
            card.unwrap_or_else(|| note.preview.clone())
        });
    let second = row::with_capacity(2)
        .spacing(sp.space_xs)
        .push(text::caption(when))
        .push(
            one_line(text::caption(snippet).class(theme::Text::Custom(muted))).width(Length::Fill),
        );
    let mut third = row::with_capacity(2)
        .spacing(sp.space_xxs)
        .align_y(Alignment::Center);
    let folder = row_folder(&app.nav, !app.query.trim().is_empty(), &note.folder);
    if !folder.is_empty() {
        third = third
            .push(icon::from_name("folder-symbolic").size(12))
            .push(one_line(
                text::caption(folder.to_string()).class(theme::Text::Custom(muted)),
            ));
    }
    let mut first = row::with_capacity(3)
        .spacing(sp.space_xxs)
        .align_y(Alignment::Center);
    let (before, after) = row_marks(app, rel);
    for mark in before {
        first = first.push(mark);
    }
    first = first
        .push(
            one_line(text::body(note.title.clone()).font(cosmic::font::bold())).width(Length::Fill),
        )
        .push_maybe(after);
    let col = column::with_capacity(3)
        .spacing(sp.space_xxxs)
        .push(first)
        .push(second)
        .push(third);
    let row = button::custom(col)
        .padding([sp.space_xs, sp.space_s])
        .width(Length::Fill)
        .class(row_button(selected))
        .selected(selected)
        .on_press(Message::Select(rel.to_string()));
    let row = match note.color {
        Some(color) => cosmic::iced::widget::stack![row, crate::colors::bar(color)].into(),
        None => row.into(),
    };
    Some(as_row(app, rel, note.title.clone(), row))
}

/// The marks before and after a note's title: not saved, in conflict, waiting to sync.
pub(crate) fn row_marks(
    app: &App,
    rel: &str,
) -> (
    Vec<Element<'static, Message>>,
    Option<Element<'static, Message>>,
) {
    let mut before = Vec::new();
    if app.is_unsaved(rel) {
        before.push(not_saved_mark());
    }
    if app.s.conflicts.iter().any(|c| c.path == rel) {
        before.push(icon::from_name("dialog-warning-symbolic").size(14).into());
    }
    let waits = app.s.status.is_some() && app.s.pending.contains(rel);
    let after = waits.then(|| {
        widget::tooltip(
            icon::from_name("network-transmit-symbolic").size(12),
            text::caption(fl!("sync-waiting-note")),
            widget::tooltip::Position::Left,
        )
        .into()
    });
    (before, after)
}

/// `row`, which stands for the note `rel`, with its right-click menu and its drag to a folder or another place.
pub(crate) fn as_row(
    app: &App,
    rel: &str,
    title: String,
    row: Element<'static, Message>,
) -> Element<'static, Message> {
    let row = crate::folder_view::with_menu(MenuTarget::Note(rel.to_string()), row);
    let dragged = rel.to_string();
    let begins = Message::Folder(FolderMsg::Dragged(dragged.clone()));
    let text = app.x.text_out.clone();
    let row = widget::dnd_source::<Message, NoteOut>(row)
        .action(DndAction::Copy)
        .drag_content(move || NoteOut {
            rel: dragged.clone(),
            text: text.clone(),
        })
        .on_start(Some(begins))
        .on_cancel(Some(Message::SortEnd))
        .on_finish(Some(Message::SortEnd))
        .drag_icon(move |_| {
            (
                // A row keeps no state, which the state given here has to match.
                row![popup_box::<()>(one_line(text::body(title.clone())), 200.0)].into(),
                cosmic::iced::core::widget::tree::State::None,
                // Beside the pointer, clear of the folder it is over.
                cosmic::iced::Vector::new(12.0, 8.0),
            )
        })
        .into();
    let pinned = app.vault().note(rel).is_some_and(|n| n.pinned);
    crate::sorting::Spot::around(row, rel, pinned, app.x.sort.clone())
}

fn not_saved_mark<'a>() -> Element<'a, Message> {
    widget::tooltip(
        icon::from_name("dialog-warning-symbolic").size(14),
        text::caption(fl!("save-failed")),
        widget::tooltip::Position::Left,
    )
    .into()
}

/// The row of a waiting note whose file the folder no longer lists.
fn gone_row(app: &App, rel: &str) -> Element<'static, Message> {
    let sp = theme::spacing();
    let selected = app.open_rel() == Some(rel);
    let name = rel
        .rsplit('/')
        .next()
        .unwrap_or(rel)
        .trim_end_matches(".md");
    let line = row::with_capacity(2)
        .spacing(sp.space_xxs)
        .align_y(Alignment::Center)
        .push(not_saved_mark())
        .push(
            one_line(text::body(name.to_string()).font(cosmic::font::bold())).width(Length::Fill),
        );
    button::custom(line)
        .padding([sp.space_xs, sp.space_s])
        .width(Length::Fill)
        .class(row_button(selected))
        .selected(selected)
        .on_press(Message::Select(rel.to_string()))
        .into()
}

// ---- editor

fn editor_key_binding(kp: KeyPress, popup_open: bool) -> Option<Binding<Message>> {
    // The editor is asked about every key, also while something else has the keyboard.
    if !matches!(kp.status, Status::Focused { .. }) {
        return None;
    }
    let find = |wanted: fn(Does) -> bool| keymap::find(&kp.key, kp.modifiers, wanted);
    if popup_open && let Some(Does::Popup(k)) = find(|d| matches!(d, Does::Popup(_))) {
        return Some(Binding::Custom(match k {
            PopupKey::Up => Message::PopupStep(false),
            PopupKey::Down => Message::PopupStep(true),
            PopupKey::Accept => Message::PopupAccept,
            PopupKey::Close => Message::PopupClose,
        }));
    }
    if let Some(Does::Editor(k)) = find(|d| matches!(d, Does::Editor(_))) {
        return Some(Binding::Custom(match k {
            EditorKey::ToggleCheck => Message::ToggleCheck,
            EditorKey::Continue => Message::EditorEnter,
            EditorKey::Indent => Message::Indent { out: false },
            EditorKey::Outdent => Message::Indent { out: true },
        }));
    }
    match find(|d| matches!(d, Does::Menu(_))) {
        // The window acts on these. The editor must not: pasting is the app's (a picture on the clipboard becomes
        // a file), and a checklist line would turn twice.
        Some(Does::Menu(MenuAction::Paste | MenuAction::Checklist)) => {
            Some(Binding::Sequence(Vec::new()))
        }
        // The app copies and pastes: a card in the text is written out for other apps, and comes back as one.
        _ => match keymap::editing(kp)? {
            Binding::Paste => Some(Binding::Custom(Message::Menu(MenuAction::Paste))),
            Binding::Copy => Some(Binding::Custom(Message::CopyText { cut: false })),
            Binding::Cut => Some(Binding::Custom(Message::CopyText { cut: true })),
            other => Some(other),
        },
    }
}

/// No box around the text: the pane is the page.
pub(crate) fn editor_style(
    t: &cosmic::Theme,
    _: cosmic::iced::widget::text_editor::Status,
) -> cosmic::iced::widget::text_editor::Style {
    let c = t.cosmic();
    let mut selection: cosmic::iced::Color = c.accent.base.into();
    selection.a = 0.4;
    cosmic::iced::widget::text_editor::Style {
        background: cosmic::iced::Background::Color(cosmic::iced::Color::TRANSPARENT),
        border: cosmic::iced::Border::default(),
        placeholder: c.palette.neutral_8.into(),
        value: c.on_bg_color().into(),
        selection,
    }
}

/// How much of the note toolbar fits in the editor pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ToolbarFit {
    /// Buttons, the checklist count and the labeled Markdown button.
    Full,
    /// Buttons and the labeled Markdown button.
    NoCount,
    /// Buttons only; the Markdown toggle is an icon.
    Icons,
}

/// Picks what the toolbar shows from the window width and the theme's spacing: an icon button is
/// 16 px of icon and `space_xxs` padding on each side, and buttons sit `space_xs` apart.
pub(crate) fn toolbar_fit(
    window_w: f32,
    sidebar_open: bool,
    sp: &cosmic::cosmic_theme::Spacing,
) -> ToolbarFit {
    let pane = window_w
        - if sidebar_open { SIDEBAR_W } else { 0.0 }
        - LIST_W
        - 3.0 * f32::from(sp.space_xxs);
    fit_of(pane, sp)
}

/// What the toolbar shows in an editor `pane` wide.
fn fit_of(pane: f32, sp: &cosmic::cosmic_theme::Spacing) -> ToolbarFit {
    let pitch = 16.0 + 2.0 * f32::from(sp.space_xxs) + f32::from(sp.space_xs);
    let edges = 2.0 * f32::from(sp.space_s);
    let icons = 7.0 * pitch + edges;
    let labeled = 84.0 + 2.0 * f32::from(sp.space_s);
    let count = 84.0 + f32::from(sp.space_xs);
    if pane >= icons + labeled + count {
        ToolbarFit::Full
    } else if pane >= icons + labeled {
        ToolbarFit::NoCount
    } else {
        ToolbarFit::Icons
    }
}

/// How an icon button looks while what it stands for is on. A selected icon button looks like any other, so it gets a
/// background.
pub(crate) fn lit(on: bool) -> theme::Button {
    if on {
        theme::Button::Standard
    } else {
        theme::Button::Icon
    }
}

fn toolbar(app: &App) -> Element<'_, Message> {
    let sp = theme::spacing();
    let pinned = app.open_pinned();
    let large = app.card_open();
    let fit = if large {
        // Less the button that closes it.
        fit_of(app.editor_width() - f32::from(sp.space_xl), &sp)
    } else {
        toolbar_fit(app.room(), app.sidebar_shown(), &sp)
    };
    let mut r = row::with_capacity(8)
        .spacing(if fit == ToolbarFit::Icons || app.narrow {
            sp.space_xxxs
        } else {
            sp.space_xs
        })
        .align_y(Alignment::Center);
    if app.narrow {
        r = r.push(
            button::icon(icon::from_name("go-previous-symbolic"))
                .tooltip(fl!("back"))
                .on_press(Message::Back),
        );
    }
    r = r
        .push(
            button::icon(icon::from_name("checkbox-checked-symbolic"))
                .tooltip(fl!("checklist"))
                .on_press(Message::ToggleChecklist),
        )
        .push(
            button::icon(icon::from_name("insert-link-symbolic"))
                .tooltip(fl!("insert-link"))
                .on_press(Message::Menu(MenuAction::InsertLink)),
        )
        .push(
            button::icon(icon::from_name("insert-image-symbolic"))
                .tooltip(fl!("insert-image"))
                .on_press(Message::PickImage),
        )
        .push(
            // No icon theme of the desktop has a tag, so the app brings its own.
            button::icon(
                icon::from_svg_bytes(include_bytes!("../res/icons/tag-symbolic.svg").as_slice())
                    .symbolic(true),
            )
            .class(lit(app.x.tags_open))
            .tooltip(fl!("tags"))
            .on_press(Message::ToggleTags),
        )
        .push(widget::tooltip(
            button::custom(
                container(crate::colors::sign(app.open_color())).center(Length::Fixed(16.0)),
            )
            .padding(sp.space_xxs)
            .class(lit(app.x.colors_open))
            .on_press(Message::Color(crate::colors::ColorMsg::Strip)),
            text::caption(fl!("color")),
            widget::tooltip::Position::Bottom,
        ))
        .push(
            button::icon(icon::from_name("pin-symbolic"))
                .class(lit(pinned))
                .tooltip(if pinned { fl!("unpin") } else { fl!("pin") })
                .on_press(Message::Pin),
        )
        .push(
            button::icon(icon::from_name("edit-delete-symbolic"))
                .tooltip(fl!("delete-note"))
                .on_press(Message::DeleteNote),
        )
        .push(widget::space::horizontal());
    let c = app.open_checklist();
    if c.total > 0 && !app.narrow && fit == ToolbarFit::Full {
        r = r.push(
            text::caption(fl!("done-count", done = c.done, total = c.total))
                .class(theme::Text::Custom(muted)),
        );
    }
    let md: Element<'_, Message> = if app.narrow || fit == ToolbarFit::Icons {
        button::icon(icon::from_name("text-x-generic-symbolic"))
            .class(lit(app.source_mode()))
            .tooltip(fl!("markdown-tooltip"))
            .on_press(Message::ToggleMarkdown)
            .into()
    } else {
        let b = if app.source_mode() {
            button::suggested(fl!("markdown"))
        } else {
            button::standard(fl!("markdown"))
        };
        widget::tooltip(
            b.on_press(Message::ToggleMarkdown),
            text::caption(fl!("markdown-tooltip")),
            widget::tooltip::Position::Bottom,
        )
        .gap(sp.space_xxs)
        .into()
    };
    r = r.push(md);
    if large {
        r = r.push(
            button::icon(icon::from_name("window-close-symbolic"))
                .tooltip(fl!("close"))
                .on_press(Message::CloseCard),
        );
    }
    let side = if app.narrow { sp.space_xxs } else { sp.space_s };
    container(r).padding([sp.space_xs, side]).into()
}

const POPUP_W: f32 = 340.0;

/// The `[[` popup: notes that match what is typed, and "new note".
fn link_popup(app: &App) -> Option<Element<'_, Message>> {
    let p = app.popup()?;
    if p.choices.is_empty() {
        return None;
    }
    let sp = theme::spacing();
    let mut col = column::with_capacity(p.choices.len() + 1)
        .spacing(sp.space_xxxs)
        .push(
            container(text::caption(fl!("link-heading")).class(theme::Text::Custom(muted)))
                .padding([sp.space_xxs, sp.space_xs]),
        );
    for (i, c) in p.choices.iter().enumerate() {
        let (name, icon_name, folder) = match c {
            crate::popup::Choice::Note { title, folder, .. } => {
                (title.clone(), "text-x-generic-symbolic", folder.clone())
            }
            crate::popup::Choice::New(t) => (
                fl!("link-new-note", name = t.clone()),
                "edit-symbolic",
                String::new(),
            ),
        };
        let line = row::with_capacity(3)
            .spacing(sp.space_xs)
            .align_y(Alignment::Center)
            .push(icon::from_name(icon_name).size(16))
            .push(one_line(text::body(name)).width(Length::Fill))
            .push(text::caption(folder).class(theme::Text::Custom(muted)));
        col = col.push(
            button::custom(line)
                .padding([sp.space_xs, sp.space_xs])
                .width(Length::Fill)
                .class(list_item())
                .selected(i == p.selected)
                .on_press(Message::PopupPick(i)),
        );
    }
    Some(popup_box(col, POPUP_W))
}

/// The raised box of a list that floats over the window.
pub(crate) fn popup_box<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
    width: f32,
) -> Element<'a, M> {
    let sp = theme::spacing();
    container(content)
        .padding(sp.space_xxs)
        .width(Length::Fixed(width))
        .class(theme::Container::custom(|t| {
            let c = t.cosmic();
            cosmic::iced::widget::container::Style {
                background: Some(cosmic::iced::Background::Color(
                    c.background(false).component.base.into(),
                )),
                border: cosmic::iced::Border {
                    radius: c.corner_radii.radius_m.into(),
                    width: 1.0,
                    color: c.small_widget_divider().into(),
                },
                ..Default::default()
            }
        }))
        .into()
}

/// `under` with the list of names for a link over it, beside the caret.
fn with_popup<'a>(app: &'a App, under: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let mut layers = cosmic::iced::widget::stack![under.into()];
    if let (Some(pop), Some(caret)) = (link_popup(app), app.x.caret) {
        let (left, y) = popup_place(caret, POPUP_W);
        let (top, bottom, align) = match y {
            Ok(top) => (top, 0.0, Vertical::Top),
            Err(bottom) => (0.0, bottom, Vertical::Bottom),
        };
        layers = layers.push(
            container(pop)
                .align_y(align)
                .padding(cosmic::iced::Padding {
                    left,
                    top,
                    bottom,
                    right: 0.0,
                })
                .width(Length::Fill)
                .height(Length::Fill),
        );
    }
    layers.into()
}

fn editor_pane(app: &App) -> Element<'_, Message> {
    let sp = theme::spacing();
    // A large card is as tall as its note.
    let large = app.card_open();
    let height = if large { Length::Shrink } else { Length::Fill };
    let inner: Element<'_, Message> = match app
        .open_text()
        .filter(|_| !matches!(app.nav, Nav::Trash | Nav::Conflicts))
    {
        None if app.nav == Nav::Trash => crate::panels::trash_pane(app),
        None if app.nav == Nav::Conflicts => crate::sync_view::conflict_pane(app),
        // Beside a list with no note in it, its page says it already.
        None if app.rows.is_empty() => {
            let blank = container(widget::space::horizontal()).height(Length::Fill);
            takes_drops(app, blank.width(Length::Fill).into())
        }
        None => {
            let page = empty::page("text-x-generic-symbolic", fl!("no-note-selected")).view();
            takes_drops(app, page)
        }
        Some(note) => {
            let date = app
                .open_modified()
                .map(|at| listing::long_date(at, app.h24))
                .unwrap_or_default();
            let popup_open = app.popup().is_some_and(|p| !p.choices.is_empty());
            let page_text = note.one();
            let body: Element<'_, Message> = if let Some(text) = page_text {
                let editor = crate::page_view::editor(app, text);
                with_popup(app, editor)
            } else if let Some(two) = note.two().filter(|t| t.source) {
                cosmic::iced::widget::text_editor(&two.content)
                    .id(app.editor_id.clone())
                    .on_action(Message::Edit)
                    .key_binding(move |kp| editor_key_binding(kp, popup_open))
                    .highlight_with::<MarkdownHighlighter>((), highlight::format)
                    .padding(0)
                    .style(editor_style)
                    .height(height)
                    .into()
            } else {
                let area = widget::scrollable(
                    container(rich::view(
                        &app.open_body().unwrap_or_default(),
                        &app.x.images,
                        app.things(true),
                    ))
                    .padding(cosmic::iced::Padding {
                        right: f32::from(sp.space_s),
                        ..cosmic::iced::Padding::ZERO
                    }),
                )
                .height(height);
                crate::keep_place::KeepPlace::new(area, app.open_place()).into()
            };
            let mut page = column::with_capacity(3).spacing(sp.space_s).push(
                container(text::caption(date).class(theme::Text::Custom(muted)))
                    .center_x(Length::Fill),
            );
            if let Some(c) = crate::sync_view::conflict_line(app) {
                page = page.push(c);
            }
            if let Some(m) = crate::sync_view::merged_line(app) {
                page = page.push(m);
            }
            // The line above comes and goes while the text is typed.
            let page = page.push(alone(body));
            let page = container(
                container(page)
                    .max_width(TEXT_W)
                    .padding([sp.space_xs, sp.space_m]),
            )
            .center_x(Length::Fill)
            .height(height);
            let layers: Element<'_, Message> = if page_text.is_some() {
                page.into()
            } else {
                CaretProbe::new(with_popup(app, page), Message::CaretMoved).into()
            };
            let mut col = column::with_capacity(4).push(toolbar(app));
            if let Some(text) = page_text {
                col = col.push(crate::page_view::format_bar(app, text));
            }
            if app.x.tags_open {
                col = col.push(crate::panels::tag_strip(app));
            }
            if app.x.colors_open {
                col = col.push(crate::colors::strip(app));
            }
            let col = col.push(layers);
            let in_place = page_text.is_some();
            transfer::area_at(col, App::drops(), move |what, at| {
                if in_place {
                    crate::app::PageMsg::dropped(what, at)
                } else {
                    Message::Dropped(what)
                }
            })
        }
    };
    container(inner)
        .width(Length::Fill)
        .height(height)
        .class(theme::Container::custom(move |t| {
            let c = t.cosmic();
            cosmic::iced::widget::container::Style {
                background: Some(cosmic::iced::Background::Color(
                    c.primary(false).base.into(),
                )),
                border: cosmic::iced::Border {
                    radius: if large {
                        c.corner_radii.radius_m.into()
                    } else {
                        c.corner_radii.radius_s.into()
                    },
                    width: if large { 1.0 } else { 0.0 },
                    color: c.primary(false).divider.into(),
                },
                ..Default::default()
            }
        }))
        .into()
}

// ---- drawer

pub fn drawer(app: &App, which: Drawer) -> drawer::Drawer<'_, Message> {
    let with = |content| drawer::drawer(content, fl!("close"), Message::CloseSettings);
    match which {
        Drawer::Settings => with(settings(app)).title(fl!("settings-title")),
        Drawer::Shortcuts => {
            with(crate::panels::shortcuts(app.new_editor())).title(fl!("keyboard-shortcuts"))
        }
        Drawer::About => with(widget::about(&app.x.about, |url| {
            Message::OpenUrl(url.to_string())
        })),
    }
}

fn settings(app: &App) -> Element<'_, Message> {
    let folder = widget::settings::item_row(vec![
        text::body(app.vault_root().display().to_string())
            .width(Length::Fill)
            .into(),
        button::standard(fl!("settings-change"))
            .on_press(Message::ChooseVault)
            .into(),
    ]);
    widget::settings::view_column(vec![
        widget::settings::section()
            .title(fl!("settings-folder"))
            .add(folder)
            .into(),
        widget::settings::section()
            .title(fl!("settings-editor"))
            .add(widget::settings::item(
                fl!("settings-new-editor"),
                widget::toggler(app.new_editor()).on_toggle(Message::NewEditor),
            ))
            .into(),
        crate::sync_view::settings_section(app),
        crate::panels::quick_key_section(app),
    ])
    .into()
}
