//! Lines that become one, and what goes across the edges of marks. `‸` is the caret and `⟨` `⟩` stand around a
//! selection.

mod common;

use std::sync::Arc;

use common::signs;
use markdown_text::{
    Action, Command, Document, Edit, LinkMarks, Motion, Piece, PieceKind, Plain, Pos, Reveal,
    Syntax, show,
};

const SYNTAX: Syntax = Syntax {
    note_links: true,
    tags: true,
    embed: None,
};

fn open(marked: &str) -> Document {
    let clean = marked.replace(['‸', '⟨', '⟩'], "");
    let mut d = signs(Document::with_syntax(&clean, SYNTAX));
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

const ENTER: Action = Action::Edit(Edit::Enter);
const BACK: Action = Action::Edit(Edit::Backspace);
const DELETE: Action = Action::Edit(Edit::Delete);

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
        return assert!(!d.can_undo());
    }
    does(&mut d, Action::Undo);
    assert_eq!((d.text(), d.caret(), d.selection()), was);
    assert!(!d.can_undo());
}

const SPLIT: &[&str] = &[
    "a **big‸ tent** z",
    "a **big ‸tent** z",
    "**b‸ig**",
    "**big‸**",
    "**‸big**",
    "a *b‸c* d",
    "a _b‸c_ d",
    "a __b‸c__ d",
    "~~b‸c~~",
    "~~b ‸c~~",
    "==b‸c==",
    "`b‸c`",
    "`b ‸c` d",
    "**a *b‸c* d**",
    "**a *b‸* d**",
    "a [b‸c](https://x.org \"t\") d",
    "a [b ‸c](https://x.org) d",
    "**a [b‸c](u) d**",
    "[a **b‸c**](u)",
    "a [[Plan#Cost|our p‸lan]] b",
    "**[[Pl‸an]]**",
    "[[Plan|Pl‸an]]",
    "# **a‸b**",
    "> **a‸b** c",
    "**a** ‸**b**",
    "**2\\*3‸ \\* 4**",
    "a #ta‸g b",
    "- **a** ‸**b**",
    "1. **a‸b**",
    "- [x] **a ‸b** c",
    "plain‸ words",
];

/// Backspace right after Enter, or Delete at the end of the line before, is as if nothing had been.
#[test]
fn enter_is_taken_back_byte_for_byte() {
    for before in SPLIT {
        for ending in ["\n", "\r\n"] {
            let before = format!("first{ending}{before}{ending}last");
            let mut d = open(&before);
            does(&mut d, ENTER);
            let mut e = d.clone();
            does(&mut d, BACK);
            // An item loses its bullet first.
            let steps = if d.text() == before.replace('‸', "") {
                2
            } else {
                3
            };
            if steps == 3 {
                does(&mut d, BACK);
            }
            assert_eq!(marked(&d), before);
            does(&mut e, Action::Move(Motion::Up));
            does(&mut e, Action::Move(Motion::End));
            does(&mut e, DELETE);
            assert_eq!(marked(&e), before);
            for (mut d, steps) in [(d, steps), (e, 2)] {
                (0..steps).for_each(|_| does(&mut d, Action::Undo));
                assert_eq!(marked(&d), before);
                assert!(!d.can_undo());
            }
        }
    }
}

