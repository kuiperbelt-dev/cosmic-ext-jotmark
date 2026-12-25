//! The widgets: header, sidebar, note list and editor, built from `App`'s state.

use cosmic::iced::advanced::text::{Ellipsize, EllipsizeHeightLimit};
use cosmic::iced::alignment::Vertical;
use cosmic::iced::core::text::Wrapping;
use cosmic::iced::widget::text_editor::{Binding, KeyPress};
use cosmic::iced::{Alignment, Length};
use cosmic::widget::menu::{Item, ItemHeight, ItemWidth};
use cosmic::widget::{self, button, column, container, icon, row, text};
use cosmic::{Element, theme};
use notes_core::Group;

use crate::app::{App, MenuAction, MenuTarget, Message, Nav, NoteDrag, Pane, SaveState};
use crate::caret::{CaretProbe, popup_place};
use crate::fl;
use crate::highlight::{self, MarkdownHighlighter};
use crate::keymap::{self, Does, EditorKey, PopupKey};
use crate::listing::{self, Heading, Row, Stamp};
use crate::named::alone;
use crate::rich;

pub const SIDEBAR_W: f32 = 220.0;
pub const LIST_W: f32 = 290.0;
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
    let edit = vec![
        history_item(fl!("undo"), app.can_undo(), MenuAction::Undo),
        history_item(fl!("redo"), app.can_redo(), MenuAction::Redo),
        Item::Divider,
        note_item(fl!("insert-link"), MenuAction::InsertLink),
        note_item(fl!("insert-image"), MenuAction::InsertImage),
        note_item(fl!("checklist"), MenuAction::Checklist),
        note_item(fl!("tags"), MenuAction::Tags),
        note_item(fl!("pin"), MenuAction::Pin),
        note_item(fl!("rename"), MenuAction::Rename),
        note_item(fl!("move-to"), MenuAction::MoveNote),
        note_item(fl!("delete-note"), MenuAction::DeleteNote),
        Item::Divider,
        folder_item(fl!("folder-rename"), MenuAction::RenameFolder),
        folder_item(fl!("folder-move"), MenuAction::MoveFolder),
        folder_item(fl!("folder-delete"), MenuAction::DeleteFolder),
        Item::Divider,
        Item::Button(fl!("find"), None, MenuAction::Find),
    ];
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
                vec![
                    (fl!("menu-file"), file),
                    (fl!("menu-edit"), edit),
                    (fl!("menu-view"), view_menu(has_note)),
                ],
            ),
    ]
}

pub(crate) fn view_menu(has_note: bool) -> Vec<Item<MenuAction, String>> {
    let markdown = fl!("markdown");
    vec![
        if has_note {
            Item::Button(markdown, None, MenuAction::ToggleMarkdown)
        } else {
            Item::ButtonDisabled(markdown, None, MenuAction::ToggleMarkdown)
        },
        Item::Button(fl!("toggle-sidebar"), None, MenuAction::ToggleSidebar),
        Item::Divider,
        Item::Button(fl!("settings"), None, MenuAction::Settings),
        Item::Button(fl!("menu-shortcuts"), None, MenuAction::Shortcuts),
        Item::Divider,
        Item::Button(
            fl!("about", app = crate::DISPLAY_NAME),
            None,
            MenuAction::About,
        ),
    ]
}

pub fn header_center(app: &App) -> Vec<Element<'_, Message>> {
    // A narrow header has room for the magnifier only.
    let placeholder = if app.narrow {
        String::new()
    } else {
        fl!("search-placeholder")
    };
    let input = widget::search_input(placeholder, app.query.as_str())
        .id(app.search_id.clone())
        .on_input(Message::Search)
        .width(Length::Fill);
    let input: Element<'_, Message> = if app.query.is_empty() {
        input.into()
    } else {
        input.on_clear(Message::SearchClear).into()
    };
    vec![container(input).max_width(320.0).into()]
}

pub fn header_end(app: &App) -> Vec<Element<'static, Message>> {
    vec![if app.narrow {
        button::icon(icon::from_name("edit-symbolic"))
            .tooltip(fl!("new-note"))
            .on_press(Message::NewNote)
            .into()
    } else {
        button::standard(fl!("new-note"))
            .leading_icon(icon::from_name("edit-symbolic").size(16))
            .on_press(Message::NewNote)
            .into()
    }]
}

