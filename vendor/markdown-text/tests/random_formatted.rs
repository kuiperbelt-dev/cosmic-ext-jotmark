//! The formatted view against a simple model of a word processor: lines of letters that each have a format. The same keys
//! go to both, and after each one the letters and their formats must be the same, also when the text is read again. The
//! model says what may differ: where this Markdown cannot write a format, the letter has that of its neighbors.

mod random_notes;

use markdown_text::{
    Action, Command, Document, Edit, LineKind, Motion, Piece, PieceKind, Plain, Pos, pieces,
};

use random_notes::{Dice, SYNTAX, TYPED, WORDS_IN_NOTES, note, odd_note, seeds};

const BOLD: u8 = 1;
const ITALIC: u8 = 2;
const STRUCK: u8 = 4;
const HIGHLIGHT: u8 = 8;
const CODE: u8 = 16;
const LINK: u8 = 32;
const NOTE: u8 = 64;
/// What ends only at the ends of words.
const WORDS: u8 = ITALIC | HIGHLIGHT;

type Letter = (char, u8);

#[derive(Clone, Debug, PartialEq)]
struct Row {
    /// Text, heading and level, bullet, number, box, quote, code, rule.
    kind: String,
    letters: Vec<Letter>,
}

fn some_note(seed: u64, dice: &mut Dice) -> String {
    if seed.is_multiple_of(2) {
        odd_note(dice)
    } else {
        note(dice)
    }
}

/// The letters of a line with their formats, read from the pieces without any help of the editor.
fn letters(line: &str, within: std::ops::Range<usize>) -> Vec<Letter> {
    fn walk(line: &str, r: std::ops::Range<usize>, all: &[Piece], has: u8, out: &mut Vec<Letter>) {
        let mut at = r.start;
        let plain = |r: std::ops::Range<usize>, out: &mut Vec<Letter>| {
            out.extend(line[r].chars().map(|c| (c, has)));
        };
        for p in all {
            plain(at..p.open.start, out);
            let own = match p.kind {
                PieceKind::Bold => BOLD,
                PieceKind::Italic => ITALIC,
                PieceKind::Struck => STRUCK,
                PieceKind::Highlight => HIGHLIGHT,
                PieceKind::Code => CODE,
                PieceKind::Web => LINK,
                PieceKind::Note => NOTE,
                _ => 0,
            };
            walk(line, p.text.clone(), &p.inside, has | own, out);
            at = p.close.end;
        }
        plain(at..r.end, out);
    }
    let mut out = Vec::new();
    walk(
        line,
        within.clone(),
        &pieces(line, within, &SYNTAX),
        0,
        &mut out,
    );
    out
}

fn rows(d: &Document) -> Vec<Row> {
    let mut out = Vec::new();
    for l in d.lines() {
        let kind = match l.kind() {
            LineKind::Text => "text".to_string(),
            LineKind::Heading(n) => format!("heading {n}"),
            LineKind::Item(i) => match (i.check, i.number) {
                (Some(c), _) => format!("box {c}"),
                (_, Some(_)) => "number".to_string(),
                _ => "bullet".to_string(),
            },
            LineKind::Quote => "quote".to_string(),
            LineKind::Code => "code".to_string(),
            LineKind::Fence => continue,
            LineKind::Rule | LineKind::Embed { .. } => "rule".to_string(),
            LineKind::TableHead | LineKind::TableRule | LineKind::TableRow => "table".to_string(),
        };
        let letters = match l.kind() {
            LineKind::Code => l.text().chars().map(|c| (c, 0)).collect(),
            LineKind::Rule | LineKind::Embed { .. } => Vec::new(),
            LineKind::TableHead | LineKind::TableRule | LineKind::TableRow => {
                l.text().chars().map(|c| (c, 0)).collect()
            }
            _ => letters(l.text(), l.prefix()..l.text().len()),
        };
        out.push(Row { kind, letters });
    }
    out
}

