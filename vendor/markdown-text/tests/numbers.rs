//! Numbers of lists follow what is done to their items. `‸` is the caret and `⟨` `⟩` stand around a selection.

mod common;

use std::sync::Arc;

use common::signs;
use markdown_text::{Action, Command, Document, Edit, LineKind, Plain, Pos};

fn open(marked: &str) -> Document {
    let clean = marked.replace(['‸', '⟨', '⟩'], "");
    let mut d = signs(Document::new(&clean));
    let at = |c: char| {
        let before = marked[..marked.find(c)?].replace(['‸', '⟨', '⟩'], "");
        Some(d.pos(before.len()))
    };
    match (at('‸'), at('⟨'), at('⟩')) {
        (Some(c), ..) => d.move_to(c),
        (_, Some(a), Some(b)) => d.select(a, b),
        _ => panic!("no caret in {marked}"),
    }
    d
}

fn does(d: &mut Document, action: Action) {
    d.perform(action, &mut Plain::default());
}

fn marked(d: &Document) -> String {
    let mut text = d.text();
    text.insert(d.offset(d.caret()), '‸');
    text
}

/// An action gives a text, and one undo the text before.
#[track_caller]
fn gives(before: &str, action: Action, after: &str) {
    let mut d = open(before);
    let was = (d.text(), d.caret(), d.selection());
    does(&mut d, action);
    assert_eq!(marked(&d), after);
    if d.text() == was.0 {
        return;
    }
    does(&mut d, Action::Undo);
    assert_eq!((d.text(), d.caret(), d.selection()), was);
    assert!(!d.can_undo());
    does(&mut d, Action::Redo);
    assert_eq!(marked(&d), after);
}

const ENTER: Action = Action::Edit(Edit::Enter);
const BACK: Action = Action::Edit(Edit::Backspace);
const DELETE: Action = Action::Edit(Edit::Delete);
const TAB: Action = Action::Format(Command::Indent);
const OUT: Action = Action::Format(Command::Outdent);

fn paste(text: &str) -> Action {
    Action::Edit(Edit::Paste(Arc::new(text.to_string())))
}

#[test]
fn a_new_item_moves_those_behind_it_on() {
    gives(
        "1. a\n2. b‸\n3. c\n4. d",
        ENTER,
        "1. a\n2. b\n3. ‸\n4. c\n5. d",
    );
    gives("1. a‸b\n2. c", ENTER, "1. a\n2. ‸b\n3. c");
    // Not the list within an item, and that is not counted on into the next one.
    gives(
        "1. a‸\n   1. x\n   2. y\n2. b\n   1. z",
        ENTER,
        "1. a\n2. ‸\n   1. x\n   2. y\n3. b\n   1. z",
    );
    gives(
        "1. a\n   1. x‸\n   2. y\n2. b\n   7. z",
        ENTER,
        "1. a\n   1. x\n   2. ‸\n   3. y\n2. b\n   7. z",
    );
    // The first number stays, and each list keeps its sign.
    gives("5) a‸\n6) b", ENTER, "5) a\n6) ‸\n7) b");
    // Lines of an item, and items with room between them.
    gives("1. a‸\n   more\n2. b", ENTER, "1. a\n2. ‸\n   more\n3. b");
    gives("1. a‸\n\n2. b", ENTER, "1. a\n2. ‸\n\n3. b");
}

#[test]
fn other_lists_stay_as_they_were_written() {
    gives("1. a‸\n\n1. x\n1. y", ENTER, "1. a\n2. ‸\n\n1. x\n1. y");
    gives("1. a‸\ntext\n5. x", ENTER, "1. a\n2. ‸\ntext\n5. x");
    gives("1. a‸\n- b\n7. x", ENTER, "1. a\n2. ‸\n- b\n7. x");
    gives("- a‸\n7. x\n7. y", ENTER, "- a\n- ‸\n7. x\n7. y");
    // Writing in an item is no reason to count.
    gives(
        "1. a‸\n1. b",
        Action::Edit(Edit::Insert('x')),
        "1. ax‸\n1. b",
    );
    gives("7. x\n7. ‸ab\n7. c", DELETE, "7. x\n7. ‸b\n7. c");
}

