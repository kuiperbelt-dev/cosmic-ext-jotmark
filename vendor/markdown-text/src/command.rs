//! What buttons and menus do to the selection: a look on the words, or another kind on the lines.

use std::ops::Range;

use crate::document::Document;
use crate::enter::around;
use crate::history::{Places, Run};
use crate::inline::{
    BOLD, CODE, Escaping, ITALIC, LINK, Letter, Letters, Looks, STRUCK, as_text, look_of,
};
use crate::limit::Limit;
use crate::lines::{Line, Pos};
use crate::numbers::{Changed, Numbers};
use crate::pieces::{Piece, PieceKind, pieces};
use crate::read::{Facts, Item, LineKind, cells, item};
use crate::runs::{Counted, Runs};

/// Something to put on the selected words or lines. It is taken off where all of them have it.
///
/// Without a selection a look goes on the word around the caret, or else on what is typed next; and a line command goes
/// on the line of the caret.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    Bold,
    Italic,
    Strikethrough,
    Code,
    /// A web link on the selected words. It is written with an empty address, open and with the caret in it.
    Link,
    Heading1,
    Heading2,
    Heading3,
    BulletList,
    NumberedList,
    CheckList,
    Quote,
    /// One level more for list items and lines of code.
    Indent,
    /// One level less.
    Outdent,
    /// A row below the caret's in a table.
    AddRow,
    /// A column to the right of the caret's.
    AddColumn,
    /// The caret's row. Without a row but the head the table goes.
    DeleteRow,
    /// The caret's column. The table goes with its last.
    DeleteColumn,
    /// A new table with two columns, a head and two rows.
    InsertTable,
}

impl Command {
    /// Those for words and lines, in the order of a menu.
    pub const TEXT: &[Command] = Self::ALL.split_at(14).0;

    /// Those for the rows and columns of a table.
    pub const TABLE: &[Command] = Self::ALL.split_at(14).1;

    /// All of them.
    pub const ALL: [Command; 19] = [
        Command::Bold,
        Command::Italic,
        Command::Strikethrough,
        Command::Code,
        Command::Link,
        Command::Heading1,
        Command::Heading2,
        Command::Heading3,
        Command::BulletList,
        Command::NumberedList,
        Command::CheckList,
        Command::Quote,
        Command::Indent,
        Command::Outdent,
        Command::AddRow,
        Command::AddColumn,
        Command::DeleteRow,
        Command::DeleteColumn,
        Command::InsertTable,
    ];

    /// A name that stays the same, to look up the words for a menu entry or to keep a key for it.
    pub fn name(self) -> &'static str {
        match self {
            Command::Bold => "bold",
            Command::Italic => "italic",
            Command::Strikethrough => "strikethrough",
            Command::Code => "code",
            Command::Link => "link",
            Command::Heading1 => "heading-1",
            Command::Heading2 => "heading-2",
            Command::Heading3 => "heading-3",
            Command::BulletList => "bullet-list",
            Command::NumberedList => "numbered-list",
            Command::CheckList => "check-list",
            Command::Quote => "quote",
            Command::Indent => "indent",
            Command::Outdent => "outdent",
            Command::AddRow => "add-row",
            Command::AddColumn => "add-column",
            Command::DeleteRow => "delete-row",
            Command::DeleteColumn => "delete-column",
            Command::InsertTable => "insert-table",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.name() == name)
    }

    fn bit(self) -> u32 {
        1 << self as u32
    }

    pub(crate) fn is_for_table(self) -> bool {
        Self::TABLE.contains(&self)
    }

    pub(crate) fn is_look(self) -> bool {
        self.look().is_some()
    }

    /// The look that it puts on words.
    fn look(self) -> Option<Looks> {
        Some(match self {
            Command::Bold => BOLD,
            Command::Italic => ITALIC,
            Command::Strikethrough => STRUCK,
            Command::Code => CODE,
            Command::Link => LINK,
            _ => return None,
        })
    }

    /// Whether a line is what the command makes of it.
    fn is_on_line(self, kind: LineKind) -> bool {
        match (self, kind) {
            (Command::Heading1, LineKind::Heading(n)) => n == 1,
            (Command::Heading2, LineKind::Heading(n)) => n == 2,
            (Command::Heading3, LineKind::Heading(n)) => n == 3,
            (Command::BulletList, LineKind::Item(i)) => i.number.is_none() && i.check.is_none(),
            (Command::NumberedList, LineKind::Item(i)) => i.number.is_some() && i.check.is_none(),
            (Command::CheckList, LineKind::Item(i)) => i.check.is_some(),
            (Command::Quote, LineKind::Quote) => true,
            _ => false,
        }
    }
}

