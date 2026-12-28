//! Numbers that say something, such as years, dates and pages, stay as they are. Only those that count on, each one more
//! than the one before it, follow what is done to a list. `‸` is the caret and `⟨` `⟩` stand around a selection.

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

const ENTER: Action = Action::Edit(Edit::Enter);
const BACK: Action = Action::Edit(Edit::Backspace);
const DELETE: Action = Action::Edit(Edit::Delete);
const TAB: Action = Action::Format(Command::Indent);
const OUT: Action = Action::Format(Command::Outdent);

fn key(c: char) -> Action {
    Action::Edit(Edit::Insert(c))
}

fn paste(text: &str) -> Action {
    Action::Edit(Edit::Paste(Arc::new(text.to_string())))
}

/// Actions give a text, and undoing them all the text before.
#[track_caller]
fn gives<const N: usize>(before: &str, actions: [Action; N], after: &str) {
    let mut d = open(before);
    let was = (d.text(), d.caret(), d.selection());
    for a in actions {
        does(&mut d, a);
    }
    assert_eq!(marked(&d), after);
    while d.can_undo() {
        does(&mut d, Action::Undo);
    }
    assert_eq!((d.text(), d.caret(), d.selection()), was);
}

#[test]
fn a_line_put_between_changes_no_year() {
    gives(
        "1969. Moon landing‸\n1981. First shuttle\n1990. Hubble",
        [ENTER, key('x')],
        "1969. Moon landing\n1970. x‸\n1981. First shuttle\n1990. Hubble",
    );
    gives(
        "1969. a‸\n\n1981. b\n\n1990. c",
        [ENTER],
        "1969. a\n1970. ‸\n\n1981. b\n\n1990. c",
    );
    gives(
        "3. Oktober‸\n12. Oktober\n13. Oktober",
        [ENTER],
        "3. Oktober\n4. ‸\n12. Oktober\n13. Oktober",
    );
    gives("1. a‸\n1. b\n1. c", [ENTER], "1. a\n2. ‸\n1. b\n1. c");
    // As far as they count on they follow, and no farther.
    gives(
        "1. a‸\n2. b\n3. c\n7. d\n8. e",
        [ENTER],
        "1. a\n2. ‸\n3. b\n4. c\n7. d\n8. e",
    );
    gives(
        "1. a‸\n\n2. b\n\n3. c\n\n5. d",
        [ENTER],
        "1. a\n2. ‸\n\n3. b\n\n4. c\n\n5. d",
    );
    gives(
        "1. a‸\n   1990. x\n   1991. y\n2. b",
        [ENTER],
        "1. a\n2. ‸\n   1990. x\n   1991. y\n3. b",
    );
}

/// What stands behind a number that is corrected goes on from it only if it did so before the first letter.
#[test]
fn a_corrected_number_changes_only_those_that_count_on_from_it() {
    gives(
        "1968‸. a\n1981. b\n1990. c",
        [BACK, key('9')],
        "1969‸. a\n1981. b\n1990. c",
    );
    gives(
        "69‸. a\n70. b\n81. c",
        [BACK, key('8')],
        "68‸. a\n69. b\n81. c",
    );
    // The number is a 1 on the way from 12 to 15, and one more than that is no reason to count.
    gives("12‸. a\n2. b", [BACK, key('5')], "15‸. a\n2. b");
    // Nor is it one to stop, on the way from 2 to 3 without any number.
    gives(
        "1. a\n2‸. b\n3. c\n4. d",
        [BACK, key('5')],
        "1. a\n5‸. b\n6. c\n7. d",
    );
    gives(
        "1. a\n2.‸ b\n7. c\n9. d",
        [BACK, key('.')],
        "1. a\n2.‸ b\n7. c\n9. d",
    );
    gives(
        "1. a\n2.‸ b\n3. c\n9. d",
        [BACK, key('.')],
        "1. a\n2.‸ b\n3. c\n9. d",
    );
    // Another edit in between, and what is there then is what counts.
    let mut d = open("12‸. a\n2. b");
    does(&mut d, BACK);
    d.move_to(Pos::new(0, 4));
    does(&mut d, key('x'));
    d.move_to(Pos::new(0, 1));
    does(&mut d, key('5'));
    assert_eq!(d.text(), "15. ax\n16. b");
}

