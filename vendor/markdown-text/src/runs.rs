//! Which numbers of lists count: those below 1000 that are one more than the number before them. All others, such as
//! years, dates and pages, say something of their own and stay as they are.

use crate::lines::Line;
use crate::read::{Item, LineKind};

/// Lines of a list farther up than this say nothing new for most lists.
const FAR: usize = 1000;

/// Numbers from this one on are years more often than not, and never count.
pub(crate) const YEARS: u32 = 1000;

/// How the number of an item stands to the one before it at its level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Follows {
    /// A 1 that begins a list, unless the next one is a 1 too.
    Begins,
    /// One more than the number before it.
    Next,
    /// Any other, and all from [`YEARS`] on.
    Apart,
}

/// The number of an item as it stands in a text.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Counted {
    pub number: u32,
    pub follows: Follows,
    /// The line of the first number of those that count on up to this one, and that number.
    pub run: (usize, u32),
}

impl Counted {
    /// Whether the number may change with those around it.
    pub fn counts(self) -> bool {
        self.follows != Follows::Apart
    }
}

/// What the numbers of some lines are, from the start of their list on.
#[derive(Clone, Debug)]
pub(crate) struct Runs {
    top: usize,
    all: Vec<Option<Counted>>,
}

/// Whether a line parts two items: an empty one or text of its own, but not the further lines of an item.
pub(crate) fn parts_items(l: &Line) -> bool {
    let within = l.kind() == LineKind::Text
        && l.text().starts_with([' ', '\t'])
        && !l.text().trim().is_empty();
    !within && !matches!(l.kind(), LineKind::Item(_))
}

/// The first line of the list that goes on up to a line, over one line between two items at most.
pub(crate) fn list_top(lines: &[Line], line: usize) -> usize {
    let (mut top, mut parted) = (line, 0);
    for i in (line.saturating_sub(FAR)..line).rev() {
        if matches!(lines[i].kind(), LineKind::Item(_)) {
            (top, parted) = (i, 0);
        } else if parts_items(&lines[i]) {
            parted += 1;
            if parted > 1 {
                break;
            }
        }
    }
    top
}

impl Runs {
    /// Of the list above a line, and on to the end of the list that `last` is in.
    pub fn of(lines: &[Line], line: usize, last: usize) -> Self {
        let top = list_top(lines, line);
        let mut runs = Runs {
            top,
            all: Vec::new(),
        };
        // The last item at each level, as its line and number, and how many lines had parted items up to there.
        let mut levels: Vec<Option<(usize, Option<u32>, usize)>> = Vec::new();
        // Those since the last item, and all.
        let (mut parted, mut all_parted) = (0, 0);
        for (i, l) in lines.iter().enumerate().skip(top) {
            let LineKind::Item(Item { depth, number, .. }) = l.kind() else {
                if parts_items(l) {
                    parted += 1;
                    all_parted += 1;
                    let is_text = !l.text().trim().is_empty();
                    if i > last && (is_text || parted > 1) {
                        break;
                    }
                }
                if parted > 1 {
                    levels.clear();
                }
                runs.all.push(None);
                continue;
            };
            let before = levels.get(depth).copied().flatten();
            levels.resize(depth + 1, None);
            levels[depth] = Some((i, number, all_parted));
            let new = number.map(|n| {
                let above = before.and_then(|(line, m, _)| Some((line, m?)));
                let apart = before.is_some_and(|(_, _, p)| p != all_parted);
                match above {
                    Some((line, m)) if n == m + 1 && n < YEARS => Counted {
                        number: n,
                        follows: Follows::Next,
                        run: runs.get(line).map_or((line, m), |c| c.run),
                    },
                    Some((line, 1)) if n == 1 && !apart => {
                        runs.set_apart(line);
                        Counted {
                            number: n,
                            follows: Follows::Apart,
                            run: (i, n),
                        }
                    }
                    _ => Counted {
                        number: n,
                        follows: if n == 1 && (above.is_none() || apart) {
                            Follows::Begins
                        } else {
                            Follows::Apart
                        },
                        run: (i, n),
                    },
                }
            });
            runs.all.push(new);
            parted = 0;
        }
        runs
    }

    fn set_apart(&mut self, line: usize) {
        if let Some(c) = self.all[line - self.top].as_mut() {
            c.follows = Follows::Apart;
        }
    }

    /// `None` for a line that has no number.
    pub fn get(&self, line: usize) -> Option<Counted> {
        *self.all.get(line.checked_sub(self.top)?)?
    }
}