/// Which commands are on at the selection, for pressed buttons, and which can do anything there, for gray ones.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Formats {
    on: u32,
    can: u32,
}

impl Formats {
    /// All of the selection has it, so the command takes it off.
    pub fn is_on(self, c: Command) -> bool {
        self.on & c.bit() != 0
    }

    pub fn can(self, c: Command) -> bool {
        self.can & c.bit() != 0
    }

    /// Without the commands for lines.
    pub(crate) fn only_looks(self) -> Self {
        let looks = Command::Heading1.bit() - 1;
        Formats {
            on: self.on & looks,
            can: self.can & looks,
        }
    }

    pub(crate) fn and_can(mut self, c: Command, can: bool) -> Self {
        self.can |= if can { c.bit() } else { 0 };
        self
    }
}

/// The deepest level that a list item is indented to.
const DEEPEST: usize = 9;

/// Whether a line takes part in line commands. Code, tables, rules and what the app draws do not.
pub(crate) fn is_plain(kind: LineKind) -> bool {
    matches!(
        kind,
        LineKind::Text | LineKind::Heading(_) | LineKind::Item(_) | LineKind::Quote
    )
}

/// The parts of a line that hold text with looks: all behind its prefix, or each cell of a table.
pub(crate) fn text_parts(line: &Line) -> Vec<Range<usize>> {
    match line.kind() {
        LineKind::TableHead | LineKind::TableRow => cells(line.text()),
        kind if is_plain(kind) => std::iter::once(line.prefix()..line.text().len()).collect(),
        _ => Vec::new(),
    }
}

/// The looks that all letters have that were added.
#[derive(Clone, Copy, Default)]
struct Common {
    letters: Option<Looks>,
    /// Links to notes are apart: they cannot be in code, which must not keep the text around them from being all code.
    notes: Option<Looks>,
}

impl Common {
    fn looks(self) -> Option<Looks> {
        match (self.letters, self.notes) {
            (Some(a), Some(b)) => Some(a & (b | CODE)),
            (a, b) => a.or(b),
        }
    }

    /// Adds what a range of a line has of visible text.
    fn add(
        &mut self,
        line: &str,
        within: Range<usize>,
        all: &[Piece],
        r: &Range<usize>,
        looks: Looks,
    ) {
        let shows = |part: Range<usize>| {
            let (a, b) = (part.start.max(r.start), part.end.min(r.end));
            a < b && !line[a..b].trim().is_empty()
        };
        let and = |to: &mut Option<Looks>, looks| *to = Some(to.unwrap_or(Looks::MAX) & looks);
        let mut at = within.start;
        for p in all {
            if shows(at..p.open.start) {
                and(&mut self.letters, looks);
            }
            at = p.all().end;
            let inner = looks | look_of(p.kind);
            if p.kind == PieceKind::Note {
                if shows(p.text.clone()) {
                    and(&mut self.notes, inner);
                }
            } else if p.all().start < r.end && r.start < at {
                self.add(line, p.text.clone(), &p.inside, r, inner);
            }
        }
        if shows(at..within.end) {
            and(&mut self.letters, looks);
        }
    }
}

/// Whether a byte is inside of an address that is hidden.
fn in_address(line: &str, all: &[Piece], col: usize) -> bool {
    let holds = |r: &Range<usize>| r.start < col && col < r.end;
    all.iter().any(|p| {
        p.hides_address(line) && (holds(&p.open) || holds(&p.close))
            || in_address(line, &p.inside, col)
    })
}

/// The looks of what is typed at a byte: those of each piece that the byte is in or at the end of.
pub(crate) fn looks_at(all: &[Piece], col: usize) -> Looks {
    all.iter()
        .filter(|p| p.text.start <= col && col <= p.text.end && !p.text.is_empty())
        .fold(0, |looks, p| {
            looks | look_of(p.kind) | looks_at(&p.inside, col)
        })
}

