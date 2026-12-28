//! Blocks as lines of Markdown.

use super::FromHtml;
use super::blocks::{Block, Kind, Table};
use crate::inline::{BOLD, CODE, Escaping, Kind as LetterKind, Letters, as_text};
use crate::limit::Limit;
use crate::pieces::{PieceKind, pieces};
use crate::read::{Align, Facts, Item, LineKind, Syntax};

/// The widest that a column of a table is filled up to.
const WIDEST: usize = 40;

/// `None` where there is no formatting, and beyond the limit.
pub(crate) fn write(blocks: Vec<Block>, syntax: &Syntax, limit: &Limit) -> Option<FromHtml> {
    let says = |b: &Block| {
        !matches!(b.kind, Kind::Text | Kind::More(_))
            || b.quote.is_some()
            || b.letters
                .all
                .iter()
                .any(|l| l.looks != 0 || l.link.is_some())
    };
    let seen = |b: &Block| {
        !b.letters.all.is_empty() || matches!(b.kind, Kind::Code(..) | Kind::Rule | Kind::Table(_))
    };
    let blocks: Vec<Block> = blocks.into_iter().filter(seen).collect();
    if !blocks.iter().any(says) {
        return None;
    }
    let lines = !matches!(&blocks[..], [b] if matches!(b.kind, Kind::Text) && b.quote.is_none());
    let mut out = String::new();
    let mut before: Option<Block> = None;
    let mut within = Within::default();
    for mut b in blocks {
        // A quote here is one line of words, and what is not that stands outside of it.
        if matches!(b.kind, Kind::Code(..) | Kind::Table(_) | Kind::Rule) {
            b.quote = None;
        }
        if before.as_ref().is_some_and(|last| !goes_on(last, &b)) {
            within.0.clear();
        }
        let text = block(&mut b, &mut within, syntax, limit)?;
        if let Some(last) = &before {
            out.push('\n');
            if b.apart || !goes_on(last, &b) {
                out.push_str(if last.quote.is_some() && last.quote == b.quote {
                    ">\n"
                } else {
                    "\n"
                });
            }
        }
        out.push_str(&text);
        if limit.count() || !limit.fits(out.len()) {
            return None;
        }
        before = Some(b);
    }
    Some(FromHtml {
        markdown: out,
        lines,
    })
}

/// Whether a block may stand right below another.
fn goes_on(above: &Block, b: &Block) -> bool {
    let list = |b: &Block| matches!(b.kind, Kind::Item(_) | Kind::More(_));
    let text = |b: &Block| matches!(b.kind, Kind::Text);
    above.quote == b.quote && ((list(above) && list(b)) || (text(above) && text(b)))
}

fn block(b: &mut Block, within: &mut Within, syntax: &Syntax, limit: &Limit) -> Option<String> {
    let quote = if b.quote.is_some() { "> " } else { "" };
    let mut text = match &mut b.kind {
        Kind::Rule => "---".to_string(),
        Kind::Code(language, text) => code(language, text.trim_end(), syntax),
        Kind::Table(t) => table(t, syntax, limit)?,
        kind => {
            let start = match kind {
                Kind::Heading(_) if b.quote.is_some() => {
                    b.letters.all.iter_mut().for_each(|l| l.looks |= BOLD);
                    String::new()
                }
                Kind::Heading(n) => {
                    b.letters.all.iter_mut().for_each(|l| l.looks &= !BOLD);
                    format!("{} ", "#".repeat((*n).into()))
                }
                Kind::Item(i) => item_start(i, within),
                Kind::More(depth) => " ".repeat(within.start(*depth + 1)),
                _ => String::new(),
            };
            let words = words(&mut b.letters, syntax, limit)?;
            // The kind of a quoted line comes from its `>`, whatever follows it.
            match kind {
                _ if b.quote.is_some() => start + &words,
                Kind::Heading(_) => start + &words,
                Kind::Item(_) => item_line(&start, &words),
                _ => as_text(&(start + &words), false, syntax),
            }
        }
    };
    if b.quote.is_some() {
        text = text
            .split('\n')
            .map(|l| format!("{quote}{l}"))
            .collect::<Vec<_>>()
            .join("\n");
    }
    Some(text)
}

/// Where the text of the item at each level begins, so that what is within it can begin there too.
#[derive(Default)]
struct Within(Vec<usize>);

impl Within {
    fn start(&self, depth: usize) -> usize {
        let known = depth.min(self.0.len());
        let last = known.checked_sub(1).map_or(0, |i| self.0[i]);
        last + 2 * (depth - known)
    }
}

