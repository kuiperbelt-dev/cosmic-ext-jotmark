//! Moves and edits in text with drawn links, compared with what is seen: the text without brackets and addresses, edited
//! the simple way. The seeds are fixed.

mod common;

use common::signs;
use markdown_text::{
    Action, Document, Edit, LineKind, Link, LinkMarks, Motion, PieceKind, Plain, Pos, Reveal,
    Syntax, show,
};

const SYNTAX: Syntax = Syntax {
    note_links: true,
    tags: true,
    embed: None,
};

const LINES: [&str; 10] = [
    "see [the site](https://x.org) now",
    "[first](u)[second](v)",
    "- [item one](https://example.org/a_b)",
    "plain words only",
    "",
    "a [[Plan|our plan]] and [[Home]]",
    "**bold [link in it](u) bold** end",
    "[**all** of it](u), and [one more](w)",
    "# [Head](u)",
    "ends with [été 日本](https://x.org/very/long)",
];

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % sides
    }
}

/// All the text that is seen, and the place in it of a place in the source.
fn seen(d: &Document, at: Pos) -> (String, usize) {
    let (mut text, mut place) = (String::new(), 0);
    for (i, l) in d.lines().iter().enumerate() {
        let shown = show(l, Reveal::Hidden, d.syntax());
        let prefix = &l.text()[..l.prefix()];
        if i == at.line {
            let col = if at.col < l.prefix() {
                at.col
            } else {
                prefix.len() + shown.to_shown(at.col)
            };
            place = text.len() + col;
        }
        text = text + prefix + &shown.text + "\n";
    }
    (text, place)
}

/// The notes that links lead to.
fn notes(d: &Document) -> Vec<String> {
    fn gather(line: &str, all: &[markdown_text::Piece], out: &mut Vec<String>) {
        for p in all {
            if let Some(Link::Note(name)) = p.link(line) {
                out.push(name);
            }
            gather(line, &p.inside, out);
        }
    }
    let mut out = Vec::new();
    for (i, l) in d.lines().iter().enumerate() {
        gather(l.text(), &d.pieces(i), &mut out);
    }
    out
}

fn links(d: &Document) -> usize {
    let count = |i| {
        fn of(all: &[markdown_text::Piece]) -> usize {
            all.iter()
                .map(|p| match p.kind {
                    PieceKind::Web | PieceKind::Note => 1,
                    _ => of(&p.inside),
                })
                .sum()
        }
        of(&d.pieces(i))
    };
    (0..d.lines().len()).map(count).sum()
}

/// Letters and deletions, with and without a selection, change what is seen as if there were no links.
#[test]
fn what_is_seen_is_edited_as_plain_text() {
    let mut shape = Plain {
        columns: 18,
        rows: 10,
    };
    for seed in 1..=2000u64 {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        // Bold text has marks that show, so those lines are for the other test.
        let lines: Vec<&str> = (0..4)
            .map(|_| LINES[dice.roll(LINES.len())])
            .filter(|l| !l.contains("**"))
            .collect();
        let start = lines.join("\n");
        let mut d = signs(Document::with_syntax(&start, SYNTAX));
        d.move_to(d.pos(dice.roll(start.len() + 1)));
        // In an address the link would be open.
        if matches!(d.reveal(d.caret().line), Reveal::At(_, LinkMarks::Of(_))) {
            d = signs(Document::with_syntax(&start, SYNTAX));
        }
        for step in 0..30 {
            let motions = [
                Motion::Left,
                Motion::Right,
                Motion::WordLeft,
                Motion::WordRight,
                Motion::Up,
                Motion::Down,
                Motion::Home,
                Motion::End,
            ];
            let m = motions[dice.roll(motions.len())];
            let action = match dice.roll(8) {
                0 | 1 => Action::Move(m),
                2 | 3 => Action::Select(m),
                4 | 5 => Action::Edit(Edit::Insert(['x', 'é', '7'][dice.roll(3)])),
                6 => Action::Edit(Edit::Backspace),
                _ => Action::Edit(Edit::Delete),
            };
            let why = format!("seed {seed}, step {step}, {action:?}\n{}", d.text());
            let caret = d.caret();
            let sel = d.selection();
            let (before, mut from) = seen(&d, sel.map_or(caret, |s| s.0));
            // From the first letter of an item on into another line, the item goes with its bullet.
            let is_edit = matches!(action, Action::Edit(Edit::Backspace | Edit::Delete));
            if let Some((a, _)) = sel.filter(|(a, b)| is_edit && a.line < b.line) {
                let l = &d.lines()[a.line];
                if matches!(l.kind(), LineKind::Item(_)) && a.col == l.prefix() {
                    from -= l.prefix();
                }
            }
            let (_, to) = seen(&d, sel.map_or(caret, |s| s.1));
            let why = format!("{why}\nfrom {from} to {to} of {before:?}");
            d.perform(action.clone(), &mut shape);
            let (after, place) = seen(&d, d.caret());
            let why = format!("{why}\n{}", d.text());
            // What is written in the words of a link never makes it lead elsewhere.
            let led = notes(&d);
            assert!(led.iter().all(|n| n == "Plan" || n == "Home"), "{why}");
            match action {
                Action::Edit(Edit::Insert(c)) => {
                    let want = format!("{}{c}{}", &before[..from], &before[to..]);
                    assert_eq!((after, place), (want, from + c.len_utf8()), "{why}");
                }
                Action::Edit(_) if from < to => {
                    let want = format!("{}{}", &before[..from], &before[to..]);
                    assert_eq!((after, place), (want, from), "{why}");
                }
                // A bullet goes as one, and at the ends nothing goes.
                Action::Edit(Edit::Backspace) => {
                    let gone = before.len() - after.len();
                    let want = format!("{}{}", &before[..from - gone], &before[from..]);
                    assert_eq!((after, place), (want, from - gone), "{why}");
                    assert_eq!(gone == 0, d.offset(d.caret()) == 0 && from == 0, "{why}");
                }
                Action::Edit(_) => {
                    let gone = before.len() - after.len();
                    let want = format!("{}{}", &before[..from], &before[from + gone..]);
                    assert_eq!((after, place), (want, from), "{why}");
                    assert_eq!(gone == 0, from + 1 == before.len(), "{why}");
                }
                _ => assert_eq!(after, before, "{why}"),
            }
        }
        while d.can_undo() {
            d.undo();
        }
        assert_eq!(d.text(), start, "seed {seed}");
    }
}

