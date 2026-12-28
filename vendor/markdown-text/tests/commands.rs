//! Each command on written-out texts. `|` is the caret and `<` `>` stand around a selection, the caret at its `>`.

mod common;

use common::signs;
use markdown_text::{Action, Command, Document, Edit, Motion, Plain, Pos, Syntax};

const SYNTAX: Syntax = Syntax {
    note_links: true,
    tags: true,
    embed: None,
};

const CARET: char = '\u{e000}';
const FROM: char = '\u{e001}';
const TO: char = '\u{e002}';

/// `‸` is the caret, `⟨` and `⟩` the selection.
fn open(marked: &str) -> Document {
    let marked = marked
        .replace('‸', &CARET.to_string())
        .replace('⟨', &FROM.to_string())
        .replace('⟩', &TO.to_string());
    let clean: String = marked
        .chars()
        .filter(|c| ![CARET, FROM, TO].contains(c))
        .collect();
    let mut d = signs(Document::with_syntax(&clean, SYNTAX));
    let at = |c: char| {
        let before = &marked[..marked.find(c)?];
        let before: String = before
            .chars()
            .filter(|c| ![CARET, FROM, TO].contains(c))
            .collect();
        Some(d.pos(before.len()))
    };
    let (caret, from, to) = (at(CARET), at(FROM), at(TO));
    match (caret, from, to) {
        (Some(c), None, None) => d.move_to(c),
        (None, Some(a), Some(b)) => d.select(a, b),
        _ => panic!("no caret in {marked}"),
    }
    d
}

fn marked(d: &Document) -> String {
    let mut text = d.text();
    match d.selection() {
        Some((a, b)) => {
            text.insert(d.offset(b), '⟩');
            text.insert(d.offset(a), '⟨');
        }
        None => text.insert(d.offset(d.caret()), '‸'),
    }
    text
}

fn does(d: &mut Document, action: Action) {
    d.perform(action, &mut Plain::default());
}

/// The command gives what is expected, and one undo gives the text and the places back.
#[track_caller]
fn gives(command: Command, before: &str, after: &str) {
    let mut d = open(before);
    does(&mut d, Action::Format(command));
    assert_eq!(marked(&d), after);
    if d.can_undo() {
        does(&mut d, Action::Undo);
    }
    assert_eq!(marked(&d), before);
    assert!(!d.can_undo());
}

#[track_caller]
fn there_and_back(command: Command, before: &str, after: &str) {
    assert!(!open(before).formats().is_on(command));
    assert!(open(after).formats().is_on(command));
    gives(command, before, after);
    gives(command, after, before);
}

#[test]
fn the_selected_words_get_a_look_and_lose_it() {
    there_and_back(Command::Bold, "a ⟨big⟩ day", "a **⟨big⟩** day");
    there_and_back(Command::Italic, "a ⟨big⟩ day", "a *⟨big⟩* day");
    there_and_back(Command::Strikethrough, "a ⟨big⟩ day", "a ~~⟨big⟩~~ day");
    there_and_back(Command::Code, "a ⟨big⟩ day", "a `⟨big⟩` day");
    there_and_back(Command::Bold, "# a ⟨big⟩ day", "# a **⟨big⟩** day");
    there_and_back(
        Command::Bold,
        "| a | ⟨b⟩ |\n|-|-|",
        "| a | **⟨b⟩** |\n|-|-|",
    );
}

#[test]
fn the_marks_can_be_in_the_selection() {
    gives(Command::Bold, "a ⟨**big**⟩ day", "a ⟨big⟩ day");
    gives(Command::Bold, "⟨a **big** day⟩", "**⟨a big day⟩**");
    gives(Command::Italic, "a ⟨**big**⟩ day", "a ***⟨big⟩*** day");
}

#[test]
fn a_part_of_a_look_is_taken_off() {
    gives(Command::Bold, "**one ⟨two⟩ six**", "**one** ⟨two⟩ **six**");
    gives(Command::Bold, "**one ⟨two six⟩**", "**one** ⟨two six⟩");
    // A selection over both gets it where it was missing.
    gives(Command::Bold, "**one ⟨two** six⟩ x", "**one ⟨two six⟩** x");
}