/// The word that a byte is inside of, with letters at both of its sides.
pub(crate) fn word_around(line: &str, within: &Range<usize>, col: usize) -> Option<Range<usize>> {
    let (before, after) = (&line[within.start..col], &line[col..within.end]);
    let from = before.trim_end_matches(char::is_alphanumeric).len() + within.start;
    let to = within.end - after.trim_start_matches(char::is_alphanumeric).len();
    (from < col && col < to).then_some(from..to)
}

/// Grown until no word is cut at its ends.
fn whole_words(line: &str, within: &Range<usize>, r: Range<usize>) -> Range<usize> {
    let grow = |col: usize| word_around(line, within, col);
    let from = grow(r.start).map_or(r.start, |w| w.start);
    from..grow(r.end).map_or(r.end, |w| w.end)
}

/// A line with a part of it written anew.
pub(crate) struct Rewritten {
    /// The bytes that went and what came.
    pub gone: Range<usize>,
    pub new: String,
    /// All letters of the part, before and after.
    old_letters: Letters,
    new_letters: Letters,
}

impl Rewritten {
    /// Where the letter that starts at or after a byte begins now.
    pub fn start(&self, col: usize) -> usize {
        let n = self.old_letters.visible(col, false);
        let here = self.new_letters.with_visible(n);
        here.map_or_else(|| self.end(col), |l| l.source.start)
    }

    /// Where a letter ends that comes some visible bytes after those before a byte of the line as it was.
    pub fn end_of(&self, more: usize, col: usize) -> usize {
        let n = self.old_letters.visible(col, false) + more;
        let last = n.checked_sub(1);
        let here = last.and_then(|n| self.new_letters.with_visible(n));
        here.map_or(self.gone.start, |l| l.source.end)
    }

    /// Where the letter that ends at or before a byte ends now.
    pub fn end(&self, col: usize) -> usize {
        let last = self.old_letters.visible(col, true).checked_sub(1);
        let here = last.and_then(|n| self.new_letters.with_visible(n));
        here.map_or(self.gone.start, |l| l.source.end)
    }
}

impl Document {
    /// The first and last line that a line command works on. A selection that ends at the start of a line leaves it out.
    fn chosen_lines(&self) -> (usize, usize) {
        match self.selection() {
            Some((a, b)) if b.line > a.line && b.col == 0 => (a.line, b.line - 1),
            Some((a, b)) => (a.line, b.line),
            None => (self.caret.line, self.caret.line),
        }
    }

    /// The part of a line that is selected.
    fn chosen_in(&self, line: usize) -> Range<usize> {
        let (a, b) = self.selection().unwrap_or((self.caret, self.caret));
        let len = self.lines()[line].text().len();
        let from = if line == a.line { a.col } else { 0 };
        from..if line == b.line { b.col } else { len }
    }

    /// The part of the caret's line that it is in, and the pieces there.
    pub(crate) fn part_at_caret(&self) -> Option<(Range<usize>, Vec<Piece>)> {
        let line = &self.lines()[self.caret.line];
        let holds = |r: &Range<usize>| (r.start..=r.end).contains(&self.caret.col);
        let part = text_parts(line).into_iter().find(holds)?;
        let found = pieces(line.text(), part.clone(), self.syntax());
        Some((part, found))
    }

    /// What the commands would do at the selection. It looks at the selected lines only, and without a selection at the
    /// caret's, so it can be asked for every view.
    pub fn formats(&self) -> Formats {
        let found = self.formats_in_cell();
        self.formats_of_table(found.unwrap_or_else(|| self.formats_of_lines()))
    }

