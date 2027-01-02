//! Sync in the window: the account section of Settings, the state line of the sidebar, the merged
//! line under a note's date, and the Conflicts list and view.

use cosmic::iced::{Alignment, Length};
use cosmic::widget::{self, button, column, container, icon, row, text};
use cosmic::{Element, theme};
use cosmic_ext_parts::{empty, motion};
use notes_sync::ConflictKind;
use notes_sync::merge::Piece;

use crate::app::{App, Message, SaveState, Stop, SyncMsg, SyncWith, starts_on};
use crate::fl;
use crate::syncing::{DRIVE_NAME, Status};
use crate::view::{list_item, muted, one_line, row_button};

fn local_time(unix: i64, h24: bool) -> String {
    chrono::DateTime::from_timestamp(unix, 0)
        .map(|t| crate::listing::time_of_day(t.with_timezone(&chrono::Local).time(), h24))
        .unwrap_or_default()
}

/// Two arrows in a circle: syncing, or waiting to.
const ARROWS: &str = "emblem-synchronizing-symbolic";

/// The icon of a state. The arrows turn while a sync runs.
fn state_icon<'a>(app: &App, name: &'static str) -> Element<'a, Message> {
    let turns = app.s.status == Some(Status::Syncing) && name == ARROWS;
    motion::turning(icon::from_name(name).size(14).handle(), 14, turns)
}

/// Icon and words for the account's state, or `None` without an account.
pub fn status(app: &App) -> Option<(&'static str, String)> {
    let st = app.s.status.as_ref()?;
    let waiting = app.s.pending.len();
    Some(match st {
        Status::Syncing => (ARROWS, fl!("sync-syncing")),
        Status::Synced(_) if !app.s.failed.is_empty() => (
            "dialog-warning-symbolic",
            fl!("sync-not-synced", count = app.s.failed.len()),
        ),
        Status::Synced(_) if waiting > 0 => (ARROWS, fl!("sync-waiting", count = waiting)),
        Status::Synced(_) => ("emblem-ok-symbolic", fl!("sync-synced")),
        Status::Offline if waiting > 0 => (
            "network-disconnected-symbolic",
            format!(
                "{}, {}",
                fl!("sync-offline"),
                fl!("sync-waiting", count = waiting)
            ),
        ),
        Status::Offline => ("network-disconnected-symbolic", fl!("sync-offline")),
        Status::SignIn => ("dialog-warning-symbolic", fl!("sync-sign-in")),
        Status::Full => (
            "dialog-warning-symbolic",
            fl!("sync-server-full", service = service(app)),
        ),
        Status::Paused => ("dialog-warning-symbolic", fl!("sync-paused")),
        Status::Failed => ("dialog-warning-symbolic", fl!("sync-failed")),
    })
}

/// Which wording a text takes: the folder's account is Google Drive or a server.
fn service(app: &App) -> &'static str {
    if app.account().is_some_and(|a| a.drive) {
        "drive"
    } else {
        "server"
    }
}

/// How many paths the deletion question lists before "and N more".
const ASK_LIST: usize = 8;

/// Why a connection was not taken, in the color of a warning.
fn error_line<'a>(e: &str) -> Element<'a, Message> {
    text::caption(e.to_string())
        .class(theme::Text::Custom(|t| cosmic::iced::widget::text::Style {
            color: Some(t.cosmic().destructive_text_color().into()),
            ..Default::default()
        }))
        .into()
}

fn sign_in_button<'a>() -> Element<'a, Message> {
    button::suggested(fl!("sign-in"))
        .on_press(Message::Sync(SyncMsg::SignInShow))
        .into()
}

