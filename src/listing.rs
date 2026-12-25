//! What the note list shows: its rows in order, with headings, and how a date is written in a row.

use chrono::{DateTime, Datelike, Local};
use notes_core::{Group, Note, group_of};

/// A heading between rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heading {
    Pinned,
    Group(Group),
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
pub fn time_of_day(at: DateTime<Local>, h24: bool) -> String {
    let format = if h24 { "%H:%M" } else { "%-I:%M %p" };
    at.format(format).to_string()
}

pub fn stamp(modified: DateTime<Local>, now: DateTime<Local>, h24: bool) -> Stamp {
    let days = now
        .date_naive()
        .signed_duration_since(modified.date_naive())
        .num_days();
    match days {
        i64::MIN..=0 => Stamp::Time(time_of_day(modified, h24)),
        1 => Stamp::Yesterday,
        _ if modified.year() == now.year() => Stamp::Date(modified.format("%b %-d").to_string()),
        _ => Stamp::Date(modified.format("%b %-d, %Y").to_string()),
    }
}

/// The date line above the editor: `December 21, 2026 at 10:42`.
pub fn long_date(modified: DateTime<Local>, h24: bool) -> String {
    let day = modified.format("%B %-d, %Y");
    format!("{day} at {}", time_of_day(modified, h24))
}

/// The words of a heading's month group: `November 2026`.
pub fn month_name(year: i32, month: u32) -> String {
    chrono::NaiveDate::from_ymd_opt(year, month, 1)
        .map(|d| d.format("%B %Y").to_string())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(y, m, d, h, min, 0).unwrap()
    }

    #[test]
    fn rows_get_a_heading_when_the_group_changes() {
        use notes_core::{Scope, Vault};
        let d = tempfile::tempdir().unwrap();
        let now = Local::now();
        let mk = |name: &str, text: &str, days: u64| {
            let p = d.path().join(name);
            std::fs::write(&p, text).unwrap();
            let f = std::fs::File::options().write(true).open(&p).unwrap();
            f.set_modified(
                std::time::SystemTime::now() - std::time::Duration::from_secs(days * 86400 + 60),
            )
            .unwrap();
        };
        mk("pin.md", "---\npinned: true\n---\nx", 40);
        mk("old.md", "x", 40);
        mk("yest.md", "x", 1);
        mk("yest2.md", "x", 1);
        let v = Vault::open(d.path()).unwrap();
        let notes = v.list(&Scope::All);
        let got = rows(&notes, now);
        assert_eq!(got.len(), 7);
        assert_eq!(got[0], Row::Heading(Heading::Pinned));
        assert_eq!(got[1], Row::Note("pin.md".into()));
        assert!(matches!(
            got[2],
            Row::Heading(Heading::Group(Group::Yesterday))
        ));
        assert!(matches!(got[5], Row::Heading(Heading::Group(_))));
        assert_eq!(got[6], Row::Note("old.md".into()));
    }

    #[test]
    fn stamps() {
        let now = at(2026, 12, 21, 12, 0);
        assert_eq!(
            stamp(at(2026, 12, 21, 9, 5), now, true),
            Stamp::Time("09:05".into())
        );
        assert_eq!(
            stamp(at(2026, 12, 21, 9, 5), now, false),
            Stamp::Time("9:05 AM".into())
        );
        assert_eq!(stamp(at(2026, 12, 20, 23, 59), now, true), Stamp::Yesterday);
        assert_eq!(
            stamp(at(2026, 12, 17, 8, 0), now, false),
            Stamp::Date("Dec 17".into())
        );
        assert_eq!(
            stamp(at(2025, 3, 2, 8, 0), now, false),
            Stamp::Date("Mar 2, 2025".into())
        );
    }

    #[test]
    fn long_date_and_month() {
        assert_eq!(
            long_date(at(2026, 12, 21, 22, 42), true),
            "December 21, 2026 at 22:42"
        );
        assert_eq!(
            long_date(at(2026, 12, 21, 22, 42), false),
            "December 21, 2026 at 10:42 PM"
        );
        assert_eq!(month_name(2026, 11), "November 2026");
    }
}