    fn formats_of_lines(&self) -> Formats {
        let (first, last) = self.chosen_lines();
        let lines = &self.lines()[first..=last];
        let (mut on, mut can) = (u32::MAX, 0);
        let (mut blank, mut filled) = (0, false);
        for l in lines {
            if l.kind() == LineKind::Code {
                can |= Command::Indent.bit() | Command::Outdent.bit();
            }
            if !is_plain(l.kind()) {
                continue;
            }
            let mut here = 0;
            for c in &Command::ALL[5..12] {
                can |= c.bit();
                if c.is_on_line(l.kind()) {
                    here |= c.bit();
                }
            }
            if let LineKind::Item(i) = l.kind() {
                can |= if i.depth < DEEPEST {
                    Command::Indent.bit()
                } else {
                    0
                };
                can |= if i.depth > 0 {
                    Command::Outdent.bit()
                } else {
                    0
                };
            }
            // Empty lines between others do not count.
            if l.text().trim().is_empty() {
                blank = here;
            } else {
                filled = true;
                on &= here;
            }
        }
        if !filled {
            on = blank;
        }
        let looks = self.looks();
        let in_link = self.selection().is_none() && self.in_web_link();
        for c in &Command::ALL[..5] {
            let look = c.look().unwrap_or(0);
            if look == LINK && in_link {
                on |= c.bit();
                can |= c.bit();
                continue;
            }
            on |= if looks.unwrap_or(0) & look != 0 {
                c.bit()
            } else {
                0
            };
            let here = looks.is_some()
                && (look != LINK || looks.unwrap_or(0) & LINK != 0 || self.can_link());
            can |= if here { c.bit() } else { 0 };
        }
        Formats { on, can }
    }

    /// The looks that all of the selection has, or the word around the caret, or what is typed at it. `None` where there
    /// can be none.
    fn looks(&self) -> Option<Looks> {
        let Some((a, b)) = self.selection() else {
            let (part, found) = self.part_at_caret()?;
            let line = self.lines()[self.caret.line].text();
            if in_address(line, &found, self.caret.col) {
                return None;
            }
            if self.is_formatted() {
                // What the next letter looks like.
                let here = looks_at(&found, self.caret.col);
                return Some(self.typing.map_or(here, |t| t | here & LINK));
            }
            let mut of_word = Common::default();
            if let Some(word) = word_around(line, &part, self.caret.col) {
                of_word.add(line, part, &found, &word, 0);
            }
            return of_word.looks().or_else(|| {
                let here = looks_at(&found, self.caret.col);
                Some(self.typing.unwrap_or(here))
            });
        };
        let mut all = Common::default();
        for i in a.line..=b.line {
            let line = &self.lines()[i];
            let r = self.chosen_in(i);
            for part in text_parts(line) {
                if part.end <= r.start || r.end <= part.start {
                    continue;
                }
                let found = pieces(line.text(), part.clone(), self.syntax());
                all.add(line.text(), part, &found, &r, 0);
                if all.letters == Some(0) {
                    return Some(0);
                }
            }
        }
        all.looks()
    }

    pub(crate) fn format(&mut self, command: Command) {
        if self.format_cell(command) {
            return;
        }
        match command {
            c if c.is_for_table() => self.change_table(c),
            Command::Link => self.toggle_link(),
            _ => match command.look() {
                Some(look) => self.toggle_look(look),
                None if matches!(
                    command,
                    Command::Indent | Command::Outdent | Command::NumberedList
                ) =>
                {
                    let (first, last) = self.chosen_lines();
                    let moves = command != Command::NumberedList;
                    let changed = Changed {
                        first,
                        last,
                        in_front: false,
                        counted: true,
                        written: false,
                        moves,
                    };
                    let change = |d: &mut Self| {
                        d.with_numbers(changed, |d| d.toggle_lines(command));
                    };
                    if moves {
                        self.move_lines((first, last), command == Command::Indent, change);
                    } else {
                        change(self);
                    }
                }
                None => self.toggle_lines(command),
            },
        }
        self.end_undo_run();
    }

    // Looks

    fn toggle_look(&mut self, look: Looks) {
        let Some(looks) = self.looks() else { return };
        let on = looks & look == 0;
        let set = move |l: &mut Letter| {
            l.looks = if on { l.looks | look } else { l.looks & !look };
        };
        if self.selection().is_some() {
            return self.rewrite_selection(look == ITALIC, &set);
        }
        let Some((part, found)) = self.part_at_caret() else {
            return;
        };
        let at = self.caret;
        let line = self.lines()[at.line].text();
        if let Some(word) = word_around(line, &part, at.col) {
            if let Some(new) = self.rewrite(at.line, &part, word, &set) {
                let caret = Pos::new(at.line, new.end(at.col));
                self.take(vec![(at.line, new)], None, caret);
            }
            return;
        }
        if self.is_formatted() {
            return self.turn(look);
        }
        let here = looks_at(&found, at.col);
        let next = self.typing.unwrap_or(here) ^ look;
        self.typing = (next != here).then_some(next);
    }