/// The new password for a refused account. Its address and user name are shown, not changed.
pub fn sign_in_dialog(app: &App) -> Option<Element<'_, Message>> {
    let s = app.s.sign_in.as_ref()?;
    let sp = theme::spacing();
    let mut body = column::with_capacity(8)
        .spacing(sp.space_xxs)
        .push(text::caption_heading(fl!("webdav-url")))
        .push(widget::text_input("", s.account.url.as_str()))
        .push(text::caption_heading(fl!("webdav-user")))
        .push(widget::text_input("", s.account.user.as_str()))
        .push(text::caption_heading(fl!("webdav-password")))
        .push(
            widget::secure_input("", s.password.as_str(), None, true)
                .id(app.x.sign_in_field.clone())
                .on_input(|t| Message::Sync(SyncMsg::SignInPassword(t)))
                .on_submit(|_| Message::Sync(SyncMsg::SignInSubmit)),
        );
    if let Some(e) = &s.error {
        body = body.push(error_line(e));
    }
    let ready = !s.busy && !s.password.is_empty();
    Some(
        widget::dialog()
            .title(fl!("sign-in-title"))
            .control(body)
            .primary_action(
                button::suggested(if s.busy {
                    fl!("webdav-checking")
                } else {
                    fl!("sign-in-do")
                })
                .on_press_maybe(ready.then_some(Message::Sync(SyncMsg::SignInSubmit))),
            )
            .secondary_action(
                button::standard(fl!("cancel")).on_press(Message::Sync(SyncMsg::SignInCancel)),
            )
            .into(),
    )
}

/// The question a stopped run asks: the deletions it would make, or the empty folder.
pub fn ask_dialog(app: &App) -> Option<Element<'_, Message>> {
    if !app.s.ask_open {
        return None;
    }
    match app.s.stop {
        Some(Stop::Empty) => {
            return Some(
                widget::dialog()
                    .title(fl!("ask-empty-title"))
                    .body(fl!("ask-empty-body"))
                    .icon(icon::from_name("dialog-warning-symbolic").size(48))
                    .primary_action(starts_on(
                        button::suggested(fl!("ask-retry")).on_press(Message::Sync(SyncMsg::Now)),
                    ))
                    .secondary_action(
                        button::standard(fl!("ask-download"))
                            .on_press(Message::Sync(SyncMsg::DownloadAll)),
                    )
                    .tertiary_action(
                        button::standard(fl!("ask-later"))
                            .on_press(Message::Sync(SyncMsg::AskLater)),
                    )
                    .into(),
            );
        }
        Some(stop @ (Stop::ServerChanged | Stop::VaultRestored)) => {
            let (title, body) = if stop == Stop::ServerChanged {
                (
                    fl!("ask-server-title", service = service(app)),
                    fl!("ask-server-body"),
                )
            } else {
                (fl!("ask-restored-title"), fl!("ask-restored-body"))
            };
            return Some(
                widget::dialog()
                    .title(title)
                    .body(body)
                    .icon(icon::from_name("dialog-warning-symbolic").size(48))
                    .primary_action(starts_on(
                        button::suggested(fl!("ask-merge"))
                            .on_press(Message::Sync(SyncMsg::MergeOnly)),
                    ))
                    .tertiary_action(
                        button::standard(fl!("ask-later"))
                            .on_press(Message::Sync(SyncMsg::AskLater)),
                    )
                    .into(),
            );
        }
        None => {}
    }
    let d = app.s.ask.as_ref()?;
    let sp = theme::spacing();
    let mut body = column::with_capacity(4).spacing(sp.space_xs);
    for (head, paths) in [
        (fl!("ask-delete-remote", service = service(app)), &d.remote),
        (fl!("ask-delete-local"), &d.local),
    ] {
        if paths.is_empty() {
            continue;
        }
        let mut list = column::with_capacity(ASK_LIST + 2).push(text::caption_heading(head));
        for p in paths.iter().take(ASK_LIST) {
            list = list.push(one_line(text::caption(format!(
                "• {}",
                p.trim_end_matches(".md")
            ))));
        }
        if paths.len() > ASK_LIST {
            list = list.push(
                text::caption({
                    let more = paths.len() - ASK_LIST;
                    fl!("ask-delete-more", count = more)
                })
                .class(theme::Text::Custom(muted)),
            );
        }
        body = body.push(list);
    }
    let total = d.remote.len() + d.local.len();
    Some(
        widget::dialog()
            .title(fl!("ask-delete-title", count = total))
            .icon(icon::from_name("dialog-warning-symbolic").size(48))
            .control(body)
            .primary_action(starts_on(
                button::suggested(fl!("ask-keep")).on_press(Message::Sync(SyncMsg::DeletionsKeep)),
            ))
            .secondary_action(
                button::destructive(fl!("ask-delete"))
                    .on_press(Message::Sync(SyncMsg::DeletionsAllow)),
            )
            .tertiary_action(
                button::standard(fl!("ask-later")).on_press(Message::Sync(SyncMsg::AskLater)),
            )
            .into(),
    )
}