/// The halves become one whenever they stand so, not only right after Enter.
#[test]
fn halves_become_one_at_any_time() {
    for (first, second, whole) in [
        ("a **big**", "**tent** z", "a **big‸tent** z"),
        ("[[Plan]]", "[[Plan]] x", "[[Plan]]‸[[Plan]] x"),
        ("a **big** ", "**tent** z", "a **big ‸tent** z"),
        ("a **big**", " **tent** z", "a **big‸ tent** z"),
        ("*b*", "*c*", "*b‸c*"),
        ("_b_", "_c_", "_b‸c_"),
        ("~~b~~", "~~c~~", "~~b‸c~~"),
        ("==b== ", "==c==", "==b ‸c=="),
        ("`b`", "`c`", "`b‸c`"),
        ("**a *b***", "***c* d**", "**a *b‸c* d**"),
        ("a [b](u \"t\")", "[c](u \"t\") d", "a [b‸c](u \"t\") d"),
        ("**a [b](u)**", "**[c](u) d**", "**a [b‸c](u) d**"),
        ("[[Plan|our p]]", "[[Plan|lan]]", "[[Plan|our p‸lan]]"),
        ("[[Plan|Pl]]", "[[Plan|an]] x", "[[Pl‸an]] x"),
        // What is not the same stays what it is.
        ("[b](u)", "[c](v)", "[b](u)‸[c](v)"),
        ("[[Plan]]", "[[Home]]", "[[Plan]]‸[[Home]]"),
        ("[[Plan|a]]", "[[Home|b]]", "[[Plan|a]]‸[[Home|b]]"),
        ("**b**", "c", "**b**‸c"),
        ("b", "**c**", "b‸**c**"),
        ("**b**", "~~c~~", "**b**‸~~c~~"),
        ("***a***", "**b** c", "**a‸b** c"),
        ("**a**", "", "**a**‸"),
        ("a", "b", "a‸b"),
        ("# **a**", "**b**", "# **a‸b**"),
        ("- **a**", "**b**", "- **a‸b**"),
    ] {
        // The caret before and within the marks at both sides.
        let inner = second.len() - second.trim_start_matches(['*', '_', '~', '=', '`']).len();
        for at in [0, inner] {
            let before = format!("{first}\n{}‸{}", &second[..at], &second[at..]);
            gives(&before, BACK, whole);
        }
        let inner = first.trim_end_matches(['*', '_', '~', '=', '`']).len();
        for at in [first.len(), inner] {
            let before = format!("{}‸{}\n{second}", &first[..at], &first[at..]);
            gives(&before, DELETE, whole);
        }
    }
}

#[test]
fn slanted_text_that_would_end_within_a_word_is_plain() {
    // Markdown has no way to say it, and the signs would be on the screen.
    gives("*a*\n‸b c", BACK, "a‸b c");
    gives("a\n‸*b* c", BACK, "a‸b c");
    gives("x *a*\n‸ b", BACK, "x *a*‸ b");
}

#[test]
fn a_bullet_goes_before_the_lines_become_one() {
    gives("- **a**\n- **‸b**", BACK, "- **a**\n**‸b**");
    gives("- **a**\n**‸b**", BACK, "- **a‸b**");
    gives("# **‸b**", BACK, "**‸b**");
    // Delete takes both at once.
    gives("- **a‸**\n- **b**", DELETE, "- **a‸b**");
    gives("1. a‸\n2. b\n3. c", DELETE, "1. a‸b\n2. c");
    gives("- [ ] a‸\n- [x] b", DELETE, "- [ ] a‸b");
    gives("a‸\n## b", DELETE, "a‸b");
    gives("‸\n- b", DELETE, "‸- b");
    // At the first and the last letter of all there is nothing to take.
    gives("**‸b**", BACK, "**‸b**");
    gives("**b‸**", DELETE, "**b‸**");
}

#[test]
fn code_and_tables_are_joined_as_text() {
    gives("```\n**a**\n‸**b**\n```", BACK, "```\n**a**‸**b**\n```");
    gives("| a |\n|---|\n‸**b**", BACK, "| a |\n|---|‸**b**");
    let mut d = open("**a**\n‸**b**");
    d.set_as_text(true);
    does(&mut d, BACK);
    assert_eq!(marked(&d), "**a**‸**b**");
    let mut d = open("- a\n- ‸b");
    d.set_as_text(true);
    does(&mut d, BACK);
    assert_eq!(marked(&d), "- a\n-‸b");
}