/// Numbers of 1000 and more are years more often than not, also where each is one more than the one before.
#[test]
fn numbers_from_1000_on_stay() {
    gives(
        "1969. a‸\n1970. b\n1971. c",
        [ENTER],
        "1969. a\n1970. ‸\n1970. b\n1971. c",
    );
    gives(
        "1969‸. a\n1970. b\n1971. c",
        [BACK, key('8')],
        "1968‸. a\n1970. b\n1971. c",
    );
    gives(
        "998. a‸\n999. b\n1000. c",
        [ENTER],
        "998. a\n999. ‸\n1000. b\n1000. c",
    );
    gives(
        "998. a\n⟨999. b\n⟩1000. c\n1001. d",
        [DELETE],
        "998. a\n‸1000. c\n1001. d",
    );
    gives(
        "1969. a\n⟨1980. b\n⟩1981. c\n1982. d",
        [DELETE],
        "1969. a\n‸1981. c\n1982. d",
    );
    gives(
        "1969. a\n1970. b‸\n1971. c",
        [TAB],
        "1969. a\n      1970. b‸\n1971. c",
    );
    // A year that is pasted into a list, and the list behind it.
    gives(
        "1. a\n‸2. b\n3. c",
        [paste("1985. x\n")],
        "1. a\n1985. x\n‸2. b\n3. c",
    );
    gives(
        "1969. a\n‸1970. b",
        [paste("1969. x\n1970. y\n")],
        "1969. a\n1969. x\n1970. y\n‸1970. b",
    );
    let list = Action::Format(Command::NumberedList);
    let mut d = open("⟨a\n1969. b\n1970. c\nd⟩");
    does(&mut d, list);
    assert_eq!(d.text(), "1. a\n1969. b\n1970. c\n1971. d");
}

#[test]
fn what_goes_leaves_other_numbers_alone() {
    gives(
        "1969. a\n⟨1981. b\n⟩1990. c\n1991. d",
        [DELETE],
        "1969. a\n‸1990. c\n1991. d",
    );
    gives("1. a\n⟨2. b\n⟩7. c", [DELETE], "1. a\n‸7. c");
    // Where the first of those that count goes, the next one has its number, and not one that counts on from before.
    gives(
        "69. a\n⟨80. b\n⟩81. c\n82. d",
        [DELETE],
        "69. a\n‸80. c\n81. d",
    );
    gives(
        "1. a\n⟨   3. x\n2. b\n   1. p\n⟩   2. q",
        [DELETE],
        "1. a\n‸   1. q",
    );
    // The line above becomes one with the list.
    gives("1. a\n‸b\n1969. c", [BACK], "1. a‸b\n1969. c");
}

#[test]
fn in_and_out_again_is_as_before() {
    for text in [
        "3. page 40\n7. page‸ 52\n12. page 60",
        "3. page 40\n7. page‸ 52\n8. page 53",
        "1. a\n1. b‸\n1. c",
        "1. a\n1. b‸",
        "1. a\n2. b‸\n3. c\n7. d",
        "1969. a\n1970. b‸\n1971. c",
        "- a\n5. b‸\n6. c",
        "1. a\n9. b‸\n   - x\n   - y\n10. c",
        "- a\n\t- b‸\n\t- c",
        "1. a\n⟨2. b\n9. c⟩\n10. d",
    ] {
        let mut d = open(text);
        let was = (d.text(), d.caret(), d.selection());
        does(&mut d, TAB);
        assert_ne!(d.text(), was.0);
        let once = d.text();
        does(&mut d, TAB);
        does(&mut d, OUT);
        assert_eq!(d.text(), once);
        does(&mut d, OUT);
        assert_eq!((d.text(), d.caret(), d.selection()), was);
        while d.can_undo() {
            does(&mut d, Action::Undo);
        }
        assert_eq!((d.text(), d.caret(), d.selection()), was);
    }
    // With something typed in between, the numbers say it.
    gives(
        "3. a\n7. b‸\n12. c",
        [TAB, key('x'), OUT],
        "3. a\n7. bx‸\n12. c",
    );
    gives(
        "1. a\n2. b‸\n3. c\n9. d",
        [TAB, key('x'), OUT],
        "1. a\n2. bx‸\n3. c\n9. d",
    );
    gives("3. a\n7. b‸\n12. c", [TAB], "3. a\n   7. b‸\n12. c");
    // An undo in between takes the way in back already.
    gives(
        "1. a\n   1. b‸\n1. c",
        [TAB, Action::Undo, OUT],
        "1. a\n2. b‸\n1. c",
    );
}

