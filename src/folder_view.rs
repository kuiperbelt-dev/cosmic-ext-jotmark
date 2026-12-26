//! The folders in the sidebar, the right-click menus and the "Move to…" dialog.

use cosmic::iced::{Alignment, Length};
use cosmic::widget::{self, button, column, container, icon, row, text};
use cosmic::{Element, theme};

use crate::app::{App, FolderMsg, MenuTarget, Message, MoveWhat, Nav, NoteDrag};
use crate::fl;
use crate::pointer::PressProbe;
use crate::view::{muted, one_line, popup_box};

const MENU_W: f32 = 220.0;
/// The list in "Move to…" keeps one height, so typing moves nothing.
const LIST_H: f32 = 240.0;

fn msg(m: FolderMsg) -> Message {
    Message::Folder(m)
}

/// The "Folders" heading, or the account's, with the button that makes a folder.
pub fn heading(app: &App) -> Element<'_, Message> {
    let sp = theme::spacing();
    let words = crate::sync_view::account_heading(app).unwrap_or_else(|| {
        container(text::caption_heading(fl!("folders")).class(theme::Text::Custom(muted)))
            .padding([sp.space_xxs, sp.space_xs])
            .into()
    });
    let add = button::icon(icon::from_name("folder-new-symbolic").size(16))
        .extra_small()
        .tooltip(fl!("new-folder"))
        .on_press(msg(FolderMsg::New(app.chosen_folder())));
    let line: Element<'_, Message> = container(
        row::with_capacity(2)
            .align_y(Alignment::Center)
            .push(container(words).width(Length::Fill))
            .push(add),
    )
    .padding([sp.space_s, 0, 0, 0])
    .into();
    match crate::sync_view::sidebar_sign_in(app) {
        Some(sign_in) => column::with_capacity(2).push(line).push(sign_in).into(),
        None => line,
    }
}

/// The field a folder's name is typed in, where the folder is or will be.
fn name_field(app: &App, depth: usize) -> Element<'_, Message> {
    let sp = theme::spacing();
    let Some(edit) = app.x.folder_edit.as_ref() else {
        return column::with_capacity(0).into();
    };
    let input = widget::text_input(fl!("folder-name"), edit.text.as_str())
        .id(app.x.folder_id.clone())
        .on_input(|t| msg(FolderMsg::Input(t)))
        .on_submit(|_| msg(FolderMsg::Submit));
    // The line is there with nothing on it, so an error moves nothing.
    let error = edit.error.clone().unwrap_or_else(|| " ".to_string());
    let col = column::with_capacity(2)
        .spacing(sp.space_xxxs)
        .push(input)
        .push(text::caption(error).class(theme::Text::Custom(|t| {
            cosmic::iced::widget::text::Style {
                color: Some(t.cosmic().destructive_text_color().into()),
                ..Default::default()
            }
        })));
    container(col).padding([0, 0, 0, indent(depth)]).into()
}

fn indent(depth: usize) -> u16 {
    // Deep trees stop moving right, so the names stay readable.
    theme::spacing().space_s * depth.min(5) as u16
}

/// A row that takes a dropped note into `folder` and has a right-click menu.
fn folder_target<'a>(folder: String, row: Element<'a, Message>) -> Element<'a, Message> {
    let menu = with_menu(MenuTarget::Folder(folder.clone()), row);
    let (enter, drop) = (folder.clone(), folder);
    widget::dnd_destination::dnd_destination_for_data::<NoteDrag, Message>(menu, move |note, _| {
        msg(FolderMsg::Drop(drop.clone(), note))
    })
    .on_enter(move |_, _, _| msg(FolderMsg::DragOver(Some(enter.clone()))))
    .on_leave(|| msg(FolderMsg::DragOver(None)))
    .into()
}

fn folder_row<'a>(
    icon_name: &'static str,
    label: String,
    count: usize,
    depth: usize,
    selected: bool,
    nav: Nav,
) -> Element<'a, Message> {
    let sp = theme::spacing();
    let mut r = row::with_capacity(4)
        .spacing(sp.space_xs)
        .align_y(Alignment::Center);
    if depth > 0 {
        r = r.push(widget::space::horizontal().width(Length::Fixed(f32::from(indent(depth)))));
    }
    let r = r
        .push(icon::from_name(icon_name).size(16))
        .push(one_line(text::body(label)).width(Length::Fill))
        .push(text::caption(count.to_string()));
    button::custom(r)
        .padding([sp.space_xs, sp.space_xs])
        .width(Length::Fill)
        .class(theme::Button::ListItem([8.0; 4]))
        .selected(selected)
        .on_press(Message::Nav(nav))
        .into()
}

/// "All notes", which stands for the notes folder itself.
pub fn all_notes(app: &App) -> Element<'_, Message> {
    let selected = (app.nav == Nav::All && app.query.trim().is_empty())
        || app.x.drag_over.as_deref() == Some("");
    let row = folder_row(
        "view-list-symbolic",
        fl!("all-notes"),
        app.vault().len(),
        0,
        selected,
        Nav::All,
    );
    folder_target(String::new(), row)
}

/// The folder tree, with the name field where one is being typed.
pub fn tree(app: &App) -> Vec<Element<'_, Message>> {
    let searching = !app.query.trim().is_empty();
    let edit = app.x.folder_edit.as_ref();
    let new_in = edit
        .filter(|e| e.renaming.is_none())
        .map(|e| e.parent.as_str());
    let mut out = Vec::new();
    if new_in == Some("") {
        out.push(name_field(app, 0));
    }
    for f in app.vault().folder_tree() {
        if edit.is_some_and(|e| e.renaming.as_deref() == Some(f.rel.as_str())) {
            out.push(name_field(app, f.depth));
        } else {
            let nav = Nav::Folder(f.rel.clone());
            let selected = (app.nav == nav && !searching)
                || app.x.drag_over.as_deref() == Some(f.rel.as_str());
            let row = folder_row("folder-symbolic", f.name, f.count, f.depth, selected, nav);
            out.push(folder_target(f.rel.clone(), row));
        }
        if new_in == Some(f.rel.as_str()) {
            out.push(name_field(app, f.depth + 1));
        }
    }
    out
}