#[test]
fn no_signs_are_left_where_a_selection_has_one_end_in_a_mark() {
    gives("B⟨ush **bi⟩g bread** now", DELETE, "B‸**g bread** now");
    gives("a **big br⟨ead** no⟩w", BACK, "a **big br‸**w");
    gives("**a⟨b** c **d⟩e** f", DELETE, "**a‸e** f");
    gives("**a⟨b** c ~~d⟩e~~ f", DELETE, "**a‸**~~e~~ f");
    gives("**a *b⟨c* d⟩e**", DELETE, "**a b‸e**");
    gives("x⟨y\n**b⟩c** d", DELETE, "x‸**c** d");
    gives("**x⟨y**\nb⟩c d", DELETE, "**x‸**c d");
    gives("- x **a⟨b**\n- c⟩d", DELETE, "- x **a‸**d");
    gives("a ⟨b `c⟩d`", DELETE, "a ‸`d`");
    gives("a⟨b [li⟩nk](u) *c*", DELETE, "a‸[nk](u) *c*");
    gives("a⟨b **x [li⟩nk](u) y** c", DELETE, "a‸**[nk](u) y** c");
    gives("a⟨b **x [[Pl⟩an]] y** c", DELETE, "a‸**[[Plan|an]] y** c");
    gives(
        "| a⟨b **c⟩d** | e |\n|---|---|",
        DELETE,
        "| a‸**d** | e |\n|---|---|",
    );
    // Slanted text cannot begin within a word.
    gives("a⟨b *c⟩d* e", DELETE, "a‸d e");
    gives("a ⟨b *c⟩d* e", DELETE, "a ‸*d* e");
    // Only signs are selected, which are on show here.
    gives("a ⟨**⟩b** c", DELETE, "a ‸b** c");
    let x = Action::Edit(Edit::Insert('x'));
    gives("B⟨ush **bi⟩g bread** now", x.clone(), "Bx‸**g bread** now");
    gives("a **big br⟨ead** no⟩w", x, "a **big brx‸**w");
    let paste = Action::Edit(Edit::Paste(Arc::new("x y".into())));
    gives("a **big br⟨ead** no⟩w", paste, "a **big brx y‸**w");
    gives("B⟨ush **bi⟩g bread** now", ENTER, "B\n‸**g bread** now");
}

#[test]
fn marks_that_meet_when_a_word_goes_become_one() {
    gives("**a**⟨ b ⟩**c** d", DELETE, "**a‸c** d");
    gives("**a**⟨\nb⟩**c** d", DELETE, "**a‸c** d");
    gives("**a**x‸**c**", BACK, "**a‸c**");
    gives("**a**⟨ b ⟩~~c~~", DELETE, "**a**‸~~c~~");
    // What is typed over it stands between them.
    gives(
        "**a**⟨ b ⟩**c**",
        Action::Edit(Edit::Insert('x')),
        "**a**x‸**c**",
    );
}

