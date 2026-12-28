//! Many edits, moves, undos and changes from outside, compared with a plain string that is edited the simple way.
//! The seeds are fixed; a failure names its seed and step.

mod common;

use std::sync::Arc;

use common::signs;
use markdown_text::{
    Action, Document, Edit, LineKind, Motion, Plain, Point, Pos, Reveal, Syntax, show,
};

const NOTE: &str = include_str!("varied.md");

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % sides
    }

    fn pick<T: Clone>(&mut self, from: &[T]) -> T {
        from[self.roll(from.len())].clone()
    }
}

fn syntax() -> Syntax {
    Syntax {
        note_links: true,
        tags: true,
        embed: Some(|l| (l.starts_with("![") && l.ends_with(')')).then_some(5.0)),
    }
}

const MOTIONS: [Motion; 12] = [
    Motion::Left,
    Motion::Right,
    Motion::Up,
    Motion::Down,
    Motion::WordLeft,
    Motion::WordRight,
    Motion::Home,
    Motion::End,
    Motion::PageUp,
    Motion::PageDown,
    Motion::DocumentStart,
    Motion::DocumentEnd,
];

const SCRAPS: [&str; 17] = [
    "word ",
    "**",
    "*",
    "__",
    "_",
    "`",
    "\n",
    "\r\n",
    "- [ ] item\n",
    "```\n",
    "| a | b |\n| - | - |\n",
    "[l](u)",
    "[[N]]",
    "é\u{301}日",
    "\r",
    "# ",
    "![p](p.png)",
];

/// What must hold for a document at any time.
fn sound(d: &Document, why: &str) {
    let text = d.text();
    let fresh = signs(Document::with_syntax(&text, syntax()));
    assert_eq!(d.lines().len(), fresh.lines().len(), "{why}");
    for (a, b) in d.lines().iter().zip(fresh.lines()) {
        assert_eq!(
            (a.text(), a.ending(), a.kind(), a.block()),
            (b.text(), b.ending(), b.kind(), b.block()),
            "{why}"
        );
    }
    let mut ids: Vec<u64> = d.lines().iter().map(|l| l.id()).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), d.lines().len(), "an id is there twice, {why}");
    for p in [Some(d.caret()), d.selection().map(|s| s.0)]
        .into_iter()
        .flatten()
    {
        assert!(d.lines()[p.line].text().is_char_boundary(p.col), "{why}");
        assert_eq!(d.pos(d.offset(p)), p, "{why}");
    }
}

/// Whether a text is a new line, with the start of a list item perhaps.
fn is_new_line(text: &str) -> bool {
    let Some(new) = text.trim_start_matches('\r').strip_prefix('\n') else {
        return false;
    };
    let list = new.trim_start_matches([' ', '\t', '[', ']', '.', ')', '-', '*', '+']);
    let number = list.trim_end_matches(|c: char| " .)[]".contains(c));
    number.bytes().all(|b| b.is_ascii_digit())
}

/// What is seen of a line between two of its bytes, its bullet included.
fn seen(d: &Document, line: usize, from: usize, to: usize) -> String {
    let l = &d.lines()[line];
    let (from, to) = (from.min(l.text().len()), to.min(l.text().len()));
    let shown = show(l, Reveal::Hidden, d.syntax());
    let prefix = l.prefix();
    let text = &shown.text[shown.to_shown(from.max(prefix))..shown.to_shown(to.max(prefix))];
    let start = l.text()[..prefix].get(from..to.min(prefix)).unwrap_or("");
    format!("{start}{text}")
}

const SIGNS: [char; 6] = ['*', '_', '~', '=', '`', '\\'];

fn is_sign(new: &str) -> bool {
    new.contains(SIGNS)
}

