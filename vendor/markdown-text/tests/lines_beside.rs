//! The lines that an edit in the formatted view is not for keep every byte. After each key of random sessions, all lines
//! but those of the edit are what they were, empty lines counted, and at most one new empty line is beside the edit.

mod random_notes;

use std::ops::Range;

use markdown_text::{Action, Command, Document, Edit, LineKind, Motion, Plain};

use random_notes::{Dice, SYNTAX, TYPED, WORDS_IN_NOTES, odd_note, seeds};

fn is_code(d: &Document, line: usize) -> bool {
    matches!(d.lines()[line].kind(), LineKind::Code | LineKind::Fence)
}

fn is_text(d: &Document, line: usize) -> bool {
    let kind = d.lines()[line].kind();
    let is_item = matches!(kind, LineKind::Item(_));
    is_item
        || matches!(
            kind,
            LineKind::Text | LineKind::Quote | LineKind::Heading(_)
        )
}

/// The lines that an edit is for: those of the selection or the caret, the next one where Backspace or Delete has no
/// letter in the line, and all of a block of code, which can get other fences.
fn lines_of(d: &Document, edit: &Action) -> Range<usize> {
    let c = d.caret();
    let (mut from, mut to) = d
        .selection()
        .map_or((c.line, c.line), |(a, b)| (a.line, b.line));
    if d.selection().is_none() {
        let l = &d.lines()[c.line];
        let shown = d.shown(c.line);
        let at = shown.to_shown(c.col);
        let is_text = is_text(d, c.line);
        let first = at <= shown.to_shown(l.prefix()) || c.col == 0;
        let last = at >= shown.text.len();
        match edit {
            Action::Edit(Edit::Backspace) if first || !is_text => from = from.saturating_sub(1),
            Action::Edit(Edit::Delete) if last || !is_text => {
                to = (to + 1).min(d.lines().len() - 1)
            }
            _ => {}
        }
    }
    if is_code(d, from) {
        from = d.lines()[from].block().start;
    }
    if is_code(d, to) {
        to = d.lines()[to].block().end - 1;
    }
    from..to + 1
}

/// Whether a line below an edit is what it was, or an item whose number went on: one of the list that the edit is in or
/// joins, with nothing in between that ends a list.
fn is_kept(was: &Document, edit_end: usize, line: usize, now: &str) -> bool {
    let old = &was.lines()[line];
    if old.text() == now {
        return true;
    }
    let ends_list = |l: usize| {
        let l = &was.lines()[l];
        match l.kind() {
            LineKind::Item(_) | LineKind::Quote | LineKind::Code => false,
            LineKind::Text => !l.text().trim().is_empty() && !l.text().starts_with(' '),
            _ => true,
        }
    };
    let is_number = matches!(old.kind(), LineKind::Item(i) if i.number.is_some());
    let without = |l: &str| {
        let own = l.trim_start_matches([' ', '\t', '>']);
        let start = l.len() - own.len();
        let rest = own.trim_start_matches(|c: char| c.is_ascii_digit());
        (l[..start].to_string(), rest.to_string())
    };
    is_number && !(edit_end..line).any(ends_list) && without(old.text()) == without(now)
}

fn blanks<T: AsRef<str>>(lines: &[T]) -> usize {
    let is_blank = |l: &&T| l.as_ref().trim().is_empty();
    lines.iter().filter(is_blank).count()
}

fn texts(d: &Document) -> Vec<String> {
    d.lines().iter().map(|l| l.text().to_string()).collect()
}

fn action(dice: &mut Dice) -> Action {
    match dice.roll(20) {
        0..=8 => Action::Edit(Edit::Insert(dice.pick(TYPED))),
        9 | 10 => Action::Edit(Edit::Enter),
        11..=13 => Action::Edit(Edit::Backspace),
        14 => Action::Edit(Edit::Delete),
        15 | 16 => Action::Format(dice.pick(Command::TEXT)),
        17 => {
            let new = [dice.pick(WORDS_IN_NOTES), dice.pick(WORDS_IN_NOTES)];
            let new = new.join(dice.pick(&["", "\n", "\n- "]));
            Action::Edit(Edit::Paste(new.into()))
        }
        18 => Action::Undo,
        _ => Action::Move(dice.pick(&[Motion::Up, Motion::Down, Motion::Home, Motion::End])),
    }
}

/// Whether a letter that was typed into text is not on show. Where it made a format, one step back shows it as typed.
fn is_lost(was: &Document, now: &Document, c: char) -> bool {
    if was.selection().is_some() || c == ' ' || !is_text(was, was.caret().line) {
        return false;
    }
    // A line of a table has all of its signs on show.
    let seen = |d: &Document, i: usize| {
        if is_text(d, i) {
            d.shown(i).text
        } else {
            d.lines()[i].text().to_string()
        }
    };
    let count = |d: &Document| {
        let lines = 0..d.lines().len();
        lines.map(|i| seen(d, i).matches(c).count()).sum::<usize>()
    };
    let before = count(was);
    let mut back = now.clone();
    back.undo();
    count(now) <= before && count(&back) <= before
}

