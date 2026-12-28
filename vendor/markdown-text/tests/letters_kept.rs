//! No letter and no sign that is typed or pasted in the formatted view is lost: afterward all that was on show is on show
//! still, and with it all that can be seen of what came. What can be seen of each pasted text is written here by hand.

mod random_notes;

use std::collections::BTreeMap;

use markdown_text::{Action, Document, Edit, Line, LineKind, Plain};

use random_notes::{Dice, SYNTAX, TYPED, note, odd_note, seeds};

/// Texts to paste, with what is seen of them.
const PASTED: &[(&str, &str)] = &[
    ("`", "`"),
    ("``", "``"),
    ("```", "```"),
    ("````", "````"),
    ("```js", "```js"),
    ("``` js", "``` js"),
    ("a ``` b", "a ``` b"),
    ("~", "~"),
    ("~~", "~~"),
    ("~~~", "~~~"),
    ("~~~~", "~~~~"),
    ("~~~ x", "~~~ x"),
    ("`a` ``", "a ``"),
    ("`a``b`", "a``b"),
    ("**a** ```", "a ```"),
    ("a [b] c", "a [b] c"),
    ("[", "["),
    ("]]", "]]"),
    ("*", "*"),
    ("2 * 3", "2 * 3"),
    ("a_b", "a_b"),
    ("==", "=="),
    ("a | b", "a | b"),
    (r"\*x\*", "*x*"),
    (r"C:\dir", r"C:\dir"),
    ("**big** *x*", "big x"),
    ("~~gone~~ y", "gone y"),
    ("see [a site](u) now", "see a site now"),
    ("one\ntwo ``", "one two ``"),
    ("é 日本", "é 日本"),
];

/// How often each letter and sign is on show. Tables, rules and code have all of theirs, and a fence none.
fn seen(d: &Document) -> BTreeMap<char, usize> {
    let mut out = BTreeMap::new();
    for (i, l) in d.lines().iter().enumerate() {
        if l.kind() == LineKind::Fence {
            continue;
        }
        let is_text = matches!(
            l.kind(),
            LineKind::Text | LineKind::Quote | LineKind::Item(_) | LineKind::Heading(_)
        );
        let text = if is_text {
            d.shown(i).text
        } else {
            l.text().to_string()
        };
        for c in text.chars().filter(|c| !c.is_whitespace()) {
            *out.entry(c).or_default() += 1;
        }
    }
    out
}

/// The first letter or sign that is on show less often than it has to be.
fn lost(now: &Document, want: &BTreeMap<char, usize>) -> Option<char> {
    let now = seen(now);
    let less = |(c, n): &(&char, &usize)| now.get(*c).copied().unwrap_or(0) < **n;
    want.iter().find(less).map(|(c, _)| *c)
}

#[test]
fn what_is_typed_or_pasted_is_on_show() {
    let collect = std::env::var("COLLECT").is_ok();
    let (mut count, mut found) = (0, Vec::new());
    for seed in seeds(4000) {
        let mut dice = Dice(seed.wrapping_mul(0xC2B2_AE3D_27D4_EB4F) | 1);
        let start = if seed % 2 == 0 {
            odd_note(&mut dice)
        } else {
            note(&mut dice)
        };
        let mut d = Document::with_syntax(&start, SYNTAX);
        for step in 0..12 {
            if step == 0 || dice.roll(3) == 0 {
                let at = dice.roll(d.text().len() + 1);
                d.move_to(d.pos(at));
            }
            let (edit, own) = if dice.roll(2) == 0 {
                let c = dice.pick(TYPED);
                (Edit::Insert(c), c.to_string())
            } else {
                let (text, own) = dice.pick(PASTED);
                (Edit::Paste(text.to_string().into()), own.to_string())
            };
            // The lines of a table are edited as they are written, with signs that are marks.
            let kind = d.lines()[d.caret().line].kind();
            if matches!(
                kind,
                LineKind::TableHead | LineKind::TableRow | LineKind::TableRule
            ) {
                continue;
            }
            let was = d.clone();
            let mut want = seen(&d);
            for c in own.chars().filter(|c| !c.is_whitespace()) {
                *want.entry(c).or_default() += 1;
            }
            d.perform(Action::Edit(edit.clone()), &mut Plain::default());
            count += 1;
            // One line that begins a block of code makes one in an empty line, and in the new one beside a rule or a block.
            let line = was.caret().line;
            let fences = |d: &Document| {
                let is_own = |l: &&Line| l.kind() == LineKind::Fence && l.text() == own;
                d.lines().iter().filter(is_own).count()
            };
            let old = &was.lines()[line];
            let is_line = old.text().is_empty()
                || matches!(
                    old.kind(),
                    LineKind::Rule | LineKind::Fence | LineKind::Embed { .. }
                );
            if is_line && fences(&d) > fences(&was) {
                continue;
            }
            // Where a sign made a format, one step back shows it as it was typed.
            let mut back = d.clone();
            back.undo();
            let Some(c) = lost(&d, &want).filter(|_| lost(&back, &want).is_some()) else {
                continue;
            };
            let why = format!(
                "{c:?} is lost: {:?}, caret {:?}, {edit:?}\n  {:?}  seed {seed} step {step}",
                was.text(),
                was.caret(),
                d.text()
            );
            assert!(collect, "{why}");
            found.push(why);
        }
    }
    found.sort_by_key(String::len);
    println!("{count} edits, {} at fault", found.len());
    found.iter().take(40).for_each(|f| println!("{f}"));
}
