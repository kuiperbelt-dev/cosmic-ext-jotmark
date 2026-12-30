//! Any command on any selection of a varied text, twice, and undone. The seeds are fixed.

use markdown_text::{
    Action, Command, Document, LineKind, Plain, Pos, Reveal, Style, Syntax, cells, show, show_part,
};

const NOTE: &str = include_str!("varied.md");

const SYNTAX: Syntax = Syntax {
    note_links: true,
    tags: true,
    embed: Some(|l| (l.starts_with("![") && l.ends_with(')')).then_some(5.0)),
};

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % sides
    }

    fn place(&mut self, d: &Document) -> Pos {
        d.pos(self.roll(d.text().len() + 1))
    }
}

const LOOKS: [Command; 4] = [
    Command::Bold,
    Command::Italic,
    Command::Strikethrough,
    Command::Code,
];

/// What a reader sees of each line, without the spaces at its start.
fn seen(d: &Document) -> Vec<String> {
    let line = |l: &markdown_text::Line| match l.kind() {
        LineKind::TableHead | LineKind::TableRow => cells(l.text())
            .into_iter()
            .map(|c| show_part(l.text(), c, Style::default(), d.syntax()).text)
            .map(|t| format!("{}|", t.trim()))
            .collect(),
        // An item with a picture is one line of text; without its bullet the app draws it.
        LineKind::Embed { .. } => {
            let all = 0..l.text().len();
            show_part(l.text(), all, Style::default(), d.syntax()).text
        }
        LineKind::Code => l.text().trim_start().to_string(),
        LineKind::Fence | LineKind::Rule => l.text().to_string(),
        _ => show(l, Reveal::Hidden, d.syntax())
            .text
            .trim_start()
            .to_string(),
    };
    d.lines().iter().map(line).collect()
}

fn kinds(d: &Document) -> Vec<LineKind> {
    d.lines().iter().map(|l| l.kind()).collect()
}

const PATHS: &str = "A C:\\a\\.b (*c*) and \\\\nas\\_d\\(e) #ff0000 x\\_y [D:\\_f](u) z\n";