#[test]
fn a_pasted_number_counts_where_the_list_does() {
    gives(
        "1981. b\n‸1990. c",
        [paste("1969. a\n")],
        "1981. b\n1969. a\n‸1990. c",
    );
    gives(
        "1. a\n‸2. b\n3. c",
        [paste("7. x\n")],
        "1. a\n2. x\n‸3. b\n4. c",
    );
    gives("1. a\n2. c\n‸x", [paste("2. b\n")], "1. a\n2. c\n3. b\n‸x");
    gives("1. a\n2. b\n‸", [paste("1985. c")], "1. a\n2. b\n1985. c‸");
    gives(
        "1. a\n‸2. b",
        [paste("1. x\n9. y\n")],
        "1. a\n2. x\n9. y\n‸10. b",
    );
    // In front of a list.
    gives("‸1. a\n2. b", [paste("1. x\n")], "1. x\n‸2. a\n3. b");
    gives("‸1981. a", [paste("1969. x\n")], "1969. x\n‸1981. a");
}

#[test]
fn the_list_command_keeps_numbers_that_do_not_count() {
    let list = Action::Format(Command::NumberedList);
    let mut d = open("⟨a\n1969. b\n1981. c⟩");
    does(&mut d, list.clone());
    assert_eq!(d.text(), "1. a\n1969. b\n1981. c");
    let mut d = open("⟨a\n1. b\n2. c⟩\n3. d");
    does(&mut d, list);
    assert_eq!(d.text(), "1. a\n2. b\n3. c\n4. d");
}

/// The number in the caret's own line changes too, and the caret stays at its letter.
#[test]
fn the_caret_stays_at_its_letter_when_the_number_before_it_changes_its_length() {
    gives("9. a‸", [paste("\n1. bcd")], "9. a\n10. bcd‸");
    gives("9. a\n   1. b‸c\n10. d", [OUT], "9. a\n10. b‸c\n11. d");
    gives("9. a⟨\n10. b\n⟩11. cd", [DELETE], "9. a‸11. cd");
    gives("⟨9. a\n⟩10. b", [DELETE], "‸9. b");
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

/// An item with the word behind its number, by which it is found again.
struct Found {
    word: String,
    number: u32,
    /// Less than 1000, and one more than the number before it at its level, or a 1 that begins a list and has no other 1
    /// behind it.
    counts: bool,
}

fn numbers(d: &Document) -> Vec<Found> {
    let items: Vec<(usize, usize, Option<u32>)> = d
        .lines()
        .iter()
        .enumerate()
        .filter_map(|(i, l)| match l.kind() {
            LineKind::Item(it) => Some((i, it.depth, it.number)),
            _ => None,
        })
        .collect();
    let near = |mut all: Box<dyn Iterator<Item = &(usize, usize, Option<u32>)> + '_>, depth| {
        all.find(|i| i.1 <= depth).filter(|i| i.1 == depth).copied()
    };
    // Lines that are neither items nor in one.
    let parted = |from: usize, to: usize| {
        d.lines()[from..to]
            .iter()
            .any(|l| l.kind() == LineKind::Text && !l.text().starts_with("  "))
    };
    let mut out = Vec::new();
    for (k, &(line, depth, number)) in items.iter().enumerate() {
        let Some(number) = number else { continue };
        let before = near(Box::new(items[..k].iter().rev()), depth);
        let after = near(Box::new(items[k + 1..].iter()), depth);
        let follows = before.is_some_and(|b| b.2.map(|n| n + 1) == Some(number));
        let begins = before.is_none_or(|b| b.2.is_none() || parted(b.0, line));
        let ones = after.is_some_and(|a| a.2 == Some(1) && !parted(line, a.0));
        let text = d.lines()[line].text();
        out.push(Found {
            word: text.split(' ').next_back().unwrap_or("").to_string(),
            number,
            counts: number < 1000 && (follows || (number == 1 && begins && !ones)),
        });
    }
    out
}

