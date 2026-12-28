//! The numbers of lists, and how far in the items of a list within a list begin.

use std::ops::Range;

use crate::document::Document;
use crate::history::{Places, Swap};
use crate::lines::{Line, Pos};
use crate::read::{Item, LineKind, item};
use crate::runs::{Counted, Follows, Runs, YEARS, list_top, parts_items};

/// The largest number that is read as one of a list.
pub(crate) const LARGEST: u32 = 999_999_999;

/// What the numbers behind an item have to do with it.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Leads {
    /// They go on from it: it is new there, or its number was written just now.
    #[default]
    All,
    /// Only those of its own run do, which begins at this line of the text before the change. `counts` as in `Counted`.
    Run { first: usize, counts: bool },
    /// It came with a number of its own, and those behind it stay.
    None,
}

/// The last item at a level of a list.
#[derive(Clone, Default)]
struct Level {
    number: Option<u32>,
    leads: Leads,
    indent: String,
    /// The bytes of its bullet or number with the space behind it.
    width: usize,
}

/// The items that a line stands under and behind, by level.
pub(crate) struct Numbers {
    levels: Vec<Option<Level>>,
    /// Whether an item stands right above.
    any: bool,
}

/// The part of a line in front of its number or bullet, and the width of that.
fn start(l: &Line) -> (&str, usize) {
    let text = l.text();
    item(text).map_or(("", 2), |p| (&text[..p.indent], p.bullet_end - p.indent))
}

impl Numbers {
    /// As the items above a line leave it. Behind an empty line numbers begin anew, but an item there still stands under
    /// those above.
    pub fn before(d: &Document, line: usize) -> Self {
        // Those of a list farther up than this say nothing new for most lists.
        let above = d.lines()[..line].iter().rev().take(1000);
        let is_blank = |l: &Line| l.kind() == LineKind::Text && l.text().trim().is_empty();
        let mut blank = 0;
        let items = above.map_while(|l| {
            blank = if is_blank(l) { blank + 1 } else { 0 };
            let goes_on = matches!(l.kind(), LineKind::Item(_)) || blank == 1;
            goes_on.then_some(l)
        });
        let mut items: Vec<&Line> = items.collect();
        items.reverse();
        let mut numbers = Numbers {
            levels: Vec::new(),
            any: false,
        };
        for l in items {
            if let LineKind::Item(i) = l.kind() {
                numbers.pass(i.depth, i.number, start(l));
            } else {
                numbers.any = false;
                let levels = numbers.levels.iter_mut().flatten();
                levels.for_each(|l| l.number = None);
            }
        }
        numbers
    }

    /// The same over an empty line and the further lines of items, for numbers that go on there.
    fn above(d: &Document, line: usize, runs: &Runs) -> Self {
        let mut numbers = Numbers {
            levels: Vec::new(),
            any: false,
        };
        let top = list_top(d.lines(), line);
        for (i, l) in d.lines().iter().enumerate().take(line).skip(top) {
            if let LineKind::Item(it) = l.kind() {
                numbers.pass(it.depth, it.number, start(l));
                numbers.set_leads(it.depth, Leads::of(runs.get(i)));
            } else if parts_items(l) {
                numbers.any = false;
            }
        }
        numbers
    }

    fn set_leads(&mut self, depth: usize, leads: Leads) {
        if let Some(Some(l)) = self.levels.get_mut(depth) {
            l.leads = leads;
        }
    }

    pub fn is_first(&self) -> bool {
        !self.any
    }

    /// Takes note of an item with what is in front of its number and the width of that.
    pub fn pass(&mut self, depth: usize, number: Option<u32>, (indent, width): (&str, usize)) {
        self.any = true;
        self.levels.resize(depth + 1, None);
        self.levels[depth] = Some(Level {
            number,
            leads: Leads::All,
            indent: indent.to_string(),
            width,
        });
    }

    fn level(&self, depth: usize) -> Option<&Level> {
        self.levels.get(depth)?.as_ref()
    }

    pub fn next(&self, depth: usize) -> u32 {
        let last = self.level(depth).and_then(|l| l.number);
        last.map_or(1, |n| (n + 1).min(LARGEST))
    }

    /// What an item in the list at a level has in front of its bullet.
    pub fn indent(&self, depth: usize) -> Option<String> {
        self.level(depth).map(|l| l.indent.clone())
    }

