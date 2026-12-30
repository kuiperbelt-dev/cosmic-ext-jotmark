//! What is written in the formatted view is read by another program as it is seen: after each key the letters and their
//! formats are compared with those that pulldown-cmark finds in the text.

mod other_reader;
mod random_notes;

use std::collections::{BTreeMap, HashSet};

use markdown_text::{Action, Command, Document, Edit, LineKind, Motion, Plain};
use other_reader::{known_difference, others, ours};
use random_notes::{Dice, SYNTAX, TYPED, WORDS_IN_NOTES, note, odd_note, seeds};

/// Whether others pair a sign with one in a line that the edit was not for, and no backslash in the lines that it was
/// for parts the two. The last one of the known differences: it is told by what was there before the edit.
fn no_backslash_parts(was: &str, d: &Document) -> bool {
    let text = d.text();
    let (seen, other) = (ours(d), others(&text));
    let first = seen.iter().zip(&other).find(|(a, b)| a != b);
    if !first.is_some_and(|(a, _)| "*_~".contains(a.0)) {
        return false;
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let is_new = |l: &&str| !was.split('\n').any(|w| w == *l);
    // The sign that they take for a mark is in a line that is as it was.
    let mut before = 0;
    let at = seen.iter().zip(&other).take_while(|(a, b)| a == b).count();
    let line = (0..lines.len()).find(|i| {
        before = ours(&Document::with_syntax(&lines[..=*i].join("\n"), SYNTAX)).len();
        before > at
    });
    if line.is_none_or(|l| is_new(&lines[l])) {
        return false;
    }
    let mut start = 0;
    for l in &lines {
        let signs = l.char_indices().filter(|(_, c)| c.is_ascii_punctuation());
        for (i, _) in signs.filter(|_| is_new(l)) {
            let new = format!("{}\\{}", &text[..start + i], &text[start + i..]);
            let new_seen = ours(&Document::with_syntax(&new, SYNTAX));
            if new_seen == seen && others(&new) == seen {
                return false;
            }
        }
        start += l.len() + 1;
    }
    true
}

/// Whether others take a line for a part of the one above it, neither of which the edit was for: only an empty line
/// between the two would part them, and an edit changes nothing there.
fn is_far_from_edit(was: &str, d: &Document) -> bool {
    let text = d.text();
    let old: Vec<&str> = was.split('\n').collect();
    let lines: Vec<&str> = text.split('\n').collect();
    let mut new = lines[0].to_string();
    for i in 1..lines.len() {
        let own = lines[i].trim_start_matches(['>', ' ']).trim_end();
        let is_sign = own.trim_matches('=').is_empty() || own.trim_matches('-').is_empty();
        let is_below_table = lines[i - 1].contains('|') && !own.contains('|');
        let is_old = old.windows(2).any(|w| w == &lines[i - 1..=i]);
        new.push_str(if (is_sign || is_below_table) && is_old {
            "\n\n"
        } else {
            "\n"
        });
        new.push_str(lines[i]);
    }
    new != text && ours(&Document::with_syntax(&new, SYNTAX)) == others(&new)
}

/// The text without the empty line that came with a letter, if one came. With one above and one below the line of the
/// caret it can be either.
fn without_room(was: &str, d: &Document) -> Vec<String> {
    let text = d.text();
    let old: Vec<&str> = was.split('\n').collect();
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.len() != old.len() + 1 {
        return Vec::new();
    }
    let caret = d.caret().line;
    let without = |at: usize| {
        let mut rest = lines.clone();
        rest.remove(at);
        let own = caret - usize::from(at < caret);
        // All others are the lines from before the letter.
        let same = rest[..own] == old[..own] && rest[own + 1..] == old[own + 1..];
        same.then(|| rest.join("\n"))
    };
    let beside = [caret + 1, caret.wrapping_sub(1)].into_iter();
    let blank = beside.filter(|l| lines.get(*l).is_some_and(|l| l.is_empty()));
    blank.filter_map(without).collect()
}

#[test]
fn others_see_what_is_seen() {
    let collect = std::env::var("COLLECT").is_ok();
    let mut found: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let (mut compared, mut known, mut rooms) = (0usize, 0usize, 0usize);
    for seed in seeds(2500) {
        let mut dice = Dice(seed.wrapping_mul(0xA24B_AED4_963E_E407) | 1);
        let is_odd = seed % 2 == 0;
        let start = if is_odd {
            odd_note(&mut dice)
        } else {
            note(&mut dice)
        };
        let mut d = Document::with_syntax(&start, SYNTAX);
        // The view does not know a quote in a quote. What is typed never makes one.
        if start.contains(">>") {
            continue;
        }
        if !is_odd && known_difference(&d).is_none() {
            assert_eq!(ours(&d), others(&start), "{start:?}");
        }
        let mut had = known_difference(&d).is_some() || ours(&d) != others(&start);
        let mut texts = HashSet::from([start.clone()]);
        for step in 0..14 {
            let len = d.text().len();
            if dice.roll(3) == 0 {
                let at = dice.roll(len + 1);
                let to = (at + dice.roll(20)).min(len);
                let anchor = (dice.roll(3) == 0).then(|| d.pos(at));
                d.select(anchor, d.pos(to));
            }
            let (was, caret, selected) = (d.text(), d.caret(), d.selection());
            let kind = d.lines()[caret.line].kind();
            let is_thing = matches!(kind, LineKind::Rule | LineKind::Embed { .. });
            let heads = d
                .lines()
                .iter()
                .filter(|l| matches!(l.kind(), LineKind::TableHead | LineKind::TableRow))
                .count();
            let action = match dice.roll(24) {
                0..=11 => Action::Edit(Edit::Insert(dice.pick(TYPED))),
                12 | 13 => Action::Edit(Edit::Enter),
                14..=16 => Action::Edit(Edit::Backspace),
                17 => Action::Edit(Edit::Delete),
                18 | 19 => Action::Format(dice.pick(Command::TEXT)),
                20 => Action::Edit(Edit::Paste(dice.pick(WORDS_IN_NOTES).to_string().into())),
                21 => Action::Move(dice.pick(&[Motion::Left, Motion::Right, Motion::End])),
                22 => Action::Undo,
                _ => Action::Redo,
            };
            d.perform(action.clone(), &mut Plain::default());
            let known_text = !texts.insert(d.text());
            // The lines of a table that is none any more were never on show as text.
            let tables = |d: &Document| {
                let is_table = |k| matches!(k, LineKind::TableHead | LineKind::TableRow);
                d.lines().iter().filter(|l| is_table(l.kind())).count()
            };
            // A bullet or number alone on its line was text only as long as there was text right above it.
            let text = d.text();
            let is_lone = |l: &&str| {
                let l = l.trim().trim_start_matches("> ");
                let digits = l.trim().trim_start_matches(|c: char| c.is_ascii_digit());
                matches!(l.trim(), "-" | "*" | "+")
                    || matches!(digits, "." | ")") && l.trim() != digits
            };
            let mut lone = text.lines().filter(is_lone);
            let known_line = lone.any(|l| was.lines().any(|w| w == l));
            if known_difference(&d).is_some() || known_line || tables(&d) < heads {
                known += 1;
                had = true;
                continue;
            }
            // Backspace right behind Enter brings the text back too.
            let goes_back = matches!(
                action,
                Action::Undo | Action::Redo | Action::Edit(Edit::Backspace | Edit::Delete)
            );
            let is_back = goes_back && known_text;
            if is_back {
                // The same bytes as before, which were looked at then.
                had = ours(&d) != others(&text);
                continue;
            }
            // Beside a rule or a picture a letter gets a line of its own. A backslash is not compared.
            let is_typed = matches!(action, Action::Edit(Edit::Insert(c)) if c != '\\')
                && selected.is_none()
                && !is_thing;
            let without = without_room(&was, &d);
            if is_typed && !had && !without.is_empty() {
                rooms += 1;
                let alike = |t: &String| ours(&Document::with_syntax(t, SYNTAX)) == others(t);
                assert!(
                    !without.iter().all(alike),
                    "the empty line is not needed: {was:?}\n  {text:?}"
                );
            }
            compared += 1;
            let (a, b) = (ours(&d), others(&d.text()));
            let is_known = || no_backslash_parts(&was, &d) || is_far_from_edit(&was, &d);
            if a == b || had || is_known() {
                // What was not alike before the key may stay so.
                had = a != b;
                continue;
            }
            let i = a
                .iter()
                .zip(&b)
                .position(|(a, b)| a != b)
                .unwrap_or(a.len().min(b.len()));
            let case = format!(
                "seed {seed}, step {step}, {action:?} at {caret:?} {selected:?}\n  {was:?}\n  {:?}\n  here {:?}, elsewhere {:?}",
                d.text(),
                a.get(i),
                b.get(i)
            );
            assert!(collect, "{case}");
            let short = |l: Option<&(char, u16)>| {
                l.map(|l| (if l.0.is_alphanumeric() { 'x' } else { l.0 }, l.1))
            };
            let e = found
                .entry(format!("{:?} {:?}", short(a.get(i)), short(b.get(i))))
                .or_default();
            e.0 += 1;
            if e.1.is_empty() || case.len() < e.1.len() {
                e.1 = case;
            }
            break;
        }
    }
    let mut all: Vec<_> = found.into_iter().collect();
    all.sort_by_key(|(_, (n, _))| std::cmp::Reverse(*n));
    for (what, (n, case)) in all.iter().take(25) {
        println!("[{n}] {what}\n {case}");
    }
    println!(
        "{compared} compared, {known} with a known difference, {} not alike, {rooms} empty lines",
        all.iter().map(|a| a.1.0).sum::<usize>()
    );
    assert!(rooms * 5000 > compared, "{rooms} empty lines were made");
    assert!(
        known * 3 < compared,
        "{known} of {compared} with a known difference"
    );
}
