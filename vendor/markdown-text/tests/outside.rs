//! Texts that another device or program has changed in ways that are hard to compare: repeated and empty lines, lines
//! moved about, letters of several bytes.

use markdown_text::{Action, Document, Edit, Plain, Pos, Syntax};

struct Dice(u64);

impl Dice {
    fn new(seed: u64) -> Self {
        Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.roll(from.len())]
    }
}

fn takes_over(old: &str, new: &str) {
    let mut d = Document::new(old);
    d.change_from_outside(new);
    assert_eq!(d.text(), new, "from {old:?}");
}

/// Every text of up to four from three parts, each turned into every other.
#[test]
fn every_short_text_turns_into_every_other() {
    for parts in [["a ", "b ", "c "], ["a\n", "b\n", "\n"]] {
        let mut all = vec![String::new()];
        let mut from = 0;
        for _ in 0..4 {
            let to = all.len();
            for i in from..to {
                for p in parts {
                    all.push(format!("{}{p}", all[i]));
                }
            }
            from = to;
        }
        assert_eq!(all.len(), 121);
        for a in &all {
            for b in &all {
                takes_over(a, b);
            }
        }
    }
}

const LINES: [&str; 11] = [
    "",
    "",
    "",
    "- [ ] milk",
    "- [ ] eggs",
    "- [x] rope",
    "# Trip",
    "Call Sam on Friday about the boat.",
    "The lake is cold in May.",
    "- [ ] tent",
    "---",
];