/// The simple way to do an edit: the text before, the bytes selected, and the text that must come out.
fn check_edit(
    before: &str,
    sel: (usize, usize),
    edit: &Edit,
    d: &Document,
    as_text: bool,
    why: &str,
) {
    let after = d.text();
    let (a, b) = sel;
    let with = |new: &str| format!("{}{new}{}", &before[..a], &before[b..]);
    // Half of a mark is closed again, and a new letter may have a look of its own. What is seen is as in a plain text.
    let seen_as = |new: &str| {
        let text = signs(Document::with_syntax(before, syntax()));
        let (start, end) = (text.pos(a), text.pos(b));
        let after = end.line + 1..text.lines().len();
        let same = |i: usize, j: usize| text.lines()[i].text() == d.lines()[j].text();
        // A sign that is new may make text of the signs of a mark, or a mark of others.
        let words = |t: String| {
            if is_sign(new) {
                t.replace(SIGNS, "")
            } else {
                t
            }
        };
        let gone = end.line - start.line;
        let want = seen(&text, start.line, 0, start.col)
            + new
            + &seen(&text, end.line, end.col, usize::MAX);
        !as_text
            && d.lines().len() + gone == text.lines().len()
            && (0..start.line).all(|i| same(i, i))
            && after.into_iter().all(|i| same(i, i - gone))
            && words(seen(d, start.line, 0, usize::MAX)) == words(want)
    };
    match edit {
        Edit::Insert(c) => {
            let new = c.to_string();
            assert!(after == with(&new) || seen_as(&new), "{why}: {after:?}");
        }
        Edit::Paste(t) if !t.contains(['\n', '\r']) && seen_as(t) => {}
        // Lines pasted where there was half of a mark: all but signs and line endings is that of a plain text.
        Edit::Paste(t)
            if t.contains(['\n', '\r']) && !as_text && {
                let words = |s: &str| s.replace(SIGNS, "").replace(['\n', '\r'], "");
                words(&after) == words(&with(t))
            } => {}
        Edit::Backspace | Edit::Delete if a != b && seen_as("") => {}
        Edit::Paste(t) => {
            // The line endings may be fitted to the text around; nothing else.
            let plain = |s: &str| s.replace("\r\n", "\n").replace('\r', "\n");
            assert!(
                after.starts_with(&before[..a]) && after.ends_with(&before[b..]),
                "{why}"
            );
            let new = &after[a..after.len() - (before.len() - b)];
            assert_eq!(plain(new), plain(t), "{why}");
        }
        Edit::PasteFormatted(_) => unreachable!("tests/clipboard.rs has those"),
        Edit::Enter => {
            let line = before[..a].rfind('\n').map_or(0, |i| i + 1);
            let ended = after.len() <= before.len() && a == b;
            if ended {
                // An empty item is cleared: only its own line lost anything.
                assert!(after.starts_with(&before[..line]), "{why}");
                let rest = before[line..]
                    .find('\n')
                    .map_or("", |i| &before[line + i..]);
                assert!(after.ends_with(rest.trim_start_matches('\r')), "{why}");
            } else if after.starts_with(&before[..a])
                && after.ends_with(&before[b..])
                && is_new_line(&after[a..after.len() - (before.len() - b)])
            {
                // The text is that of before but for the new line.
            } else {
                // Marks were closed and opened again, or went with all that they were around. What is seen is that of
                // a new line all the same, and other lines are untouched.
                assert!(!as_text, "{why}");
                let text = signs(Document::with_syntax(before, syntax()));
                let (start, end) = (text.pos(a), text.pos(b));
                let caret = d.caret();
                assert_eq!(caret.line, start.line + 1, "{why}");
                assert_eq!(
                    d.lines().len() + end.line,
                    text.lines().len() + start.line + 1,
                    "{why}"
                );
                for (i, l) in text.lines().iter().enumerate() {
                    let now = match i {
                        i if i < start.line => i,
                        i if i > end.line => i + d.lines().len() - text.lines().len(),
                        _ => continue,
                    };
                    assert_eq!(l.text(), d.lines()[now].text(), "{why}");
                }
                // From the first letter of an item on into another line, the item goes with its bullet.
                let first = &text.lines()[start.line];
                let whole = start.line < end.line && start.col == first.prefix();
                let whole = whole && matches!(first.kind(), LineKind::Item(_));
                let col = if whole { 0 } else { start.col };
                let old =
                    seen(&text, start.line, 0, col) + &seen(&text, end.line, end.col, usize::MAX);
                let new = seen(d, start.line, 0, usize::MAX)
                    + &seen(d, caret.line, d.lines()[caret.line].prefix(), usize::MAX);
                assert_eq!(new, old, "{why}");
            }
        }
        Edit::Backspace | Edit::Delete => {
            let gone = before.len() - after.len();
            if a != b {
                assert!(gone >= b - a, "{why}");
                if as_text {
                    assert_eq!(after, with(""), "{why}");
                }
                // More than the selection goes only with a piece's own hidden characters around it.
                let same = after
                    .bytes()
                    .zip(before.bytes())
                    .take_while(|(x, y)| x == y)
                    .count();
                assert!(same + gone >= b && before.is_char_boundary(same), "{why}");
                assert_eq!(after[same..], before[same + gone..], "{why}");
            } else if d.lines().len() + 1
                == signs(Document::with_syntax(before, syntax())).lines().len()
            {
                // Two lines are one. Marks that meet are too, and the bullet of the second line goes.
                let text = signs(Document::with_syntax(before, syntax()));
                let line = d.caret().line;
                let next = text.lines()[line + 1].prefix();
                let whole = seen(d, line, 0, usize::MAX);
                let all = |from| {
                    seen(&text, line, 0, usize::MAX) + &seen(&text, line + 1, from, usize::MAX)
                };
                let raw = format!(
                    "{}{}",
                    text.lines()[line].text(),
                    text.lines()[line + 1].text()
                );
                let same = d.lines()[line].text() == raw;
                assert!(same || whole == all(next) || whole == all(0), "{why}");
            } else {
                let at = d.offset(d.caret());
                assert_eq!(
                    after,
                    format!("{}{}", &before[..at], &before[at + gone..]),
                    "{why}"
                );
            }
        }
        Edit::ToggleCheck { .. } => {
            let changed = before
                .bytes()
                .zip(after.bytes())
                .filter(|(x, y)| x != y)
                .count();
            assert!(before.len() == after.len() && changed <= 1, "{why}");
        }
    }
}