    /// Changes the letters of the selection and keeps them selected.
    pub(crate) fn rewrite_selection(&mut self, words: bool, set: &dyn Fn(&mut Letter)) {
        let Some((a, b)) = self.selection() else {
            return;
        };
        let mut all = Vec::new();
        let (mut from, mut to) = (a, b);
        for i in a.line..=b.line {
            let line = &self.lines()[i];
            let chosen = self.chosen_in(i);
            // From the last cell of a table on, so that the places in those before it stay.
            for part in text_parts(line).into_iter().rev() {
                let r = chosen.start.max(part.start)..chosen.end.min(part.end);
                if r.start >= r.end {
                    continue;
                }
                let r = if words {
                    whole_words(line.text(), &part, r)
                } else {
                    r
                };
                let Some(new) = self.rewrite(i, &part, r, set) else {
                    continue;
                };
                let grown = |to: usize| to + new.new.len() - new.gone.len();
                if i == a.line {
                    from.col = if a.col >= part.start {
                        new.start(a.col)
                    } else {
                        a.col
                    };
                }
                if i == b.line {
                    to.col = if b.col <= part.end {
                        new.end(b.col)
                    } else {
                        grown(to.col)
                    };
                }
                all.push((i, new));
            }
        }
        all.sort_by_key(|(i, r)| (*i, r.gone.start));
        let (anchor, caret) = if self.caret == a {
            (to, from)
        } else {
            (from, to)
        };
        self.take(all, Some(anchor), caret);
    }

    /// Makes the changes to the lines, in order, one step.
    pub(crate) fn take(&mut self, all: Vec<(usize, Rewritten)>, anchor: Option<Pos>, caret: Pos) {
        let swaps = all.into_iter().map(|(i, r)| (i, r.gone, r.new)).collect();
        self.swap_in_lines(swaps, |d| Places {
            caret: d.lines.offset(d.lines.clamp(caret)),
            anchor: anchor.map(|a| d.lines.offset(d.lines.clamp(a))),
        });
    }

    pub(crate) fn swap_in_lines(
        &mut self,
        swaps: Vec<(usize, Range<usize>, String)>,
        after: impl FnOnce(&Self) -> Places,
    ) {
        let Some(first) = swaps.first().map(|s| s.0) else {
            return;
        };
        let (mut line, mut start) = (first, self.lines.offset(Pos::new(first, 0)));
        let mut all = Vec::with_capacity(swaps.len());
        for (i, r, new) in swaps {
            while line < i {
                let l = &self.lines()[line];
                start += l.text().len() + l.ending().as_str().len();
                line += 1;
            }
            all.push((start + r.start..start + r.end, new));
        }
        self.change_all(all, Run::Alone, after);
    }

    /// A part of a line with the letters in a range changed by `set`. Only the pieces that the range touches are written
    /// anew. `None` when that changes nothing or cannot be written.
    pub(crate) fn rewrite(
        &self,
        line: usize,
        part: &Range<usize>,
        r: Range<usize>,
        set: &dyn Fn(&mut Letter),
    ) -> Option<Rewritten> {
        let change = |all: &mut Letters| {
            let chosen = |l: &&mut Letter| l.source.start < r.end && r.start < l.source.end;
            all.all.iter_mut().filter(chosen).for_each(set);
        };
        let new = self.rewrite_with(line, part, &r, change)?;
        (new.new != self.lines()[line].text()[new.gone.clone()]).then_some(new)
    }

    /// The same with any change to the letters of the pieces around a range. `None` when that cannot be written.
    pub(crate) fn rewrite_with(
        &self,
        line: usize,
        part: &Range<usize>,
        r: &Range<usize>,
        change: impl Fn(&mut Letters),
    ) -> Option<Rewritten> {
        self.rewrite_within(line, part, r, &Limit::none(), change)
    }

    /// The same, `None` beyond a limit.
    pub(crate) fn rewrite_within(
        &self,
        line: usize,
        part: &Range<usize>,
        r: &Range<usize>,
        limit: &Limit,
        change: impl Fn(&mut Letters),
    ) -> Option<Rewritten> {
        // A lone sign elsewhere in the line can pair up with a new mark. Then all of the part is written anew.
        [false, true]
            .into_iter()
            .find_map(|all| self.rewrite_near(line, part, r, all, limit, &change, &|_| true))
    }

