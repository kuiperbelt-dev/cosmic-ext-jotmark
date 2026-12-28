//! Random notes for the tests of the formatted view.

use std::fmt::Write as _;

use markdown_text::Syntax;

pub const SYNTAX: Syntax = Syntax {
    note_links: true,
    tags: true,
    embed: Some(|l| {
        (l.starts_with("![") && l.ends_with(')') && l.contains("](") && !l[2..].contains('['))
            .then_some(5.0)
    }),
};

/// The seeds of a random test. More of them with `ROUNDS=20000`, and others with `ROUNDS=20000..40000`.
pub fn seeds(count: u64) -> std::ops::Range<u64> {
    let number = |n: &str| n.parse::<u64>().expect("a number");
    match std::env::var("ROUNDS") {
        Ok(r) => match r.split_once("..") {
            Some((from, to)) => number(from).max(1)..number(to),
            None => 1..number(&r) + 1,
        },
        Err(_) => 1..count + 1,
    }
}

pub struct Dice(pub u64);

impl Dice {
    pub fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % sides
    }

    pub fn pick<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.roll(all.len())]
    }
}

/// What lines hold. Here and for others it is the same.
pub const WORDS_IN_NOTES: &[&str] = &[
    "a **big** tent",
    "*slanted* and __bold__",
    "~~gone~~ ==kept==",
    "see `code` here",
    "**bold *both* bold**",
    "[a site](https://x.org) and [**b** c](u)",
    r"5 \* 3 is not \*it\*",
    r"snake_case and 2\*3\*4",
    r"C:\dir\file",
    "plain words",
    "",
    "é 日本 שלום",
    "**a** **b**",
    "**a**b",
    "***x***",
    "a ~~**b** c~~ d",
    "#tag here",
    "**Note:** text",
    "[[Plan]] - the big one",
    "~~[[Note]]~~ and [[Home|at home]]",
    "**[[A]] b** [[C#d]]",
    "see http://x.y/z now",
    "https://x.org",
    "three ``` in a row",
    "`a``b` and ~~~",
    "x `` y",
];

/// Blocks of their own, with the lines that they need around them.
const BLOCKS: &[&str] = &[
    "```\nx = *1*\n# y\n```",
    "```\n~~~\nx\n```",
    "~~~sh\n```\ny\n~~~",
    "~~~\n\n~~~",
    "\n---",
    "***",
    "| a | *b* |\n|---|---|\n| 1 | 2 |\n",
    "![pic](p.png)",
    ">I think so",
    ">> deep",
];

/// Blocks that others read in another way from the start, or that make something else of a line beside them.
const ODD_BLOCKS: &[&str] = &[
    "-----",
    "-",
    "===",
    "=",
    "= x",
    "= ",
    "- - -",
    "Title\n===",
    "Title\n---",
    "Shopping\n-----\n- milk",
    "---\n---",
    "---\n\n---",
    "a\n---\n\n---",
    "> ---",
    "``two`` and ```three``` x",
    "| a |b|\n|---|---|\ny\n\n---",
];

const STARTS: &[&str] = &["", "", "", "# ", "- ", "- [ ] ", "1. ", "> "];

#[allow(dead_code, reason = "each test has its own kind of notes")]
pub fn note(dice: &mut Dice) -> String {
    note_of(dice, BLOCKS)
}

/// A note with lines of signs, headings with a line under them, and rules in a row.
#[allow(dead_code, reason = "each test has its own kind of notes")]
pub fn odd_note(dice: &mut Dice) -> String {
    let all = [BLOCKS, ODD_BLOCKS, ODD_BLOCKS].concat();
    note_of(dice, &all)
}

fn note_of(dice: &mut Dice, blocks: &[&'static str]) -> String {
    let mut out = String::new();
    for i in 0..1 + dice.roll(6) {
        if i > 0 {
            out.push('\n');
        }
        if dice.roll(3) == 0 {
            out.push_str(dice.pick(blocks));
        } else {
            write!(out, "{}{}", dice.pick(STARTS), dice.pick(WORDS_IN_NOTES)).expect("a string");
        }
    }
    out
}

/// Letters and signs to type.
pub const TYPED: &[char] = &[
    'x', 'y', 'e', ' ', ' ', '.', ',', '*', '_', '`', '~', '=', '#', '-', '[', ']', '(', ')', '>',
    '\\', '!', '1', '|', '<', '日', '+', '*', '&', ';', ':', '…',
];