/// Where the caret is: the row of the model, and how many letters are before it.
fn place(d: &Document) -> (usize, usize) {
    let c = d.caret();
    let fences = |l: &&markdown_text::Line| l.kind() == LineKind::Fence;
    let row = c.line - d.lines()[..c.line].iter().filter(fences).count();
    let l = &d.lines()[c.line];
    let at = match l.kind() {
        LineKind::Rule | LineKind::Embed { .. } => usize::from(c.col > 0),
        LineKind::Code => l.text()[..c.col].chars().count(),
        _ => d.shown(c.line).to_shown(c.col),
    };
    if matches!(
        l.kind(),
        LineKind::Code | LineKind::Rule | LineKind::Embed { .. }
    ) {
        return (row, at);
    }
    let shown = d.shown(c.line);
    let before = shown.text[..at].chars().count();
    let start = shown.text[..shown.to_shown(l.prefix())].chars().count();
    (row, before - start)
}

fn is_word(l: Option<&Letter>) -> bool {
    l.is_some_and(|l| l.0.is_alphanumeric() || l.0 == '_')
}

/// A format within a word cannot begin or end with a sign, so such signs have none here.
fn without_edges(all: &[Letter]) -> Vec<Letter> {
    let mut all = all.to_vec();
    let is_sign = |l: Letter| !l.0.is_alphanumeric() && l.1 & NOTE == 0;
    for look in [BOLD, ITALIC, STRUCK] {
        let edge = |outside: Letter, inside: Letter| {
            outside.1 & look == 0 && inside.1 & look != 0 && is_sign(inside)
        };
        // Behind a letter, with nothing but other signs without the format between them.
        let mut in_word = false;
        for i in 1..all.len() {
            let before = all[i - 1];
            in_word = before.0.is_alphanumeric() || (in_word && is_sign(before));
            in_word &= before.1 & look == 0;
            if in_word && edge(before, all[i]) {
                all[i].1 &= !look;
            }
        }
        in_word = false;
        for i in (1..all.len()).rev() {
            let behind = all[i];
            in_word = behind.0.is_alphanumeric() || (in_word && is_sign(behind));
            in_word &= behind.1 & look == 0;
            if in_word && edge(behind, all[i - 1]) {
                all[i - 1].1 &= !look;
            }
        }
    }
    all
}

/// Whether a row is a rule, or signs that would underline a text right above them.
fn is_mark(r: &Row) -> bool {
    let all = |sign| r.letters.iter().all(|l| l.0 == sign || l.0 == ' ');
    r.kind == "rule" || (matches!(r.kind.as_str(), "text" | "quote") && (all('=') || all('-')))
}

/// Whether two rows are the same but for the format of spaces, and of slanted and highlighted letters in a word.
fn same_letters(a: &[Letter], b: &[Letter], loose: bool) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            let same = (x.1 ^ y.1) & if loose { !WORDS } else { u8::MAX } == 0;
            x.0 == y.0 && (same || x.0.is_whitespace())
        })
}

/// Links that other programs take for pictures. No note here has one.
fn pictures(d: &Document) -> usize {
    fn count(text: &str, all: &[Piece]) -> usize {
        let one = |p: &Piece| {
            let before = text[..p.all().start].trim_end_matches('!').len();
            let signs = p.all().start - before;
            let is_link = matches!(p.kind, PieceKind::Web | PieceKind::Note);
            let is_escaped = signs == 1 && text[..before].ends_with('\\');
            usize::from(is_link && signs > 0 && !is_escaped) + count(text, &p.inside)
        };
        all.iter().map(one).sum()
    }
    let lines = 0..d.lines().len();
    lines
        .map(|i| count(d.lines()[i].text(), &d.pieces(i)))
        .sum()
}

/// Tables open as text.
fn has_table(d: &Document) -> bool {
    use LineKind::{TableHead, TableRow, TableRule};
    let is_table = |k| matches!(k, TableHead | TableRow | TableRule);
    d.lines().iter().any(|l| is_table(l.kind()))
}

fn press(d: &mut Document, a: Action) {
    d.perform(a, &mut Plain::default());
}

/// No sign is seen that is not a letter of the text.
fn check_shown(d: &Document, why: &str) {
    for (i, l) in d.lines().iter().enumerate() {
        if matches!(
            l.kind(),
            LineKind::Fence
                | LineKind::Rule
                | LineKind::Code
                | LineKind::Embed { .. }
                | LineKind::TableHead
                | LineKind::TableRule
                | LineKind::TableRow
        ) {
            continue;
        }
        let shown = d.shown(i).text;
        let read: String = letters(l.text(), l.prefix()..l.text().len())
            .iter()
            .map(|l| l.0)
            .collect();
        assert!(shown.ends_with(&read), "{why}: {shown:?} for {read:?}");
        let start = &shown[..shown.len() - read.len()];
        assert!(start.trim().is_empty(), "{why}: {start:?} is on show");
    }
}