/// A number that is written by hand is what was meant, and those behind it go on from there.
#[test]
fn a_number_can_be_written() {
    let key = |c| Action::Edit(Edit::Insert(c));
    gives("1‸. a\n2. b", key('7'), "17‸. a\n18. b");
    gives("1. a\n2‸. b\n3. c", key('0'), "1. a\n20‸. b\n21. c");
    gives("1. a\n25‸. b\n26. c", BACK, "1. a\n2‸. b\n3. c");
    let mut d = open("1. a\n‸");
    "2026. ".chars().for_each(|c| does(&mut d, key(c)));
    assert_eq!(marked(&d), "1. a\n2026. ‸");
}

#[test]
fn items_that_go_leave_no_gap() {
    gives("1. a\n⟨2. b\n⟩3. c\n4. d", DELETE, "1. a\n‸2. c\n3. d");
    gives("1. a⟨\n2. b⟩\n3. c", DELETE, "1. a‸\n2. c");
    gives("⟨3. a\n⟩4. b\n5. c", DELETE, "‸3. b\n4. c");
    gives(
        "1. a\n2. ⟨b\n3. c⟩\n4. d",
        Action::Edit(Edit::Insert('x')),
        "1. a\n2. x‸\n3. d",
    );
    // One that becomes text, and the last one, which ends the list.
    gives("1. a\n2. ‸b\n3. c", BACK, "1. a\n‸b\n2. c");
    gives("1. a\n2. ‸\n3. c", ENTER, "1. a\n‸\n2. c");
    // Two lists become one when what is between them goes.
    gives(
        "1. a\n   - b\n‸c\n1. d\n2. e",
        BACK,
        "1. a\n   - b‸c\n2. d\n3. e",
    );
    let mut d = open("1. a\n⟨2. b\n⟩3. c");
    d.set_as_text(true);
    does(&mut d, DELETE);
    assert_eq!(d.text(), "1. a\n3. c");
}

#[test]
fn moved_items_count_where_they_come_to() {
    gives("1. a\n2. b‸\n3. c", TAB, "1. a\n   1. b‸\n2. c");
    gives("1. a\n   1. b‸\n2. c", OUT, "1. a\n2. b‸\n3. c");
    gives(
        "1. a\n   1. x‸\n   2. y\n2. b",
        OUT,
        "1. a\n2. x‸\n   1. y\n3. b",
    );
    gives(
        "1. a\n2. b‸\n   1. x\n3. c",
        TAB,
        "1. a\n   1. b‸\n   2. x\n2. c",
    );
    gives(
        "- a\n  1. x‸\n  2. y\n     - z\n- b",
        OUT,
        "- a\n1. x‸\n   1. y\n      - z\n- b",
    );
    gives(
        "- a\n  - x‸\n    - y\n    - z\n- b",
        OUT,
        "- a\n- x‸\n  - y\n  - z\n- b",
    );
    gives(
        "- a\n  1. x‸\n     1. y\n  2. z",
        OUT,
        "- a\n1. x‸\n   1. y\n   2. z",
    );
    // Cut and pasted elsewhere.
    let mut d = open("1. a\n⟨2. b\n⟩3. c\n4. d");
    let cut = d.clip().expect("a line is selected").markdown;
    does(&mut d, DELETE);
    d.move_to(Pos::new(2, 0));
    does(&mut d, paste(&cut));
    assert_eq!(d.text(), "1. a\n2. c\n3. b\n4. d");
    // A list with numbers of its own in an empty text keeps them.
    gives("‸", paste("4. a\n9. b"), "4. a\n9. b‸");
    let list = Action::Format(Command::NumberedList);
    gives("1. a\nb‸\n2. c", list, "1. a\n2. b‸\n3. c");
}

