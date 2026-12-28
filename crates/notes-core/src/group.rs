//! The headings of the note list: Today, Yesterday, Previous 7 days, then months.

use chrono::{DateTime, Datelike, Local, NaiveDate};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    Pinned,
    Today,
    Yesterday,
    /// The 2 to 7 days before today.
    Week,
    /// Earlier in the current month than the above.
    Month,
    /// An earlier month.
    Earlier {
        year: i32,
        month: u32,
    },
}

/// The heading a note changed at `modified` falls under on the day `now`.
pub fn group_of(modified: DateTime<Local>, now: DateTime<Local>) -> Group {
    let day = modified.date_naive();
    let today = now.date_naive();
    let age = today.signed_duration_since(day).num_days();
    match age {
        i64::MIN..=0 => Group::Today,
        1 => Group::Yesterday,
        2..=7 => Group::Week,
        _ if same_month(day, today) => Group::Month,
        _ => Group::Earlier {
            year: day.year(),
            month: day.month(),
        },
    }
}

fn same_month(a: NaiveDate, b: NaiveDate) -> bool {
    a.year() == b.year() && a.month() == b.month()
}