/// One letter typed, Backspace, Delete and moves, against the model. Marks typed by hand are kept out by a move in
/// between: they have tests of their own.
#[test]
fn letters_and_formats_are_those_of_a_word_processor() {
    let seeds = seeds(2500);
    let rounds = seeds.end - seeds.start;
    let (mut typed, mut taken, mut joined) = (0, 0, 0);
    for seed in seeds {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let start = some_note(seed, &mut dice);
        let mut d = Document::with_syntax(&start, SYNTAX);
        for step in 0..14 {
            if dice.roll(3) == 0 {
                d.move_to(d.pos(dice.roll(start.len() + 1)));
            }
            for _ in 0..dice.roll(3) {
                let to = [Motion::Left, Motion::Right, Motion::Home, Motion::End];
                let to = dice.pick(&to);
                press(&mut d, Action::Move(to));
            }
            if has_table(&d) {
                break;
            }
            if d.lines()[d.caret().line].kind() == LineKind::Fence {
                continue;
            }
            // A sign from before is no partner for one that is typed now.
            let caret = d.caret();
            d.clear_typed_by_hand();
            assert_eq!(d.caret(), caret);
            let text = d.text();
            let (was, (row, at)) = (rows(&d), place(&d));
            let mut want = was.clone();
            let kind = was[row].kind.clone();
            let textual = !matches!(kind.as_str(), "code" | "rule");
            // Spaces before the text of a heading can become a part of its start, and all is one letter further then.
            if kind.starts_with("heading") && was[row].letters.first().is_some_and(|l| l.0 == ' ') {
                break;
            }
            // Signs in code can end the marks around it, and then it cannot always be written anew.
            let in_code = |l: &Letter| l.1 & CODE != 0 && "*_~=`[]\\".contains(l.0);
            if textual && was[row].letters.iter().any(in_code) {
                break;
            }
            let formats = d.formats();
            let mut look = 0;
            for (c, l) in [
                (Command::Bold, BOLD),
                (Command::Italic, ITALIC),
                (Command::Strikethrough, STRUCK),
                (Command::Code, CODE),
            ] {
                look |= if textual && formats.is_on(c) { l } else { 0 };
            }
            d.end_undo_run();
            let key = dice.roll(10);
            let why = format!("seed {seed}, step {step}, key {key} at {caret:?} in\n{text}\n");
            let mut loose = false;
            if key < 6 {
                let c = dice.pick(TYPED);
                if kind == "rule" {
                    continue;
                }
                press(&mut d, Action::Edit(Edit::Insert(c)));
                let is_picture = matches!(d.lines()[caret.line].kind(), LineKind::Embed { .. });
                if has_table(&d) || is_picture {
                    break;
                }
                let letters = &mut want[row].letters;
                // No code can have a backtick in it here, nor a bracket in the words of a link: letters that were
                // code around one are plain then.
                let code = |l: &Letter| l.1 & CODE != 0;
                let count = |l: &[Letter]| l.iter().filter(|l| code(l)).count();
                let gone = count(letters) > count(&rows(&d)[row].letters);
                if (matches!(c, '`' | '[' | ']') && gone) || (c == '`' && look & CODE != 0) {
                    break;
                }
                let near = [
                    at.checked_sub(1).map(|i| letters[i]),
                    letters.get(at).copied(),
                ];
                // The words of a link are not told by the buttons.
                let link = near
                    .iter()
                    .flatten()
                    .fold(0, |a, l| a | (l.1 & (LINK | NOTE)));
                if link & NOTE != 0 && "[]`*_~=".contains(c) {
                    // The name of a note cannot have some of these, and the others can end the marks around the link.
                    break;
                }
                let same = |l: &Row| l.letters.get(at).is_some_and(|l| l.1 & (LINK | NOTE) == 0);
                let link = if rows(&d).get(row).is_none_or(same) {
                    0
                } else {
                    link
                };
                // No button tells highlighted text, also not when the last letter of it went.
                let now = rows(&d)
                    .get(row)
                    .and_then(|r| r.letters.get(at))
                    .map_or(0, |l| l.1);
                let kept = if start.contains("==") {
                    now & HIGHLIGHT
                } else {
                    0
                };
                let look = look | kept;
                // The name of a note has one format for all of it.
                let look = match rows(&d).get(row).and_then(|r| r.letters.get(at)) {
                    Some(l) if l.1 & NOTE != 0 => l.1 & !(LINK | NOTE),
                    _ => look,
                };
                letters.insert(at, (c, look | link));
                let (before, behind) = letters.split_at(at);
                loose = is_word(Some(&(c, 0)))
                    && (is_word(before.last()) || is_word(behind.get(1)))
                    || !c.is_alphanumeric();
                // Slanted text cannot begin behind a letter or end before one.
                loose |= near
                    .iter()
                    .flatten()
                    .any(|n| (n.1 ^ (look | link)) & WORDS != 0);
                // Code that is not bold stays in one piece.
                loose |= near.iter().flatten().all(|n| n.1 & CODE != 0);
                // Nor can bold text end there within a slanted word: `***a**b*` has no other half.
                loose |= look & WORDS != 0
                    && near
                        .iter()
                        .flatten()
                        .any(|n| n.1 & WORDS != 0 && (n.1 ^ look) & BOLD != 0);
                typed += 1;
                let now = rows(&d);
                if kind.starts_with("heading") && at == 0 && c == ' ' {
                    want = was.clone();
                }
                let new = now.get(row).and_then(|r| r.letters.get(at));
                if loose && let Some(new) = new {
                    // It may look like its neighbors, but not otherwise than both.
                    // A sign at the edge of a format within a word can lose that.
                    let fewer = !c.is_alphanumeric() && new.1 & !(look | link) == 0;
                    let ok = fewer
                        || new.1 == look | link
                        || near.iter().flatten().any(|n| (new.1 ^ n.1) & WORDS == 0);
                    assert!(
                        ok || c == ' ',
                        "{why}typed {c:?}: {new:?}, not {look}, among {near:?} in\n{}",
                        d.text()
                    );
                    if let Some(l) = want[row].letters.get_mut(at).filter(|l| l.0 == c) {
                        l.1 = new.1;
                    }
                    loose = false;
                }
            } else if key < 9 {
                let back = key < 8;
                press(
                    &mut d,
                    Action::Edit(if back { Edit::Backspace } else { Edit::Delete }),
                );
                let is_picture = matches!(d.lines()[d.caret().line].kind(), LineKind::Embed { .. });
                if has_table(&d) || (is_picture && kind != "rule") {
                    break;
                }
                let len = was[row].letters.len();
                if kind == "rule" {
                    if (at == 1) == back {
                        want[row] = Row {
                            kind: "text".into(),
                            letters: Vec::new(),
                        };
                    } else {
                        continue;
                    }
                } else if back && at > 0 {
                    want[row].letters.remove(at - 1);
                    taken += 1;
                    loose = true;
                } else if !back && at < len {
                    want[row].letters.remove(at);
                    taken += 1;
                    loose = true;
                } else if !textual {
                    continue;
                } else if back && kind != "text" {
                    want[row].kind = "text".into();
                } else {
                    let first = if back { row.checked_sub(1) } else { Some(row) };
                    let Some(first) = first.filter(|f| f + 1 < was.len()) else {
                        assert_eq!(d.text(), text, "{why}");
                        continue;
                    };
                    if d.text() == text && caret != d.caret() {
                        // An empty line that keeps a rule from being a mark for text or a picture above it stays.
                        let blank =
                            |r: &Row| r.kind == "text" && r.letters.iter().all(|l| l.0 == ' ');
                        let parts = |r: &[Row]| !blank(&r[0]) && blank(&r[1]) && is_mark(&r[2]);
                        let is_text = was[row].letters.iter().any(|l| l.0 != ' ');
                        assert!(
                            was.windows(3).any(parts) || is_text || kind != "text",
                            "{why}"
                        );
                        continue;
                    }
                    let other = &was[if back { first } else { first + 1 }].kind;
                    if matches!(other.as_str(), "code" | "rule") {
                        if was[row].letters.iter().all(|l| l.0 == ' ') && kind == "text" {
                            want.remove(row);
                        }
                    } else {
                        let mut second = want.remove(first + 1);
                        let blank = want[first].letters.iter().all(|l| l.0 == ' ');
                        if blank && want[first].kind == "text" {
                            want[first] = second;
                        } else {
                            want[first].letters.append(&mut second.letters);
                        }
                        joined += 1;
                        loose = true;
                    }
                }
            } else {
                let c = dice.pick(&[Command::Bold, Command::Italic, Command::Code]);
                press(&mut d, Action::Format(c));
                check_shown(&d, &why);
                continue;
            }
            // `~~a~~==b==` is read, but where it has to be written anew slanted and highlighted text keeps to words.
            let meet = |r: &Row| {
                r.letters.windows(2).any(|l| {
                    let ends = |l: &Letter| is_word(Some(l)) || l.0 == '\\';
                    let both = ends(&l[0]) && ends(&l[1]);
                    both && (l[0].1 ^ l[1].1) & WORDS != 0
                })
            };
            loose |= meet(&was[row]) || want.get(row).is_some_and(meet);
            let mut now = rows(&d);
            let why = format!("{why}now\n{}\n", d.text());
            while now.len() > want.len() {
                // An empty line that keeps a rule from being a mark for the text above it.
                let is_blank = |r: &Row| r.kind == "text" && r.letters.is_empty();
                let room = (1..now.len()).filter(|i| is_blank(&now[i - 1]) && is_mark(&now[*i]));
                let room = room.min_by_key(|i| i.abs_diff(row + 2));
                now.remove(room.unwrap_or_else(|| panic!("{why}{want:?}")) - 1);
            }
            assert_eq!(now.len(), want.len(), "{why}{want:?}");
            for (i, (a, b)) in now.iter().zip(&want).enumerate() {
                let heading = b.kind.starts_with("heading");
                let trimmed = |l: &[Letter]| {
                    let n = l.iter().take_while(|l| heading && l.0 == ' ').count();
                    l[n..].to_vec()
                };
                let (x, y) = (trimmed(&a.letters), trimmed(&b.letters));
                let same =
                    |x: &[Letter], y: &[Letter]| same_letters(x, y, loose && i.abs_diff(row) < 2);
                let same = same(&x, &y) || same(&without_edges(&x), &without_edges(&y));
                assert!(
                    a.kind == b.kind && same,
                    "{why}line {i}: {a:?}\nwanted {b:?}"
                );
            }
            check_shown(&d, &why);
            let fresh = Document::with_syntax(&d.text(), SYNTAX);
            assert_eq!(rows(&fresh), rows(&d), "{why}");
            // The lines that the key was not for have the bytes that they had.
            let (old, new): (Vec<_>, _) = (text.lines().collect(), d.text());
            let new: Vec<_> = new.lines().collect();
            // A letter is for its own line, and Backspace and Delete can be for the one beside it too. The numbers of a
            // list go on, and a fence typed in a block changes those of the block.
            let is_number = |r: &Row| r.kind == "number";
            if kind != "code" && !was.iter().any(is_number) {
                let beside = usize::from(key >= 6);
                let is_text = |l: &&&str| !l.trim().is_empty();
                let above = &old[..caret.line.saturating_sub(beside)];
                let below = old.get(caret.line + beside + 1..).unwrap_or(&[]);
                let below: Vec<_> = below.iter().filter(is_text).collect();
                let filled: Vec<_> = new.iter().filter(is_text).collect();
                assert!(new.starts_with(above) && filled.ends_with(&below), "{why}");
                assert!(new.len() <= old.len() + 2, "{why}");
            }
            let mut undone = d.clone();
            if d.text() != text {
                undone.undo();
                assert_eq!(undone.text(), text, "{why}undone");
            }
        }
        while d.can_undo() {
            d.undo();
        }
        assert_eq!(d.text(), start, "seed {seed}");
    }
    let all = [typed, taken, joined];
    assert!(all.iter().all(|n| *n > rounds / 20), "{all:?}");
}

