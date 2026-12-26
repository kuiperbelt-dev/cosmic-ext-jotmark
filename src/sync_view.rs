//! Sync in the window: the account section of Settings, the account line in the sidebar, the merged
//! line under a note's date, and the Conflicts list and view.

use cosmic::iced::{Alignment, Length};
use cosmic::widget::{self, button, column, container, icon, row, text};
use cosmic::{Element, theme};
use notes_sync::ConflictKind;
use notes_sync::merge::Piece;

use crate::app::{App, Message, Stop, SyncMsg, starts_on};
use crate::fl;
use crate::syncing::Status;
use crate::view::{muted, one_line, row_button};

fn local_time(unix: i64, h24: bool) -> String {
    chrono::DateTime::from_timestamp(unix, 0)
        .map(|t| crate::listing::time_of_day(t.with_timezone(&chrono::Local), h24))
        .unwrap_or_default()
}

/// Icon and words for the account's state, or `None` without an account.
pub fn status(app: &App) -> Option<(&'static str, String)> {
    let st = app.s.status.as_ref()?;
    let waiting = app.s.pending.len();
    Some(match st {
        Status::Syncing => ("emblem-synchronizing-symbolic", fl!("sync-syncing")),
        Status::Synced(_) if !app.s.failed.is_empty() => (
            "dialog-warning-symbolic",
            fl!("sync-not-synced", count = app.s.failed.len()),
        ),
        Status::Synced(_) if waiting > 0 => (
            "emblem-synchronizing-symbolic",
            fl!("sync-waiting", count = waiting),
        ),
        Status::Synced(_) => ("emblem-ok-symbolic", fl!("sync-synced")),
        Status::Offline if waiting > 0 => (
            "network-disconnected-symbolic",
            format!(
                "{} · {}",
                fl!("sync-offline"),
                fl!("sync-waiting", count = waiting)
            ),
        ),
        Status::Offline => ("network-disconnected-symbolic", fl!("sync-offline")),
        Status::SignIn => ("dialog-warning-symbolic", fl!("sync-sign-in")),
        Status::Paused => ("dialog-warning-symbolic", fl!("sync-paused")),
        Status::Failed => ("dialog-warning-symbolic", fl!("sync-failed")),
    })
}

/// The account's state in a word or two, for the sidebar heading.
fn short_status(st: &Status) -> (&'static str, String) {
    match st {
        Status::Syncing => ("emblem-synchronizing-symbolic", fl!("sync-syncing")),
        Status::Synced(_) => ("emblem-ok-symbolic", fl!("sync-synced")),
        Status::Offline => ("network-disconnected-symbolic", fl!("sync-offline")),
        Status::SignIn => ("dialog-warning-symbolic", fl!("sync-sign-in")),
        Status::Paused => ("dialog-warning-symbolic", fl!("sync-paused")),
        Status::Failed => ("dialog-warning-symbolic", fl!("sync-failed")),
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
                (fl!("ask-server-title"), fl!("ask-server-body"))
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
        (fl!("ask-delete-remote"), &d.remote),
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
pub fn account_heading(app: &App) -> Option<Element<'_, Message>> {
    let st = app.s.status.as_ref()?;
    let waiting = app.s.pending.len();
    let (mut icon_name, mut words) = short_status(st);
    // "Synced" says nothing true beside files that did not sync or are still waiting.
    if matches!(st, Status::Synced(_)) && (waiting > 0 || !app.s.failed.is_empty()) {
        words = String::new();
        icon_name = if app.s.failed.is_empty() {
            "emblem-synchronizing-symbolic"
        } else {
            "dialog-warning-symbolic"
        };
    }
    let paused = *st == Status::Paused;
    let sp = theme::spacing();
    let line = row::with_capacity(4)
        .spacing(sp.space_xxs)
        .align_y(Alignment::Center)
        .push(text::caption_heading(fl!("webdav")).class(theme::Text::Custom(muted)))
        // The status sits at the right, and wraps when the two do not fit on one line.
        .push(widget::space::horizontal())
        .push(icon::from_name(icon_name).size(14))
        .push(text::caption(words).class(theme::Text::Custom(muted)));
    let mut col = column::with_capacity(3).push(line);
    if waiting > 0 {
        col = col.push(one_line(
            text::caption(fl!("sync-waiting", count = waiting)).class(theme::Text::Custom(muted)),
        ));
    }
    if !app.s.failed.is_empty() {
        col = col.push(one_line(
            text::caption(fl!("sync-not-synced", count = app.s.failed.len()))
                .class(theme::Text::Custom(muted)),
        ));
    }
    // The new-folder button follows on the right and brings its own space.
    let pad = [sp.space_s, sp.space_xxxs, sp.space_xxs, sp.space_xs];
    Some(if paused {
        button::custom(col)
            .padding(pad)
            .width(Length::Fill)
            .class(theme::Button::ListItem([8.0; 4]))
            .on_press(Message::Sync(SyncMsg::AskShow))
            .into()
    } else {
        container(col).padding(pad).into()
    })
}

/// The sidebar's button under the account's heading after a refused sign-in.
pub fn sidebar_sign_in(app: &App) -> Option<Element<'_, Message>> {
    let sp = theme::spacing();
    (app.s.status == Some(Status::SignIn)).then(|| {
        container(sign_in_button())
            .padding([0, sp.space_xs, sp.space_xxs, sp.space_xs])
            .into()
    })
}