// ---- layout

pub fn content(app: &App) -> Element<'_, Message> {
    let sp = theme::spacing();
    let mut r = row::with_capacity(3)
        .spacing(sp.space_xxs)
        .height(Length::Fill);
    if app.narrow {
        // One pane at a time: the folders when asked for, else the list or the note.
        r = if app.sidebar_open {
            r.push(
                container(sidebar(app))
                    .width(Length::Fill)
                    .height(Length::Fill),
            )
        } else if app.pane == Pane::Editor {
            r.push(editor_pane(app))
        } else {
            r.push(
                container(note_list(app))
                    .width(Length::Fill)
                    .height(Length::Fill),
            )
        };
    } else {
        if app.sidebar_open {
            r = r.push(
                container(sidebar(app))
                    .width(Length::Fixed(SIDEBAR_W))
                    .height(Length::Fill),
            );
        }
        r = r.push(
            container(note_list(app))
                .width(Length::Fixed(LIST_W))
                .height(Length::Fill),
        );
        r = r.push(editor_pane(app));
    }
    container(r)
        .padding([0, sp.space_xxs, sp.space_xxs, sp.space_xxs])
        .width(Length::Fill)
        .height(Length::Fill)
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
    let sp = theme::spacing();
    let r = row::with_capacity(3)
        .spacing(sp.space_xs)
        .align_y(Alignment::Center)
        .push(icon::from_name(icon_name).size(16))
        .push(one_line(text::body(label)).width(Length::Fill))
        .push(text::caption(count.to_string()));
    button::custom(r)
        .padding([sp.space_xs, sp.space_xs])
        .width(Length::Fill)
        .class(theme::Button::ListItem([8.0; 4]))
        .selected(*current == nav && !searching)
        .on_press(Message::Nav(nav))
        .into()
}

fn section_heading<'a>(label: String) -> Element<'a, Message> {
    let sp = theme::spacing();
    container(text::caption_heading(label).class(theme::Text::Custom(muted)))
        .padding([sp.space_s, sp.space_xs, sp.space_xxs, sp.space_xs])
        .into()
}

fn sidebar(app: &App) -> Element<'_, Message> {
    let sp = theme::spacing();
    let searching = !app.query.trim().is_empty();
    let vault = app.vault();
    let mut col = column::with_capacity(16).spacing(sp.space_xxxs);
    col = col.push(crate::folder_view::all_notes(app));
    if !app.s.conflicts.is_empty() {
        col = col.push(nav_item(
            "dialog-warning-symbolic",
            fl!("conflicts"),
            app.s.conflicts.len(),
            Nav::Conflicts,
            &app.nav,
            searching,
        ));
    }
    col = col.push(crate::folder_view::heading(app));
    for row in crate::folder_view::tree(app) {
        col = col.push(row);
    }
    let tags = vault.tags();
    if !tags.is_empty() {
        col = col.push(section_heading(fl!("tags")));
        let mut chips = row::with_capacity(tags.len()).spacing(sp.space_xxs);
        let mut line = column::with_capacity(4).spacing(sp.space_xxs);
        let mut on_line = 0;
        for (t, _) in tags {
            let nav = Nav::Tag(t.clone());
            let selected = app.nav == nav && !searching;
            let chip = button::custom(text::caption(format!("#{t}")))
                .padding([sp.space_xxxs, sp.space_xs])
                .class(if selected {
                    theme::Button::Suggested
                } else {
                    theme::Button::Standard
                })
                .on_press(Message::Nav(nav));
            chips = chips.push(chip);
            on_line += 1;
            if on_line == 2 {
                line = line.push(std::mem::replace(
                    &mut chips,
                    row::with_capacity(2).spacing(sp.space_xxs),
                ));
                on_line = 0;
            }
        }
        if on_line > 0 {
            line = line.push(chips);
        }
        col = col.push(container(line).padding([0, sp.space_xs]));
    }
    col = col.push(widget::space::vertical().height(Length::Fixed(sp.space_s as f32)));
    col = col.push(nav_item(
        "user-trash-symbolic",
        fl!("recently-deleted"),
        app.x.trash_count,
        Nav::Trash,
        &app.nav,
        searching,
    ));
    let (icon_name, label) = match app.save_state() {
        SaveState::Saved => ("emblem-ok-symbolic", fl!("saved")),
        SaveState::Unsaved => ("document-save-symbolic", fl!("saving")),
        SaveState::Failed => ("dialog-warning-symbolic", fl!("save-failed")),
    };
    let status = row::with_capacity(2)
        .spacing(sp.space_xs)
        .align_y(Alignment::Center)
        .push(icon::from_name(icon_name).size(14))
        .push(text::caption(label));
    column::with_capacity(2)
        .push(
            widget::scrollable(container(col).padding([sp.space_xxs, sp.space_xs]))
                .height(Length::Fill),
        )
        .push(container(status).padding([sp.space_xs, sp.space_s]))
        .into()
}