    /// The same for one that belongs to the last item at a level: it begins where the text of that does, as other
    /// programs want it.
    pub fn indent_within(&self, depth: usize) -> Option<String> {
        let within = |l: &Level| format!("{}{}", l.indent, " ".repeat(l.width));
        self.level(depth).map(within)
    }
}

impl Leads {
    fn of(c: Option<Counted>) -> Self {
        c.map_or(Leads::All, |c| Leads::Run {
            first: c.run.0,
            counts: c.counts(),
        })
    }
}

/// A number that is being written, letter by letter. Those behind it follow as they did before the first letter: on the
/// way from 12 to 15 it is a 1, and a 2 behind it does not come from that.
#[derive(Clone, Debug)]
pub(crate) struct Written {
    revision: u64,
    line: usize,
    runs: Runs,
}

/// Lines that went a level in, with what brings back all that this changed. A number that an item had before says more
/// than can be read from where it stands now.
#[derive(Clone, Debug)]
pub(crate) struct WentIn {
    revision: u64,
    lines: (usize, usize),
    back: Vec<Swap>,
    /// Caret and selection before and after.
    places: [Places; 2],
}

/// What the numbers behind a change have to follow.
pub(crate) struct Changed {
    /// The first line of it.
    pub first: usize,
    /// The last line of it before the change.
    pub last: usize,
    /// Whether it begins in front of the text of that line, so that what was there comes behind what is new.
    pub in_front: bool,
    /// Whether the new lines have the right numbers already.
    pub counted: bool,
    /// Whether a number in it is as someone wrote it, if the line stays one line.
    pub written: bool,
    /// Whether items go in or out, and take along what is within them.
    pub moves: bool,
}

/// The number of an item and what is in front of it.
fn number_start(l: &Line) -> Option<(Item, &str)> {
    let LineKind::Item(i) = l.kind() else {
        return None;
    };
    let p = item(l.text())?;
    let digits = i.number.map_or(0, |_| p.bullet_end - p.indent - 2);
    Some((i, &l.text()[..p.indent + digits]))
}

/// What there was before a change.
struct Before {
    /// The first changed line, if it was an item.
    first: Option<(Item, String)>,
    /// Whether it is that still.
    first_stays: bool,
    /// The last changed line up to its number, if it was an item.
    end: Option<String>,
    runs: Runs,
    /// Whether there are as many lines as before.
    same_lines: bool,
}

impl Before {
    /// The line that an item was before the change. `None` for one that is new.
    fn line_of(&self, c: &Changed, line: usize, last: usize, start: &str) -> Option<usize> {
        if line > last {
            return Some(line - last + c.last);
        }
        let stays = self.first_stays && line == c.first;
        if stays || c.written || (c.counted && self.same_lines) {
            return Some(line);
        }
        let is_end = line == last && self.end.as_deref() == Some(start);
        (is_end && !(self.first_stays && c.first == c.last)).then_some(c.last)
    }

    /// Whether the first number of a run counts too, and is not one of its own such as a year.
    fn run_counts(&self, counted: Counted) -> bool {
        self.runs.get(counted.run.0).is_some_and(Counted::counts)
    }

    /// The number of an item whose run has lost its beginning: it takes the place of that. But where that has moved in or
    /// out with a number of its own, the item stays as it is.
    fn without_first(&self, c: &Changed, counted: Counted, own: u32) -> u32 {
        let (line, number) = counted.run;
        if c.moves && (c.first..=c.last).contains(&line) && !self.run_counts(counted) {
            own
        } else {
            number
        }
    }
}

/// A number and what comes in its place, with what is in front of it: line, bytes, new text.
type Swaps = Vec<(usize, Range<usize>, String)>;

impl Document {
    /// Whether the numbers at a level count on from above a change to below it.
    fn count_goes_on(&self, c: &Changed, last: usize, depth: usize, before: &Before) -> bool {
        let below = self.lines().iter().enumerate().skip(last);
        let mut items = below.filter_map(|(i, l)| {
            let (item, start) = number_start(l)?;
            let was = before.line_of(c, i, last, start)?;
            (item.depth <= depth).then_some((item.depth, was))
        });
        items.next().is_some_and(|(d, was)| {
            let counted = before.runs.get(was);
            d == depth && counted.is_some_and(|c| c.follows == Follows::Next)
        })
    }

