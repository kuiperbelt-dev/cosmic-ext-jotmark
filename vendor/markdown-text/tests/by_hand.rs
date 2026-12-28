//! Markdown typed by hand in the formatted view: what becomes a format, when, and what never does.

use markdown_text::{Action, Document, Edit, Motion, Plain, Syntax};

const SYNTAX: Syntax = Syntax {
    note_links: true,
    tags: true,
    embed: None,
};

fn press(d: &mut Document, action: Action) {
    d.perform(action, &mut Plain::default());
}

/// Types letters. A new line is Enter, `⌫` Backspace, `←` Left.
fn typed(d: &mut Document, text: &str) {
    for c in text.chars() {
        press(
            d,
            match c {
                '\n' => Action::Edit(Edit::Enter),
                '⌫' => Action::Edit(Edit::Backspace),
                '←' => Action::Move(Motion::Left),
                c => Action::Edit(Edit::Insert(c)),
            },
        );
    }
}

fn seen(d: &Document) -> String {
    let lines = 0..d.lines().len();
    lines
        .map(|l| d.shown(l).text)
        .collect::<Vec<_>>()
        .join("\n")
}

fn open(marked: &str) -> Document {
    let at = marked.find('‸').expect("a caret");
    let mut d = Document::with_syntax(&marked.replace('‸', ""), SYNTAX);
    d.move_to(d.pos(at));
    d
}

/// What typing gives in the file, with the caret, and what is seen.
#[track_caller]
fn gives(start: &str, text: &str, file: &str, shows: &str) {
    let mut d = open(start);
    typed(&mut d, text);
    let mut now = d.text();
    now.insert(d.offset(d.caret()), '‸');
    assert_eq!(
        (now.as_str(), seen(&d).as_str()),
        (file, shows),
        "{text:?} in {start:?}"
    );
}

#[test]
fn marks_around_words_become_a_format_with_the_last_sign() {
    for (text, shows) in [
        ("**word**", "word"),
        ("*word*", "word"),
        ("_word_", "word"),
        ("***word***", "word"),
        ("~~word~~", "word"),
        ("==word==", "word"),
        ("`word`", "word"),
        ("__two words__", "two words"),
        ("[words](https://x.org)", "words"),
    ] {
        gives("‸", text, &format!("{text}‸"), shows);
        gives(
            "see ‸ now",
            text,
            &format!("see {text}‸ now"),
            &format!("see {shows} now"),
        );
        gives("- ‸", text, &format!("- {text}‸"), shows);
    }
}

#[test]
fn what_comes_after_is_plain() {
    gives("‸", "**word** and", "**word** and‸", "word and");
    gives("‸", "a *b* c", "a *b* c‸", "a b c");
    gives("‸", "`a` b", "`a` b‸", "a b");
    gives("‸", "**a** **b**", "**a** **b**‸", "a b");
    gives("‸", "**a *b* c**", "**a *b* c**‸", "a b c");
}

#[test]
fn until_the_last_sign_they_are_characters() {
    let mut d = open("‸");
    for (c, shows) in ["*", "*", "a", "b", "*"]
        .iter()
        .zip(["*", "**", "**a", "**ab", "**ab*"])
    {
        typed(&mut d, c);
        assert_eq!(seen(&d), shows);
    }
    typed(&mut d, "*");
    assert_eq!((seen(&d).as_str(), d.text().as_str()), ("ab", "**ab**"));
}

#[test]
fn one_undo_gives_the_signs_back_as_characters_for_good() {
    for (text, before, shows) in [
        ("**word**", r"\*\*word\*\*", "**word**"),
        ("*word*", r"\*word\*", "*word*"),
        ("`word`", r"\`word\`", "`word`"),
        ("# ", r"\# ", "# "),
        ("- ", r"\- ", "- "),
        ("1. ", r"1\. ", "1. "),
        ("> ", r"\> ", "> "),
    ] {
        let mut d = open("‸");
        typed(&mut d, text);
        let done = d.text();
        assert_ne!(seen(&d), shows, "{text}");
        d.undo();
        assert_eq!(seen(&d), shows);
        let file = d.text();
        // Both ways to write it are fine as long as it is read as text.
        assert_eq!(
            seen(&Document::with_syntax(&file, SYNTAX)),
            shows,
            "{before}"
        );
        typed(&mut d, "x y");
        assert_eq!(seen(&d), format!("{shows}x y"), "{text}");
        d.undo();
        d.undo();
        assert_eq!(d.text(), "", "{text}");
        d.redo();
        assert_eq!(d.text(), file);
        typed(&mut d, "z⌫");
        assert_eq!(seen(&d), shows);
        let mut d = open("‸");
        typed(&mut d, text);
        d.undo();
        d.redo();
        assert_eq!(d.text(), done, "{text}");
    }
}

