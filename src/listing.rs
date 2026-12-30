//! What the note list shows: its rows in order, with headings, and how a date is written in a row.

use chrono::{DateTime, Datelike, Local};
use notes_core::{Group, Note, group_of};

/// A heading between rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heading {
    Pinned,
    Group(Group),
    /// Where the pinned notes end, in the person's own order: a line without words.
    Rest,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Heading(Heading),
    /// A note by its path below the vault.
    Note(String),
}

/// Rows for notes already sorted pinned first, then newest first.
pub fn rows(notes: &[&Note], now: DateTime<Local>) -> Vec<Row> {
    let mut out = Vec::with_capacity(notes.len() + 6);
    let mut last: Option<Heading> = None;
    for n in notes {
        let h = if n.pinned {
            Heading::Pinned
        } else {
            Heading::Group(group_of(n.modified_local(), now))
        };
        if last != Some(h) {
            out.push(Row::Heading(h));
            last = Some(h);
        }
        out.push(Row::Note(n.rel.clone()));
    }
    out
}

/// Rows for notes in the person's own order, pinned ones first: no headings by date.
pub fn own_rows(notes: &[&Note]) -> Vec<Row> {
    let pinned = notes.iter().take_while(|n| n.pinned).count();
    let mut out: Vec<Row> = notes.iter().map(|n| Row::Note(n.rel.clone())).collect();
    if pinned > 0 {
        if pinned < out.len() {
            out.insert(pinned, Row::Heading(Heading::Rest));
        }
        out.insert(0, Row::Heading(Heading::Pinned));
    }
    out
}

/// How a row writes the time a note changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stamp {
    /// Today: the time of day, `10:42` or `10:42 AM`.
    Time(String),
    Yesterday,
    /// Any other day: `Dec 17`, with the year when it is not this year.
    Date(String),
}

/// The time of day, on a 24-hour or a 12-hour clock.
pub fn time_of_day(at: chrono::NaiveTime, h24: bool) -> String {
    let format = if h24 { "%H:%M" } else { "%-I:%M %p" };
    at.format(format).to_string()
}

pub fn stamp(modified: DateTime<Local>, now: DateTime<Local>, h24: bool) -> Stamp {
    let days = now
        .date_naive()
        .signed_duration_since(modified.date_naive())
        .num_days();
    match days {
        i64::MIN..=0 => Stamp::Time(time_of_day(modified.time(), h24)),
        1 => Stamp::Yesterday,
        _ => Stamp::Date(short_day(modified.date_naive(), now.year())),
    }
}

/// The date line above the editor: `December 21, 2026 at 10:42`.
pub fn long_date(modified: DateTime<Local>, h24: bool) -> String {
    date_and_time(modified.naive_local(), h24)
}

/// A day alone: `December 21, 2026`.
pub fn day(date: chrono::NaiveDate) -> String {
    date.format("%B %-d, %Y").to_string()
}

/// A day in a tight place: `Dec 21`, with the year when it is not `year`.
pub fn short_day(date: chrono::NaiveDate, year: i32) -> String {
    let format = if date.year() == year {
        "%b %-d"
    } else {
        "%b %-d, %Y"
    };
    date.format(format).to_string()
}

/// A day and a time on whatever clock they were written for.
pub fn date_and_time(at: chrono::NaiveDateTime, h24: bool) -> String {
    format!("{} at {}", day(at.date()), time_of_day(at.time(), h24))
}

/// The words of a heading's month group: `November 2026`.
pub fn month_name(year: i32, month: u32) -> String {
    chrono::NaiveDate::from_ymd_opt(year, month, 1)
        .map(|d| d.format("%B %Y").to_string())
        .unwrap_or_default()
}
