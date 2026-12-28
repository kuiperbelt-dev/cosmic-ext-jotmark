//! Enter within marks and links. `‸` is the caret and `⟨` `⟩` stand around a selection.

mod common;

use common::signs;
use markdown_text::{Action, Command, Document, Edit, Plain, Syntax};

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
    let (caret, from, to) = (at('‸'), at('⟨'), at('⟩'));
    match (caret, from, to) {
        (Some(c), ..) => d.move_to(c),
        (_, Some(a), Some(b)) => d.select(a, b),
        _ => panic!("no caret in {marked}"),
    }
    d
}

fn does(d: &mut Document, action: Action) {
    d.perform(action, &mut Plain::default());
}

fn types(d: &mut Document, text: &str) {
    for c in text.chars() {
        let edit = if c == '\n' {
            Edit::Enter
        } else {
            Edit::Insert(c)
        };
        does(d, Action::Edit(edit));
    }
}

fn marked(d: &Document) -> String {
    let mut text = d.text();
    text.insert(d.offset(d.caret()), '‸');
    text
}

/// Enter gives a text, `x` after it another one, and Enter is one step of undo.
#[track_caller]
fn enter(before: &str, after: &str, typed: &str) {
    let mut d = open(before);
    let (text, selection, caret) = (d.text(), d.selection(), d.caret());
    types(&mut d, "\n");
    assert_eq!(marked(&d), after);
    let mut e = d.clone();
    types(&mut e, "x");
    assert_eq!(marked(&e), typed);
    does(&mut d, Action::Undo);
    assert_eq!(
        (d.text(), d.selection(), d.caret()),
        (text, selection, caret)
    );
    assert!(!d.can_undo());
}

#[test]
fn marks_are_closed_and_opened_again() {
    enter("**Lake‸**", "**Lake**\n‸", "**Lake**\n**x‸**");
    enter("**La‸ke** z", "**La**\n**‸ke** z", "**La**\n**x‸ke** z");
    enter("a *b‸c* d", "a *b*\n*‸c* d", "a *b*\n*x‸c* d");
    enter("a _b‸c_ d", "a _b_\n_‸c_ d", "a _b_\n_x‸c_ d");
    enter("~~b‸c~~", "~~b~~\n~~‸c~~", "~~b~~\n~~x‸c~~");
    enter("==b‸c==", "==b==\n==‸c==", "==b==\n==x‸c==");
    enter("`b‸*`", "`b`\n`‸*`", "`b`\n`x‸*`");
    enter(
        "**a *b‸c* d**",
        "**a *b***\n***‸c* d**",
        "**a *b***\n***x‸c* d**",
    );
    enter("- **a‸b**", "- **a**\n- **‸b**", "- **a**\n- **x‸b**");
    enter(
        "- [x] **ab‸**",
        "- [x] **ab**\n- [ ] ‸",
        "- [x] **ab**\n- [ ] **x‸**",
    );
    enter("# **a‸b**", "# **a**\n**‸b**", "# **a**\n**x‸b**");
    enter(
        "**a**\r\n**b‸c**",
        "**a**\r\n**b**\r\n**‸c**",
        "**a**\r\n**b**\r\n**x‸c**",
    );
}

#[test]
fn no_signs_are_left_behind() {
    // At the start all of it moves down.
    enter("a **‸bc**", "a \n**‸bc**", "a \n**x‸bc**");
    enter("**bc‸** d", "**bc**\n‸ d", "**bc**\n**x‸** d");
    // Marks have no space at their inner side.
    enter("**a ‸b**", "**a** \n**‸b**", "**a** \n**x‸b**");
    enter("**a‸ b**", "**a**\n‸ **b**", "**a**\n**x‸** **b**");
    enter("a **⟨b⟩** c", "a \n‸ c", "a \nx‸ c");
    enter("**a⟨b⟩c**", "**a**\n**‸c**", "**a**\n**x‸c**");
}

#[test]
fn outside_of_marks_and_among_their_signs_it_is_a_new_line() {
    enter("‸**b**", "\n‸**b**", "\nx‸**b**");
    enter("**b**‸", "**b**\n‸", "**b**\nx‸");
    enter("*‸*b**", "*\n‸*b**", "*\nx‸*b**");
    enter("a ** b‸ c", "a ** b\n‸ c", "a ** b\nx‸ c");
    let mut d = open("**a‸b**");
    d.set_as_text(true);
    types(&mut d, "\nx");
    assert_eq!(d.text(), "**a\nxb**");
}

