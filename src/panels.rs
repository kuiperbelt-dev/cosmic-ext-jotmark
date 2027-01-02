//! Smaller panels: the dialogs for a name and for tags, the tag strip under the toolbar and the Recently deleted list and pane.

use cosmic::iced::{Alignment, Length};
use cosmic::widget::{self, button, column, container, icon, row, text};
use cosmic::{Element, theme};
use cosmic_ext_parts::empty;
use cosmic_ext_parts::named::alone;

use crate::app::{App, Message, starts_on};
use crate::fl;
use crate::keymap;
use crate::listing;
use crate::rich;
use crate::view::{muted, one_line};

/// The most height the tags of the dialog take before they scroll.
const TAGS_H: f32 = 240.0;

/// Asked when the window is to close and some text can neither be saved nor kept.
pub fn unsaved_dialog(app: &App) -> Option<Element<'_, Message>> {
    app.x.quit_ask.then(|| {
        widget::dialog()
            .title(fl!("unsaved-title"))
            .primary_action(button::suggested(fl!("copy-text")).on_press(Message::CopyUnsaved))
            .secondary_action(starts_on(
                button::standard(fl!("cancel")).on_press(Message::QuitCancel),
            ))
            .tertiary_action(button::destructive(fl!("quit-anyway")).on_press(Message::Closed))
            .into()
    })
}

pub fn rename_dialog(app: &App) -> Option<Element<'_, Message>> {
    let value = app.x.rename_input.as_ref()?;
    let sp = theme::spacing();
    let input = widget::text_input(fl!("rename-placeholder"), value.as_str())
        .id(app.x.rename_id.clone())
        .on_input(Message::RenameInput)
        .on_submit(|_| Message::RenameSubmit);
    // The line is there with nothing on it, so an error moves nothing.
    let error = app
        .x
        .rename_error
        .clone()
        .unwrap_or_else(|| " ".to_string());
    let body = column::with_capacity(2)
        .spacing(sp.space_xxs)
        .push(input)
        .push(text::caption(error).class(theme::Text::Custom(|t| {
            cosmic::iced::widget::text::Style {
                color: Some(t.cosmic().destructive_text_color().into()),
                ..Default::default()
            }
        })));
    Some(
        widget::dialog()
            .title(fl!("rename-title"))
            .body(fl!("rename-body"))
            .control(body)
            .primary_action(button::suggested(fl!("rename")).on_press(Message::RenameSubmit))
            .secondary_action(button::standard(fl!("cancel")).on_press(Message::RenameCancel))
            .into(),
    )
}

/// The tags of the marked note, without opening it: every tag in use to switch on or off, and a field for a new one.
pub fn tags_dialog(app: &App) -> Option<Element<'_, Message>> {
    let mut all = app.x.tags_ask.clone()?;
    let title = app.vault().note(app.open_rel()?)?.title.clone();
    let sp = theme::spacing();
    let (front, inline) = app.open_tags();
    for t in front.iter().chain(&inline) {
        if !all.contains(t) {
            all.push(t.clone());
        }
    }
    let chips = all.into_iter().map(|t| {
        let label = format!("#{t}");
        // A tag written in the text goes only with the text.
        if inline.contains(&t) {
            return widget::tooltip(
                button::suggested(label),
                text::caption(fl!("tag-in-text")),
                widget::tooltip::Position::Top,
            )
            .into();
        }
        let chip = if front.contains(&t) {
            button::suggested(label)
        } else {
            button::standard(label)
        };
        chip.on_press(Message::TagSwitch(t)).into()
    });
    let chips: Vec<Element<'_, Message>> = chips.collect();
    let input = widget::text_input(fl!("tag-add"), app.x.tag_input.as_str())
        .id(app.x.tag_id.clone())
        .on_input(Message::TagInput)
        .on_submit(|_| Message::TagAdd);
    let mut body = column::with_capacity(2).spacing(sp.space_s).push(input);
    if !chips.is_empty() {
        let line = widget::flex_row(chips).spacing(sp.space_xxs);
        // The scroll bar stands beside the tags.
        let line = container(line).padding([0, sp.space_s, 0, 0]);
        body = body.push(container(widget::scrollable(line)).max_height(TAGS_H));
    }
    Some(
        widget::dialog()
            .title(fl!("tags-title", name = title))
            .control(body)
            .primary_action(button::suggested(fl!("done")).on_press(Message::TagsDone))
            .into(),
    )
}

/// Asked before notes leave Recently deleted: nothing brings them back.
pub fn purge_dialog(app: &App) -> Option<Element<'_, Message>> {
    let count = app.x.purge_ask.as_ref()?.len();
    Some(
        widget::dialog()
            .title(fl!("purge-title", count = count))
            .primary_action(
                button::destructive(fl!("delete-forever")).on_press(Message::TrashEmpty),
            )
            .secondary_action(starts_on(
                button::standard(fl!("cancel")).on_press(Message::TrashKeep),
            ))
            .into(),
    )
}