#[test]
fn items_begin_under_the_text_of_the_one_that_they_are_in() {
    gives("- a\n- b‸", TAB, "- a\n  - b‸");
    gives("10. a\n- b‸", TAB, "10. a\n    - b‸");
    gives(
        "10. a\n    1. x\n    - b‸",
        TAB,
        "10. a\n    1. x\n       - b‸",
    );
    gives(
        "10. a\n    1. x\n       - b‸",
        OUT,
        "10. a\n    1. x\n    - b‸",
    );
    gives("- a\n\t- b\n\t- c‸", TAB, "- a\n\t- b\n\t\t- c‸");
    gives("9. a‸\n   - x", ENTER, "9. a\n10. ‸\n    - x");
    // A number that gets longer takes along what is within its item.
    gives(
        "8. a‸\n9. b\n   - x\n     - y\n   more\n10. c",
        ENTER,
        "8. a\n9. ‸\n10. b\n    - x\n      - y\n   more\n11. c",
    );
}

#[test]
fn a_level_is_what_an_item_stands_under() {
    let depths = |text: &str| -> Vec<usize> {
        let d = signs(Document::new(text));
        let depth = |l: &markdown_text::Line| match l.kind() {
            LineKind::Item(i) => Some(i.depth),
            _ => None,
        };
        d.lines().iter().filter_map(depth).collect()
    };
    assert_eq!(
        depths("1. a\n   1. b\n      - c\n        - d"),
        [0, 1, 2, 3]
    );
    assert_eq!(depths("1. a\n  1. b\n    - c\n- d"), [0, 1, 2, 0]);
    assert_eq!(depths("- a\n    - b\n- c\n\t- d"), [0, 2, 0, 1]);
    assert_eq!(depths("- a\n - b\n  - c"), [0, 0, 0]);
    assert_eq!(depths("    - a\n\ntext\n  - b"), [2, 1]);
    assert_eq!(depths("100. a\n\n     - b\n     text\n     - c"), [0, 1, 1]);
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % sides
    }
}

fn spaces(d: &Document, line: usize) -> usize {
    let text = d.lines()[line].text();
    text.len() - text.trim_start().len()
}

/// Reads the lists of a text as CommonMark does, and says what is wrong with them: a number that does not follow the one
/// above it in its list, or an item that is at another level here. The numbers in `own` may stand anywhere.
fn wrong(d: &Document, own: &[u32]) -> Option<String> {
    // How far in the item begins, where its text does, and its number.
    let mut open: Vec<(usize, usize, Option<u32>)> = Vec::new();
    let mut from_the_edge = false;
    for l in d.lines() {
        let line = l.text();
        let indent = line.len() - line.trim_start().len();
        let rest = &line[indent..];
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let is_item = rest[digits..].starts_with(". ") || rest.starts_with("- ");
        if !is_item {
            open.clear();
            continue;
        }
        // Farther in than it has to be is a level more here.
        let far = open.last().is_some_and(|o| indent >= o.1 + 2);
        from_the_edge &= !far;
        from_the_edge = if open.is_empty() {
            indent == 0
        } else {
            from_the_edge
        };
        let number: Option<u32> = rest[..digits].parse().ok();
        let mut above = None;
        while let Some(o) = open.last().filter(|o| indent < o.1) {
            above = Some(*o);
            open.pop();
        }
        match above {
            // Farther out than the first one behind a line of text.
            Some((at, _, _)) if at > indent && open.is_empty() => {}
            Some((_, _, Some(n))) if number.is_some_and(|m| m != n + 1 && !own.contains(&m)) => {
                return Some(format!("{line:?} comes behind {n}"));
            }
            _ => {}
        }
        if let LineKind::Item(it) = l.kind()
            && it.depth != open.len()
            && from_the_edge
        {
            return Some(format!("{line:?} is at {} for others", open.len()));
        }
        open.push((
            indent,
            indent + digits.max(1) + if digits > 0 { 2 } else { 1 },
            number,
        ));
    }
    None
}

/// The number at the start of a line behind its spaces.
fn number(line: &str) -> Option<u32> {
    let (digits, _) = line.trim_start().split_once(". ")?;
    digits.parse().ok()
}

