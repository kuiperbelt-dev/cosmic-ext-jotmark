//! What each line of a text is. One pass over the lines; a line is read by itself first (`Facts`), then `mark` finds
//! code blocks and tables, inside which lines mean something else.

use std::ops::Range;

use crate::lines::Line;

/// What the app switches on beside plain Markdown.
#[derive(Clone, Copy, Debug, Default)]
pub struct Syntax {
    /// `[[Note]]` and `[[Note|shown]]`.
    pub note_links: bool,
    /// `#tag`.
    pub tags: bool,
    /// Claims a line for an element of the app's own, such as a picture. It sees the text of each line that is an
    /// ordinary paragraph and answers with about how tall the element is, which counts until it has been drawn.
    pub embed: Option<fn(&str) -> Option<f32>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LineKind {
    /// A paragraph, or an empty line.
    Text,
    /// Level 1 to 6.
    Heading(u8),
    Item(Item),
    Quote,
    Rule,
    /// The first or last line of a code block.
    Fence,
    Code,
    TableHead,
    /// The row of dashes under the head of a table.
    TableRule,
    TableRow,
    /// Claimed by the app. `height` is what it expects the element to take.
    Embed {
        height: f32,
    },
}

/// A list item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    /// How many items it stands under. An item that begins two spaces or a tab farther in than one above it is within
    /// that, and two more than the text of that make another level.
    pub depth: usize,
    /// `None` for a bullet.
    pub number: Option<u32>,
    /// `Some(checked)` for an item with a box.
    pub check: Option<bool>,
}

/// The fence of a block of code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Fence {
    pub sign: u8,
    pub count: usize,
    /// Nothing is behind the signs. Only such a one can end a block.
    pub bare: bool,
}

impl Fence {
    pub fn of(line: &str) -> Option<Self> {
        let start = line.trim();
        let sign = *start.as_bytes().first().filter(|b| b"`~".contains(b))?;
        let count = start.bytes().take_while(|b| *b == sign).count();
        let behind = &start[count..];
        // Backticks with others behind them are code within a line.
        let is_fence = count > 2 && (sign == b'~' || !behind.contains('`'));
        is_fence.then_some(Fence {
            sign,
            count,
            bare: behind.is_empty(),
        })
    }

    /// Whether the block that this fence begins ends with another one.
    pub fn ends_with(&self, other: &Fence) -> bool {
        other.bare && other.sign == self.sign && other.count >= self.count
    }
}

/// What a line is when no code block or table is around it.
#[derive(Clone, Debug)]
pub(crate) struct Facts {
    pub kind: LineKind,
    pub prefix: usize,
    fence: Option<Fence>,
    pipes: bool,
    blank: bool,
    /// How far in an item begins, and the width of its bullet or number with the space behind it.
    place: (usize, usize),
    /// The line begins with a space, so it may belong to an item above it.
    indented: bool,
}

/// The parts of a list item's prefix, as byte places in the line.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ItemParts {
    pub item: Item,
    pub indent: usize,
    /// Where the text after the bullet and its space starts: the box, if there is one.
    pub bullet_end: usize,
    /// Where the item's own text starts.
    pub text: usize,
}

fn wide(indent: &str) -> usize {
    let wide = |b| if b == b'\t' { 2 } else { 1 };
    indent.bytes().map(wide).sum()
}

pub(crate) fn item(line: &str) -> Option<ItemParts> {
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    let rest = &line[indent..];
    let (number, bullet) = if rest.starts_with(['-', '*', '+']) {
        (None, 1)
    } else {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if !(1..=9).contains(&digits) || !rest[digits..].starts_with(['.', ')']) {
            return None;
        }
        (rest[..digits].parse().ok(), digits + 1)
    };
    let after = rest[bullet..].strip_prefix(' ')?;
    let bullet_end = indent + bullet + 1;
    let check = match after.as_bytes() {
        [b'[', c @ (b' ' | b'x' | b'X'), b']']
        | [b'[', c @ (b' ' | b'x' | b'X'), b']', b' ', ..] => Some(*c != b' '),
        _ => None,
    };
    let text = match check {
        Some(_) => (bullet_end + 4).min(line.len()),
        None => bullet_end,
    };
    Some(ItemParts {
        item: Item {
            depth: wide(&line[..indent]) / 2,
            number,
            check,
        },
        indent,
        bullet_end,
        text,
    })
}