#[test]
fn both_halves_of_a_link_lead_to_the_same() {
    enter(
        "a [b‸c](u \"t\") d",
        "a [b](u \"t\")\n‸[c](u \"t\") d",
        "a [b](u \"t\")\nx‸[c](u \"t\") d",
    );
    enter(
        "**a [b‸c](u) d**",
        "**a [b](u)**\n**‸[c](u) d**",
        "**a [b](u)**\n**x‸[c](u) d**",
    );
    enter(
        "[a **b‸c**](u)",
        "[a **b**](u)\n‸[**c**](u)",
        "[a **b**](u)\n**x‸[c](u)**",
    );
    enter("- [bc‸](u)", "- [bc](u)\n- ‸", "- [bc](u)\n- x‸");
    enter(
        "[[Plan#Cost|our p‸lan]]",
        "[[Plan#Cost|our p]]\n‸[[Plan#Cost|lan]]",
        "[[Plan#Cost|our p]]\nx‸[[Plan#Cost|lan]]",
    );
    enter(
        "**[[Pl‸an]]**",
        "**[[Plan|Pl]]**\n**‸[[Plan|an]]**",
        "**[[Plan|Pl]]**\n**x‸[[Plan|an]]**",
    );
    // Open as text it is text.
    let mut d = open("[b‸c](u)");
    does(&mut d, Action::ShowAddress);
    types(&mut d, "\n");
    assert_eq!(d.text(), "[b\nc](u)");
}

#[test]
fn a_look_that_was_asked_for_goes_on_over_lines() {
    let mut d = open("‸");
    does(&mut d, Action::Format(Command::Bold));
    types(&mut d, "\n");
    assert_eq!(d.text(), "\n");
    assert!(d.formats().is_on(Command::Bold));
    types(&mut d, "Shopping for the lake\n");
    assert_eq!(d.text(), "\n**Shopping for the lake**\n");
    types(&mut d, "\nmilk");
    assert_eq!(d.text(), "\n**Shopping for the lake**\n\n**milk**");
    // Off again at the end of the line.
    does(&mut d, Action::Format(Command::Bold));
    types(&mut d, "\nand");
    assert_eq!(d.text(), "\n**Shopping for the lake**\n\n**milk**\nand");
}

/// Marks around nothing would be signs on the screen.
#[test]
fn the_last_letter_takes_its_marks_along_and_the_next_one_has_them_again() {
    let mut d = open("a **b‸** c");
    does(&mut d, Action::Edit(Edit::Backspace));
    assert_eq!(marked(&d), "a ‸ c");
    assert!(d.formats().is_on(Command::Bold));
    types(&mut d, "x");
    assert_eq!(marked(&d), "a **x‸** c");
    does(&mut d, Action::Undo);
    does(&mut d, Action::Undo);
    assert_eq!(d.text(), "a **b** c");
    let mut d = open("a **[*‸b*](u)** c");
    does(&mut d, Action::Edit(Edit::Delete));
    assert_eq!(marked(&d), "a ‸ c");
    // A sign that is on show goes alone, and so does all else in a text without drawing.
    let mut d = open("a **b‸** c");
    does(&mut d, Action::Edit(Edit::Delete));
    assert_eq!(marked(&d), "a **b‸* c");
    let mut d = open("a **b‸** c");
    d.set_as_text(true);
    does(&mut d, Action::Edit(Edit::Backspace));
    assert_eq!(marked(&d), "a **‸** c");
}

/// Signs and letters that are text within a mark are still that when they stand beside the signs of its halves.
#[test]
fn a_half_is_read_as_what_it_was() {
    enter("**b‸***", "**b**\n**‸\\***", "**b**\n**x‸\\***");
    enter("***‸a**", "**\\***\n**‸a**", "**\\***\n**x‸a**");
    // A lone # is no tag, and the letters behind it are none.
    enter("_#‸t_", "_#_\n_‸t_", "_#_\n_x‸t_");
}