/// Whatever is done to a list, no number changes that did not count.
#[test]
fn no_number_changes_that_does_not_count() {
    // More of them with `ROUNDS=20000`.
    let more = std::env::var("ROUNDS").ok().and_then(|n| n.parse().ok());
    let (mut followed, mut stayed) = (0, 0);
    for seed in 1..=more.unwrap_or(1500u64) {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut words = 0;
        let mut line = |dice: &mut Dice, n: &mut u32| {
            words += 1;
            *n = match dice.roll(8) {
                0 => [1, 1969, 1981, 7, 12, 9][dice.roll(6)],
                1 => *n,
                _ => *n + 1,
            };
            let indent = ["", "", "", "   ", "      "][dice.roll(5)];
            match dice.roll(12) {
                0 => String::new(),
                1 => format!("text w{words}"),
                2 => format!("   more w{words}"),
                3 => format!("{indent}- w{words}"),
                _ => format!("{indent}{n}. w{words}"),
            }
        };
        let mut n = [0, 0, 1968, 8, 995][dice.roll(5)];
        let count = 2 + dice.roll(9);
        let start: Vec<String> = (0..count).map(|_| line(&mut dice, &mut n)).collect();
        let start = start.join("\n");
        let mut d = signs(Document::new(&start));
        // What Shift+Tab right after Tab gives back, with the numbers that counted then.
        let mut before_tab: Vec<String> = Vec::new();
        // What Backspace and Delete behind Enter give back, likewise.
        let mut before_enter = None;
        for step in 0..12 {
            let i = dice.roll(d.lines().len());
            let (prefix, len) = (d.lines()[i].prefix(), d.lines()[i].text().len());
            let (before, text) = (numbers(&d), d.text());
            // The word whose number was written in by hand, or that went to another item.
            let mut by_hand = None;
            // A number from 1000 on that is pasted.
            let mut pasted = None;
            d.move_to(Pos::new(i, len));
            let what = dice.roll(9);
            match what {
                0 | 1 => {
                    does(&mut d, ENTER);
                    before_enter = Some(text.clone());
                }
                2 => {
                    d.move_to(Pos::new(i, prefix));
                    does(&mut d, BACK);
                }
                3 => {
                    let to = (i + 1 + dice.roll(2)).min(d.lines().len() - 1);
                    d.select(Pos::new(i, 0), Pos::new(to, 0));
                    if to > i {
                        does(&mut d, DELETE);
                    }
                }
                4 => {
                    let new = line(&mut dice, &mut n);
                    d.move_to(Pos::new(i, 0));
                    does(&mut d, paste(&format!("{new}\n")));
                    let number = new.trim_start().split(". ").next();
                    let number = number.and_then(|n| n.parse::<u32>().ok());
                    pasted = number.filter(|n| *n >= 1000).map(|n| (n, new));
                }
                5 => does(&mut d, OUT),
                6 => {
                    does(&mut d, TAB);
                    if d.text() != text {
                        let inner = d.text();
                        does(&mut d, OUT);
                        assert_eq!(d.text(), text, "seed {seed}, step {step}, out of {inner:?}");
                        does(&mut d, TAB);
                        before_tab.push(text.clone());
                    }
                }
                7 => {
                    let line = d.lines()[i].text().to_string();
                    let digits = line.trim_start().split(". ").next().unwrap_or("");
                    if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
                        by_hand = line.split(' ').next_back().map(str::to_string);
                        let end = line.len() - line.trim_start().len() + digits.len();
                        d.move_to(Pos::new(i, end));
                        for _ in 0..1 + dice.roll(digits.len()) {
                            does(&mut d, BACK);
                        }
                        for _ in 0..1 + dice.roll(3) {
                            does(&mut d, key(['1', '2', '9'][dice.roll(3)]));
                        }
                    }
                }
                _ => {
                    let next = d.line(i + 1).and_then(|l| l.text().split(' ').next_back());
                    by_hand = next.map(str::to_string);
                    does(&mut d, DELETE);
                }
            }
            let now = d.text();
            if !matches!(what, 5 | 6) && now != text {
                before_tab.clear();
            }
            if (what == 5 && before_tab.contains(&now))
                || (matches!(what, 2 | 8) && before_enter.as_ref() == Some(&now))
            {
                continue;
            }
            if let Some((n, new)) = pasted {
                let word = new.split(' ').next_back();
                let there = numbers(&d).into_iter().find(|f| Some(&f.word[..]) == word);
                // In a block of code it is no item.
                assert!(
                    there.is_none_or(|f| f.number == n),
                    "seed {seed}, step {step}, {new} pasted at {i}\n{text}\n--\n{}",
                    d.text()
                );
            }
            for f in numbers(&d) {
                let was = before
                    .iter()
                    .find(|b| b.word == f.word && !f.word.is_empty());
                let Some(was) = was.filter(|_| by_hand.as_ref() != Some(&f.word)) else {
                    continue;
                };
                assert!(
                    was.counts || was.number == f.number,
                    "seed {seed}, step {step}, {what} at {i}: {} became {} at {}\n{text}\n--\n{}",
                    was.number,
                    f.number,
                    f.word,
                    d.text()
                );
                followed += usize::from(was.number != f.number);
                stayed += usize::from(!was.counts);
            }
        }
        while d.can_undo() {
            d.undo();
        }
        assert_eq!(d.text(), start, "seed {seed}");
    }
    assert!(
        followed > 500 && stayed > 5000,
        "{followed} followed, {stayed} stayed"
    );
}

#[test]
fn an_item_far_in_goes_out_with_those_within_it() {
    let mut d = signs(Document::new("    - a\n               1. b\n      - c"));
    d.move_to(Pos::new(0, 7));
    does(&mut d, OUT);
    assert_eq!(d.text(), "  - a\n    1. b\n    - c");
}