/// Everything else at once: selections, Enter, pasting, buttons, undo. Fewer promises, for any key: no sign on show, the
/// same when read again, and undo to the byte.
#[test]
fn no_key_leaves_a_sign() {
    for seed in seeds(2500) {
        let mut dice = Dice(seed.wrapping_mul(0xD6E8_FEB8_6659_FD93) | 1);
        let start = some_note(seed, &mut dice);
        let mut d = Document::with_syntax(&start, SYNTAX);
        for step in 0..12 {
            let len = d.text().len();
            if dice.roll(2) == 0 {
                let at = dice.roll(len + 1);
                let to = (at + dice.roll(25)).min(len);
                let anchor = (dice.roll(3) > 0).then(|| d.pos(at));
                d.select(anchor, d.pos(to));
            }
            let (text, selected) = (d.text(), d.selection());
            let selects = selected.is_some();
            let seen: usize = rows(&d).iter().map(|r| r.letters.len()).sum();
            let had_table = has_table(&d);
            d.end_undo_run();
            let key = dice.roll(9);
            let mut more = 0;
            match key {
                0 | 1 => {
                    more = 1;
                    press(&mut d, Action::Edit(Edit::Insert(dice.pick(TYPED))));
                }
                2 => press(&mut d, Action::Edit(Edit::Enter)),
                3 => press(&mut d, Action::Edit(Edit::Backspace)),
                4 => press(&mut d, Action::Edit(Edit::Delete)),
                5 => {
                    let new = [dice.pick(WORDS_IN_NOTES), dice.pick(WORDS_IN_NOTES)];
                    let new = new.join(dice.pick(&["", "\n", "\n- "]));
                    let end = dice.pick(&["", "", "!"]);
                    let new = new + end;
                    more = new.len();
                    press(&mut d, Action::Edit(Edit::Paste(new.into())));
                }
                6 => press(&mut d, Action::Format(dice.pick(&Command::ALL))),
                7 => press(&mut d, Action::Undo),
                _ => press(&mut d, Action::Redo),
            }
            let why = format!(
                "seed {seed}, step {step}, key {key}, {selected:?} in\n{text:?}\nnow\n{:?}\n",
                d.text()
            );
            check_shown(&d, &why);
            if !had_table {
                assert_eq!(pictures(&d), 0, "{why}");
            }
            let now = rows(&d);
            assert_eq!(
                rows(&Document::with_syntax(&d.text(), SYNTAX)),
                now,
                "{why}"
            );
            // The lines of a table have their marks on show.
            let blank_name = text.contains("[[") && (text.contains("| ") || text.contains(" ]]"));
            if key < 6 && !selects && !blank_name && !had_table && !has_table(&d) {
                // Enter can put a space before the text of a heading into its start, and Backspace brings it back.
                let spaces = now.iter().filter(|r| r.kind.starts_with("heading")).count();
                let count: usize = now.iter().map(|r| r.letters.len()).sum();
                assert!(
                    count <= seen + more + spaces && count + 9 > seen,
                    "{why}{seen} {count}"
                );
            }
            if key < 6 && d.text() != text {
                let mut undone = d.clone();
                undone.undo();
                if undone.text() != text {
                    undone.undo();
                }
                if key > 1 {
                    assert_eq!(undone.text(), text, "{why}");
                }
            }
        }
        while d.can_undo() {
            d.undo();
        }
        assert_eq!(d.text(), start, "seed {seed}");
    }
}