    /// Makes a change, and lets the numbers of the lists that it touches go on behind it, in the same step of undo.
    pub(crate) fn with_numbers<T>(
        &mut self,
        mut c: Changed,
        change: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let below = self.lines().len().min(c.last + 2);
        let numbered = |l: &Line| {
            matches!(
                l.kind(),
                LineKind::Item(Item {
                    number: Some(_),
                    ..
                })
            )
        };
        let is_item = |l: &Line| matches!(l.kind(), LineKind::Item(_));
        let text = |l: &[Line]| l.iter().filter(|l| !is_item(l)).count();
        let parted = text(&self.lines()[c.first..=c.last]);
        // Lists that a line of text has kept apart may become one.
        let mut behind = self.lines()[c.last + 1..].iter().take_while(|l| is_item(l));
        let any = self.lines()[c.first..below].iter().any(numbered)
            || c.moves
            || (parted > 0 && c.first < c.last && behind.any(numbered));
        let old: Vec<(Item, String)> = self.lines()[c.first..=c.last]
            .iter()
            .filter(|_| any)
            .filter_map(|l| number_start(l).map(|(i, s)| (i, s.to_string())))
            .collect();
        let first = number_start(&self.lines()[c.first]).map(|(i, s)| (i, s.to_string()));
        let end = number_start(&self.lines()[c.last]).map(|(_, s)| s.to_string());
        let now = self.revision();
        let writing = self.writing.take();
        let writing = writing.filter(|w| c.written && w.revision == now && w.line == c.first);
        let runs = match writing {
            Some(w) => Some(w.runs),
            None => any.then(|| Runs::of(self.lines(), c.first, c.last)),
        };
        let (count, edits) = (self.lines().len(), self.edits());
        let out = change(self);
        c.written &= count == self.lines().len();
        if edits == self.edits() {
            return out;
        }
        c.first = c.first.min(self.lines().len() - 1);
        let last = (c.last + self.lines().len()).saturating_sub(count);
        let last = last.clamp(c.first, self.lines().len() - 1);
        let new_lines = &self.lines()[c.first..=last];
        if !any && !new_lines.iter().any(numbered) {
            return out;
        }
        // Where there was no number, those above are all there is to count from.
        let above = || Runs::of(&self.lines()[..c.first], c.first, c.first);
        let runs = runs.unwrap_or_else(above);
        let new: Vec<(Item, &str)> = new_lines.iter().filter_map(number_start).collect();
        let same = count == self.lines().len()
            && old.len() == new.len()
            && old.iter().zip(&new).all(|(a, b)| a.0 == b.0 && a.1 == b.1);
        if same && !c.counted {
            return out;
        }
        let writes =
            c.written && (old.len() != new.len() || old.iter().zip(&new).any(|(a, b)| a.1 != b.1));
        let joined = text(new_lines) < parted;
        let depths = old.iter().map(|o| o.0.depth);
        let depths = depths.chain(new.iter().map(|n| n.0.depth));
        let mut live = Vec::new();
        for d in depths {
            if live.len() <= d {
                live.resize(d + 1, false);
            }
            live[d] = true;
        }
        let same_lines = count == self.lines().len();
        let before = Before {
            first_stays: !c.in_front
                && first.is_some()
                && number_start(&self.lines()[c.first]).map(|(i, s)| (i, s.to_string())) == first,
            first,
            end,
            runs,
            same_lines,
        };
        let swaps = self.renumbered(&c, last, (live, joined), &before);
        if !swaps.is_empty() {
            self.also(|d| d.renumber(swaps));
        }
        if writes {
            self.writing = Some(Written {
                revision: self.revision(),
                line: c.first,
                runs: before.runs,
            });
        }
        out
    }