/// The sidebar's heading over the folders when the folder syncs: "WebDAV ✓ Synced", and the number
/// of changes waiting under it.
/// The one line at the foot of the sidebar: whether what was typed is saved, and with an account whether it is
/// synced.
pub fn state_line(app: &App) -> Element<'_, Message> {
    let sp = theme::spacing();
    let (icon_name, words) = match app.save_state() {
        SaveState::Failed => ("dialog-warning-symbolic", fl!("save-failed")),
        SaveState::Unsaved => ("document-save-symbolic", fl!("saving")),
        SaveState::Saved => status(app).unwrap_or(("emblem-ok-symbolic", fl!("saved"))),
    };
    let warning = icon_name == "dialog-warning-symbolic";
    let mut words = text::caption(words);
    if warning {
        words = words.class(theme::Text::Custom(|t| cosmic::iced::widget::text::Style {
            color: Some(t.cosmic().warning_text_color().into()),
            ..Default::default()
        }));
    }
    let line = row::with_capacity(2)
        .spacing(sp.space_xs)
        .align_y(Alignment::Center)
        .padding([0, sp.space_xs])
        .push(state_icon(app, icon_name))
        .push(words.width(Length::Fill));
    match app.s.status {
        Some(Status::SignIn) => column::with_capacity(2)
            .spacing(sp.space_xxs)
            .push(line)
            .push(container(sign_in_button()).padding([0, sp.space_xs]))
            .into(),
        // The question that stopped sync is asked again from here.
        Some(Status::Paused) => button::custom(container(line).center_y(Length::Fill))
            .padding(0)
            .height(Length::Fixed(sp.space_l.into()))
            .width(Length::Fill)
            .class(list_item())
            .on_press(Message::Sync(SyncMsg::AskShow))
            .into(),
        _ => line.into(),
    }
}

// ---- settings