#[test]
fn spaces_at_the_ends_of_a_selection_get_no_marks() {
    let mut d = open("a⟨ big ⟩day");
    does(&mut d, Action::Format(Command::Bold));
    assert_eq!(d.text(), "a **big** day");
    assert!(d.formats().is_on(Command::Bold));
    does(&mut d, Action::Format(Command::Bold));
    assert_eq!(d.text(), "a big day");
}

#[test]
fn slanted_letters_in_a_word_take_all_of_it() {
    gives(Command::Italic, "un⟨believ⟩able", "*un⟨believ⟩able*");
}

#[test]
fn at_a_caret_the_word_around_it_is_changed() {
    there_and_back(Command::Bold, "a b‸ig day", "a **b‸ig** day");
    gives(Command::Code, "a b‸ig day", "a `b‸ig` day");
}

#[test]
fn at_a_caret_outside_of_a_word_the_next_letters_get_the_look() {
    let mut d = open("a ‸");
    does(&mut d, Action::Format(Command::Bold));
    assert_eq!(marked(&d), "a ‸");
    assert!(d.formats().is_on(Command::Bold) && !d.can_undo());
    does(&mut d, Action::Edit(Edit::Insert('b')));
    does(&mut d, Action::Edit(Edit::Insert('c')));
    assert_eq!(marked(&d), "a **bc‸**");
    // Off again: what comes is plain.
    does(&mut d, Action::Format(Command::Bold));
    assert!(!d.formats().is_on(Command::Bold));
    for c in " so".chars() {
        does(&mut d, Action::Edit(Edit::Insert(c)));
    }
    assert_eq!(marked(&d), "a **bc** so‸");
    does(&mut d, Action::Undo);
    assert_eq!(marked(&d), "a **bc‸**");
    does(&mut d, Action::Undo);
    assert_eq!(marked(&d), "a ‸");
}

#[test]
fn a_space_first_waits_for_the_letter() {
    let mut d = open("a‸");
    does(&mut d, Action::Format(Command::Italic));
    for c in " b c".chars() {
        does(&mut d, Action::Edit(Edit::Insert(c)));
    }
    assert_eq!(marked(&d), "a *b c‸*");
}

#[test]
fn a_look_that_was_asked_for_is_gone_when_the_caret_moves() {
    let mut d = open("a ‸b");
    does(&mut d, Action::Format(Command::Bold));
    does(&mut d, Action::Move(Motion::Left));
    does(&mut d, Action::Move(Motion::Right));
    assert!(!d.formats().is_on(Command::Bold));
    does(&mut d, Action::Edit(Edit::Insert('x')));
    assert_eq!(d.text(), "a xb");
}

#[test]
fn several_lines_get_their_marks_each() {
    let text = "- on⟨e\n\n# two\n```\ncode\n```\nth⟩ree";
    gives(
        Command::Bold,
        text,
        "- on**⟨e**\n\n# **two**\n```\ncode\n```\n**th⟩**ree",
    );
}

#[test]
fn a_link_needs_an_address_so_the_command_alone_writes_none() {
    for (at, label) in [
        ("see ⟨the page⟩ now", "the page"),
        ("see ⟨**it**⟩ now", "it"),
        ("the pa‸ge", "page"),
        ("so ‸", ""),
        ("a ⟨b ⟩c", "b"),
    ] {
        gives(Command::Link, at, at);
        let d = open(at);
        assert!(d.formats().can(Command::Link));
        let link = d.link_to_edit().expect("a link can be made");
        assert_eq!((link.label.as_str(), link.address.as_str()), (label, ""));
    }
}

#[test]
fn a_link_is_taken_off_and_leaves_its_words() {
    gives(
        Command::Link,
        "see [the ‸**page**](u) now",
        "see the ‸**page** now",
    );
    gives(
        Command::Link,
        "see [⟨the page⟩](u) now",
        "see ⟨the page⟩ now",
    );
}