    /// The same where the whole line has to be right in one more way.
    pub(crate) fn rewrite_checked(
        &self,
        line: usize,
        r: &Range<usize>,
        change: &dyn Fn(&mut Letters),
        is_right: &dyn Fn(&str) -> bool,
    ) -> Option<Rewritten> {
        let l = &self.lines()[line];
        let part = l.prefix()..l.text().len();
        let limit = Limit::none();
        [false, true]
            .into_iter()
            .find_map(|all| self.rewrite_near(line, &part, r, all, &limit, change, is_right))
    }

    #[allow(clippy::too_many_arguments)]
    fn rewrite_near(
        &self,
        line: usize,
        part: &Range<usize>,
        r: &Range<usize>,
        all: bool,
        limit: &Limit,
        change: &dyn Fn(&mut Letters),
        also: &dyn Fn(&str) -> bool,
    ) -> Option<Rewritten> {
        let l = &self.lines()[line];
        let (text, syntax) = (l.text(), self.syntax());
        let found = pieces(text, part.clone(), syntax);
        let touched = found
            .iter()
            .filter(|p| p.all().start <= r.end && r.start <= p.all().end);
        let mut near = touched.fold(r.clone(), |g, p| {
            g.start.min(p.all().start)..g.end.max(p.all().end)
        });
        let old = Letters::read(text, part.clone(), syntax);
        // A `!` gets a backslash when a link comes to stand behind it.
        let sign = |l: &Letter| l.source.end == near.start && l.text == "!";
        near.start -= usize::from(old.all.iter().any(sign));
        let gone = if all { part.clone() } else { near };
        let from = old.all.partition_point(|l| l.source.start < gone.start);
        let to = old.all.partition_point(|l| l.source.start < gone.end);
        let mut middle = Letters {
            all: old.all[from..to].to_vec(),
            links: old.links.clone(),
            low: old.low,
        };
        change(&mut middle);
        let (before, after) = (&text[..gone.start], &text[gone.end..]);
        let facts = Facts::of(text, syntax);
        let cell = l.kind() == LineKind::TableHead || l.kind() == LineKind::TableRow;
        let read = |new: &str| {
            let all = format!("{before}{new}{after}");
            let again = Facts::of(&all, syntax);
            let end = part.end + new.len() - gone.len();
            let same = again.kind == facts.kind && again.prefix == facts.prefix;
            let bars = !cell || cells(&all).len() == cells(text).len();
            (same && bars && again.opens_code() == facts.opens_code())
                .then(|| Letters::read(&all, part.start..end, syntax))
        };
        let ways = [Escaping::Kept, Escaping::Needed, Escaping::All];
        let new = middle.write(&ways, false, syntax, limit, |new, middle| {
            let mut want = Letters {
                all: old.all[..from].to_vec(),
                ..Letters::default()
            };
            want.all.extend_from_slice(&middle.all);
            want.all.extend_from_slice(&old.all[to..]);
            let is_right = |got: Letters| got.looks_like(&want) && got.pictures() <= old.pictures();
            read(new).is_some_and(is_right) && also(&format!("{before}{new}{after}"))
        })?;
        let new_letters = read(&new)?;
        Some(Rewritten {
            gone,
            new,
            old_letters: old,
            new_letters,
        })
    }

    /// Whether the caret is among the letters of a tag, an address or the words of a link to a note, which have their
    /// looks as one.
    pub(crate) fn is_in_whole(&self) -> bool {
        fn find(all: &[Piece], col: usize) -> bool {
            use PieceKind::{Address, Note, Tag};
            all.iter().any(|p| match p.kind {
                Address | Note | Tag => p.text.start < col && col < p.text.end,
                _ => find(&p.inside, col),
            })
        }
        let found = self.part_at_caret();
        found.is_some_and(|(_, found)| find(&found, self.caret.col))
    }