pub fn settings_section(app: &App) -> Element<'_, Message> {
    let mut section = widget::settings::section().title(fl!("settings-sync"));
    if let Some(acct) = app.account() {
        let (icon_name, words) = status(app).unwrap_or(("emblem-ok-symbolic", String::new()));
        let words = match &app.s.status {
            Some(Status::Synced(t)) if app.s.pending.is_empty() && app.s.failed.is_empty() => {
                fl!("sync-synced-at", time = local_time(*t, app.h24))
            }
            _ => words,
        };
        let who = column::with_capacity(2)
            .width(Length::Fill)
            .push(text::body(if acct.drive {
                DRIVE_NAME.to_string()
            } else {
                fl!("webdav")
            }))
            .push(
                text::caption(if acct.drive {
                    fl!("drive-only-own")
                } else {
                    format!("{} · {}", acct.user, acct.label())
                })
                .class(theme::Text::Custom(muted)),
            );
        section = section.add(widget::settings::item_row(vec![
            icon::from_name("network-server-symbolic").size(24).into(),
            who.into(),
        ]));
        let said: Element<'_, Message> = if app.s.status == Some(Status::Paused) {
            button::text(words)
                .leading_icon(icon::from_name(icon_name).size(14))
                .on_press(Message::Sync(SyncMsg::AskShow))
                .into()
        } else {
            row::with_capacity(2)
                .spacing(theme::spacing().space_xxs)
                .align_y(Alignment::Center)
                .push(state_icon(app, icon_name))
                .push(text::body(words))
                .into()
        };
        let next: Element<'_, Message> = if app.s.status == Some(Status::SignIn) {
            sign_in_button()
        } else {
            button::standard(fl!("sync-now"))
                .on_press_maybe(
                    (app.s.status != Some(Status::Syncing)).then_some(Message::Sync(SyncMsg::Now)),
                )
                .into()
        };
        section = section.add(if app.s.drive_wait.is_some() {
            drive_waiting()
        } else {
            widget::settings::item_row(vec![container(said).width(Length::Fill).into(), next])
                .into()
        });
        if let Some(e) = app.s.drive_error.as_ref().filter(|_| acct.drive) {
            section = section.add(error_line(e));
        }
        if !app.s.failed.is_empty() {
            // The status line above counts them; this names each with its reason.
            let mut list = column::with_capacity(app.s.failed.len()).width(Length::Fill);
            for (path, why) in &app.s.failed {
                list = list.push(one_line(
                    text::caption(format!(
                        "{} · {}",
                        path.trim_end_matches(".md"),
                        not_synced(why, service(app))
                    ))
                    .class(theme::Text::Custom(muted)),
                ));
            }
            section = section.add(widget::settings::item_row(vec![list.into()]));
        }
        // Apart from Sync now, so that one is not hit for the other.
        section = section.add(widget::settings::item_row(vec![
            widget::space::horizontal().width(Length::Fill).into(),
            remove_button(),
        ]));
    } else {
        let mut choices = vec![(SyncWith::Nothing, fl!("sync-with-nothing"))];
        if app.google().is_some() {
            choices.push((SyncWith::Drive, DRIVE_NAME.to_string()));
        }
        choices.push((SyncWith::Server, fl!("webdav")));
        for (with, name) in choices {
            section = section.add(
                widget::radio(
                    text::body(name).width(Length::Fill),
                    with,
                    Some(app.s.with),
                    |with| Message::Sync(SyncMsg::With(with)),
                )
                .width(Length::Fill),
            );
        }
        section = match app.s.with {
            SyncWith::Nothing => section,
            SyncWith::Drive if app.s.drive_wait.is_some() => section.add(drive_waiting()),
            SyncWith::Drive => section.add(drive_offer(app)),
            SyncWith::Server => server_form(app, section),
        };
    }
    section.into()
}

/// The address, user name and password of a server, and the button that tries them.
fn server_form<'a>(
    app: &'a App,
    mut section: widget::settings::Section<'a, Message>,
) -> widget::settings::Section<'a, Message> {
    let busy = app.s.form_busy;
    let ready = !busy && !app.s.form_url.trim().is_empty() && !app.s.form_user.trim().is_empty();
    let url = widget::text_input("https://", app.s.form_url.as_str())
        .on_input(|t| Message::Sync(SyncMsg::AccountUrl(t)))
        .on_submit(|_| Message::Sync(SyncMsg::AccountConnect));
    let user = widget::text_input("", app.s.form_user.as_str())
        .on_input(|t| Message::Sync(SyncMsg::AccountUser(t)))
        .on_submit(|_| Message::Sync(SyncMsg::AccountConnect));
    let password = widget::secure_input("", app.s.form_password.as_str(), None, true)
        .on_input(|t| Message::Sync(SyncMsg::AccountPassword(t)))
        .on_submit(|_| Message::Sync(SyncMsg::AccountConnect));
    section = section
        .add(field(
            fl!("webdav-url"),
            url.into(),
            Some(fl!("webdav-url-hint")),
        ))
        .add(field(fl!("webdav-user"), user.into(), None))
        .add(field(
            fl!("webdav-password"),
            password.into(),
            Some(fl!("webdav-password-hint")),
        ));
    let go = button::suggested(if busy {
        fl!("webdav-checking")
    } else {
        fl!("webdav-connect")
    })
    .on_press_maybe(ready.then_some(Message::Sync(SyncMsg::AccountConnect)));
    let said: Element<'_, Message> = match &app.s.form_error {
        Some(e) => error_line(e),
        None => widget::space::horizontal().into(),
    };
    section = section.add(widget::settings::item_row(vec![
        container(said).width(Length::Fill).into(),
        go.into(),
    ]));
    section
}

fn remove_button<'a>() -> Element<'a, Message> {
    button::standard(fl!("webdav-remove"))
        .on_press(Message::Sync(SyncMsg::AccountRemove))
        .into()
}

