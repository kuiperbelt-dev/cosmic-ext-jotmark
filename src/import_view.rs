//! The dialog of the Google Keep import.

use cosmic::iced::Length;
use cosmic::widget::{self, button, column, container, text};
use cosmic::{Element, theme};
use notes_core::keep::{Summary, Why};

use crate::app::{App, ImportMsg, ImportState, Message, starts_on};
use crate::fl;
use crate::view::muted;

/// The most left-out files listed by name.
const LISTED: usize = 100;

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

/// The counts that are not zero, then the files left out.
fn report<'a>(head: String, s: &Summary) -> Element<'a, Message> {
    let sp = theme::spacing();
    let mut col = column::with_capacity(8)
        .spacing(sp.space_xxxs)
        .push(text::body(head));
    let counts = [
        (s.pinned, fl!("import-pinned", count = s.pinned)),
        (s.archived, fl!("import-archived", count = s.archived)),
        (s.files, fl!("import-files", count = s.files)),
        (s.present, fl!("import-present", count = s.present)),
        (s.trashed, fl!("import-trashed", count = s.trashed)),
        (s.colored, fl!("import-colored", count = s.colored)),
        (s.shared, fl!("import-shared", count = s.shared)),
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

pub fn dialog(app: &App) -> Option<Element<'_, Message>> {
    let base = || widget::dialog().title(fl!("import-title"));
    let close = |label: String| button::standard(label).on_press(msg(ImportMsg::Close));
    let d = match &app.x.import {
        ImportState::Closed => return None,
        ImportState::Choose => base()
            .body(fl!("import-choose"))
            .primary_action(starts_on(
                button::suggested(fl!("import-zip")).on_press(msg(ImportMsg::PickZip)),
            ))
            .secondary_action(
                button::standard(fl!("import-folder")).on_press(msg(ImportMsg::PickFolder)),
            )
            .tertiary_action(button::standard(fl!("cancel")).on_press(msg(ImportMsg::Close))),
        ImportState::Reading(_) => base()
            .body(fl!("import-reading"))
            .secondary_action(starts_on(close(fl!("cancel")))),
        ImportState::Preview { summary, .. } => {
            let go = button::suggested(fl!("import-button"));
            let cancel = close(fl!("cancel"));
            // With nothing to import the keyboard starts on Cancel.
            let (go, cancel) = if summary.notes > 0 {
                (starts_on(go.on_press(msg(ImportMsg::Start))), cancel.into())
            } else {
                (go.into(), starts_on(cancel))
            };
            base()
                .control(report(fl!("import-will", count = summary.notes), summary))
                .primary_action(go)
                .secondary_action(cancel)
        }
        ImportState::Running => base().body(fl!("import-running")),
        ImportState::Done(summary) => base()
            .control(report(fl!("import-did", count = summary.notes), summary))
            .primary_action(starts_on(
                button::suggested(fl!("import-close")).on_press(msg(ImportMsg::Close)),
            )),
        ImportState::Failed(why) => base()
            .body(why.clone())
            .secondary_action(starts_on(close(fl!("import-close")))),
    };
    Some(d.into())
}