/// The open note's tags as chips: ones in the frontmatter can be removed, ones written in the text cannot.
pub fn tag_strip(app: &App) -> Element<'_, Message> {
    let sp = theme::spacing();
    let (front, inline) = app.open_tags();
    let mut r = row::with_capacity(front.len() + inline.len() + 2)
        .spacing(sp.space_xxs)
        .align_y(Alignment::Center);
    for t in front {
        let chip = row::with_capacity(2)
            .align_y(Alignment::Center)
            .push(text::caption(format!("#{t}")))
            .push(
                button::icon(icon::from_name("window-close-symbolic").size(12))
                    .extra_small()
                    .tooltip(fl!("tag-remove"))
                    .on_press(Message::TagRemove(t)),
            );
        r = r.push(chip_box(chip));
    }
    for t in inline {
        r = r.push(chip_box(
            text::caption(format!("#{t}")).class(theme::Text::Custom(muted)),
        ));
    }
    // Its place among the tags changes with each one added.
    r = r.push(alone(
        widget::text_input(fl!("tag-add"), app.x.tag_input.as_str())
            .id(app.x.tag_id.clone())
            .on_input(Message::TagInput)
            .on_submit(|_| Message::TagAdd)
            .width(Length::Fixed(180.0)),
    ));
    container(r)
        .padding([0, sp.space_s, sp.space_xs, sp.space_s])
        .into()
}

fn chip_box<'a>(e: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let sp = theme::spacing();
    container(e)
        .padding([sp.space_xxxs, sp.space_xs])
        .class(theme::Container::custom(|t| {
            let c = t.cosmic();
            cosmic::iced::widget::container::Style {
                background: Some(cosmic::iced::Background::Color(
                    c.primary_component_color().into(),
                )),
                border: cosmic::iced::Border {
                    radius: c.corner_radii.radius_l.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        }))
        .into()
}

/// The middle column in the Recently deleted view.
pub fn trash_list(app: &App) -> Element<'_, Message> {
    let sp = theme::spacing();
    let n = app.x.trash.len();
    let head = row::with_capacity(2)
        .align_y(Alignment::Center)
        .spacing(sp.space_xs)
        .push(text::title4(fl!("recently-deleted")))
        .push(text::caption(fl!("notes-count", count = n)).class(theme::Text::Custom(muted)));
    let mut col = column::with_capacity(n + 2).spacing(sp.space_xxxs);
    col = col.push(container(head).padding([sp.space_xs, sp.space_s]));
    if n == 0 {
        let page = empty::page("edit-delete-symbolic", fl!("trash-none"));
        return col.push(page.view()).height(Length::Fill).into();
    } else {
        let empty = button::standard(fl!("trash-empty")).on_press(Message::TrashAskEmpty);
        col = col
            .push(
                container(text::caption(fl!("trash-hint")).class(theme::Text::Custom(muted)))
                    .padding([0, sp.space_s, 0, sp.space_s]),
            )
            .push(container(empty).padding([sp.space_xs, sp.space_s]));
    }
    let now = chrono::Local::now();
    for t in &app.x.trash {
        let selected = app.x.trash_sel.as_deref() == Some(t.name.as_str());
        let when = match listing::stamp(t.deleted_local(), now, app.h24) {
            listing::Stamp::Time(s) | listing::Stamp::Date(s) => s,
            listing::Stamp::Yesterday => fl!("group-yesterday"),
        };
        let second = row::with_capacity(2)
            .spacing(sp.space_xs)
            .push(text::caption(when))
            .push(
                one_line(text::caption(t.preview.clone()).class(theme::Text::Custom(muted)))
                    .width(Length::Fill),
            );
        let c = column::with_capacity(2)
            .spacing(sp.space_xxxs)
            .push(one_line(
                text::body(t.title.clone()).font(cosmic::font::bold()),
            ))
            .push(second);
        col = col.push(
            button::custom(c)
                .padding([sp.space_xs, sp.space_s])
                .width(Length::Fill)
                .class(crate::view::row_button(selected))
                .selected(selected)
                .on_press(Message::TrashSelect(t.name.clone())),
        );
    }
    widget::scrollable(col).height(Length::Fill).into()
}