/// The row that starts Google Drive, what it will see, and what became of the last try under it.
fn drive_offer(app: &App) -> Element<'_, Message> {
    if let Some(account) = app.drive_elsewhere() {
        let folder = account.vault.display().to_string();
        let who = column::with_capacity(2)
            .spacing(theme::spacing().space_xxs)
            .width(Length::Fill)
            .push(text::body(DRIVE_NAME))
            .push(
                text::caption(fl!("webdav-syncs", folder = folder))
                    .class(theme::Text::Custom(muted)),
            );
        return widget::settings::item_row(vec![who.into(), remove_button()]).into();
    }
    let line = row::with_capacity(2)
        .spacing(theme::spacing().space_xs)
        .align_y(Alignment::Center)
        .push(
            container(text::caption(fl!("drive-only-own")).class(theme::Text::Custom(muted)))
                .width(Length::Fill),
        )
        .push(
            button::suggested(fl!("webdav-connect"))
                .on_press_maybe((!app.s.form_busy).then_some(Message::Sync(SyncMsg::DriveConnect))),
        );
    column::with_capacity(2)
        .spacing(theme::spacing().space_xxs)
        .push(line)
        .push_maybe(app.s.drive_error.as_deref().map(error_line))
        .into()
}

/// The row while the browser is waited for.
fn drive_waiting<'a>() -> Element<'a, Message> {
    widget::settings::item_row(vec![
        container(text::body(fl!("drive-waiting")))
            .width(Length::Fill)
            .into(),
        button::standard(fl!("cancel"))
            .on_press(Message::Sync(SyncMsg::DriveCancel))
            .into(),
    ])
    .into()
}

/// Why a note is not synced, in words. The log has the server's own.
fn not_synced(why: &str, service: &'static str) -> String {
    if why == notes_sync::provider::Error::Full.to_string() {
        return fl!("sync-server-full", service = service);
    }
    match why.strip_prefix("server error: ") {
        Some(code) if code.contains("507") => fl!("sync-server-full", service = service),
        Some(_) => fl!("sync-not-taken", service = service),
        None => why.to_string(),
    }
}

/// A row of the connection form: the name at the left, the field at the right, and a line under both when the name
/// alone would mislead.
fn field<'a>(
    name: String,
    input: Element<'a, Message>,
    hint: Option<String>,
) -> Element<'a, Message> {
    let sp = theme::spacing();
    let line = row::with_capacity(2)
        .spacing(sp.space_xs)
        .align_y(Alignment::Center)
        .push(text::body(name).width(Length::FillPortion(2)))
        .push(container(input).width(Length::FillPortion(3)));
    column::with_capacity(2)
        .spacing(sp.space_xxs)
        .push(line)
        .push_maybe(hint.map(|h| text::caption(h).class(theme::Text::Custom(muted))))
        .into()
}

// ---- merged line

fn pill<'a>(e: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let sp = theme::spacing();
    container(e)
        .padding([sp.space_xxxs, sp.space_s])
        .class(theme::Container::custom(|t| {
            let c = t.cosmic();
            cosmic::iced::widget::container::Style {
                background: Some(cosmic::iced::Background::Color(
                    c.primary_component_color().into(),
                )),
                border: cosmic::iced::Border {
                    radius: c.corner_radii.radius_m.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        }))
        .into()
}

/// "Merged changes from another device, 18:58 · Show · Undo", and the changes when shown.
pub fn merged_line(app: &App) -> Option<Element<'_, Message>> {
    let m = app.open_merge()?;
    let sp = theme::spacing();
    let line = row::with_capacity(4)
        .spacing(sp.space_xs)
        .align_y(Alignment::Center)
        .push(icon::from_name(ARROWS).size(14))
        .push(
            text::caption(fl!("merged-line", time = local_time(m.time, app.h24)))
                .class(theme::Text::Custom(muted)),
        )
        .push(
            button::text(if app.s.show_merge {
                fl!("merged-hide")
            } else {
                fl!("merged-show")
            })
            .on_press(Message::Sync(SyncMsg::MergeShow)),
        )
        .push(button::standard(fl!("merged-undo")).on_press(Message::Sync(SyncMsg::MergeUndo)));
    let mut col = column::with_capacity(2)
        .spacing(sp.space_xxs)
        .push(pill(line));
    if app.s.show_merge {
        let mut list = column::with_capacity(m.changes.len()).spacing(sp.space_xxxs);
        for c in &m.changes {
            list = list.push(
                row::with_capacity(2)
                    .spacing(sp.space_xs)
                    .align_y(Alignment::Center)
                    .push(accent_bar())
                    .push(text::caption(c.clone())),
            );
        }
        col = col.push(container(list).padding([0, sp.space_s]));
    }
    Some(col.into())
}