fn entry<'a>(label: String, on_press: Message) -> Element<'a, Message> {
    let sp = theme::spacing();
    button::custom(text::body(label))
        .padding([sp.space_xxs, sp.space_xs])
        .width(Length::Fill)
        .class(theme::Button::ListItem([8.0; 4]))
        .on_press(on_press)
        .into()
}

fn menu_of<'a>(app: &'a App, target: &MenuTarget) -> Element<'a, Message> {
    let sp = theme::spacing();
    // Choosing an entry closes the menu first.
    let pick = |label: String, then: Message| entry(label, Message::FromMenu(Box::new(then)));
    let mut col = column::with_capacity(4).spacing(sp.space_xxxs);
    match target {
        MenuTarget::Folder(f) => {
            col = col.push(pick(fl!("new-folder"), msg(FolderMsg::New(f.clone()))));
            if !f.is_empty() {
                col = col
                    .push(pick(
                        fl!("folder-rename"),
                        msg(FolderMsg::Rename(f.clone())),
                    ))
                    .push(pick(
                        fl!("move-to"),
                        msg(FolderMsg::AskMove(MoveWhat::Folder(f.clone()))),
                    ))
                    .push(pick(
                        fl!("folder-delete"),
                        msg(FolderMsg::Delete(f.clone())),
                    ));
            }
        }
        MenuTarget::Note(rel) => {
            let pinned = app.vault().note(rel).is_some_and(|n| n.pinned);
            col = col
                .push(pick(
                    if pinned { fl!("unpin") } else { fl!("pin") },
                    Message::Pin,
                ))
                .push(pick(
                    fl!("rename"),
                    Message::Menu(crate::app::MenuAction::Rename),
                ))
                .push(pick(
                    fl!("move-to"),
                    msg(FolderMsg::AskMove(MoveWhat::Note(rel.clone()))),
                ))
                .push(pick(fl!("delete-note"), Message::DeleteNote));
        }
    }
    popup_box(col, MENU_W)
}

/// `row` with a right-click menu.
pub fn with_menu<'a>(target: MenuTarget, row: Element<'a, Message>) -> Element<'a, Message> {
    widget::mouse_area(row)
        .on_right_press(msg(FolderMsg::Menu(target)))
        .into()
}

/// The window's content with the right-click menu over it, at the pointer. The menu belongs to the whole
/// window, not to its row: a toast on screen hides the popups of everything under it.
pub fn menu_layer<'a>(app: &'a App, content: Element<'a, Message>) -> Element<'a, Message> {
    let open = app.x.menu.as_ref();
    // Under the menu: any press beside it closes it and does nothing else.
    let beside: Element<'a, Message> = if open.is_some() {
        widget::mouse_area(widget::space::horizontal().height(Length::Fill))
            .on_press(msg(FolderMsg::CloseMenu))
            .on_right_press(msg(FolderMsg::CloseMenu))
            .into()
    } else {
        widget::space::horizontal().into()
    };
    let area = PressProbe::new(cosmic::iced::widget::stack![content, beside], |at| {
        msg(FolderMsg::Pointer(at))
    });
    let mut pop = widget::popover(area);
    if let Some((target, at)) = open {
        pop = pop
            .position(widget::popover::Position::Point(*at))
            .popup(menu_of(app, target));
    }
    pop.into()
}

pub fn move_dialog(app: &App) -> Option<Element<'_, Message>> {
    let m = app.x.moving.as_ref()?;
    let sp = theme::spacing();
    let input = widget::search_input(fl!("folder-search"), m.query.as_str())
        .id(app.x.move_id.clone())
        .on_input(|t| msg(FolderMsg::Query(t)))
        .on_submit(|_| msg(FolderMsg::Confirm));
    let to = app.destinations();
    let mut list = column::with_capacity(to.len().max(1)).spacing(sp.space_xxxs);
    if to.is_empty() {
        list = list.push(
            container(text::body(fl!("no-results")).class(theme::Text::Custom(muted)))
                .padding(sp.space_xs),
        );
    }
    let count = to.len();
    for (i, f) in to.into_iter().enumerate() {
        let name = if f.is_empty() { fl!("folder-main") } else { f };
        let line = row::with_capacity(2)
            .spacing(sp.space_xs)
            .align_y(Alignment::Center)
            .push(icon::from_name("folder-symbolic").size(16))
            .push(one_line(text::body(name)).width(Length::Fill));
        list = list.push(
            button::custom(line)
                .padding([sp.space_xs, sp.space_xs])
                .width(Length::Fill)
                .class(theme::Button::ListItem([8.0; 4]))
                .selected(i == m.selected)
                .on_press(msg(FolderMsg::Pick(i))),
        );
    }
    let body = column::with_capacity(2)
        .spacing(sp.space_xs)
        .push(input)
        .push(
            widget::scrollable(list)
                .id(app.x.move_list_id.clone())
                .height(Length::Fixed(LIST_H)),
        );
    let mut go = button::suggested(fl!("move"));
    if count > 0 {
        go = go.on_press(msg(FolderMsg::Confirm));
    }
    Some(
        widget::dialog()
            .title(fl!("move-to-title"))
            .control(body)
            .primary_action(go)
            .secondary_action(button::standard(fl!("cancel")).on_press(msg(FolderMsg::Cancel)))
            .into(),
    )
}