/// Whether an item has no number or one that counts: a 1, or one more than the one before it in its list. All others
/// stay as they are, also where that leaves a gap. With `from_one` all before it have to count too.
fn counts(d: &Document, line: usize, from_one: bool) -> bool {
    let is_item = |l: &&markdown_text::Line| matches!(l.kind(), LineKind::Item(_));
    let Some(own) = number(d.lines()[line].text()) else {
        return true;
    };
    let indent = spaces(d, line);
    let above = d.lines()[..line].iter().rev().take_while(is_item).count();
    let mut above = (line - above..line).rev();
    let before = above.find(|i| spaces(d, *i) <= indent);
    let follows = |i: usize| number(d.lines()[i].text()) == Some(own - 1);
    own == 1 || before.is_some_and(|i| follows(i) && (!from_one || counts(d, i, true)))
}

/// Lists that are right stay right, whatever is done to their items, and all of it can be undone.
#[test]
fn right_lists_stay_right() {
    for seed in 1..=400u64 {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let start = "1. a\n2. b\n   - c\n   - d\n     1. e\n     2. f\n3. g\n4. h\n5. i\n6. j\n7. k\n8. l\n9. m\n   1. n\n10. o";
        let mut d = signs(Document::new(start));
        assert_eq!(wrong(&d, &[]), None);
        let mut cut = String::new();
        for step in 0..40 {
            let line = dice.roll(d.lines().len());
            let l = &d.lines()[line];
            let (prefix, len) = (l.prefix(), l.text().len());
            let before = d.text();
            let what = dice.roll(7);
            // Where one that does not count moves in or out, those that count on from it stay too.
            let moves = what == 2 || what == 3;
            let own = (0..d.lines().len()).filter(|i| !counts(&d, *i, moves));
            let own = own.filter_map(|i| number(d.lines()[i].text()));
            let own: Vec<u32> = own.collect();
            d.move_to(Pos::new(line, len));
            match what {
                0 => does(&mut d, ENTER),
                1 => {
                    d.move_to(Pos::new(line, prefix));
                    does(&mut d, ENTER);
                    does(&mut d, Action::Edit(Edit::Insert('x')));
                }
                // Below an item to be in. Without one it goes two spaces in and has no list of its own elsewhere.
                2 if line > 0 => {
                    let is_item = matches!(d.lines()[line - 1].kind(), LineKind::Item(_));
                    let alone =
                        line + 1 == d.lines().len() || spaces(&d, line + 1) <= spaces(&d, line);
                    if is_item && alone && spaces(&d, line - 1) >= spaces(&d, line) {
                        does(&mut d, TAB);
                    }
                }
                3 => does(&mut d, OUT),
                // Not one that has others in it.
                4 if line + 1 < d.lines().len()
                    && d.lines().len() > 6
                    && spaces(&d, line + 1) <= spaces(&d, line) =>
                {
                    d.select(Pos::new(line, 0), Pos::new(line + 1, 0));
                    cut = d.clip().expect("a line is selected").markdown;
                    does(&mut d, DELETE);
                }
                5 if !cut.is_empty() && cut.starts_with(|c: char| c != ' ') => {
                    // In front of a number of a list that counts.
                    let text = d.lines()[line].text();
                    if text.starts_with(|c: char| c.is_ascii_digit()) && counts(&d, line, false) {
                        d.move_to(Pos::new(line, 0));
                        does(&mut d, paste(&cut));
                    }
                }
                // What is joined over a line of text may be at levels that only this editor has.
                6 if prefix > 0 => {
                    d.move_to(Pos::new(line, prefix));
                    does(&mut d, BACK);
                }
                _ => {}
            }
            let why = format!(
                "seed {seed}, step {step}, {what} at {line}\n{before:?}\n--\n{:?}",
                d.text()
            );
            assert_eq!(wrong(&d, &own), None, "{why}");
        }
        while d.can_undo() {
            d.undo();
        }
        assert_eq!(d.text(), start);
    }
}