impl Facts {
    pub fn of(line: &str, syntax: &Syntax) -> Self {
        let trimmed = line.trim();
        let fence = Fence::of(line);
        let (kind, prefix) = Self::kind(line, trimmed, syntax);
        let place = match kind {
            LineKind::Item(_) => item(line).map_or((0, 2), |p| {
                (wide(&line[..p.indent]), p.bullet_end - p.indent)
            }),
            _ => (0, 0),
        };
        Facts {
            kind,
            prefix,
            fence,
            pipes: line.contains('|'),
            blank: trimmed.is_empty(),
            place,
            indented: line.starts_with([' ', '\t']),
        }
    }

    /// Whether the line begins or ends a block of code.
    pub fn opens_code(&self) -> bool {
        self.fence.is_some()
    }

    fn kind(line: &str, trimmed: &str, syntax: &Syntax) -> (LineKind, usize) {
        let hashes = line.bytes().take_while(|b| *b == b'#').count();
        let after = &line[hashes..];
        if (1..=6).contains(&hashes) && (after.is_empty() || after.starts_with(' ')) {
            let space = after.len() - after.trim_start().len();
            return (LineKind::Heading(hashes as u8), hashes + space);
        }
        if matches!(trimmed, "---" | "***" | "___") {
            return (LineKind::Rule, 0);
        }
        if let Some(p) = item(line) {
            return (LineKind::Item(p.item), p.text);
        }
        if let Some(rest) = line.strip_prefix('>') {
            return (LineKind::Quote, 1 + usize::from(rest.starts_with(' ')));
        }
        match syntax
            .embed
            .filter(|_| !trimmed.is_empty())
            .and_then(|f| f(line))
        {
            Some(height) => {
                // A place that has no end, or is no number, would spoil that of every line below it.
                let height = if height.is_finite() {
                    height.max(0.0)
                } else {
                    0.0
                };
                (LineKind::Embed { height }, 0)
            }
            None => (LineKind::Text, 0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// The cells of a table line, as trimmed byte ranges. A `|` after a backslash belongs to its cell.
pub fn cells(line: &str) -> Vec<Range<usize>> {
    let all = between_bars(line).into_iter();
    all.map(|c| trimmed(line, &c)).collect()
}

/// A range of a line without the spaces at its ends. Where there is nothing else it is empty and at the end.
pub(crate) fn trimmed(line: &str, r: &Range<usize>) -> Range<usize> {
    let text = &line[r.clone()];
    let start = r.end - text.trim_start().len();
    start..start + text.trim().len()
}

/// The cells of a table line from bar to bar, with the spaces beside their text.
pub(crate) fn between_bars(line: &str) -> Vec<Range<usize>> {
    let bytes = line.as_bytes();
    let bar = |i: usize| bytes[i] == b'|' && (i == 0 || bytes[i - 1] != b'\\');
    let mut from = line.len() - line.trim_start().len();
    let mut to = line.trim_end().len().max(from);
    if from < to && bar(from) {
        from += 1;
    }
    if from < to && bar(to - 1) {
        to -= 1;
    }
    let mut out = Vec::new();
    let mut start = from;
    for i in (from..to).filter(|i| bar(*i)).chain([to]) {
        out.push(start..i);
        start = i + 1;
    }
    out
}

/// The alignments that the row of dashes under a table's head gives, or `None` when the line is not one.
pub fn alignments(line: &str) -> Option<Vec<Align>> {
    // Dashes alone make the line above them a heading.
    if line.trim().bytes().all(|b| b == b'-') || !line.contains('-') {
        return None;
    }
    cells(line)
        .into_iter()
        .map(|c| {
            let c = &line[c];
            let core = c.trim_matches(':');
            if core.is_empty() || !core.bytes().all(|b| b == b'-') {
                return None;
            }
            Some(match (c.starts_with(':'), c.ends_with(':')) {
                (true, true) => Align::Center,
                (false, true) => Align::Right,
                _ => Align::Left,
            })
        })
        .collect()
}

/// The items that a line may stand under: how far in each begins, the width of its bullet, and its level.
#[derive(Default)]
struct Above(Vec<(usize, usize, usize)>);

impl Above {
    fn depth(&mut self, (wide, width): (usize, usize)) -> usize {
        let mut depth = wide / 2;
        while let Some(&(above, text, level)) = self.0.last() {
            if wide >= above + 2 {
                depth = level + 1 + (wide - above).saturating_sub(text) / 2;
                break;
            }
            self.0.pop();
            if wide >= above {
                depth = level;
                break;
            }
        }
        self.0.push((wide, width, depth));
        depth
    }

    fn pass(&mut self, facts: &Facts) {
        if !facts.blank && !facts.indented {
            self.0.clear();
        }
    }
}

/// Gives every line its kind and the lines that open with it.
pub(crate) fn mark(lines: &mut [Line]) {
    let mut i = 0;
    let mut above = Above::default();
    while i < lines.len() {
        if !matches!(lines[i].facts.kind, LineKind::Item(_)) {
            above.pass(&lines[i].facts);
        }
        if let Some(fence) = lines[i].facts.fence {
            let ends = |j: &usize| lines[*j].facts.fence.is_some_and(|f| fence.ends_with(&f));
            let close = (i + 1..lines.len()).find(ends);
            let end = close.map_or(lines.len(), |c| c + 1);
            for (j, l) in lines[i..end].iter_mut().enumerate() {
                let edge = j == 0 || Some(i + j) == close;
                l.kind = if edge {
                    LineKind::Fence
                } else {
                    LineKind::Code
                };
                l.block = i..end;
            }
            i = end;
        } else if let Some(end) = table_end(lines, i) {
            for (j, l) in lines[i..end].iter_mut().enumerate() {
                l.kind = match j {
                    0 => LineKind::TableHead,
                    1 => LineKind::TableRule,
                    _ => LineKind::TableRow,
                };
                l.block = i..end;
            }
            i = end;
        } else {
            lines[i].kind = lines[i].facts.kind;
            if let LineKind::Item(it) = &mut lines[i].kind {
                it.depth = above.depth(lines[i].facts.place);
            }
            lines[i].block = i..i + 1;
            i += 1;
        }
    }
}

/// The end of the table that starts at a line, if one does.
fn table_end(lines: &[Line], i: usize) -> Option<usize> {
    // What begins like an item, a quote or a heading is one, whatever it has in it.
    let is_text = |l: &Line| matches!(l.facts.kind, LineKind::Text | LineKind::Embed { .. });
    if !lines[i].facts.pipes || i + 1 == lines.len() || !is_text(&lines[i]) {
        return None;
    }
    let columns = alignments(lines[i + 1].text())?.len();
    if cells(lines[i].text()).len() != columns {
        return None;
    }
    let more = lines[i + 2..].iter();
    Some(i + 2 + more.take_while(|l| l.facts.pipes && is_text(l)).count())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lines::Lines;

    fn kinds(text: &str) -> Vec<LineKind> {
        let l = Lines::new(text, &Syntax::default());
        l.all().iter().map(Line::kind).collect()
    }

    fn list(depth: usize, number: Option<u32>, check: Option<bool>) -> LineKind {
        LineKind::Item(Item {
            depth,
            number,
            check,
        })
    }

    #[test]
    fn headings_need_a_space_and_at_most_six_marks() {
        use LineKind::{Heading, Text};
        assert_eq!(
            kinds("# One\n###### Six\n####### Seven\n#tag\n##\n ## in"),
            [Heading(1), Heading(6), Text, Text, Heading(2), Text]
        );
    }

    #[test]
    fn items_carry_depth_number_and_box() {
        assert_eq!(
            kinds(
                "- a\n  * [x] b\n\t+ [ ] c\n12. d\n3) [X] e\n- [ ]\n-[ ] f\n- [y] g\n1234567890. h"
            ),
            [
                list(0, None, None),
                list(1, None, Some(true)),
                list(1, None, Some(false)),
                list(0, Some(12), None),
                list(0, Some(3), Some(true)),
                list(0, None, Some(false)),
                LineKind::Text,
                list(0, None, None),
                LineKind::Text,
            ]
        );
    }

    #[test]
    fn the_prefix_ends_where_the_text_starts() {
        let l = Lines::new(
            "##  Two\n  - [ ] box\n10. ten\n> said\n>said\n- [x]\nplain",
            &Syntax::default(),
        );
        let got: Vec<usize> = l.all().iter().map(Line::prefix).collect();
        assert_eq!(got, [4, 8, 4, 2, 1, 5, 0]);
    }

    #[test]
    fn a_code_block_ends_at_its_own_kind_of_fence() {
        use LineKind::{Code, Fence, Heading, Text};
        assert_eq!(
            kinds("```rust\n# no\n~~~\n  ```\n# yes\n~~~\nopen"),
            [Fence, Code, Code, Fence, Heading(1), Fence, Code]
        );
        assert_eq!(kinds("a\n```"), [Text, Fence]);
        let l = Lines::new("a\n```\nb\n```\nc", &Syntax::default());
        let blocks: Vec<_> = l.all().iter().map(Line::block).collect();
        assert_eq!(blocks, [0..1, 1..4, 1..4, 1..4, 4..5]);
    }

    #[test]
    fn a_table_needs_a_row_of_dashes_with_as_many_cells() {
        use LineKind::{TableHead, TableRow, TableRule, Text};
        let item = list(0, None, None);
        assert_eq!(
            kinds("| a | b |\n|---|:-:|\n| 1 | 2 |\n- x | y\n\n| no |"),
            [TableHead, TableRule, TableRow, item, Text, Text]
        );
        assert_eq!(kinds("- a | b\n--|--"), [item, Text]);
        // Dashes alone are a heading's for others.
        assert_eq!(kinds("| a |\n---"), [Text, LineKind::Rule]);
        assert_eq!(kinds("| a |\n--"), [Text, Text]);
        assert_eq!(kinds("| a | b |\n| --- |"), [Text, Text]);
        assert_eq!(kinds("a | b"), [Text]);
        assert_eq!(kinds("a\n---"), [Text, LineKind::Rule]);
    }

    #[test]
    fn cells_are_trimmed_and_keep_escaped_bars() {
        let of = |l: &'static str| cells(l).into_iter().map(|r| &l[r]).collect::<Vec<_>>();
        assert_eq!(of("| a | b c |"), ["a", "b c"]);
        assert_eq!(of("a|b"), ["a", "b"]);
        assert_eq!(of(r"| x \| y | z |"), [r"x \| y", "z"]);
        assert_eq!(of("| a |  |"), ["a", ""]);
        assert_eq!(of("|"), [""]);
        assert_eq!(of(r"| a \|"), [r"a \|"]);
    }

    #[test]
    fn dashes_give_the_alignment() {
        use Align::{Center, Left, Right};
        assert_eq!(
            alignments("| --- | ---: | :-: | :- |"),
            Some(vec![Left, Right, Center, Left])
        );
        assert_eq!(alignments("| a- |"), None);
        assert_eq!(alignments("| : |"), None);
    }

    #[test]
    fn only_a_paragraph_can_be_claimed() {
        let syntax = Syntax {
            embed: Some(|l| l.contains("pic").then_some(90.0)),
            ..Syntax::default()
        };
        let l = Lines::new("pic\n- pic\n```\npic\n```\n# pic\n> pic\nother", &syntax);
        let claimed: Vec<bool> = l
            .all()
            .iter()
            .map(|l| l.kind() == LineKind::Embed { height: 90.0 })
            .collect();
        assert_eq!(
            claimed,
            [true, false, false, false, false, false, false, false]
        );
        let odd = Syntax {
            embed: Some(|l| l.parse().ok()),
            ..Syntax::default()
        };
        let l = Lines::new("inf\nNaN\n-5\n7", &odd);
        let heights = l.all().iter().map(|l| match l.kind() {
            LineKind::Embed { height } => height,
            _ => panic!("not claimed"),
        });
        assert_eq!(heights.collect::<Vec<_>>(), [0.0, 0.0, 0.0, 7.0]);
    }
}