fn round(seed: u64, steps: usize, outside: bool) {
    let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    // Where links stay drawn an edit goes around their marks; `random_links.rs` compares what is seen then. Numbers that
    // follow an edit are in `numbers.rs`.
    let plain = dice.roll(2) == 0;
    let mut start = NOTE.to_string();
    if plain {
        start = start
            .replace("1. first", "- first")
            .replace("2) second", "* second");
    }
    if !seed.is_multiple_of(2) {
        start = start.replace('\n', "\r\n");
    }
    let mut d = signs(Document::with_syntax(&start, syntax()));
    let mut shape = Plain {
        columns: 24,
        rows: 12,
    };
    d.set_links_as_text(plain);
    // Every text there has been since the last change from outside; undo and redo may only lead to one of them.
    let mut known = vec![start.clone()];
    let mut added = 0;
    for step in 0..steps {
        let why = format!("seed {seed}, step {step}");
        let before = d.text();
        let sel = d.selection().map_or_else(
            || (d.offset(d.caret()), d.offset(d.caret())),
            |(a, b)| (d.offset(a), d.offset(b)),
        );
        match dice.roll(if outside { 21 } else { 20 }) {
            0..=7 => {
                let edit = match dice.roll(9) {
                    0..=2 => {
                        Edit::Insert(dice.pick(&['a', ' ', '*', '[', ']', '`', '-', '|', '日']))
                    }
                    3 => Edit::Paste(Arc::new(dice.pick(&SCRAPS).to_string())),
                    4 => Edit::Enter,
                    5 | 6 => Edit::Backspace,
                    7 => Edit::Delete,
                    _ => Edit::ToggleCheck {
                        id: d.lines()[dice.roll(d.lines().len())].id(),
                    },
                };
                if dice.roll(3) == 0 {
                    d.end_undo_run();
                }
                d.perform(Action::Edit(edit.clone()), &mut shape);
                // With `ROUNDS` it is undo that is looked at, over many more texts than the simple way has a word for.
                if !plain || std::env::var_os("ROUNDS").is_some() {
                    known.push(d.text());
                    sound(&d, &why);
                    continue;
                }
                check_edit(
                    &before,
                    sel,
                    &edit,
                    &d,
                    d.is_as_text(),
                    &format!("{why}, {edit:?}"),
                );
                known.push(d.text());
            }
            8..=15 => {
                let m = dice.pick(&MOTIONS);
                let action = if dice.roll(3) == 0 {
                    Action::Select(m)
                } else {
                    Action::Move(m)
                };
                d.perform(action, &mut shape);
                assert_eq!(d.text(), before, "{why}");
            }
            16 => {
                let at = Point {
                    x: dice.roll(26) as f32,
                    y: dice.roll(60) as f32,
                };
                let to = Point {
                    x: dice.roll(26) as f32,
                    y: dice.roll(60) as f32,
                };
                d.perform(
                    Action::Click {
                        at,
                        select: dice.roll(4) == 0,
                    },
                    &mut shape,
                );
                d.perform(Action::Drag(to), &mut shape);
                d.perform(
                    dice.pick(&[Action::Release, Action::SelectWord, Action::SelectLine]),
                    &mut shape,
                );
                assert_eq!(d.text(), before, "{why}");
            }
            17 | 18 => {
                for _ in 0..1 + dice.roll(4) {
                    d.perform(
                        dice.pick(&[Action::Undo, Action::Undo, Action::Redo]),
                        &mut shape,
                    );
                    if !outside {
                        assert!(
                            known.contains(&d.text()),
                            "{why}: undo led to a text that never was"
                        );
                    }
                }
            }
            19 => {
                d.set_as_text(dice.roll(2) == 0);
                d.set_active(dice.roll(4) != 0);
            }
            _ => {
                // Another program puts a mark of its own somewhere, and takes a word away elsewhere.
                added += 1;
                let mut other = before.clone();
                let place = |dice: &mut Dice, t: &str| {
                    let mut p = dice.roll(t.len() + 1);
                    while !t.is_char_boundary(p) {
                        p -= 1;
                    }
                    p
                };
                let p = place(&mut dice, &other);
                other.insert_str(p, &format!(" <{added}> "));
                let p = place(&mut dice, &other);
                if let Some(i) = other[p..].find("the ") {
                    other.replace_range(p + i..p + i + 4, "");
                }
                d.change_from_outside(&other);
                assert_eq!(d.text(), other, "{why}");
            }
        }
        sound(&d, &why);
    }
    if outside {
        // Taking back everything done here leaves what came from outside, and doing it again gives the text back.
        let end = d.text();
        let marks = |t: &str| {
            (1..=added)
                .filter(|n| t.contains(&format!("<{n}>")))
                .count()
        };
        let mut undone = 0;
        let had = marks(&end);
        while d.can_undo() {
            d.undo();
            undone += 1;
            sound(&d, &format!("seed {seed}, last undo {undone}"));
        }
        assert!(
            marks(&d.text()) >= had,
            "seed {seed}: undo took text from outside"
        );
        while d.can_redo() {
            d.redo();
        }
        sound(&d, &format!("seed {seed}, after redo"));
    } else {
        while d.can_undo() {
            d.undo();
        }
        assert_eq!(d.text(), start, "seed {seed}: everything undone");
    }
}