/// The right pane in the Recently deleted view: the note, read only, with Restore and Delete for good.
pub fn trash_pane(app: &App) -> Element<'_, Message> {
    let sp = theme::spacing();
    let Some(t) = app.trash_selected() else {
        // Beside an empty list its page says it already.
        if app.x.trash.is_empty() {
            return widget::space::horizontal().into();
        }
        return empty::page("edit-delete-symbolic", fl!("trash-pick")).view();
    };
    let mut bar = row::with_capacity(5)
        .spacing(sp.space_xs)
        .align_y(Alignment::Center);
    if app.narrow {
        bar = bar.push(
            button::text(fl!("back"))
                .leading_icon(icon::from_name("go-previous-symbolic").size(16))
                .on_press(Message::Back),
        );
    }
    let bar = bar
        .push(
            button::suggested(fl!("restore"))
                .leading_icon(icon::from_name("edit-undo-symbolic").size(16))
                .on_press(Message::TrashRestore),
        )
        .push(
            button::standard(fl!("delete-forever"))
                .leading_icon(icon::from_name("edit-delete-symbolic").size(16))
                .on_press(Message::TrashPurge),
        );
    // The date is left out where the buttons need the room.
    let bar = if app.narrow || app.editor_width() < 520.0 {
        bar
    } else {
        bar.push(widget::space::horizontal()).push(
            text::caption(fl!(
                "deleted-on",
                when = listing::long_date(t.deleted_local(), app.h24)
            ))
            .class(theme::Text::Custom(muted)),
        )
    };
    let page = container(
        container(match &app.x.trash_text {
            Some(text) => crate::page_view::read_only(app, text),
            None => widget::scrollable(rich::view(&t.body, &app.x.images, app.things(false)))
                .height(Length::Fill)
                .into(),
        })
        .max_width(680.0)
        .padding([sp.space_xs, sp.space_m]),
    )
    .center_x(Length::Fill)
    .height(Length::Fill);
    column::with_capacity(2)
        .push(container(bar).padding([sp.space_xs, sp.space_s]))
        .push(page)
        .into()
}

/// The first-run line above the note list.
pub fn quick_key_offer<'a>() -> Element<'a, Message> {
    let sp = theme::spacing();
    let buttons = row::with_capacity(2)
        .spacing(sp.space_xs)
        .push(button::suggested(fl!("quick-key-set-up")).on_press(Message::KeyInstall))
        .push(button::standard(fl!("quick-key-not-now")).on_press(Message::KeyNotNow));
    let card = container(
        column::with_capacity(2)
            .spacing(sp.space_xxs)
            .push(text::body(fl!("quick-key-offer")))
            .push(buttons),
    )
    .padding(sp.space_s)
    .width(Length::Fill)
    .class(theme::Container::Card);
    container(card).padding([0, sp.space_s]).into()
}

/// Settings > Quick Note: what the key does, with the button that changes it.
pub fn quick_key_section(app: &App) -> Element<'_, Message> {
    use crate::keys::State;
    let sp = theme::spacing();
    if crate::in_flatpak() {
        let body = column::with_capacity(2)
            .spacing(sp.space_xxs)
            .push(text::body(fl!("quick-key-flatpak")))
            .push(text::monotext(crate::keys::flatpak_command()));
        return widget::settings::section()
            .title(fl!("quick-note"))
            .add(container(body).padding([sp.space_xs, sp.space_s]))
            .into();
    }
    let (says, action): (String, Option<Element<'_, Message>>) = match app.quick_key_state() {
        Some(State::Ours) => (
            fl!("quick-key-bound"),
            Some(
                button::standard(fl!("quick-key-remove"))
                    .on_press(Message::KeyRemove)
                    .into(),
            ),
        ),
        Some(State::Free) => (
            fl!("quick-key-free"),
            Some(
                button::standard(fl!("quick-key-set-up"))
                    .on_press(Message::KeyInstall)
                    .into(),
            ),
        ),
        Some(State::Taken(_)) | None => (fl!("quick-key-taken"), None),
    };
    let mut line: Vec<Element<'_, Message>> = vec![text::body(says).width(Length::Fill).into()];
    line.extend(action);
    widget::settings::section()
        .title(fl!("quick-note"))
        .add(widget::settings::item_row(line))
        .into()
}

/// Every key, grouped, from the table the app itself reads.
pub fn shortcuts<'a>(new_editor: bool) -> Element<'a, Message> {
    let all = keymap::listed(new_editor);
    let sections = keymap::Group::ALL
        .into_iter()
        .filter(|g| all.iter().any(|k| k.group == *g))
        .map(|g| {
            let mut s = widget::settings::section().title(g.title());
            for k in all.iter().filter(|k| k.group == g) {
                s = s.add(widget::settings::item(
                    k.label.clone(),
                    text::body(keymap::label(k)).class(theme::Text::Custom(muted)),
                ));
            }
            s.into()
        })
        .collect();
    widget::settings::view_column(sections).into()
}