/// Takes pieces out, puts pieces in, and moves pieces.
fn change(dice: &mut Dice, all: &mut Vec<&str>, new: &[&'static str], times: usize) {
    for _ in 0..times {
        let i = dice.roll(all.len());
        match dice.roll(3) {
            0 => drop(all.remove(i)),
            1 => all.insert(i, dice.pick(new)),
            _ => {
                let one = all.remove(i);
                all.insert(dice.roll(all.len() + 1), one);
            }
        }
    }
}

#[test]
fn whole_lines_changed_elsewhere() {
    let mut dice = Dice::new(1);
    for round in 0..12_000 {
        let mut lines: Vec<&str> = (0..20).map(|_| dice.pick(&LINES)).collect();
        let old = lines.join("\n") + "\n";
        change(&mut dice, &mut lines, &LINES, 1 + round % 5);
        takes_over(&old, &(lines.join("\n") + "\n"));
    }
}

#[test]
fn words_changed_elsewhere() {
    const WORDS: [&str; 12] = [
        "the ", "tent ", "and ", "to ", "Paul ", "é ", "milk ", "日本 ", "a ", "\n", "**two** ",
        "lake, ",
    ];
    let mut dice = Dice::new(2);
    for round in 0..12_000 {
        let mut words: Vec<&str> = (0..60).map(|_| dice.pick(&WORDS)).collect();
        let old = words.concat();
        change(&mut dice, &mut words, &WORDS, 1 + round % 10);
        takes_over(&old, &words.concat());
    }
}

/// Edits here and any text from there, in turns: undoing and redoing everything gives the last text back.
#[test]
fn any_text_from_outside_between_edits() {
    const BITS: [&str; 12] = [
        "é",
        "日本",
        "\r\n",
        "\n",
        "a ",
        "👨‍👩‍👧",
        "\r",
        "- [ ] x\n",
        "**b**",
        "\0",
        "ש",
        "e\u{301}",
    ];
    for seed in 1..1500 {
        let mut dice = Dice::new(seed);
        let make = |dice: &mut Dice, n: usize| (0..n).map(|_| dice.pick(&BITS)).collect::<String>();
        let mut d = Document::with_syntax(
            &make(&mut dice, 12),
            Syntax {
                note_links: true,
                tags: true,
                embed: None,
            },
        );
        // Every other text in each of the two views.
        d.set_signs_at_caret(seed % 2 == 0);
        for _ in 0..30 {
            let text = d.text();
            let place = |dice: &mut Dice| {
                let mut p = dice.roll(text.len() + 1);
                while !text.is_char_boundary(p) {
                    p -= 1;
                }
                p
            };
            let (p, q) = (place(&mut dice), place(&mut dice));
            match dice.roll(6) {
                0 | 1 => {
                    d.select(d.pos(p), d.pos(q));
                    d.insert(dice.pick(&BITS));
                }
                2 => {
                    d.move_to(d.pos(p));
                    d.perform(Action::Edit(Edit::Backspace), &mut Plain::default());
                }
                3 if dice.roll(2) == 0 => d.undo(),
                3 => d.redo(),
                _ => {
                    let new = if dice.roll(6) == 0 {
                        make(&mut dice, 10)
                    } else {
                        let end = q.clamp(p, text.len());
                        format!("{}{}{}", &text[..p], make(&mut dice, 2), &text[end..])
                    };
                    d.change_from_outside(&new);
                    assert_eq!(d.text(), new, "seed {seed}");
                }
            }
        }
        d.move_to(d.end());
        d.insert("end");
        let end = d.text();
        while d.can_undo() {
            d.undo();
        }
        while d.can_redo() {
            d.redo();
        }
        assert_eq!(d.text(), end, "seed {seed}");
    }
}

/// Edits here on even lines and there on odd ones: undoing all of them leaves the first text with their changes.
#[test]
fn undo_takes_back_only_what_was_done_here() {
    const COUNT: usize = 12;
    for seed in 1..400 {
        let mut dice = Dice::new(seed);
        let start: Vec<String> = (0..COUNT)
            .map(|i| format!("line{i} é{i} **w{i}** end{i}"))
            .collect();
        let (mut ours, mut theirs) = (start.clone(), start.clone());
        let both = |ours: &[String], theirs: &[String]| {
            let line = |i: usize| {
                if i.is_multiple_of(2) {
                    &ours[i]
                } else {
                    &theirs[i]
                }
            };
            (0..COUNT)
                .map(|i| line(i).as_str())
                .collect::<Vec<_>>()
                .join("\n")
        };
        let mut d = Document::new(&start.join("\n"));
        for n in 0..40 {
            let line = dice.roll(COUNT / 2) * 2;
            if dice.roll(3) > 0 {
                let len = d.lines()[line].text().len();
                let from = dice.roll(len + 1);
                let to = (from + dice.roll(5)).min(len);
                d.select(Pos::new(line, from), Pos::new(line, to));
                if dice.roll(2) == 0 && d.selection().is_some() {
                    d.perform(Action::Edit(Edit::Delete), &mut Plain::default());
                } else {
                    d.insert("ü X");
                }
                ours[line] = d.lines()[line].text().to_string();
            } else {
                theirs[line + 1].push_str(&format!(" t{n}"));
                let text = both(&ours, &theirs);
                d.change_from_outside(&text);
                assert_eq!(d.text(), text, "seed {seed}");
            }
        }
        let end = d.text();
        while d.can_undo() {
            d.undo();
        }
        assert_eq!(d.text(), both(&start, &theirs), "seed {seed}");
        while d.can_redo() {
            d.redo();
        }
        assert_eq!(d.text(), end, "seed {seed}");
    }
}

/// While its address is typed, a sync must not close it and hide what is being written.
#[test]
fn a_link_that_is_open_as_text_stays_so() {
    let open = |d: &Document| d.shown(d.caret().line).text;
    let mut d = Document::new("one\nsee [a](u) now");
    d.move_to(Pos::new(1, 5));
    d.perform(Action::ShowAddress, &mut Plain::default());
    d.move_to(Pos::new(1, 5));
    assert_eq!(open(&d), "see [a](u) now");
    for (text, caret) in [
        ("zero\none\nsee [a](u) now", Pos::new(2, 5)),
        ("zero\none\nyou see [a](u) now", Pos::new(2, 9)),
    ] {
        assert!(d.change_from_outside(text));
        assert_eq!(
            (d.caret(), open(&d)),
            (caret, text.lines().last().unwrap().to_string())
        );
    }
    // The link itself is gone.
    d.change_from_outside("zero\none\nyou see now");
    assert_eq!(open(&d), "you see now");
}
