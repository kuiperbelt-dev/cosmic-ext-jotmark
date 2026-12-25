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

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(y: i32, m: u32, d: u32, h: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(y, m, d, h, 0, 0).unwrap()
    }

    #[test]
    fn groups_by_calendar_day() {
        let now = at(2026, 12, 21, 10);
        assert_eq!(group_of(at(2026, 12, 21, 0), now), Group::Today);
        assert_eq!(group_of(at(2026, 12, 20, 23), now), Group::Yesterday);
        assert_eq!(group_of(at(2026, 12, 19, 12), now), Group::Week);
        assert_eq!(group_of(at(2026, 12, 14, 12), now), Group::Week);
        assert_eq!(group_of(at(2026, 12, 13, 12), now), Group::Month);
        assert_eq!(group_of(at(2026, 12, 1, 12), now), Group::Month);
        assert_eq!(
            group_of(at(2026, 11, 30, 12), now),
            Group::Earlier {
                year: 2026,
                month: 11
            }
        );
        assert_eq!(
            group_of(at(2025, 12, 25, 12), now),
            Group::Earlier {
                year: 2025,
                month: 12
            }
        );
    }

    #[test]
    fn a_future_date_counts_as_today() {
        assert_eq!(
            group_of(at(2026, 12, 22, 12), at(2026, 12, 21, 10)),
            Group::Today
        );
    }
}