/// Looking at a text, all of it and in every way, changes nothing.
#[test]
fn moving_changes_no_byte() {
    for seed in 1..=300 {
        let mut dice = Dice(seed * 0x9E37_79B9 + 1);
        let start = some_note(seed, &mut dice);
        let mut d = Document::with_syntax(&start, SYNTAX);
        let mut last = Pos::default();
        for turn in 0..400 {
            press(&mut d, Action::Move(Motion::Right));
            assert!(
                d.caret() >= last,
                "seed {seed}: Right went back in\n{start}"
            );
            if d.caret() == last && turn > 0 {
                break;
            }
            last = d.caret();
        }
        press(&mut d, Action::Move(Motion::DocumentEnd));
        assert!(
            last.line == d.caret().line,
            "seed {seed}: Right got stuck at {last:?} in\n{start}"
        );
        for _ in 0..400 {
            press(&mut d, Action::Move(Motion::Left));
            assert!(d.caret() <= last, "seed {seed}: Left went on in\n{start}");
            last = d.caret();
        }
        for m in [
            Motion::Down,
            Motion::End,
            Motion::Up,
            Motion::Home,
            Motion::WordRight,
            Motion::WordLeft,
        ] {
            for _ in 0..4 {
                press(&mut d, Action::Move(m));
                press(&mut d, Action::SelectWord);
                press(&mut d, Action::ClearSelection);
            }
        }
        assert_eq!(d.text(), start);
        assert!(!d.can_undo());
    }
}