#[test]
fn signs_that_are_no_marks_stay() {
    for text in [
        "5 * 3",
        "5 * 3 * 2",
        "2*3*4",
        "snake_case_name",
        "a ** b **",
        "**word*",
        "a* b*",
        "*a*b",
        "don`t can`t",
        "x == y == z",
        "#tag",
        "1.5 kg",
        "[a] (b)",
        "[](b)",
        "C:\\dir\\file",
        "-5",
    ] {
        let mut d = open("‸");
        typed(&mut d, text);
        let shows = if text == "*a*b" { "ab" } else { text };
        assert_eq!(seen(&d), shows, "{text}");
    }
}

#[test]
fn a_sign_that_was_there_is_never_a_partner() {
    // From the note, and from before the caret was in another line.
    gives("a *b‸", "*", "a *b\\*‸", "a *b*");
    let mut d = open("‸\nx");
    typed(&mut d, "a *b");
    d.move_to(d.pos(d.text().len()));
    d.move_to(d.pos(4));
    typed(&mut d, "*");
    assert_eq!(seen(&d), "a *b*\nx");
    // Within the line the caret may move.
    let mut d = open("‸");
    typed(&mut d, "a *bd←c");
    press(&mut d, Action::Move(Motion::End));
    typed(&mut d, "*");
    assert_eq!((seen(&d).as_str(), d.text().as_str()), ("a bcd", "a *bcd*"));
}

#[test]
fn starts_of_lines() {
    for (typed_, kind) in [
        ("# ", "# "),
        ("### ", "### "),
        ("- ", "- "),
        ("* ", "* "),
        ("+ ", "+ "),
        ("1. ", "1. "),
        ("1) ", "1) "),
        ("> ", "> "),
    ] {
        gives("‸", &format!("{typed_}a"), &format!("{kind}a‸"), "a");
        gives("‸a", typed_, &format!("{kind}‸a"), "a");
    }
    gives("‸", "- [ ] a", "- [ ] a‸", "a");
    gives("‸", "- [x] a", "- [x] a‸", "a");
    gives("- a\n‸", "7. b", "- a\n7. b‸", "a\nb");
    // Not within a line, and not in an item, which is one already.
    gives("‸*a* b", "+ ", "+ ‸*a* b", "a b");
    gives("*‸a* b", "+ ", "+ *‸a* b", "a b");
    gives("a‸", " # b", "a # b‸", "a # b");
    gives("- ‸", "# b", "- \\# b‸", "# b");
}

#[test]
fn blocks_with_enter() {
    gives("‸", "```\nx", "```\nx‸\n```", "\nx\n");
    gives("‸", "```sh\nx", "```sh\nx‸\n```", "\nx\n");
    gives("‸", "---\nx", "---\nx‸", "\nx");
    gives("a\n‸\nb", "```\nx", "a\n```\nx‸\n```\nb", "a\n\nx\n\nb");
}

#[test]
fn links_to_notes() {
    gives("‸", "[[Plan]] x", "[[Plan]] x‸", "Plan x");
    gives("‸", "[[Plan|our plan]]", "[[Plan|our plan]]‸", "our plan");
    let mut d = open("‸");
    typed(&mut d, "[[Pl");
    assert_eq!(seen(&d), "[[Pl");
}

#[test]
fn a_whole_note_as_a_person_types_it() {
    let mut d = open("‸");
    typed(
        &mut d,
        "# Lake trip\nWe go on **Friday**, *not* Saturday.\n- tent\n[x] stove\n\n\n> call `Ann`\nsee [map](https://x.org) 2*3",
    );
    assert_eq!(
        d.text(),
        "# Lake trip\nWe go on **Friday**, *not* Saturday.\n- tent\n- [x] stove\n\n> call `Ann`\nsee [map](https://x.org) 2*3"
    );
}

#[test]
fn an_address_can_have_round_brackets_in_pairs() {
    let typed = "[a](http://x.y/a_(b))";
    gives("‸", typed, "[a](http://x.y/a_(b))‸", "a");
    gives("‸", "[a](u(b)", "[a](u(b)‸", "[a](u(b)");
}
