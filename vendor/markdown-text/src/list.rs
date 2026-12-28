//! What Enter and a click on a box do to a list line.

use std::ops::Range;

use crate::numbers::LARGEST;
use crate::read::item;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Continue {
    /// The next line starts with this: indent, bullet or next number, an empty box.
    With(String),
    /// The item is empty, so the list ends here.
    End,
}

pub(crate) fn continue_list(line: &str) -> Option<Continue> {
    let p = item(line)?;
    if line[p.text..].trim().is_empty() {
        return Some(Continue::End);
    }
    let indent = &line[..p.indent];
    let bullet = &line[p.indent..p.bullet_end];
    let bullet = match p.item.number {
        // The sign after the number and its space.
        Some(n) => format!("{}{}", (n + 1).min(LARGEST), &bullet[bullet.len() - 2..]),
        None => bullet.to_string(),
    };
    let check = if p.item.check.is_some() { "[ ] " } else { "" };
    Some(Continue::With(format!("{indent}{bullet}{check}")))
}

/// The byte to swap to flip a line's box, and what goes there.
pub(crate) fn flip_check(line: &str) -> Option<(Range<usize>, &'static str)> {
    let p = item(line)?;
    let at = p.bullet_end + 1;
    Some((at..at + 1, if p.item.check? { " " } else { "x" }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enter_goes_on_with_a_list_or_ends_it() {
        let with = |s: &str| Some(Continue::With(s.into()));
        assert_eq!(continue_list("- [x] a"), with("- [ ] "));
        assert_eq!(continue_list("  * item"), with("  * "));
        assert_eq!(continue_list("9. nine"), with("10. "));
        assert_eq!(continue_list("999999999. a"), with("999999999. "));
        assert_eq!(continue_list("3) [ ] c"), with("4) [ ] "));
        assert_eq!(continue_list("- [ ] "), Some(Continue::End));
        assert_eq!(continue_list("- [ ]"), Some(Continue::End));
        assert_eq!(continue_list("- "), Some(Continue::End));
        assert_eq!(continue_list("plain"), None);
    }

    #[test]
    fn a_box_is_flipped_in_place() {
        assert_eq!(flip_check("- [ ] a"), Some((3..4, "x")));
        assert_eq!(flip_check("  1. [X] a"), Some((6..7, " ")));
        assert_eq!(flip_check("- a"), None);
    }
}