// ---- note list

fn heading_label(h: Heading) -> String {
    match h {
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
        Nav::Folder(f) => f.clone(),
        Nav::Tag(t) => format!("#{t}"),
        Nav::Trash => fl!("recently-deleted"),
        Nav::Conflicts => fl!("conflicts"),
    }
}

fn note_list(app: &App) -> Element<'_, Message> {
    if app.nav == Nav::Trash {
        return crate::panels::trash_list(app);
    }
    if app.nav == Nav::Conflicts {
        return crate::sync_view::conflict_list(app);
    }
    let sp = theme::spacing();
    let count = app
        .rows
        .iter()
        .filter(|r| matches!(r, Row::Note(_)))
        .count();
    let head = row::with_capacity(2)
        .align_y(Alignment::Center)
        .spacing(sp.space_xs)
        .push(text::title4(list_title(app)))
        .push(text::caption(fl!("notes-count", count = count)).class(theme::Text::Custom(muted)));
    let mut col = column::with_capacity(app.rows.len() + 2).spacing(sp.space_xxxs);
    col = col.push(container(head).padding([sp.space_xs, sp.space_s]));
    if app.offers_quick_key() {
        col = col.push(crate::panels::quick_key_offer());
    }
    if count == 0 {
        col = col.push(container(empty_list(app)).padding(sp.space_s));
    }
    for r in &app.rows {
        match r {
            Row::Heading(h) => {
                let mut line = row::with_capacity(2)
                    .spacing(sp.space_xxs)
                    .align_y(Alignment::Center);
                if matches!(h, Heading::Pinned) {
                    line = line.push(icon::from_name("pin-symbolic").size(12));
                }
                line = line.push(
                    text::caption_heading(heading_label(*h)).class(theme::Text::Custom(muted)),
                );
                col = col.push(container(line).padding([
                    sp.space_s,
                    sp.space_s,
                    sp.space_xxs,
                    sp.space_s,
                ]));
            }
            Row::Note(rel) => {
                if let Some(e) = note_row(app, rel) {
                    col = col.push(e);
                }
            }
        }
    }
    widget::scrollable(col).height(Length::Fill).into()
}

/// What an empty list says, and the next step it offers.
fn empty_list(app: &App) -> Element<'_, Message> {
    let sp = theme::spacing();
    let mut col = column::with_capacity(4).spacing(sp.space_xxs);
    if !app.query.trim().is_empty() {
        return col
            .push(text::body(fl!("no-results")))
            .push(button::standard(fl!("search-clear")).on_press(Message::SearchClear))
            .into();
    }
    col = col.push(text::body(fl!("no-notes")));
    if !app.vault().is_empty() {
        return col
            .push(button::standard(fl!("new-note")).on_press(Message::NewNote))
            .into();
    }
    col.push(text::caption(fl!("no-notes-hint")).class(theme::Text::Custom(muted)))
        .push(button::suggested(fl!("new-note")).on_press(Message::NewNote))
        .push(button::standard(fl!("import-keep")).on_press(Message::Menu(MenuAction::ImportKeep)))
        .into()
}