    /// Puts text at the caret with the looks that were asked for there, or those of a path that has to be written anew for
    /// it. False when there is neither, or it cannot be done.
    pub(crate) fn insert_with_looks(&mut self, text: &str) -> bool {
        let in_path = self.typing.is_none() && self.shows_a_backslash(text);
        let want = match self.typing {
            Some(want) => want,
            None if in_path => self.looks_to_type(),
            None => return false,
        };
        let label = self.label_around(self.caret).filter(|_| in_path);
        let Some((part, found)) = self
            .part_at_caret()
            .filter(|_| !text.contains(['\n', '\r']) && !self.is_in_whole())
        else {
            return false;
        };
        let mut at = self.caret;
        // Before the first letter of a link to a note it goes before the link, as with any other.
        let whole = around(&found, at.col).last().copied();
        if let Some(p) = whole.filter(|p| p.kind == PieceKind::Note && p.text.start == at.col) {
            at.col = p.all().start;
        }
        let new = self.rewrite_with(at.line, &part, &(at.col..at.col), |letters| {
            let all = &mut letters.all;
            let n = all.partition_point(|l| l.source.start < at.col);
            let link = |l: Option<&Letter>| l.and_then(|l| l.link);
            let before = link(n.checked_sub(1).map(|i| &all[i]));
            let after = link(all.get(n));
            let link = match &label {
                Some(p) if at.col == p.text.start => after,
                Some(_) => before,
                None => before.filter(|b| after == Some(*b)),
            };
            let new = text.chars().map(|c| Letter::new(c, want, link));
            all.splice(n..n, new);
        });
        let Some(new) = new else { return false };
        let end = new.end_of(text.len(), at.col);
        let start = self.offset(Pos::new(at.line, 0));
        let after = Places {
            caret: start + end,
            anchor: None,
        };
        let r = start + new.gone.start..start + new.gone.end;
        self.change(r, &new.new, Run::Typing, Some(after));
        let here = self.part_at_caret();
        let here = here.map_or(0, |(_, found)| looks_at(&found, self.caret.col));
        self.typing = (here != want).then_some(want);
        true
    }

    // Lines

    fn toggle_lines(&mut self, command: Command) {
        let formats = self.formats();
        if !formats.can(command) {
            return;
        }
        let (first, last) = self.chosen_lines();
        let chosen = || first..=last;
        let moves = matches!(command, Command::Indent | Command::Outdent);
        let fits = |l: &Line| is_plain(l.kind()) || (moves && l.kind() == LineKind::Code);
        let filled = chosen().any(|i| {
            let l = &self.lines()[i];
            fits(l) && !l.text().trim().is_empty()
        });
        let make = !formats.is_on(command);
        let mut numbers = Numbers::before(self, first);
        let runs = Runs::of(self.lines(), first, last);
        // For each line how much of its start goes, what comes, and a backslash farther in.
        let mut starts: Vec<(usize, usize, String, Option<usize>)> = Vec::new();
        for i in chosen() {
            let l = &self.lines()[i];
            let blank = l.text().trim().is_empty();
            if !fits(l) || (blank && filled) {
                continue;
            }
            // A checked box stays checked. Numbers are counted anew.
            if make && command.is_on_line(l.kind()) && command != Command::NumberedList {
                continue;
            }
            let counts = runs.get(i).is_none_or(Counted::counts);
            let start = match command {
                Command::Indent | Command::Outdent => {
                    moved(l, command == Command::Indent, counts, &mut numbers)
                }
                _ => Some(self.other_start(l, make.then_some(command), counts, &mut numbers)),
            };
            if let Some((gone, new, sign)) = start {
                starts.push((i, gone, new, sign));
            }
        }
        // The caret stays at its letter.
        let place = |p: Pos| {
            let Some((_, gone, new, sign)) = starts.iter().find(|s| s.0 == p.line) else {
                return p;
            };
            if p.col < *gone {
                return Pos::new(p.line, new.len());
            }
            let more = usize::from(sign.is_some_and(|s| p.col - gone > s));
            Pos::new(p.line, p.col - gone + new.len() + more)
        };
        let (caret, anchor) = (place(self.caret), self.anchor.map(place));
        let mut swaps = Vec::with_capacity(starts.len());
        for (i, gone, new, sign) in starts {
            swaps.push((i, 0..gone, new));
            swaps.extend(sign.map(|s| (i, gone + s..gone + s, "\\".to_string())));
        }
        self.swap_in_lines(swaps, |d| Places {
            caret: d.lines.offset(d.lines.clamp(caret)),
            anchor: anchor.map(|a| d.lines.offset(d.lines.clamp(a))),
        });
    }