/// Right and Left stop once at each visible place, and once more at an end of a line that is an end of a link.
#[test]
fn right_and_left_go_through_all_that_is_seen() {
    let mut shape = Plain::default();
    for line in LINES {
        if line.contains("**") {
            continue;
        }
        let mut d = signs(Document::with_syntax(line, SYNTAX));
        let (text, _) = seen(&d, Pos::default());
        let ends = usize::from(line.ends_with([')', ']']));
        let first = line.trim_start_matches(['-', '#', ' ']).starts_with('[');
        let count = text.trim_end_matches('\n').chars().count();
        for (m, extra) in [(Motion::Right, ends), (Motion::Left, usize::from(first))] {
            let mut steps = 0;
            let mut last = seen(&d, d.caret()).1;
            loop {
                let before = d.caret();
                d.perform(Action::Move(m), &mut shape);
                if d.caret() == before {
                    break;
                }
                let place = seen(&d, d.caret()).1;
                assert!(place.abs_diff(last) <= 3, "{line}");
                last = place;
                steps += 1;
            }
            assert_eq!(steps, count + extra, "{m:?} in {line}");
        }
    }
}

/// New lines and signs at any place lose no text and no address.
#[test]
fn new_lines_and_signs_leave_the_links_whole() {
    let mut shape = Plain::default();
    for line in LINES {
        for col in 0..=line.len() {
            for c in ["\n", "x\ny", "]", "[", "\\", "`"] {
                let mut d = signs(Document::with_syntax(line, SYNTAX));
                if !line.is_char_boundary(col) {
                    continue;
                }
                d.move_to(Pos::new(0, col));
                let (reveal, had) = (d.reveal(0), links(&d));
                let open = matches!(reveal, Reveal::At(_, LinkMarks::Of(_)));
                let edit = if c == "\n" {
                    Edit::Enter
                } else {
                    Edit::Paste(std::sync::Arc::new(c.to_string()))
                };
                d.perform(Action::Edit(edit), &mut shape);
                let web = (line.contains("](") || line.contains("[[")) && !line.contains("**");
                // Right before a link a sign can be meant to make text of it.
                if !open && web && !line[col..].starts_with('[') {
                    let why = format!("{c:?} at {col}: {}", d.text());
                    assert!(links(&d) >= had, "{why}");
                    let led = notes(&d);
                    assert!(led.iter().all(|n| n == "Plan" || n == "Home"), "{why}");
                }
                d.undo();
                assert_eq!(d.text(), line);
            }
        }
    }
}

/// In a path every backslash is on show, so none may be written that was not typed.
#[test]
fn a_sign_typed_in_a_path_with_a_link_is_seen_once() {
    let mut shape = Plain::default();
    let (mut tried, mut wrong) = (0, Vec::new());
    for line in [
        r"C:\a\b[c\d](u) e",
        r"see [C:\ab\cd e](u) x",
        r"\\nas\x[y](u)",
        r"([D:\x\.y](u)) z",
        r"C:\a[b](u)[c](v)",
        r"- C:\a.txt[b](u), D:\c[d](u)",
    ] {
        for col in 0..=line.len() {
            for c in ['\\', ']', '['] {
                let mut d = Document::with_syntax(line, SYNTAX);
                d.move_to(Pos::new(0, col));
                let open = matches!(d.reveal(0), Reveal::At(_, LinkMarks::Of(_)));
                // Before that it is no path yet, and a sign there can make it none.
                let in_path = [r":\", r"\\n"].iter().any(|p| line[..col].contains(p));
                if open || !in_path || line[col..].starts_with(':') {
                    continue;
                }
                let (before, at) = seen(&d, d.caret());
                d.perform(Action::Edit(Edit::Insert(c)), &mut shape);
                let (after, place) = seen(&d, d.caret());
                let want = format!("{}{c}{}", &before[..at], &before[at..]);
                tried += 1;
                if (&after, place) != (&want, at + 1) {
                    wrong.push(format!(
                        "{c} at {col} of {line}: {}, seen {after}",
                        d.text()
                    ));
                }
                d.undo();
                assert_eq!(d.text(), line);
            }
        }
    }
    assert!(
        tried > 150 && wrong.is_empty(),
        "{tried}\n{}",
        wrong.join("\n")
    );
}