/// Over a note that was also changed somewhere else, until that is settled.
pub fn conflict_line(app: &App) -> Option<Element<'_, Message>> {
    let rel = app.open_rel()?;
    app.s
        .conflicts
        .iter()
        .find(|c| c.path == rel && c.kind == ConflictKind::Edited)?;
    let sp = theme::spacing();
    let line = row::with_capacity(3)
        .spacing(sp.space_xs)
        .align_y(Alignment::Center)
        .push(icon::from_name("dialog-warning-symbolic").size(14))
        .push(text::body(fl!("conflict-line")))
        .push(
            button::text(fl!("conflict-compare"))
                .on_press(Message::Sync(SyncMsg::ConflictCompare(rel.to_string()))),
        );
    Some(pill(line))
}

fn accent_bar<'a>() -> Element<'a, Message> {
    container(widget::space::horizontal().width(Length::Fixed(3.0)))
        .height(Length::Fixed(16.0))
        .class(theme::Container::custom(|t| {
            cosmic::iced::widget::container::Style {
                background: Some(cosmic::iced::Background::Color(
                    t.cosmic().accent.base.into(),
                )),
                ..Default::default()
            }
        }))
        .into()
}

// ---- conflicts

fn title_of(app: &App, path: &str) -> String {
    app.vault()
        .note(path)
        .map(|n| n.title.clone())
        .unwrap_or_else(|| notes_core::split_ext(path).0.to_string())
}

/// The middle column in the Conflicts view.
pub fn conflict_list(app: &App) -> Element<'_, Message> {
    let sp = theme::spacing();
    let head = row::with_capacity(2)
        .align_y(Alignment::Center)
        .spacing(sp.space_xs)
        .push(text::title4(fl!("conflicts")))
        .push(
            text::caption(fl!("notes-count", count = app.s.conflicts.len()))
                .class(theme::Text::Custom(muted)),
        );
    let mut col = column::with_capacity(app.s.conflicts.len() + 2).spacing(sp.space_xxxs);
    col = col.push(container(head).padding([sp.space_xs, sp.space_s]));
    if app.s.conflicts.is_empty() {
        let page = empty::page("emblem-ok-symbolic", fl!("conflicts-none"));
        return col.push(page.view()).height(Length::Fill).into();
    } else {
        col = col.push(
            container(
                text::caption_heading(fl!("conflicts-needs-decision"))
                    .class(theme::Text::Custom(muted)),
            )
            .padding([sp.space_s, sp.space_s, sp.space_xxs, sp.space_s]),
        );
    }
    let sel = app.s.conflict.as_ref().map(|v| v.conflict.path.as_str());
    for c in &app.s.conflicts {
        let what = match c.kind {
            ConflictKind::Edited => fl!("conflict-row-edited"),
            ConflictKind::DeletedRemotely => fl!("conflict-deleted-remotely"),
            ConflictKind::DeletedLocally => fl!("conflict-deleted-locally"),
        };
        let folder = notes_core::folder_of(&c.path).to_string();
        let mut body = column::with_capacity(3).spacing(sp.space_xxxs).push(
            row::with_capacity(2)
                .spacing(sp.space_xxs)
                .align_y(Alignment::Center)
                .push(icon::from_name("dialog-warning-symbolic").size(14))
                .push(one_line(
                    text::body(title_of(app, &c.path)).font(cosmic::font::bold()),
                )),
        );
        body = body.push(one_line(
            text::caption(what).class(theme::Text::Custom(muted)),
        ));
        if !folder.is_empty() {
            body = body.push(
                row::with_capacity(2)
                    .spacing(sp.space_xxs)
                    .align_y(Alignment::Center)
                    .push(icon::from_name("folder-symbolic").size(12))
                    .push(one_line(
                        text::caption(folder).class(theme::Text::Custom(muted)),
                    )),
            );
        }
        let selected = sel == Some(c.path.as_str());
        col = col.push(
            button::custom(body)
                .padding([sp.space_xs, sp.space_s])
                .width(Length::Fill)
                .class(row_button(selected))
                .selected(selected)
                .on_press(Message::Sync(SyncMsg::ConflictSelect(c.path.clone()))),
        );
    }
    widget::scrollable(col).height(Length::Fill).into()
}