#[test]
fn a_link_cannot_be_made_everywhere() {
    for at in [
        "[[No‸te]]",
        "#ho‸me",
        "⟨a\nb⟩",
        "```\nco‸de\n```",
        "`a ⟨b⟩ c`",
        "a ⟨[[N]]⟩",
        "⟨https://x.org/a_b⟩",
    ] {
        assert!(!open(at).formats().can(Command::Link), "{at}");
        gives(Command::Link, at, at);
    }
    assert!(open("| ‸a |\n|-|").formats().can(Command::Link));
}

#[test]
fn lines_become_another_kind() {
    there_and_back(Command::Heading1, "on‸e", "# on‸e");
    there_and_back(Command::Heading2, "on‸e", "## on‸e");
    there_and_back(Command::Heading3, "on‸e", "### on‸e");
    there_and_back(Command::BulletList, "on‸e", "- on‸e");
    there_and_back(Command::CheckList, "on‸e", "- [ ] on‸e");
    there_and_back(Command::NumberedList, "on‸e", "1. on‸e");
    there_and_back(Command::Quote, "on‸e", "> on‸e");
    gives(Command::Heading2, "# on‸e", "## on‸e");
    gives(Command::Quote, "- [x] on‸e", "> on‸e");
    gives(Command::BulletList, "  - [x] on‸e", "  - on‸e");
    gives(Command::NumberedList, "> on‸e", "1. on‸e");
    // In the bullet, the caret goes behind the new one.
    gives(Command::CheckList, "-‸ one", "- [ ] ‸one");
}

#[test]
fn all_selected_lines_become_a_list_but_the_empty_ones() {
    there_and_back(Command::BulletList, "o⟨ne\n\ntwo⟩", "- o⟨ne\n\n- two⟩");
    gives(
        Command::NumberedList,
        "⟨one\n\n- two\nsix⟩",
        "1. ⟨one\n\n2. two\n3. six⟩",
    );
    // Not all are, so all become it.
    gives(Command::CheckList, "- [x] ⟨a\nb⟩", "- [x] ⟨a\n- [ ] b⟩");
    // The line whose start the selection ends at is not part of it.
    gives(Command::BulletList, "⟨one\n⟩two", "- ⟨one\n⟩two");
}

#[test]
fn an_empty_line_becomes_an_item() {
    there_and_back(Command::BulletList, "a\n‸\nb", "a\n- ‸\nb");
    gives(Command::Heading1, "‸", "# ‸");
}

#[test]
fn numbers_go_on_from_the_list_above() {
    gives(
        Command::NumberedList,
        "3. a\n  1. x\n‸b\nc",
        "3. a\n  1. x\n4. ‸b\nc",
    );
}

#[test]
fn code_and_tables_are_left_as_they_are() {
    for at in ["```\nco‸de\n```", "| a‸ |\n|---|", "-‸--"] {
        let d = open(at);
        assert!(!d.formats().can(Command::Heading1));
        gives(Command::Heading1, at, at);
    }
    gives(
        Command::Quote,
        "⟨a\n```\ncode\n```\nb⟩",
        "> ⟨a\n```\ncode\n```\n> b⟩",
    );
}

#[test]
fn a_line_that_was_an_item_does_not_become_another_kind() {
    gives(Command::BulletList, "- # on‸e", r"\# on‸e");
    gives(Command::Quote, "> 1. on‸e", r"1\. on‸e");
    gives(Command::BulletList, "- [ ]‸(u)", "[ ]‸(u)");
}