pub(crate) fn row_button(selected: bool) -> theme::Button {
    use cosmic::widget::button::{Catalog, Style};
    let base = || theme::Button::ListItem([8.0; 4]);
    let tint = move |t: &cosmic::Theme, mut s: Style| {
        if selected {
            let mut c: cosmic::iced::Color = t.cosmic().accent.base.into();
            c.a = t.cosmic().small_widget_divider().alpha;
            s.background = Some(cosmic::iced::Background::Color(c));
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

fn note_row<'a>(app: &'a App, rel: &str) -> Option<Element<'a, Message>> {
    let sp = theme::spacing();
    let note = app.vault().note(rel)?;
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
        .unwrap_or_else(|| note.preview.clone());
    let second = row::with_capacity(2)
        .spacing(sp.space_xs)
        .push(text::caption(when))
        .push(
            one_line(text::caption(snippet).class(theme::Text::Custom(muted))).width(Length::Fill),
        );
    let mut third = row::with_capacity(2)
        .spacing(sp.space_xxs)
        .align_y(Alignment::Center);
    if !note.folder.is_empty() {
        third = third
            .push(icon::from_name("folder-symbolic").size(12))
            .push(one_line(
                text::caption(note.folder.clone()).class(theme::Text::Custom(muted)),
            ));
    }
    let mut first = row::with_capacity(3)
        .spacing(sp.space_xxs)
        .align_y(Alignment::Center);
    if app.s.conflicts.iter().any(|c| c.path == rel) {
        first = first.push(icon::from_name("dialog-warning-symbolic").size(14));
    }
    first = first.push(
        one_line(text::body(note.title.clone()).font(cosmic::font::bold())).width(Length::Fill),
    );
    if app.s.status.is_some() && app.s.pending.contains(rel) {
        first = first.push(widget::tooltip(
            icon::from_name("network-transmit-symbolic").size(12),
            text::caption(fl!("sync-waiting-note")),
            widget::tooltip::Position::Left,
        ));
    }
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
        .on_press(Message::Select(rel.to_string()))
        .into();
    let row = crate::folder_view::with_menu(MenuTarget::Note(rel.to_string()), row);
    let dragged = rel.to_string();
    let title = note.title.clone();
    Some(
        widget::dnd_source::<Message, NoteDrag>(row)
            .drag_content(move || NoteDrag(dragged.clone()))
            .drag_icon(move |_| {
                (
                    // A row keeps no state, which the state given here has to match.
                    row![popup_box::<()>(one_line(text::body(title.clone())), 200.0)].into(),
                    cosmic::iced::core::widget::tree::State::None,
                    // Beside the pointer, clear of the folder it is over.
                    cosmic::iced::Vector::new(12.0, 8.0),
                )
            })
            .into(),
    )
}

// ---- editor

fn editor_key_binding(kp: KeyPress, popup_open: bool) -> Option<Binding<Message>> {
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
        }));
    }
    match find(|d| matches!(d, Does::Menu(_))) {
        // The window acts on these. The editor must not: pasting is the app's (a picture on the clipboard becomes
        // a file), and a checklist line would turn twice.
        Some(Does::Menu(MenuAction::Paste | MenuAction::Checklist)) => {
            Some(Binding::Sequence(Vec::new()))
        }
        _ => Binding::from_key_press(kp),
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
    let pitch = 16.0 + 2.0 * f32::from(sp.space_xxs) + f32::from(sp.space_xs);
    let edges = 2.0 * f32::from(sp.space_s);
    let icons = 6.0 * pitch + edges;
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

fn toolbar(app: &App) -> Element<'_, Message> {
    let sp = theme::spacing();
    let pinned = app.open_pinned();
    let fit = toolbar_fit(app.width, app.sidebar_open, &sp);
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
            button::icon(icon::from_name("tag-symbolic"))
                .selected(app.x.tags_open)
                .tooltip(fl!("tags"))
                .on_press(Message::ToggleTags),
        )
        .push(
            button::icon(icon::from_name("pin-symbolic"))
                .selected(pinned)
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
            .selected(app.source_mode())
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
            crate::popup::Choice::Note { title, folder } => {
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
                .class(theme::Button::ListItem([8.0; 4]))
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

fn editor_pane(app: &App) -> Element<'_, Message> {
    let sp = theme::spacing();
    let inner: Element<'_, Message> = match app
        .open_content()
        .filter(|_| !matches!(app.nav, Nav::Trash | Nav::Conflicts))
    {
        None if app.nav == Nav::Trash => crate::panels::trash_pane(app),
        None if app.nav == Nav::Conflicts => crate::sync_view::conflict_pane(app),
        None => container(text::body(fl!("no-note-selected")).class(theme::Text::Custom(muted)))
            .center(Length::Fill)
            .into(),
        Some(content) => {
            let date = app
                .open_modified()
                .map(|at| listing::long_date(at, app.h24))
                .unwrap_or_default();
            let popup_open = app.popup().is_some_and(|p| !p.choices.is_empty());
            let body: Element<'_, Message> = if app.source_mode() {
                cosmic::iced::widget::text_editor(content)
                    .id(app.editor_id.clone())
                    .on_action(Message::Edit)
                    .key_binding(move |kp| editor_key_binding(kp, popup_open))
                    .highlight_with::<MarkdownHighlighter>((), highlight::format)
                    .padding(0)
                    .style(editor_style)
                    .height(Length::Fill)
                    .into()
            } else {
                widget::scrollable(
                    container(rich::view(
                        &app.open_body().unwrap_or_default(),
                        &app.x.images,
                    ))
                    .padding(cosmic::iced::Padding {
                        right: f32::from(sp.space_s),
                        ..cosmic::iced::Padding::ZERO
                    }),
                )
                .height(Length::Fill)
                .into()
            };
            let mut page = column::with_capacity(3).spacing(sp.space_s).push(
                container(text::caption(date).class(theme::Text::Custom(muted)))
                    .center_x(Length::Fill),
            );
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
            .height(Length::Fill);
            let mut layers = cosmic::iced::widget::stack![page];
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
            let layers = CaretProbe::new(layers, Message::CaretMoved);
            let mut col = column::with_capacity(3).push(toolbar(app));
            if app.x.tags_open {
                col = col.push(crate::panels::tag_strip(app));
            }
            let col = col.push(layers);
            widget::dnd_destination(col, App::drop_mimes())
                .on_finish(|_, data, _, _, _| {
                    Message::Dropped(crate::app::paths_of_uri_list(&data))
                })
                .into()
        }
    };
    container(inner)
        .width(Length::Fill)
        .height(Length::Fill)
        .class(theme::Container::custom(|t| {
            let c = t.cosmic();
            cosmic::iced::widget::container::Style {
                background: Some(cosmic::iced::Background::Color(
                    c.primary(false).base.into(),
                )),
                border: cosmic::iced::Border {
                    radius: c.corner_radii.radius_s.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        }))
        .into()
}

// ---- settings

pub fn settings(app: &App) -> Element<'_, Message> {
    let sp = theme::spacing();
    let folder = column::with_capacity(2)
        .spacing(sp.space_xxs)
        .push(text::body(app.vault_root().display().to_string()))
        .push(
            button::standard(fl!("settings-change"))
                .id(app.x.drawer_first.clone())
                .on_press(Message::ChooseVault),
        );
    widget::settings::view_column(vec![
        widget::settings::section()
            .title(fl!("settings-folder"))
            .add(container(folder).padding([sp.space_xs, sp.space_s]))
            .into(),
        crate::sync_view::settings_section(app),
        crate::panels::quick_key_section(app),
    ])
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cosmic::cosmic_theme::Spacing;

    fn spacing(xxs: u16, xs: u16, s: u16) -> Spacing {
        Spacing {
            space_xxs: xxs,
            space_xs: xs,
            space_s: s,
            ..Spacing::default()
        }
    }

    #[test]
    fn standard_density_shows_everything_in_the_default_window() {
        assert_eq!(
            toolbar_fit(1100.0, true, &spacing(8, 12, 16)),
            ToolbarFit::Full
        );
    }

    #[test]
    fn spacious_density_drops_the_count_first() {
        assert_eq!(
            toolbar_fit(1100.0, true, &spacing(12, 16, 24)),
            ToolbarFit::NoCount
        );
    }

    #[test]
    fn spacious_density_in_a_smaller_window_uses_the_icon_toggle() {
        assert_eq!(
            toolbar_fit(1000.0, true, &spacing(12, 16, 24)),
            ToolbarFit::Icons
        );
    }

    #[test]
    fn closing_the_folders_gives_the_editor_their_width() {
        assert_eq!(
            toolbar_fit(1000.0, false, &spacing(12, 16, 24)),
            ToolbarFit::Full
        );
    }

    #[test]
    fn compact_density_fits_more() {
        assert_eq!(
            toolbar_fit(950.0, true, &spacing(4, 8, 8)),
            ToolbarFit::Full
        );
        assert_eq!(
            toolbar_fit(700.0, true, &spacing(4, 8, 8)),
            ToolbarFit::Icons
        );
    }
}