fn tinted<'a>(
    e: impl Into<Element<'a, Message>>,
    warn: bool,
) -> container::Container<'a, Message, cosmic::Theme> {
    container(e).class(theme::Container::custom(move |t| {
        let c = t.cosmic();
        let mut bg: cosmic::iced::Color = if warn {
            c.warning.base.into()
        } else {
            c.primary_component_color().into()
        };
        if warn {
            bg.a = 0.18;
        }
        cosmic::iced::widget::container::Style {
            background: Some(cosmic::iced::Background::Color(bg)),
            border: cosmic::iced::Border {
                radius: c.corner_radii.radius_s.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }))
}

/// One side of a clash: its heading, the lines, and its button.
fn side<'a>(
    icon_name: &'static str,
    title: String,
    lines: &[String],
    button_msg: Message,
    many: bool,
) -> Element<'a, Message> {
    let sp = theme::spacing();
    let mut body = column::with_capacity(lines.len().max(1)).spacing(sp.space_xxxs);
    if lines.is_empty() {
        body = body.push(text::body(fl!("conflict-empty-lines")).class(theme::Text::Custom(muted)));
    }
    for l in lines {
        body = body.push(text::body(l.clone()));
    }
    let card = column::with_capacity(3)
        .spacing(sp.space_xs)
        .push(
            row::with_capacity(2)
                .spacing(sp.space_xs)
                .align_y(Alignment::Center)
                .push(icon::from_name(icon_name).size(16))
                .push(text::body(title).font(cosmic::font::bold())),
        )
        .push(tinted(body, true).padding(sp.space_xs).width(Length::Fill))
        .push(
            container(
                button::standard(if many {
                    fl!("conflict-use-these")
                } else {
                    fl!("conflict-use")
                })
                .on_press(button_msg),
            )
            .align_x(Alignment::End)
            .width(Length::Fill),
        );
    tinted(card, false)
        .padding(sp.space_s)
        .width(Length::FillPortion(1))
        .into()
}