    /// Moves lines a level in or out. Out right after in is as if nothing had been.
    pub(crate) fn move_lines(
        &mut self,
        lines: (usize, usize),
        deeper: bool,
        change: impl FnOnce(&mut Self),
    ) {
        let revision = self.revision();
        if self.went_in.last().is_some_and(|w| w.revision != revision) {
            self.went_in.clear();
        }
        if !deeper && let Some(last) = self.went_in.pop_if(|w| w.lines == lines) {
            let [before, after] = last.places;
            let places = (self.places() == after).then_some(before);
            self.swap_in_turn(last.back, places);
        } else {
            let (so_far, places) = (self.swaps_so_far(), self.places());
            change(self);
            if self.revision() == revision {
                return;
            }
            if deeper {
                let swaps = self.swaps_since(so_far);
                self.went_in.push(WentIn {
                    revision,
                    lines,
                    places: [places, self.places()],
                    back: swaps.iter().rev().map(Swap::back).collect(),
                });
            } else {
                self.went_in.clear();
            }
        }
        let now = self.revision();
        if let Some(w) = self.went_in.last_mut() {
            w.revision = now;
        }
    }

    fn renumber(&mut self, swaps: Swaps) {
        let place = |p: Pos| match swaps.binary_search_by_key(&p.line, |s| s.0) {
            Ok(i) if p.col >= swaps[i].1.end => {
                Pos::new(p.line, p.col - swaps[i].1.len() + swaps[i].2.len())
            }
            Ok(i) => Pos::new(p.line, p.col.min(swaps[i].2.len())),
            Err(_) => p,
        };
        let (caret, anchor) = (place(self.caret), self.anchor.map(place));
        self.swap_in_lines(swaps, |d| Places {
            caret: d.offset(caret),
            anchor: anchor.map(|a| d.offset(a)),
        });
    }

