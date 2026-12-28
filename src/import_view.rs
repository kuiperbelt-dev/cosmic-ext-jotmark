//! The dialog of the Google Keep import.

use chrono::{DateTime, Datelike, Local, Utc};
use std::path::Path;

use cosmic::iced::{Length, Padding};
use cosmic::widget::{self, button, column, container, text};
use cosmic::{Element, theme};
use cosmic_ext_parts::sidebar;
use notes_core::keep::{Found, Summary, Why};

use crate::app::{App, ImportMsg, ImportState, Message, starts_on};
use crate::fl;
use crate::listing;
use crate::view::muted;

/// The most left-out files listed by name.
const LISTED: usize = 100;

/// Google Takeout with only Keep ticked.
const TAKEOUT: &str = "https://takeout.google.com/settings/takeout/custom/keep";

fn msg(m: ImportMsg) -> Message {
    Message::Import(m)
}

fn why(w: Why) -> String {
    match w {
        Why::Unsafe => fl!("import-why-unsafe"),
        Why::TooLarge => fl!("import-why-too-large"),
        Why::Unreadable => fl!("import-why-unreadable"),
        Why::NotANote => fl!("import-why-not-a-note"),
        Why::Missing => fl!("import-why-missing"),
        Why::NotWritten => fl!("import-why-not-written"),
    }
}

/// The headline, the choice of the archived notes where there is one, the counts, then the files left out. A count has
/// its line when it is not zero in `lines`, so the dialog keeps its lines while the choice is switched.
fn report<'a>(
    head: String,
    choice: Option<Element<'a, Message>>,
    s: &Summary,
    lines: &Summary,
) -> Element<'a, Message> {
    let sp = theme::spacing();
    let mut col = column::with_capacity(8)
        .spacing(sp.space_xxxs)
        .push(text::body(head));
    // The checkbox says how many archived notes there are, in the dialog or left out.
    let (archived, archived_left) = match &choice {
        Some(_) => (0, 0),
        None => (lines.archived, s.archived_left),
    };
    if let Some(choice) = choice {
        col = col.push(choice);
    }
    let counts = [
        (lines.pinned, fl!("import-pinned", count = s.pinned)),
        (archived, fl!("import-archived", count = s.archived)),
        (
            archived_left,
            fl!("import-archived-left", count = s.archived_left),
        ),
        (lines.files, fl!("import-files", count = s.files)),
        (lines.present, fl!("import-present", count = s.present)),
        (lines.trashed, fl!("import-trashed", count = s.trashed)),
        (lines.colored, fl!("import-colored", count = s.colored)),
        (lines.shared, fl!("import-shared", count = s.shared)),
    ];
    for (n, line) in counts {
        if n > 0 {
            col = col.push(text::caption(line));
        }
    }
    if !s.skipped.is_empty() {
        let mut list = column::with_capacity(s.skipped.len().min(LISTED) + 1);
        for k in s.skipped.iter().take(LISTED) {
            list = list.push(
                text::caption(format!("{}: {}", k.name, why(k.why)))
                    .class(theme::Text::Custom(muted)),
            );
        }
        if s.skipped.len() > LISTED {
            list = list.push(text::caption(fl!(
                "import-more",
                count = (s.skipped.len() - LISTED)
            )));
        }
        col = col
            .push(text::caption(fl!(
                "import-skipped",
                count = s.skipped.len()
            )))
            .push(container(widget::scrollable(list.width(Length::Fill))).max_height(160.0));
    }
    col.into()
}

/// The checkbox of the archived notes, in a row that the keyboard reaches: Enter, Space or a click switch it.
fn archived_choice<'a>(on: bool, count: usize) -> Element<'a, Message> {
    let check = widget::checkbox(on).on_toggle(|on| msg(ImportMsg::Archived(on)));
    let name = fl!("import-with-archived", count = count);
    let row = sidebar::row(name, msg(ImportMsg::Archived(!on))).lead(check);
    // The row's own room goes outside the lines around it, so the box stands in line with them.
    let room = f32::from(theme::spacing().space_s);
    container(row)
        .padding(Padding::ZERO.left(-room).right(-room))
        .into()
}

/// The export in the download folder that one press takes. None after a part of one was picked by hand.
fn offered(app: &App) -> Option<(&Path, DateTime<Utc>)> {
    match &app.x.found {
        Some(Found::Export { path, made }) if !app.x.split_pick => Some((path, *made)),
        _ => None,
    }
}