#[test]
fn typing_over_such_a_selection_is_one_step_with_what_follows() {
    let mut d = open("B⟨ush **bi⟩g bread** now");
    for c in "xyz".chars() {
        does(&mut d, Action::Edit(Edit::Insert(c)));
    }
    assert_eq!(marked(&d), "Bxyz‸**g bread** now");
    does(&mut d, Action::Undo);
    assert_eq!(d.text(), "Bush **big bread** now");
    assert!(!d.can_undo());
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

const PARTS: &[&str] = &[
    "word ",
    "a",
    " ",
    "**bold** ",
    "**big** ",
    "*it* ",
    "~~s t~~",
    " ==h i== ",
    "`co de` ",
    "**a *b c* d**",
    "[li nk](https://x.org)",
    "[**b** c](u)",
    "[[Plan]]",
    "[[Home|our home]] ",
    "#tag ",
    "2*3 ",
    "a_b_c ",
    "\\* ",
    "日本 ",
];

/// A line without signs that run into each other.
fn line(dice: &mut Dice) -> String {
    let start = ["", "", "", "- ", "1. ", "- [ ] ", "# ", "> "][dice.roll(8)];
    let parts = (0..1 + dice.roll(5)).map(|_| PARTS[dice.roll(PARTS.len())]);
    parts.fold(start.to_string(), |l, p| {
        let space = if l.ends_with('*') && p.starts_with('*') {
            " "
        } else {
            ""
        };
        l + space + p
    })
}

/// What is seen of a text with nothing open.
fn seen(d: &Document) -> String {
    let lines = d.lines().iter();
    let all: Vec<String> = lines
        .map(|l| show(l, Reveal::Hidden, d.syntax()).text)
        .collect();
    all.join("\n")
}

/// Any selection of any marks: what is deleted is what was seen to be selected, and no sign comes to light.
#[test]
fn any_selection_goes_without_a_sign_left() {
    // More of them with `ROUNDS=200000`.
    let more = std::env::var("ROUNDS").ok().and_then(|n| n.parse().ok());
    for seed in 1..=more.unwrap_or(20_000u64) {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let lines: Vec<String> = (0..1 + dice.roll(3)).map(|_| line(&mut dice)).collect();
        let text = lines.join("\n");
        let mut d = signs(Document::with_syntax(&text, SYNTAX));
        let mut places = [0, 1].map(|_| d.pos(dice.roll(text.len() + 1)));
        places.sort();
        // Between the letters that are seen, and not among the signs or in front of a line's text.
        let shown = |p: Pos| show(&d.lines()[p.line], Reveal::Hidden, d.syntax());
        let fits = |p: Pos| {
            let s = shown(p);
            let at = s.to_shown(p.col);
            p.col >= d.lines()[p.line].prefix()
                && [s.to_source(at, true), s.to_source(at, false)].contains(&p.col)
        };
        if places[0] == places[1] || !places.iter().all(|p| fits(*p)) {
            continue;
        }
        let [a, b] = places;
        let prefix = d.lines()[a.line].prefix();
        // From the first letter of an item into other lines its bullet goes too.
        if a.line < b.line && a.col == prefix {
            continue;
        }
        let cut = |p: Pos| {
            let s = shown(p);
            let at = s.to_shown(p.col);
            (s.text[..at].to_string(), s.text[at..].to_string())
        };
        // Only with an end in a mark that the other is not in: a space that goes from before a sign, or stays behind
        // it, has that sign on show.
        let around = [a, b].map(|p| innermost(&d.pieces(p.line), p.col, 0));
        let edge = |p: Pos| {
            let line = &d.lines()[p.line];
            let words = show(line, Reveal::Hidden, d.syntax());
            let at = words.to_shown(p.col);
            words.to_source(at, true) != words.to_source(at, false)
        };
        let is_outside = |i: usize, p: Pos| around[i] == 0 || edge(p);
        if (is_outside(0, a) && is_outside(1, b)) || (a.line == b.line && around[0] == around[1]) {
            continue;
        }
        // Signs that are on show go alone.
        if a.line == b.line && cut(a) == cut(b) {
            continue;
        }
        let mut want: Vec<String> = seen(&d).split('\n').map(str::to_string).collect();
        let joined = cut(a).0 + &cut(b).1;
        want.splice(a.line..=b.line, [joined]);
        d.select(a, b);
        does(&mut d, DELETE);
        let why = format!(
            "seed {seed}: {text:?} from {a:?} to {b:?} is {:?}",
            d.text()
        );
        // A mark of a line without words is on show with the spaces beside it.
        let trimmed = |t: &str| {
            t.split('\n')
                .map(|l| l.trim().to_string())
                .collect::<Vec<_>>()
        };
        // What is left may be a heading or an item, as in any text.
        if d.lines()[a.line].prefix() != prefix {
            continue;
        }
        let is_sign = want[a.line].contains('*');
        let (mut got, mut want) = (seen(&d), want.join("\n"));
        if is_sign {
            // A sign that is text may be a mark beside what it comes to stand at.
            (got, want) = (got.replace('*', ""), want.replace('*', ""));
        }
        assert_eq!(trimmed(&got), trimmed(&want), "{why}");
        d.undo();
        assert_eq!(d.text(), text, "{why}");
    }
}

/// Where the text of the innermost mark around a place begins.
fn innermost(all: &[Piece], col: usize, outer: usize) -> usize {
    let found = all
        .iter()
        .find(|p| p.all().start < col && col < p.all().end);
    let is_word =
        |p: &&Piece| matches!(p.kind, PieceKind::Tag | PieceKind::Note | PieceKind::Escape);
    let found = found.filter(|p| !is_word(p));
    found.map_or(outer, |p| {
        let is_link = p.kind == PieceKind::Web;
        innermost(&p.inside, col, if is_link { outer } else { p.text.start })
    })
}

fn is_in_signs(all: &[Piece], col: usize) -> bool {
    let within = |r: &std::ops::Range<usize>| r.start < col && col < r.end;
    all.iter()
        .any(|p| within(&p.open) || within(&p.close) || is_in_signs(&p.inside, col))
}

/// Enter anywhere, and Backspace or Delete: the text of before, also after a move and back.
#[test]
fn enter_anywhere_is_taken_back() {
    let more = std::env::var("ROUNDS").ok().and_then(|n| n.parse().ok());
    for seed in 1..=more.unwrap_or(20_000u64) {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let text = line(&mut dice);
        let mut d = signs(Document::with_syntax(&text, SYNTAX));
        d.move_to(d.pos(dice.roll(text.len() + 1)));
        let (at, prefix) = (d.caret(), d.lines()[0].prefix());
        // An item has a bullet in the next line too, and an empty one ends.
        let is_item = matches!(d.lines()[0].kind(), markdown_text::LineKind::Item(_));
        if at.col < prefix || is_item || matches!(d.reveal(0), Reveal::At(_, LinkMarks::Of(_))) {
            continue;
        }
        does(&mut d, ENTER);
        let parted = d.text();
        if dice.roll(2) == 0 {
            does(&mut d, BACK);
        } else {
            let end = d.lines()[0].text().len();
            d.move_to(Pos::new(0, end));
            does(&mut d, DELETE);
        }
        let why = format!("seed {seed}: {at:?} in {text:?}, parted {parted:?}");
        assert_eq!(d.text(), text, "{why}");
        // With the caret among the signs of a mark, the halves have parts of signs.
        let whole = signs(Document::with_syntax(&text, SYNTAX));
        if is_in_signs(&whole.pieces(0), at.col) {
            continue;
        }
        // The second half may have a mark where the whole had none, within a word.
        let count = |all: &[Piece]| {
            let drawn = all.iter().filter(|p| p.kind != PieceKind::Escape);
            drawn.count()
        };
        let halves = signs(Document::with_syntax(&parted, SYNTAX));
        let of_halves = count(&halves.pieces(0)) + count(&halves.pieces(1));
        let within = |p: &Piece| p.all().start < at.col && at.col < p.all().end;
        let is_new = of_halves > count(&whole.pieces(0));
        let has_sign = seen(&whole).contains('*');
        if has_sign || (is_new && !whole.pieces(0).iter().any(within)) {
            continue;
        }
        // Read from a file the halves look like the whole when they are one again.
        let mut d = signs(Document::with_syntax(&parted, SYNTAX));
        d.move_to(Pos::new(1, 0));
        does(&mut d, BACK);
        assert_eq!(seen(&d), seen(&whole), "{why}, from a file");
    }
}

#[test]
fn a_look_that_waits_goes_with_the_line() {
    let mut d = open("**ab‸**");
    does(&mut d, ENTER);
    assert!(d.formats().is_on(Command::Bold));
    does(&mut d, BACK);
    does(&mut d, Action::Edit(Edit::Insert('x')));
    assert_eq!(marked(&d), "**abx‸**");
}

#[test]
fn a_link_of_a_space_stays_beside_what_is_typed() {
    let mut d = open("‸[ ](u)x");
    does(&mut d, Action::Format(Command::Italic));
    does(&mut d, Action::Edit(Edit::Insert('k')));
    assert_eq!(marked(&d), "*k‸*[ ](u)x");
}

#[test]
fn a_look_of_its_own_goes_before_the_first_letter_of_a_link() {
    for (text, new) in [
        ("a [[Plan|‸our]]", "a **k‸**[[Plan|our]]"),
        ("a [[‸Plan]]", "a **k‸**[[Plan]]"),
    ] {
        let mut d = open(text);
        does(&mut d, Action::Format(Command::Bold));
        does(&mut d, Action::Edit(Edit::Insert('k')));
        assert_eq!(marked(&d), new);
    }
}