/// The text with signs strewn into it.
fn strewn(dice: &mut Dice) -> String {
    let mut text = NOTE.to_string();
    if dice.roll(2) == 0 {
        text.insert_str(0, PATHS);
    }
    if dice.roll(3) == 0 {
        text = text.replace('\n', "\r\n");
    }
    for _ in 0..dice.roll(12) {
        let scraps = [
            "*", "**", "_", "`", "~~", "==", "[", "](u)", "\\", " ", "\n", "- ", "[[", "|", "<",
            "&amp;",
        ];
        let mut at = dice.roll(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        text.insert_str(at, scraps[dice.roll(scraps.len())]);
    }
    text
}

#[track_caller]
fn same_lines(a: &[String], b: &[String], why: &str) {
    assert_eq!(a.len(), b.len(), "{why}");
    for (a, b) in a.iter().zip(b) {
        assert_eq!(a, b, "{why}");
    }
}

#[test]
fn any_command_on_any_selection_twice_and_back() {
    let mut shape = Plain::default();
    let (mut asked, mut stayed, mut tables) = (0, 0, 0);
    let rounds = std::env::var("ROUNDS").map_or(3000u64, |r| r.parse().expect("a number"));
    for seed in 1..=rounds {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let start = strewn(&mut dice);
        // Written anew, a return at the end of marks stands behind them, and at the end of a line it is one of the line's.
        if ["\r`", "\r*", "\r_", "\r~", "\r="]
            .iter()
            .any(|r| start.contains(r))
        {
            continue;
        }
        let mut d = Document::with_syntax(&start, SYNTAX);
        // Every other text in each of the two views.
        d.set_signs_at_caret(seed % 2 == 0);
        for step in 0..6 {
            let caret = dice.place(&d);
            let near = d.pos(d.offset(caret) + dice.roll(30));
            let anchor = [None, Some(near), Some(near), Some(dice.place(&d))][dice.roll(4)];
            d.select(anchor, caret);
            let command = Command::TEXT[dice.roll(Command::TEXT.len())];
            let why = format!("seed {seed}, step {step}, {command:?}, {:?}", d.selection());
            let mut before = (d.text(), d.caret(), d.selection());
            for turn in 0..2 {
                let (was, looked, kind) = (d.formats(), seen(&d), kinds(&d));
                let (undoable, was_lines) = (d.can_undo(), d.lines().len());
                d.perform(Action::Format(command), &mut shape);
                // Text over a rule or below a table gets an empty line between them.
                let more = d.lines().len() - was_lines;
                let now = d.formats();
                let new = d.text();
                let lines = before.0.lines().zip(new.lines());
                let other: Vec<_> = lines.filter(|(a, b)| a != b).collect();
                let why = format!("{why}, turn {turn}\n{other:#?}");
                let fresh = Document::with_syntax(&d.text(), SYNTAX);
                assert_eq!(kinds(&d), kinds(&fresh), "{why}");
                // Lines whose cells did not fit the row of dashes can fit it now, and are a table then.
                let heads =
                    |all: &[LineKind]| all.iter().filter(|k| **k == LineKind::TableHead).count();
                if heads(&kinds(&d)) > heads(&kind) {
                    tables += 1;
                    d.undo();
                    assert_eq!(d.text(), before.0, "{why}");
                    break;
                }
                if !was.can(command) {
                    assert!(d.text() == before.0, "{why}");
                }
                if LOOKS.contains(&command) {
                    same_lines(&looked, &seen(&d), &why);
                    assert_eq!(kinds(&d), kind, "{why}");
                    if was.can(command) {
                        asked += 1;
                        stayed += usize::from(was.is_on(command) == now.is_on(command));
                    }
                } else if command != Command::Link {
                    let on = matches!(command, Command::Indent | Command::Outdent);
                    // A line below a table can become a row of it, and then its bars are none of its letters.
                    let rows =
                        |all: &[LineKind]| all.iter().filter(|k| **k == LineKind::TableRow).count();
                    let has_row = rows(&kinds(&d)) != rows(&kind);
                    let bars = |l: String| {
                        // With its bars it shows its other signs too.
                        let signs = |c| "| ".contains(c) || (has_row && "*_~=`".contains(c));
                        l.replace(signs, "")
                    };
                    let lines = |all: Vec<String>| -> Vec<String> {
                        let all = all.into_iter().map(bars);
                        all.filter(|l| more == 0 || !l.is_empty()).collect()
                    };
                    let is_rule = |k: &&LineKind| matches!(k, LineKind::Rule | LineKind::TableRule);
                    let dashes = looked.iter().filter(|l| l.contains("---")).count();
                    let places = dashes + kind.iter().filter(is_rule).count();
                    assert!(more <= places, "{why}");
                    same_lines(&lines(looked), &lines(seen(&d)), &why);
                    let same = was.is_on(command) == now.is_on(command);
                    assert!(on || !was.can(command) || !same, "{why}");
                }
                if d.text() == before.0 {
                    assert_eq!(d.can_undo(), undoable, "{why}");
                    continue;
                }
                // One step back and on again.
                let after = (d.text(), d.caret(), d.selection());
                d.undo();
                assert_eq!((d.text(), d.caret(), d.selection()), before, "{why}");
                d.redo();
                assert_eq!((d.text(), d.caret(), d.selection()), after, "{why}");
                before = after;
            }
        }
        while d.can_undo() {
            d.undo();
        }
        assert_eq!(d.text(), start, "seed {seed}");
    }
    assert!(tables * 100 < rounds, "{tables} tables in {rounds}");
    // Some looks have no Markdown, such as a slanted part of a word in an address. A table is
    // selected as a whole, and one cell with such a part keeps the look from being on.
    assert!(stayed * 17 < asked, "{stayed} of {asked} did nothing");
}