    /// The numbers that change from the first changed line on, in the lists at the levels that are `live`, or in all that
    /// go on where two were `joined`. A number that was there before changes only if it counted on from the one before it.
    fn renumbered(
        &self,
        c: &Changed,
        last: usize,
        (mut live, mut joined): (Vec<bool>, bool),
        before: &Before,
    ) -> Swaps {
        let Before {
            first: old_first,
            runs,
            ..
        } = before;
        let mut numbers = Numbers::above(self, c.first, runs);
        // The numbers that came with a paste, as they stand to each other.
        let first_new = (c.first + usize::from(before.first_stays)).min(last);
        let came = Runs::of(&self.lines()[first_new..=last], 0, last - first_new);
        let mut swaps = Swaps::new();
        // The level of the last item that was moved, and where its text begins.
        let mut moved: Option<(usize, usize)> = None;
        // Items under a number that has become longer or shorter move along: from which level on, how much, and how many
        // levels that is.
        let mut shifts: Vec<(usize, isize, usize)> = Vec::new();
        let (mut blank, at_top) = (0, numbers.is_first() && !before.first_stays);
        for (i, l) in self.lines().iter().enumerate().skip(c.first) {
            let Some((it, start)) = number_start(l) else {
                let text = l.text();
                blank = if text.trim().is_empty() { blank + 1 } else { 0 };
                let within = text.starts_with([' ', '\t']) || blank == 1;
                if i > last && !(l.kind() == LineKind::Text && within) {
                    break;
                }
                continue;
            };
            let depth = it.depth;
            shifts.retain(|s| s.0 < depth);
            if i > last {
                live.truncate(depth + 1);
                // Behind an empty line a list may begin anew.
                let anew = blank > 0 && it.number.is_none_or(|n| n <= 1);
                let any = joined || !shifts.is_empty() || live.contains(&true);
                if anew || !any {
                    break;
                }
            }
            blank = 0;
            let spaces = l.text().len() - l.text().trim_start_matches([' ', '\t']).len();
            // Items that come to be within one that was moved begin under its text.
            if i > last {
                moved = moved.filter(|m| m.0 < depth);
            }
            if let Some((level, text)) = moved.filter(|_| i > last)
                && let up = depth - level - 1
                // Farther out than those before it, one is still within what was moved.
                && (up == 0 || shifts.iter().all(|s| s.0 != level || up < s.2))
            {
                shifts.retain(|s| s.0 != level);
                shifts.push((level, text as isize - spaces as isize, up));
            }
            // The level that it comes to.
            let raised: usize = shifts.iter().map(|s| s.2).sum();
            let (read, depth) = (depth, depth.saturating_sub(raised));
            // Behind a bullet numbers are those of another list.
            if i > last && numbers.level(depth).is_some_and(|l| l.number.is_none()) {
                live.resize(depth + 1, false);
                live[depth] = false;
            }
            let touched = live.get(depth).copied().unwrap_or(false);
            let is_live = touched || (joined && numbers.level(depth).is_some());
            if is_live && !touched {
                live.resize(live.len().max(depth + 1), false);
                live[depth] = true;
            }
            // Behind an item of the first level nothing new comes from above.
            joined &= i <= last || depth > 0;
            let was = before.line_of(c, i, last, start);
            let counted = was.and_then(|w| runs.get(w));
            let new_and_counted = i <= last && (c.counted || (was.is_none() && at_top));
            let as_it_was = i == c.first && was == Some(i);
            let kept = !is_live || as_it_was || new_and_counted;
            let above = numbers.level(depth).filter(|l| l.number.is_some());
            let number = it.number.map(|n| {
                let goes_on = match (above, counted) {
                    _ if kept || n >= YEARS => false,
                    (_, Some(counted)) if !counted.counts() => false,
                    (Some(_), Some(counted)) if counted.follows == Follows::Begins => true,
                    (Some(above), Some(counted)) => match above.leads {
                        Leads::All => true,
                        Leads::Run { first, .. } if first == counted.run.0 => true,
                        Leads::Run { counts, .. } => {
                            // Items that come to stand in one list by moving count on through it.
                            let joins = c.moves && counts && before.run_counts(counted);
                            if !joins {
                                return before.without_first(c, counted, n);
                            }
                            true
                        }
                        Leads::None => false,
                    },
                    (None, Some(counted)) => return before.without_first(c, counted, n),
                    (Some(above), None) if i <= last => {
                        let came = i
                            .checked_sub(first_new)
                            .and_then(|i| came.get(i))
                            .map(|c| c.follows);
                        let (is_new, counts) = match above.leads {
                            Leads::Run { counts, .. } => (false, counts),
                            _ => (true, false),
                        };
                        // One that was moved to the end of its list comes with a number that is there already.
                        let there = counts && above.number.is_some_and(|a| n <= a);
                        match came {
                            Some(Follows::Begins) => true,
                            Some(Follows::Next) if is_new => true,
                            _ => !is_new && (there || self.count_goes_on(c, last, depth, before)),
                        }
                    }
                    (_, None) => false,
                };
                if goes_on { numbers.next(depth) } else { n }
            });
            if i > last && is_live && !counted.is_some_and(Counted::counts) {
                live[depth] = false;
            }
            let text = l.text();
            let mut indent = text[..spaces].to_string();
            let shift: isize = shifts.iter().map(|s| s.1).sum();
            if shift > 0 && !indent.contains('\t') {
                indent.push_str(&" ".repeat(shift.unsigned_abs()));
            } else if shift < 0 && !indent.contains('\t') {
                indent.truncate(spaces.saturating_sub(shift.unsigned_abs()));
            }
            let digits = start.len() - spaces;
            let digits_now = match number {
                Some(n) if Some(n) != it.number => n.to_string(),
                _ => start[spaces..].to_string(),
            };
            let parted = old_first.as_ref().filter(|o| {
                c.counted && c.last < i && i == last && o.0.depth == depth && o.0.number.is_some()
            });
            if let Some((_, start)) = parted {
                // What was within the item above is within this one now.
                let was = start.trim_start().len();
                if digits_now.len() != was {
                    shifts.push((read, digits_now.len() as isize - was as isize, 0));
                }
            } else if digits_now.len() != digits {
                shifts.push((read, digits_now.len() as isize - digits as isize, 0));
            }
            let width = digits_now.len() + 2;
            numbers.pass(depth, number, (&indent, width));
            let leads = match counted {
                // A year that is put into a list is no part of its count.
                None if i <= last && !c.counted && it.number.is_some_and(|n| n >= YEARS) => {
                    Leads::None
                }
                Some(n) if i <= last && c.moves && !n.counts() => Leads::None,
                Some(n) if i <= last && c.counted && (c.moves || it.number != Some(n.number)) => {
                    Leads::All
                }
                _ => Leads::of(counted),
            };
            numbers.set_leads(depth, leads);
            if i == last && c.moves {
                moved = Some((read, indent.len() + width));
            }
            let new = indent + &digits_now;
            if new != start {
                swaps.push((i, 0..start.len(), new));
            }
        }
        swaps
    }
}