fn item_start(i: &Item, within: &mut Within) -> String {
    let indent = within.start(i.depth);
    let bullet = i.number.map_or("- ".to_string(), |n| format!("{n}. "));
    within.0.truncate(i.depth);
    while within.0.len() < i.depth {
        within.0.push(within.start(within.0.len() + 1));
    }
    within.0.push(indent + bullet.len());
    let indent = " ".repeat(indent);
    let check = match i.check {
        Some(true) => "[x] ",
        Some(false) => "[ ] ",
        None => "",
    };
    format!("{indent}{bullet}{check}")
}

/// The text of an item without a box may look like one.
fn item_line(start: &str, words: &str) -> String {
    let plain = !start.ends_with("] ");
    let line = format!("{start}{words}");
    let boxed = crate::read::item(&line).is_some_and(|p| p.item.check.is_some());
    if plain && boxed {
        format!("{start}\\{words}")
    } else {
        line
    }
}

/// The letters of a line as Markdown.
fn words(letters: &mut Letters, syntax: &Syntax, limit: &Limit) -> Option<String> {
    // Where an address is all that a link shows, it is one without brackets.
    let mut from = 0;
    while let Some(first) = letters.all.get(from) {
        let link = first.link;
        let more = letters.all[from..].iter().take_while(|l| l.link == link);
        let part = from..from + more.count();
        from = part.end;
        let Some(address) = link.map(|n| &letters.links[n]) else {
            continue;
        };
        let shown: String = letters.all[part.clone()]
            .iter()
            .map(|l| l.shown())
            .collect();
        let found = pieces(&shown, 0..shown.len(), syntax);
        let bare = matches!(&found[..], [p] if p.kind == PieceKind::Address && p.all() == (0..shown.len()));
        if bare && shown == *address {
            letters.all[part].iter_mut().for_each(|l| l.link = None);
        }
    }
    let ways = [Escaping::Needed, Escaping::All];
    let found = letters.write(&ways, true, syntax, limit, |text, want| {
        Letters::read(text, 0..text.len(), syntax).looks_like(want)
    });
    let plain = || letters.all.iter().map(|l| l.shown()).collect();
    (!limit.count()).then(|| found.unwrap_or_else(plain))
}

fn code(language: &str, text: &str, syntax: &Syntax) -> String {
    let begins = |fence| text.lines().any(|l| l.trim_start().starts_with(fence));
    let fence = match (begins("```"), begins("~~~")) {
        (false, _) => "```",
        (true, false) => "~~~",
        // Neither can hold it.
        _ => {
            let line = |l: &str| as_text(l, false, syntax);
            return text.lines().map(line).collect::<Vec<_>>().join("\n");
        }
    };
    format!("{fence}{language}\n{text}\n{fence}")
}

fn table(t: &mut Table, syntax: &Syntax, limit: &Limit) -> Option<String> {
    let mut rows: Vec<Vec<String>> = Vec::with_capacity(t.rows.len());
    for row in &mut t.rows {
        let cell = |letters: &mut Letters| {
            for l in &mut letters.all {
                if l.text == "|" {
                    // It would end the cell, in code too, where a backslash is on show.
                    l.looks &= !CODE;
                    (l.text, l.kind) = ("\\|".to_string(), LetterKind::Escaped);
                }
            }
            words(letters, syntax, limit)
        };
        rows.push(row.iter_mut().map(cell).collect::<Option<_>>()?);
    }
    let wide = |c: usize| {
        let all = rows.iter().filter_map(|r| Some(r.get(c)?.chars().count()));
        all.max().unwrap_or(0).clamp(3, WIDEST)
    };
    let widths: Vec<usize> = (0..t.alignments.len()).map(wide).collect();
    // Filled up, a table with one long cell is many times as long as its text.
    let filled = rows.iter().flat_map(|r| r.iter().zip(&widths));
    let bytes = filled.map(|(c, w)| c.len().max(*w) + 3).sum();
    if !limit.fits(bytes) {
        return None;
    }
    let line = |cells: &[String]| {
        let filled = cells.iter().zip(&widths).map(|(c, w)| {
            let more = w.saturating_sub(c.chars().count());
            format!(" {c}{} |", " ".repeat(more))
        });
        format!("|{}", filled.collect::<String>())
    };
    let rule = t.alignments.iter().zip(&widths).map(|(a, w)| match a {
        Align::Left => "-".repeat(*w),
        Align::Right => format!("{}:", "-".repeat(w - 1)),
        Align::Center => format!(":{}:", "-".repeat(w - 2)),
    });
    let rule: Vec<String> = rule.collect();
    let mut out = vec![line(&rows[0]), line(&rule)];
    out.extend(rows[1..].iter().map(|r| line(r)));
    let whole = out.join("\n");
    debug_assert!(Facts::of(&out[0], syntax).kind == LineKind::Text);
    Some(whole)
}
