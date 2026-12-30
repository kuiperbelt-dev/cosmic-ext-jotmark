//! Random turns over every kind of line, with what must hold after each: nothing is written that was not asked for, and
//! what says that it did nothing did nothing.
#![cfg(feature = "html")]

use std::sync::Arc;

use markdown_text::{
    Action, Command, Document, Edit, Formatted, Line, LineKind, Motion, Plain, Reveal, Syntax, show,
};

const SYNTAX: Syntax = Syntax {
    note_links: true,
    tags: true,
    embed: Some(|l| (l.starts_with("![") && l.ends_with(')')).then_some(5.0)),
};

const LINES: &[&str] = &[
    "see [the site](https://x.org/a_(b)) now",
    "[first](u)[second](v \"t\")",
    "- [item *one*](https://e.org/a_b)",
    "plain words only",
    "",
    "a [[Plan|our plan]] and [[Home#There]] x",
    "**bold [link in it](u) bold** end",
    "1. one",
    "2. two",
    "   3. in",
    "- [ ] box",
    "- [x] done **b**",
    "# [Head](u)",
    "ends with [été 日本](https://x.org/long)",
    "שלום [עולם](https://h.org) abc",
    "👩‍👩‍👧 *fam* 👍🏽x",
    "\\*no\\* \\[x] C:\\dir \\\\server\\share",
    "D:\\a\\.b **\\\\nas\\_c** \"C:\\_d\\*.e\"",
    "`co*de` ~~s~~ ==h==",
    "> quote *q*",
    "| a | [b](u) |",
    "|---|---|",
    "| 1 | `2` |",
    "```",
    "let x = 1; // [a](b)",
    "```",
    "![pic](p.png)",
    "---",
    "a_b_c __d__ _e_",
    "e\u{301}a\u{300}[o\u{308}](u)",
    "http://x.org/a_b tail #tag/x",
    "\t- tabbed",
];

const HTML: &[&str] = &[
    "<b>bo</b> pl <a href='https://q.org/x_(y)'>li *n* k</a>",
    "<h2>T</h2><ul><li>a<ul><li>b</ul><li>c</ul>",
    "<table><tr><td>a|b<td>b<tr><td>1<td><i>2</i></table>",
    "<p>one</p><p><b>two</b></p>",
    "<pre>x\n y</pre>",
    "at <b>C:\\_a\\(*b*)</b> or \\\\nas\\.c",
    "",
];

struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n
    }
}

/// The letters of a text in their order, without the numbers in front of items, which are counted anew.
fn letters(text: &str) -> String {
    let words = |l: &str| {
        let line = l.trim_start_matches([' ', '\t', '>']);
        let rest = line.trim_start_matches(|c: char| c.is_ascii_digit());
        let is_item = rest.starts_with(". ");
        let words = if is_item { rest } else { line };
        words
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
    };
    text.lines().map(words).collect()
}

fn turn(d: &mut Document, dice: &mut Dice) {
    let (was, at) = (d.text(), d.offset(d.caret()));
    let (caret, selection) = (d.caret(), d.selection());
    let shape = &mut Plain::default();
    let same = |d: &Document, what: &str| {
        assert_eq!(d.text(), was, "{what} at {caret:?}, {selection:?}");
    };
    match dice.roll(10) {
        0 | 1 => {
            let c = ['x', 'é', ' ', '*', 'k', ']', '_', '`', '日', '\\'][dice.roll(10)];
            d.perform(Action::Edit(Edit::Insert(c)), shape);
            if selection.is_none() {
                let (start, end) = was.split_at(at);
                let want = format!("{start}{c}{end}");
                // In a name of a note, the name stays and what is seen becomes words of its own.
                let whole = letters(&d.text());
                let named = was.contains("[[") && whole.len() > letters(&want).len();
                // With a look of its own it goes out of a link at whose first or last letter the caret is.
                let sorted = |t: &str| {
                    let mut all: Vec<char> = t.chars().collect();
                    all.sort_unstable();
                    all
                };
                let edge = was[at..].starts_with("](")
                    || was[..at].ends_with('|')
                    || (was[..at].ends_with('[') && was[at..].starts_with('['));
                let outside = edge && sorted(&whole) == sorted(&letters(&want));
                assert!(
                    named || outside || whole == letters(&want),
                    "{c} at {caret:?}: {was:?} {:?}",
                    d.text()
                );
            }
        }
        2 => {
            let all = [
                Motion::Left,
                Motion::Right,
                Motion::WordLeft,
                Motion::WordRight,
                Motion::Up,
                Motion::Down,
                Motion::Home,
                Motion::End,
            ];
            let m = all[dice.roll(all.len())];
            let select = dice.roll(2) == 0;
            d.perform(
                if select {
                    Action::Select(m)
                } else {
                    Action::Move(m)
                },
                shape,
            );
            same(d, "moving");
        }
        3 => d.perform(Action::Edit(Edit::Backspace), shape),
        4 => d.perform(Action::Edit(Edit::Delete), shape),
        5 | 6 => {
            let command = Command::ALL[dice.roll(Command::ALL.len())];
            // In a cell it is for the next one, and behind the last makes a row.
            let is_tab = command == Command::Indent && d.is_drawn_table(d.caret().line);
            let can = is_tab || d.formats().can(command);
            d.perform(Action::Format(command), shape);
            if !can {
                same(d, command.name());
            }
        }
        7 => {
            let new = Formatted {
                html: HTML[dice.roll(HTML.len())].into(),
                plain: ["plain", "one\ntwo"][dice.roll(2)].into(),
            };
            d.perform(Action::Edit(Edit::PasteFormatted(Arc::new(new))), shape);
        }
        8 => {
            let Some(link) = d.link_to_edit() else { return };
            if dice.roll(2) == 0 {
                d.set_link(&link, &link.label, &link.address);
                same(d, "a link saved as it was");
            } else {
                let label = ["new", "a]b", "q|r", ""][dice.roll(4)];
                let address = ["https://z.org", "", "a b(c)", "x|y"][dice.roll(4)];
                if !d.set_link(&link, label, address) {
                    same(d, "a link that could not be set");
                }
            }
        }
        _ => {
            // Enter takes a block of code without letters away, with what its fences say.
            let lines = d.lines();
            let code = |l: &&Line| l.kind() == LineKind::Code;
            let blank = |l: &Line| l.text().is_empty();
            let empty_block = d.is_formatted()
                && code(&&lines[caret.line])
                && lines[caret.line..].iter().take_while(code).all(blank)
                && lines[..caret.line].iter().rev().take_while(code).all(blank);
            d.perform(Action::Edit(Edit::Enter), shape);
            if selection.is_none() && !empty_block {
                let (old, new) = (letters(&was), letters(&d.text()));
                // The box of an empty item goes with it.
                assert!(new.len() + 1 >= old.len(), "Enter at {caret:?}: {was:?}");
            }
        }
    }
}