    /// The start of a line as another kind of line, or as plain text: how much goes, what comes, and where in the rest a
    /// backslash keeps it from being a mark.
    fn other_start(
        &self,
        l: &Line,
        to: Option<Command>,
        counts: bool,
        numbers: &mut Numbers,
    ) -> (usize, String, Option<usize>) {
        let text = l.text();
        let spaces = text.len() - text.trim_start().len();
        let gone = l.prefix().max(if l.prefix() == 0 { spaces } else { 0 });
        let rest = &text[gone..];
        let own = item(text).filter(|_| matches!(l.kind(), LineKind::Item(_)));
        let indent = own.map_or("", |p| &text[..p.indent]);
        let depth = own.map_or(0, |p| p.item.depth);
        let start = match to {
            None => String::new(),
            Some(Command::Heading1) => "# ".to_string(),
            Some(Command::Heading2) => "## ".to_string(),
            Some(Command::Heading3) => "### ".to_string(),
            Some(Command::Quote) => "> ".to_string(),
            Some(Command::NumberedList) => {
                let own = own.and_then(|p| p.item.number).filter(|_| !counts);
                let next = own.unwrap_or_else(|| numbers.next(depth));
                let start = format!("{next}. ");
                numbers.pass(depth, Some(next), (indent, start.len()));
                format!("{indent}{start}")
            }
            Some(Command::CheckList) => format!("{indent}- [ ] "),
            Some(_) => format!("{indent}- "),
        };
        if to != Some(Command::NumberedList) {
            numbers.pass(depth, None, (indent, 2));
        }
        let text = match to {
            None => as_text(rest, false, self.syntax()),
            Some(Command::BulletList | Command::NumberedList) => {
                let boxed = item(&format!("- {rest}")).is_some_and(|p| p.item.check.is_some());
                if boxed {
                    format!("\\{rest}")
                } else {
                    rest.to_string()
                }
            }
            _ => rest.to_string(),
        };
        let same = text.bytes().zip(rest.bytes()).take_while(|(a, b)| a == b);
        let sign = (text.len() > rest.len()).then(|| same.count());
        (gone, start, sign)
    }
}

/// A list item or a line of code one level in or out. A number that does not count stays.
fn moved(
    l: &Line,
    deeper: bool,
    counts: bool,
    numbers: &mut Numbers,
) -> Option<(usize, String, Option<usize>)> {
    if l.kind() == LineKind::Code {
        if deeper {
            return Some((0, "  ".to_string(), None));
        }
        let text = l.text();
        let less = ["\t", "  ", " "].into_iter().find(|s| text.starts_with(s));
        return less.map(|s| (s.len(), String::new(), None));
    }
    let LineKind::Item(Item { depth, number, .. }) = l.kind() else {
        return None;
    };
    let p = item(l.text())?;
    let indent = &l.text()[..p.indent];
    let own = (indent, p.bullet_end - p.indent);
    let new = match (deeper, indent.strip_prefix('\t')) {
        (true, _) if depth >= DEEPEST => None,
        (true, Some(_)) => Some(format!("\t{indent}")),
        (true, None) => Some(
            numbers
                .indent_within(depth)
                .unwrap_or_else(|| format!("  {indent}")),
        ),
        (false, _) if depth == 0 => None,
        (false, Some(rest)) => Some(rest.to_string()),
        (false, None) => numbers.indent(depth - 1).or_else(|| {
            let less = indent.strip_prefix("  ").or(indent.strip_prefix(' '));
            less.map(str::to_string)
        }),
    };
    let Some(new) = new else {
        numbers.pass(depth, number, own);
        return None;
    };
    let depth = if deeper { depth + 1 } else { depth - 1 };
    let Some(old) = number else {
        numbers.pass(depth, None, (&new, own.1));
        return Some((p.indent, new, None));
    };
    let next = if numbers.is_first() || !counts {
        old
    } else {
        numbers.next(depth)
    };
    let written = next.to_string();
    numbers.pass(depth, Some(next), (&new, written.len() + 2));
    let digits = l.text()[p.indent..]
        .bytes()
        .take_while(u8::is_ascii_digit)
        .count();
    Some((p.indent + digits, format!("{new}{written}"), None))
}