#[test]
fn items_go_in_and_out() {
    gives(Command::Indent, "- a\n- b‸", "- a\n  - b‸");
    gives(Command::Outdent, "- a\n  - b‸", "- a\n- b‸");
    gives(Command::Indent, "\t- b‸", "\t\t- b‸");
    gives(
        Command::Indent,
        "- a\n⟨- b\n- c⟩\nd",
        "- a\n  ⟨- b\n  - c⟩\nd",
    );
    gives(Command::Outdent, "- a‸", "- a‸");
    gives(Command::Indent, "```\nif‸ a\n```", "```\n  if‸ a\n```");
    gives(
        Command::Outdent,
        "```\n⟨\ta\n b\nc⟩\n```",
        "```\n⟨a\nb\nc⟩\n```",
    );
    let f = open("- a‸").formats();
    assert!(f.can(Command::Indent) && !f.can(Command::Outdent));
    let f = open("a‸").formats();
    assert!(!f.can(Command::Indent) && !f.can(Command::Outdent));
}

#[test]
fn a_moved_number_fits_its_new_neighbors() {
    gives(Command::Indent, "1. a\n2. b‸\n3. c", "1. a\n   1. b‸\n2. c");
    gives(Command::Outdent, "4. a\n  1. b‸", "4. a\n5. b‸");
}

#[test]
fn names_are_all_different_and_found_again() {
    for c in Command::ALL {
        assert_eq!(Command::from_name(c.name()), Some(c));
    }
    assert_eq!(Command::from_name("nothing"), None);
}

#[test]
fn what_is_on_at_the_caret() {
    let on = |at: &str| -> Vec<&str> {
        let f = open(at).formats();
        let on = Command::ALL.into_iter().filter(|c| f.is_on(*c));
        on.map(Command::name).collect()
    };
    assert_eq!(on("- [ ] a **b ‸*c*** d"), ["bold", "check-list"]);
    assert_eq!(on("a **b‸**"), ["bold"]);
    assert_eq!(on("a **b**‸"), [""; 0]);
    assert_eq!(on("# [a‸ b](u)"), ["link", "heading-1"]);
    assert_eq!(on("⟨**a** `b`⟩"), [""; 0]);
    assert_eq!(on("⟨**a** ~~**b**~~⟩"), ["bold"]);
}

#[test]
fn a_long_text_is_no_trouble() {
    let time = |what: &str, most: u128, f: &mut dyn FnMut()| {
        let start = std::time::Instant::now();
        f();
        let took = start.elapsed();
        println!("{what}: {took:?}");
        assert!(took.as_millis() < most, "{what}: {took:?}");
    };
    let line = "- one **two *three*** and [four](https://x.org) `five` six\n";
    let mut d = signs(Document::with_syntax(&line.repeat(5000), SYNTAX));
    d.move_to(d.pos(20));
    time("asked at a caret, 1000 times", 200, &mut || {
        for _ in 0..1000 {
            assert!(!d.formats().is_on(Command::Code));
        }
    });
    does(&mut d, Action::SelectAll);
    time("asked for all lines", 100, &mut || {
        assert!(d.formats().is_on(Command::BulletList));
    });
    let mut bold = signs(Document::with_syntax(
        &"**one *two* three**\n".repeat(5000),
        SYNTAX,
    ));
    bold.select(Pos::default(), bold.end());
    time("asked for all lines when all are bold", 200, &mut || {
        assert!(bold.formats().is_on(Command::Bold));
    });
    for c in [
        Command::Quote,
        Command::Bold,
        Command::Bold,
        Command::NumberedList,
    ] {
        time(c.name(), 2000, &mut || does(&mut d, Action::Format(c)));
    }
    time("undo", 1000, &mut || d.undo());
    // One line of 100,000 letters.
    let mut d = signs(Document::with_syntax(&"a *b* c_d ".repeat(10_000), SYNTAX));
    d.select(d.pos(50_000), d.pos(50_005));
    time("a very long line", 500, &mut || {
        does(&mut d, Action::Format(Command::Bold))
    });
    let mut d = signs(Document::with_syntax(&"**a ".repeat(25_000), SYNTAX));
    d.select(d.pos(50_000), d.pos(50_005));
    time("a very long line of lone signs", 1000, &mut || {
        does(&mut d, Action::Format(Command::Bold));
    });
}