/// The button of that export, or the line about one that is in several parts.
fn found_slot(app: &App) -> Element<'_, Message> {
    if app.x.split_pick || app.x.found == Some(Found::Parts) {
        return text::caption(fl!("import-parts")).into();
    }
    let Some((path, made)) = offered(app) else {
        return column::with_capacity(0).into();
    };
    let day = made.with_timezone(&Local).date_naive();
    let date = listing::short_day(day, app.now.year());
    let take = msg(ImportMsg::Picked(Some(path.to_path_buf())));
    starts_on(button::suggested(fl!("import-found", date = date)).on_press(take))
}

/// How to get an export, what to choose, and the export that is already here.
fn choose(app: &App) -> Element<'_, Message> {
    let sp = theme::spacing();
    let takeout = column::with_capacity(3)
        .spacing(sp.space_xxs)
        .push(
            button::standard(fl!("import-takeout")).on_press(Message::OpenUrl(TAKEOUT.to_string())),
        )
        .push(text::caption(fl!("import-takeout-create")))
        .push(text::caption(fl!("import-takeout-download")));
    column::with_capacity(3)
        .spacing(sp.space_s)
        .push(takeout)
        .push(text::body(fl!("import-choose")))
        // Its place is kept while it is empty, so nothing moves when something shows up.
        .push(container(found_slot(app)).height(f32::from(sp.space_l)))
        .into()
}

pub fn dialog(app: &App) -> Option<Element<'_, Message>> {
    let base = || widget::dialog().title(fl!("import-title"));
    let close = |label: String| button::standard(label).on_press(msg(ImportMsg::Close));
    let d = match &app.x.import {
        ImportState::Closed => return None,
        ImportState::Choose => base()
            .control(choose(app))
            // With an export found, its button is the main one.
            .primary_action(if offered(app).is_some() {
                button::standard(fl!("import-zip"))
                    .on_press(msg(ImportMsg::PickZip))
                    .into()
            } else {
                starts_on(button::suggested(fl!("import-zip")).on_press(msg(ImportMsg::PickZip)))
            })
            .secondary_action(
                button::standard(fl!("import-folder")).on_press(msg(ImportMsg::PickFolder)),
            )
            .tertiary_action(button::standard(fl!("cancel")).on_press(msg(ImportMsg::Close))),
        ImportState::Reading(_) => base()
            .body(fl!("import-reading"))
            .secondary_action(starts_on(close(fl!("cancel")))),
        ImportState::Preview {
            previews, archived, ..
        } => {
            let summary = previews.get(*archived);
            let choice =
                (previews.archived() > 0).then(|| archived_choice(*archived, previews.archived()));
            let go = button::suggested(fl!("import-button"));
            let cancel = close(fl!("cancel"));
            // With nothing to import the keyboard starts on Cancel.
            let (go, cancel) = if summary.notes > 0 {
                (starts_on(go.on_press(msg(ImportMsg::Start))), cancel.into())
            } else {
                (go.into(), starts_on(cancel))
            };
            base()
                .control(report(
                    // Archived notes go to a folder of their own, which their line names.
                    if summary.archived > 0 && summary.notes > 1 {
                        fl!("import-will-split", count = summary.notes)
                    } else if summary.archived > 0 {
                        fl!("import-toast", count = summary.notes)
                    } else {
                        fl!("import-will", count = summary.notes)
                    },
                    choice,
                    summary,
                    // Lines that only the archived notes have stay, at zero.
                    &previews.with,
                ))
                .primary_action(go)
                .secondary_action(cancel)
        }
        ImportState::Running => base().body(fl!("import-running")),
        ImportState::Done(summary) => base()
            .control(report(
                if summary.archived > 0 && summary.notes > 1 {
                    fl!("import-did-split", count = summary.notes)
                } else if summary.archived > 0 {
                    fl!("import-toast", count = summary.notes)
                } else {
                    fl!("import-did", count = summary.notes)
                },
                None,
                summary,
                summary,
            ))
            .primary_action(starts_on(
                button::suggested(fl!("import-close")).on_press(msg(ImportMsg::Close)),
            )),
        ImportState::Failed(why) => base()
            .body(why.clone())
            .secondary_action(starts_on(close(fl!("import-close")))),
    };
    Some(d.into())
}