/// The right pane in the Conflicts view.
pub fn conflict_pane(app: &App) -> Element<'_, Message> {
    let sp = theme::spacing();
    let Some(v) = app.s.conflict.as_ref() else {
        return widget::space::horizontal().into();
    };
    let title = text::title4(title_of(app, &v.conflict.path));
    let mut col = column::with_capacity(8).spacing(sp.space_s);
    // Two columns, and the buttons in one row, need room to be read.
    let tight = app.narrow || app.editor_width() < 500.0;
    if app.narrow {
        col = col.push(
            button::text(fl!("back"))
                .leading_icon(icon::from_name("go-previous-symbolic").size(16))
                .on_press(Message::Back),
        );
    }
    col = col.push(title);
    if v.is_deletion() {
        let (head, hint) = if v.conflict.kind == ConflictKind::DeletedRemotely {
            (
                fl!("conflict-deleted-remotely"),
                fl!("conflict-deleted-remotely-hint", service = service(app)),
            )
        } else {
            (
                fl!("conflict-deleted-locally"),
                fl!("conflict-deleted-locally-hint"),
            )
        };
        col = col.push(banner(head, hint)).push(
            row::with_capacity(2)
                .spacing(sp.space_xs)
                .push(
                    button::destructive(fl!("conflict-delete"))
                        .on_press(Message::Sync(SyncMsg::ConflictDelete)),
                )
                .push(
                    button::suggested(fl!("conflict-keep"))
                        .on_press(Message::Sync(SyncMsg::ConflictKeep)),
                ),
        );
        return pane(col.into());
    }
    let clashes = v.merge.clashes().count();
    let merged = v.merge.remote_summary();
    let hint = if merged.is_empty() {
        fl!("conflict-hint-plain")
    } else {
        fl!("conflict-hint")
    };
    let (head, hint) = match clashes {
        0 => (fl!("conflict-clean"), fl!("conflict-clean-hint")),
        1 => (fl!("conflict-one"), hint),
        n => (fl!("conflict-many", count = n), hint),
    };
    col = col.push(banner(head, hint));
    if !merged.is_empty() {
        col = col.push(
            row::with_capacity(2)
                .spacing(sp.space_xxs)
                .align_y(Alignment::Center)
                .push(icon::from_name("emblem-ok-symbolic").size(14))
                .push(one_line(
                    text::caption(fl!("conflict-merged", list = merged.join(" · ")))
                        .class(theme::Text::Custom(muted)),
                )),
        );
    }
    let mut n = 0;
    for p in &v.merge.pieces {
        let Piece::Clash(c) = p else { continue };
        if v.picks.get(n).is_some_and(Option::is_some) {
            n += 1;
            continue;
        }
        let many = c.local.len() > 1 || c.remote.len() > 1;
        let mine = side(
            "computer-symbolic",
            fl!("conflict-this"),
            &c.local,
            Message::Sync(SyncMsg::ConflictPick(n, false)),
            many,
        );
        let theirs = side(
            "phone-symbolic",
            fl!("conflict-other"),
            &c.remote,
            Message::Sync(SyncMsg::ConflictPick(n, true)),
            many,
        );
        // One above the other where two columns would be too thin to read.
        col = if tight {
            col.push(mine).push(theirs)
        } else {
            col.push(
                row::with_capacity(2)
                    .spacing(sp.space_s)
                    .push(mine)
                    .push(theirs),
            )
        };
        n += 1;
    }
    let two: Element<'_, Message> = button::standard(fl!("conflict-two"))
        .on_press(Message::Sync(SyncMsg::ConflictTwoNotes))
        .into();
    let by_hand: Option<Element<'_, Message>> = (clashes > 0).then(|| {
        button::standard(fl!("conflict-by-hand"))
            .on_press(Message::Sync(SyncMsg::ConflictByHand))
            .into()
    });
    // Keeping both loses nothing, so it is the main button.
    let settle: Element<'_, Message> = button::suggested(if clashes > 0 {
        fl!("conflict-both")
    } else {
        fl!("conflict-merge")
    })
    .on_press(Message::Sync(SyncMsg::ConflictBoth))
    .into();
    col = if tight {
        col.push(settle).push_maybe(by_hand).push(two)
    } else {
        col.push(
            row::with_capacity(4)
                .spacing(sp.space_xs)
                .align_y(Alignment::Center)
                .push(two)
                .push(widget::space::horizontal().width(Length::Fill))
                .push_maybe(by_hand)
                .push(settle),
        )
    };
    pane(col.into())
}

fn banner<'a>(head: String, hint: String) -> Element<'a, Message> {
    let sp = theme::spacing();
    let words = column::with_capacity(2)
        .push(text::body(head).font(cosmic::font::bold()))
        .push(text::caption(hint));
    tinted(
        row::with_capacity(2)
            .spacing(sp.space_s)
            .align_y(Alignment::Center)
            .push(icon::from_name("dialog-warning-symbolic").size(20))
            .push(words),
        true,
    )
    .padding(sp.space_s)
    .width(Length::Fill)
    .into()
}

fn pane(e: Element<'_, Message>) -> Element<'_, Message> {
    let sp = theme::spacing();
    widget::scrollable(container(e).padding([sp.space_s, sp.space_m]))
        .height(Length::Fill)
        .into()
}
