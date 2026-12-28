//! Writing in the words of a link to a note. `‸` is the caret and `⟨` `⟩` stand around a selection.

mod common;

use std::sync::Arc;

use common::signs;
use markdown_text::{
    Action, Command, Document, Edit, Formatted, LinkMarks, Motion, Plain, Reveal, Syntax,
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

fn edit(d: &mut Document, edit: Edit) {
    does(d, Action::Edit(edit));
}

fn types(d: &mut Document, text: &str) {
    for c in text.chars() {
        edit(d, Edit::Insert(c));
    }
}

fn paste(text: &str) -> Edit {
    Edit::Paste(Arc::new(text.to_string()))
}

fn marked(d: &Document) -> String {
    let mut text = d.text();
    text.insert(d.offset(d.caret()), '‸');
    text
}

/// An edit gives a text, and one undo the text before.
#[track_caller]
fn gives(before: &str, e: Edit, after: &str) {
    let mut d = open(before);
    let (text, places) = (d.text(), (d.caret(), d.selection()));
    edit(&mut d, e);
    assert_eq!(marked(&d), after);
    does(&mut d, Action::Undo);
    assert_eq!((d.text(), (d.caret(), d.selection())), (text, places));
}

#[test]
fn every_way_to_write_in_a_link_keeps_the_name() {
    gives("a [[Plan‸]] b", Edit::Insert('s'), "a [[Plan|Plans‸]] b");
    gives("a [[P‸lan]] b", Edit::Insert('x'), "a [[Plan|Px‸lan]] b");
    gives("a [[‸Plan]] b", Edit::Insert('x'), "a [[Plan|x‸Plan]] b");
    gives("a [[Plan‸]] b", Edit::Backspace, "a [[Plan|Pla‸]] b");
    gives("a [[‸Plan]] b", Edit::Delete, "a [[Plan|‸lan]] b");
    gives("a [[P⟨la⟩n]] b", Edit::Insert('x'), "a [[Plan|Px‸n]] b");
    gives("a [[P⟨la⟩n]] b", Edit::Backspace, "a [[Plan|P‸n]] b");
    gives("a [[⟨Plan⟩]] b", Edit::Insert('x'), "a [[Plan|x‸]] b");
    gives(r"a [[Plan\|Pla‸]] b", Edit::Insert('n'), "a [[Plan‸]] b");
    gives("a [[P‸lan]] b", paste("our p"), "a [[Plan|Pour p‸lan]] b");
    gives("**[[P‸lan]]**", Edit::Insert('x'), "**[[Plan|Px‸lan]]**");
    // Over one edge of it, and over the edges of two.
    gives("⟨a [[Pl⟩an]] b", Edit::Delete, "‸[[Plan|an]] b");
    gives("a [[Pl⟨an]] b⟩", Edit::Delete, "a [[Plan|Pl‸]]");
    gives("a [[Pl⟨an]] b⟩", Edit::Insert('x'), "a [[Plan|Plx‸]]");
    gives(
        "[[Pl⟨an]] b [[Ho⟩me]]",
        Edit::Delete,
        "[[Plan|Pl‸]][[Home|me]]",
    );
    gives(
        "[[Pl⟨an]]\nb\n[[Ho⟩me]]",
        Edit::Delete,
        "[[Plan|Pl‸]][[Home|me]]",
    );
    // Formatted words are only words in there.
    let from = Formatted {
        html: b"<b>our</b> x".to_vec(),
        plain: "our x".into(),
    };
    let e = Edit::PasteFormatted(Arc::new(from));
    gives("[[Pl‸an]]", e, "[[Plan|Plour x‸an]]");
}

#[test]
fn a_look_that_waits_is_for_no_part_of_a_link_tag_or_address() {
    for (before, after) in [
        ("[[Pl‸an]]", "[[Plan|Plx‸an]]"),
        ("#ta‸g", "#tax‸g"),
        ("https://x.o‸rg", "https://x.ox‸rg"),
    ] {
        let mut d = open(before);
        does(&mut d, Action::Format(Command::Code));
        types(&mut d, "x");
        // A command at the caret may take the whole word instead, and then nothing waits.
        if !d.text().contains('`') {
            assert_eq!(marked(&d), after);
        }
    }
}

#[test]
fn the_heading_stays_with_the_name() {
    gives(
        "[[Plan#Cost‸]]",
        Edit::Insert('s'),
        "[[Plan#Cost|Plan#Costs‸]]",
    );
    gives("[[⟨Plan#Cost⟩]]", paste("money"), "[[Plan#Cost|money‸]]");
}

#[test]
fn words_that_are_there_change_alone() {
    gives("[[Plan|ou‸r]]", Edit::Insert('x'), "[[Plan|oux‸r]]");
    gives("[[Plan|our‸]]", paste("|b"), "[[Plan|our|b‸]]");
    gives("[[Pl‸an]]", Edit::Insert('|'), "[[Plan|Pl|‸an]]");
}

#[test]
fn letters_in_a_run_are_one_step() {
    let mut d = open("a [[Plan‸]] b");
    types(&mut d, "s now");
    assert_eq!(marked(&d), "a [[Plan|Plans now‸]] b");
    does(&mut d, Action::Undo);
    assert_eq!(marked(&d), "a [[Plan‸]] b");
    assert!(!d.can_undo());
    does(&mut d, Action::Redo);
    assert_eq!(marked(&d), "a [[Plan|Plans now‸]] b");
}

#[test]
fn an_emptied_link_goes_and_the_name_typed_again_stands_alone() {
    gives("a [[Plan|x‸]] b", Edit::Backspace, "a ‸ b");
    gives("a [[⟨Plan⟩]] b", Edit::Delete, "a ‸ b");
    let mut d = open("a [[Plan‸]] b");
    edit(&mut d, Edit::Backspace);
    types(&mut d, "n");
    assert_eq!(marked(&d), "a [[Plan‸]] b");
    types(&mut d, "s");
    assert_eq!(marked(&d), "a [[Plan|Plans‸]] b");
    gives("[[A#b|A#‸]]", Edit::Insert('b'), "[[A#b‸]]");
}

#[test]
fn signs_that_would_end_the_link_do_not_get_in() {
    let mut d = open("[[Pl‸an]]");
    types(&mut d, "[");
    assert_eq!((marked(&d).as_str(), d.can_undo()), ("[[Pl‸an]]", false));
    let mut d = open("[[P⟨la⟩n]]");
    types(&mut d, "]");
    assert_eq!((d.text().as_str(), d.can_undo()), ("[[Plan]]", false));
    gives("[[Pl‸an]]", paste("a [b] c"), "[[Plan|Pla b c‸an]]");
    gives("x ` [[Pl‸an]]", paste("a`b"), "x ` [[Plan|Plab‸an]]");
    gives("[[Pl‸an]]", paste("a`b"), "[[Plan|Pla`b‸an]]");
}

#[test]
fn a_link_that_is_text_is_written_as_text() {
    let raw = |d: &mut Document| {
        types(d, "x");
        d.text()
    };
    let mut d = open("[[Pa‸ln]]");
    d.set_as_text(true);
    assert_eq!(raw(&mut d), "[[Paxln]]");
    let mut d = open("[[Pa‸ln]]");
    d.set_links_as_text(true);
    assert_eq!(raw(&mut d), "[[Paxln]]");
    let mut d = open("[[Pa‸ln]]");
    does(&mut d, Action::ShowAddress);
    assert_eq!(raw(&mut d), "[[Paxln]]");
    let mut d = open("| [[Pa‸ln]] |\n|---|");
    assert_eq!(raw(&mut d), "| [[Paxln]] |\n|---|");
}

#[test]
fn a_name_that_is_still_written_is_no_words_for_a_link() {
    // By hand, between brackets that are there already.
    let mut d = open("a [[‸]] b");
    types(&mut d, "Plan");
    assert_eq!(marked(&d), "a [[Plan‸]] b");
    // Left and come back to, it is a link.
    does(&mut d, Action::Move(markdown_text::Motion::DocumentEnd));
    assert_eq!(d.reveal(0), Reveal::At(12, LinkMarks::Hidden));
    d.move_to(markdown_text::Pos::new(0, 8));
    types(&mut d, "s");
    assert_eq!(marked(&d), "a [[Plan|Plans‸]] b");
    // With the list of names of an app.
    let mut d = open("a [[Pl‸]] b");
    d.set_completing_note(true);
    types(&mut d, "an");
    assert_eq!(marked(&d), "a [[Plan‸]] b");
    d.set_completing_note(false);
    types(&mut d, "s");
    assert_eq!(marked(&d), "a [[Plan|Plans‸]] b");
}

#[test]
fn a_link_does_not_go_into_the_words_of_another() {
    gives("[[Pl‸]] b", paste("x [b](u)"), "[[Pl]]x [b](u)‸ b");
    gives("[a‸](u) b", paste("[[N]]"), "[a](u)[[N]]‸ b");
    gives("[‸a](u) b", paste("[[N]]"), "[[N]]‸[a](u) b");
    gives("[⟨a⟩](u) b", paste("[c](v)"), "[c](v)‸ b");
    gives("[[Pl‸an]]", paste("[[N]]"), "[[Plan|PlN‸an]]");
    gives("[[Pl‸an]]", paste("x\ny"), "[[Plan|Pl]]x\ny‸[[Plan|an]]");
}

/// A link to a note typed by hand, with no brackets there before.
#[test]
fn a_name_typed_by_hand_is_put_right_as_a_name() {
    let left = || Action::Move(Motion::Left);
    let mut d = open("a ‸ b");
    types(&mut d, "[[Paln]]");
    does(&mut d, left());
    edit(&mut d, Edit::Backspace);
    assert_eq!(marked(&d), "a [[Pa‸n]] b");
    edit(&mut d, Edit::Backspace);
    types(&mut d, "la");
    assert_eq!(marked(&d), "a [[Pla‸n]] b");
    // Right behind the last bracket it is still being written, and so it is with an undo in between.
    does(&mut d, Action::Undo);
    assert_eq!(marked(&d), "a [[P‸n]] b");
    types(&mut d, "la");
    does(&mut d, Action::Move(Motion::Right));
    edit(&mut d, Edit::Backspace);
    types(&mut d, "n");
    assert_eq!(marked(&d), "a [[Plan‸]] b");
    // The caret has left it, by itself or with another letter.
    does(&mut d, Action::Move(Motion::End));
    does(&mut d, left());
    does(&mut d, left());
    edit(&mut d, Edit::Backspace);
    assert_eq!(marked(&d), "a [[Plan|Pla‸]] b");

    let mut d = open("‸");
    types(&mut d, "**[[Paln]].");
    (0..2).for_each(|_| does(&mut d, left()));
    edit(&mut d, Edit::Backspace);
    assert_eq!(marked(&d), "**[[Paln|Pa‸n]].");
    // Words of its own stay what is written.
    let mut d = open("‸");
    types(&mut d, "[[Plan|uor]]");
    does(&mut d, left());
    edit(&mut d, Edit::Backspace);
    assert_eq!(marked(&d), "[[Plan|u‸r]]");
    // One that was there is a link with a name, also beside what is typed.
    let mut d = open("[[Plan]]‸");
    types(&mut d, "]");
    edit(&mut d, Edit::Backspace);
    edit(&mut d, Edit::Backspace);
    assert_eq!(marked(&d), "[[Plan|Pla‸]]");
    // A change from elsewhere before it moves it along.
    let mut d = open("a‸");
    types(&mut d, "[[Paln]]");
    d.change_from_outside("xyz a[[Paln]]");
    does(&mut d, left());
    edit(&mut d, Edit::Backspace);
    assert_eq!(marked(&d), "xyz a[[Pa‸n]]");
}

/// The start of a line may change while the caret is in a link.
#[test]
fn a_link_stays_open_or_a_name_when_something_comes_before_it() {
    let mut d = open("‸");
    types(&mut d, "a [[Paln]]");
    does(&mut d, Action::Move(Motion::Left));
    does(&mut d, Action::Format(Command::BulletList));
    edit(&mut d, Edit::Backspace);
    assert_eq!(marked(&d), "- a [[Pa‸n]]");

    let mut d = open("1. a [b‸](u)");
    does(&mut d, Action::ShowAddress);
    assert_eq!(d.reveal(0), Reveal::At(7, LinkMarks::Of(5)));
    does(&mut d, Action::Format(Command::Quote));
    assert_eq!(marked(&d), "> a [b‸](u)");
    assert_eq!(d.reveal(0), Reveal::At(6, LinkMarks::Of(4)));
}