/// The letters that are seen when no sign is on show.
fn visible(d: &Document) -> String {
    let shown = |(i, l): (usize, &Line)| match l.kind() {
        LineKind::TableHead | LineKind::TableRow => {
            let cells = (0..d.columns(i)).map(|c| d.shown_cell(i, c).text);
            cells.collect::<Vec<_>>().join("|")
        }
        _ => show(l, Reveal::Hidden, d.syntax()).text,
    };
    d.lines()
        .iter()
        .enumerate()
        .map(shown)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether the second text is the first with one more sign somewhere in it.
fn one_sign_more(a: &str, b: &str) -> bool {
    // The space is that behind a bullet or a number.
    b.char_indices().any(|(i, c)| {
        "*_`] ".contains(c) && a.get(..i) == Some(&b[..i]) && a.get(i..) == Some(&b[i + 1..])
    })
}

/// How many times one can undo.
fn steps(d: &Document) -> usize {
    let mut d = d.clone();
    let undo = std::iter::from_fn(|| d.can_undo().then(|| d.undo()));
    undo.count()
}

#[test]
fn nothing_happens_that_was_not_asked_for() {
    // More of them with `ROUNDS=20000`.
    let more = std::env::var("ROUNDS").ok().and_then(|n| n.parse().ok());
    for seed in 1..=more.unwrap_or(2000) {
        let mut dice = Dice(0x9E37_79B9_7F4A_7C15_u64.wrapping_mul(seed) | 1);
        let count = 1 + dice.roll(9);
        let lines: Vec<&str> = (0..count).map(|_| LINES[dice.roll(LINES.len())]).collect();
        let first = lines.join(["\n", "\r\n"][dice.roll(2)]);
        let mut d = Document::with_syntax(&first, SYNTAX);
        // Every other text in each of the two views.
        d.set_signs_at_caret(seed % 2 == 0);
        d.move_to(d.caret());
        d.set_links_as_text(dice.roll(6) == 0);
        for _ in 0..25 {
            if dice.roll(3) == 0 {
                let len = d.text().len() + 1;
                let c = dice.roll(len);
                let anchor = (dice.roll(2) == 0).then(|| d.pos(c + dice.roll(12)));
                d.select(anchor, d.pos(c));
            }
            let was = (d.text(), d.caret(), d.selection());
            let before = steps(&d);
            let seen = visible(&d);
            let shows_address = !d.open_lines().is_empty();
            // Of hidden signs alone, which only an app can select, nothing is selected.
            let hidden = d.selection().is_some_and(|(a, b)| {
                let shown = show(&d.lines()[a.line], Reveal::Hidden, d.syntax());
                a.line == b.line && shown.to_shown(a.col) == shown.to_shown(b.col)
            });
            turn(&mut d, &mut dice);
            // One undo gives the caret and the selection back too. Letters that go together go back together.
            let mut undone = d.clone();
            undone.undo();
            // In the formatted view the caret can be in an address only while that is on show.
            let in_address = d.is_formatted() && shows_address;
            // Signs that became marks with the last one are a step of their own, which gives them back as characters.
            // What is seen then is what was seen before, with the sign that was typed.
            let became = d.is_formatted() && one_sign_more(&seen, &visible(&undone));
            if steps(&d) == before + 1 && !in_address && !became {
                let selection = undone.selection().or(was.2.filter(|_| hidden));
                let now = (undone.text(), undone.caret(), selection);
                assert_eq!(now, was, "round {seed}, undone from {:?}", d.text());
            }
            assert_eq!(
                d.pos(d.offset(d.caret())),
                d.caret(),
                "round {seed}, from {was:?} to {:?}",
                d.text()
            );
            let fresh = Document::with_syntax(&d.text(), SYNTAX);
            let kinds = |d: &Document| d.lines().iter().map(|l| l.kind()).collect::<Vec<_>>();
            assert_eq!(kinds(&d), kinds(&fresh), "round {seed}");
        }
        let last = d.text();
        while d.can_undo() {
            d.undo();
        }
        assert_eq!(d.text(), first, "round {seed}");
        while d.can_redo() {
            d.redo();
        }
        assert_eq!(d.text(), last, "round {seed}");
    }
}