/// What is wrong with the lines around an edit.
fn fault(was: &Document, now: &Document, edit: &Action) -> Option<&'static str> {
    if was.text() == now.text() {
        // A letter that is typed is somewhere, and what changed nothing is no step.
        return match edit {
            Action::Edit(Edit::Insert(_)) if was.selection().is_none() => Some("a letter is lost"),
            _ if was.edits() != now.edits() => {
                let mut undone = now.clone();
                undone.undo();
                let is_undone = undone.edits() != now.edits();
                (is_undone && undone.text() == was.text()).then_some("a step of nothing")
            }
            _ => None,
        };
    }
    if matches!(edit, Action::Edit(Edit::Insert(c)) if is_lost(was, now, *c)) {
        return Some("a letter is not seen");
    }
    let mut r = lines_of(was, edit);
    if matches!(edit, Action::Format(Command::Indent | Command::Outdent)) {
        if was.is_drawn_table(was.caret().line) {
            // Behind the last cell there is a new row.
            return None;
        }
        // The items within an item go with it.
        let is_within = |l: usize| l < was.lines().len() && was.lines()[l].text().starts_with(' ');
        while is_within(r.end) {
            r.end += 1;
        }
    }
    let (old, new) = (texts(was), texts(now));
    let (above, below) = (&old[..r.start], &old[r.end..]);
    if new.len() < above.len() + below.len() {
        return Some("lines are gone");
    }
    let end = new.len() - below.len();
    if above != &new[..r.start] {
        return Some("a line above");
    }
    let is_kept = |(i, now): (usize, &String)| is_kept(was, r.end, r.end + i, now);
    if !new[end..].iter().enumerate().all(is_kept) {
        return Some("a line below");
    }
    let (had, has) = (&old[r.clone()], &new[r.start..end]);
    // Beside a rule or a block, what is typed gets a line of its own.
    let is_thing = |i: usize| !is_text(was, i);
    let beside = usize::from(r.clone().any(is_thing));
    let (own, more) = match edit {
        Action::Edit(Edit::Paste(t)) => {
            let lines: Vec<&str> = t.split('\n').collect();
            (blanks(&lines), lines.len() + 2)
        }
        Action::Edit(Edit::Enter) => (1, 1),
        Action::Edit(Edit::Insert(c)) if c.is_whitespace() => (beside, beside),
        Action::Edit(Edit::Insert(_)) => (0, beside),
        // A block of code gets its fences.
        Action::Format(_) => (1, 2),
        _ => (0, 0),
    };
    // What a selection leaves of a block of code is an empty line in it.
    let ends = [r.start, r.end - 1];
    let left = ends.iter().filter(|l| is_code(was, **l)).count();
    let left = if was.selection().is_some() { left } else { 0 };
    if blanks(has) > blanks(had) + own + left + 1 {
        return Some("empty lines");
    }
    (has.len() > had.len() + more + 1).then_some("more lines")
}

#[test]
fn lines_beside_an_edit_keep_every_byte() {
    let collect = std::env::var("COLLECT").is_ok();
    let mut found: Vec<(&str, String)> = Vec::new();
    let mut count = 0;
    for seed in seeds(4000) {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let start = odd_note(&mut dice);
        let is_crlf = dice.roll(6) == 0;
        let start = if is_crlf {
            start.replace('\n', "\r\n")
        } else {
            start
        };
        let mut d = Document::with_syntax(&start, SYNTAX);
        // The text before Enter, which Backspace and Delete bring back.
        let mut parted: Option<String> = None;
        for step in 0..12 {
            if step == 0 || dice.roll(3) == 0 {
                let len = d.text().len();
                let at = dice.roll(len + 1);
                let to = (at + dice.roll(30)).min(len);
                let anchor = (dice.roll(4) == 0).then(|| d.pos(at));
                d.select(anchor, d.pos(if anchor.is_some() { to } else { at }));
            }
            let edit = action(&mut dice);
            let was = d.clone();
            d.perform(edit.clone(), &mut Plain::default());
            count += 1;
            let deletes = matches!(edit, Action::Edit(Edit::Backspace | Edit::Delete));
            if deletes && parted == Some(d.text()) {
                continue;
            }
            if edit == Action::Edit(Edit::Enter) {
                parted = Some(was.text());
            } else if !deletes && d.text() != was.text() {
                parted = None;
            }
            if matches!(edit, Action::Undo | Action::Move(_)) {
                continue;
            }
            if let Some(what) = fault(&was, &d, &edit) {
                let (at, sel) = (was.caret(), was.selection());
                let why = format!(
                    "{:?}, caret {}:{}, selected {sel:?}, {edit:?}\n  {:?}  seed {seed} step {step}",
                    was.text(),
                    at.line,
                    at.col,
                    d.text()
                );
                assert!(collect, "{what}\n  {why}");
                found.push((what, why));
            }
        }
        while d.can_undo() {
            d.undo();
        }
        assert_eq!(d.text(), start, "seed {seed}");
    }
    println!("{count} keys, {} at fault", found.len());
    found.sort_by_key(|(what, why)| (*what, why.len()));
    for all in found.chunk_by(|a, b| a.0 == b.0) {
        println!("[{}] {}", all.len(), all[0].0);
        for (_, why) in all.iter().take(12) {
            println!("  {why}");
        }
    }
}