// ---- settings

pub fn settings_section(app: &App) -> Element<'_, Message> {
    let sp = theme::spacing();
    let mut col = column::with_capacity(8).spacing(sp.space_xs);
    if let Some(acct) = app.account() {
        let (icon_name, words) = status(app).unwrap_or(("emblem-ok-symbolic", String::new()));
        let words = match &app.s.status {
            Some(Status::Synced(t)) if app.s.pending.is_empty() && app.s.failed.is_empty() => {
                fl!("sync-synced-at", time = local_time(*t, app.h24))
            }
            _ => words,
        };
        let who = column::with_capacity(2)
            .push(text::body(fl!("webdav")).font(cosmic::font::bold()))
            .push(one_line(
                text::caption(format!("{} · {}", acct.user, acct.label()))
                    .class(theme::Text::Custom(muted)),
            ));
        col = col
            .push(
                row::with_capacity(2)
                    .spacing(sp.space_s)
                    .align_y(Alignment::Center)
                    .push(icon::from_name("network-server-symbolic").size(24))
                    .push(who),
            )
            .push(if app.s.status == Some(Status::Paused) {
                Element::from(
                    button::text(words)
                        .leading_icon(icon::from_name(icon_name).size(14))
                        .on_press(Message::Sync(SyncMsg::AskShow)),
                )
            } else {
                row::with_capacity(2)
                    .spacing(sp.space_xxs)
                    .align_y(Alignment::Center)
                    .push(icon::from_name(icon_name).size(14))
                    .push(text::caption(words))
                    .into()
            });
        if app.s.status == Some(Status::SignIn) {
            col = col.push(sign_in_button());
        }
        col = col.push(
            button::standard(fl!("sync-now"))
                .leading_icon(icon::from_name("emblem-synchronizing-symbolic").size(16))
                .on_press_maybe(
                    (app.s.status != Some(Status::Syncing)).then_some(Message::Sync(SyncMsg::Now)),
                ),
        );
        if !app.s.failed.is_empty() {
            // The status line above counts them; this names each with its reason.
            let mut list = column::with_capacity(app.s.failed.len());
            for (path, why) in &app.s.failed {
                list = list.push(one_line(
                    text::caption(format!("{path} · {why}")).class(theme::Text::Custom(muted)),
                ));
            }
            col = col.push(list);
        }
        // Apart from Sync now, so that one is not hit for the other.
        col = col.push(
            container(
                button::standard(fl!("webdav-remove"))
                    .on_press(Message::Sync(SyncMsg::AccountRemove)),
            )
            .padding([sp.space_s, 0, 0, 0]),
        );
    } else {
        let busy = app.s.form_busy;
        let ready =
            !busy && !app.s.form_url.trim().is_empty() && !app.s.form_user.trim().is_empty();
        col = col
            .push(text::caption_heading(fl!("webdav-url")))
            .push(
                widget::text_input("https://", app.s.form_url.as_str())
                    .on_input(|t| Message::Sync(SyncMsg::AccountUrl(t)))
                    .on_submit(|_| Message::Sync(SyncMsg::AccountConnect)),
            )
            .push(text::caption(fl!("webdav-url-hint")).class(theme::Text::Custom(muted)))
            .push(text::caption_heading(fl!("webdav-user")))
            .push(
                widget::text_input("", app.s.form_user.as_str())
                    .on_input(|t| Message::Sync(SyncMsg::AccountUser(t)))
                    .on_submit(|_| Message::Sync(SyncMsg::AccountConnect)),
            )
            .push(text::caption_heading(fl!("webdav-password")))
            .push(
                widget::secure_input("", app.s.form_password.as_str(), None, true)
                    .on_input(|t| Message::Sync(SyncMsg::AccountPassword(t)))
                    .on_submit(|_| Message::Sync(SyncMsg::AccountConnect)),
            );
        if let Some(e) = &app.s.form_error {
            col = col.push(error_line(e));
        }
        col = col.push(
            button::suggested(if busy {
                fl!("webdav-checking")
            } else {
                fl!("webdav-connect")
            })
            .on_press_maybe(ready.then_some(Message::Sync(SyncMsg::AccountConnect))),
        );
    }
    widget::settings::section()
        .title(fl!("settings-sync"))
        .add(container(col).padding([sp.space_xs, sp.space_s]))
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
        .push(icon::from_name("emblem-synchronizing-symbolic").size(14))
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
        .push(button::text(fl!("merged-undo")).on_press(Message::Sync(SyncMsg::MergeUndo)));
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
        col = col.push(container(text::body(fl!("conflicts-none"))).padding(sp.space_s));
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
        return container(text::body(fl!("conflicts-none")).class(theme::Text::Custom(muted)))
            .center(Length::Fill)
            .into();
    };
    let title = text::title4(title_of(app, &v.conflict.path));
    let mut col = column::with_capacity(8).spacing(sp.space_s);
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
                fl!("conflict-deleted-remotely-hint"),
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
        col = if app.narrow {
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
    let two: Element<'_, Message> = button::text(fl!("conflict-two"))
        .on_press(Message::Sync(SyncMsg::ConflictTwoNotes))
        .into();
    let both: Option<Element<'_, Message>> = (clashes > 0).then(|| {
        button::standard(fl!("conflict-both"))
            .on_press(Message::Sync(SyncMsg::ConflictBoth))
            .into()
    });
    let settle: Element<'_, Message> = if clashes > 0 {
        button::suggested(fl!("conflict-by-hand"))
            .on_press(Message::Sync(SyncMsg::ConflictByHand))
            .into()
    } else {
        button::suggested(fl!("conflict-merge"))
            .on_press(Message::Sync(SyncMsg::ConflictBoth))
            .into()
    };
    col = if app.narrow {
        col.push(settle).push_maybe(both).push(two)
    } else {
        col.push(
            row::with_capacity(4)
                .spacing(sp.space_xs)
                .align_y(Alignment::Center)
                .push(two)
                .push(widget::space::horizontal().width(Length::Fill))
                .push_maybe(both)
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

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    #[test]
    fn a_sync_time_is_written_on_the_chosen_clock() {
        let at = chrono::Local
            .with_ymd_and_hms(2026, 12, 21, 18, 58, 0)
            .unwrap()
            .timestamp();
        assert_eq!(local_time(at, true), "18:58");
        assert_eq!(local_time(at, false), "6:58 PM");
    }
}