/// The seeds from one on. More of them for undo alone with `ROUNDS=5000`.
fn rounds(from: u64, count: u64) -> std::ops::Range<u64> {
    let more = std::env::var("ROUNDS").ok().and_then(|n| n.parse().ok());
    from..from + more.unwrap_or(count)
}

#[test]
fn edits_moves_and_undo_match_a_plain_string() {
    for seed in rounds(1, 60) {
        round(seed, 300, false);
    }
}

#[test]
fn changes_from_outside_never_lose_text_of_either_side() {
    for seed in rounds(100, 61) {
        round(seed, 300, true);
    }
}

#[test]
fn all_undone_and_done_again_is_the_same_text() {
    for seed in rounds(200, 41) {
        let mut dice = Dice(seed * 7919);
        let mut d = signs(Document::with_syntax(NOTE, syntax()));
        for _ in 0..80 {
            let (a, b) = (dice.roll(NOTE.len()), dice.roll(12));
            let (a, b) = (d.pos(a), d.pos(a + b));
            d.select(a, b);
            d.insert(dice.pick(&SCRAPS));
        }
        let end = d.text();
        while d.can_undo() {
            d.undo();
        }
        assert_eq!(d.text(), NOTE);
        while d.can_redo() {
            d.redo();
        }
        assert_eq!(d.text(), end);
    }
}

#[test]
fn opening_and_leaving_every_line_changes_nothing() {
    for text in [NOTE.to_string(), NOTE.replace('\n', "\r\n")] {
        let mut d = signs(Document::with_syntax(&text, syntax()));
        let mut shape = Plain {
            columns: 30,
            rows: 12,
        };
        for line in 0..d.lines().len() {
            for col in 0..=d.lines()[line].text().len() {
                d.move_to(Pos::new(line, col));
                d.perform(Action::Move(Motion::Down), &mut shape);
                d.perform(Action::Move(Motion::Up), &mut shape);
            }
        }
        // Down through all of it and back visits every line.
        for (m, first) in [(Motion::Down, 0), (Motion::Up, d.lines().len() - 1)] {
            d.move_to(Pos::new(first, 0));
            let mut seen = vec![first];
            for _ in 0..400 {
                d.perform(Action::Move(m), &mut shape);
                if seen.last() != Some(&d.caret().line) {
                    seen.push(d.caret().line);
                }
            }
            let mut want: Vec<usize> = (0..d.lines().len()).collect();
            if first > 0 {
                want.reverse();
            }
            assert_eq!(seen, want);
        }
        assert_eq!((d.text(), d.revision(), d.can_undo()), (text, 0, false));
    }
}
