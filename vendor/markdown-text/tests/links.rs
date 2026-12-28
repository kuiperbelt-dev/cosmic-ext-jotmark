//! Changing a link from two fields.

mod common;

use common::signs;
use markdown_text::{Document, EditKind, Pos, Syntax};

const SYNTAX: Syntax = Syntax {
    note_links: true,
    tags: true,
    embed: None,
};

fn at(text: &str, col: usize) -> Document {
    let mut d = signs(Document::with_syntax(text, SYNTAX));
    d.move_to(Pos::new(0, col));
    d
}

/// The link at a byte with a new label and address.
#[track_caller]
fn changed(text: &str, col: usize, label: &str, address: &str, want: &str) {
    let mut d = at(text, col);
    let link = d.link_to_edit().expect("a link");
    assert!(d.set_link(&link, label, address));
    assert_eq!(d.text(), want);
    if text != want {
        d.undo();
        assert_eq!((d.text().as_str(), d.can_undo()), (text, false));
    }
}

#[test]
fn a_link_gives_its_label_and_address() {
    let text = "see [the **big** page](https://x.org/a%20b) and [[Plan|our plan]], [[Home]] https://y.org #tag";
    let of = |col| {
        let link = at(text, col).link_to_edit()?;
        Some((link.label, link.address, link.kind))
    };
    let some = |a: &str, b: &str, k| Some((a.to_string(), b.to_string(), k));
    assert_eq!(
        of(8),
        some("the big page", "https://x.org/a%20b", EditKind::Web)
    );
    assert_eq!(of(30), of(8));
    assert_eq!(of(60), some("our plan", "Plan", EditKind::Note));
    assert_eq!(of(72), some("Home", "Home", EditKind::Note));
    assert_eq!(
        of(85),
        some("https://y.org", "https://y.org", EditKind::Web)
    );
    assert_eq!(of(91), None);
    assert_eq!(of(1), some("see", "", EditKind::New));
    assert_eq!(of(0), some("", "", EditKind::New));
}

#[test]
fn a_link_gets_another_label_or_address() {
    let text = "see [the **big** page](u) now";
    changed(
        text,
        8,
        "the big page",
        "https://x.org",
        "see [the **big** page](https://x.org) now",
    );
    changed(text, 8, "it", "u", "see [it](u) now");
    changed(text, 8, "a [1] *", "u", "see [a [1] *](u) now");
    changed(text, 8, "a](v) *b*", "u", r"see [a\](v) \*b\*](u) now");
    changed(
        text,
        8,
        " two \n lines ",
        "u v)",
        "see [two lines](u%20v%29) now",
    );
    changed("**[a](u)**", 4, "b", "u", "[**b**](u)");
}

#[test]
fn without_an_address_the_words_stay_and_without_words_the_address() {
    let text = "see [the **big** page](u) now";
    changed(text, 8, "the big page", "", "see the **big** page now");
    changed(text, 8, "", "https://x.org", "see https://x.org now");
    changed(text, 8, "", "notes.txt", "see [notes.txt](notes.txt) now");
}

#[test]
fn a_bare_address_gets_a_label() {
    changed(
        "https://y.org",
        3,
        "Y",
        "https://y.org",
        "[Y](https://y.org)",
    );
    changed(
        "https://y.org",
        3,
        "https://z.org",
        "https://z.org",
        "https://z.org",
    );
}

#[test]
fn a_link_to_a_note_stays_one() {
    changed("[[Plan|our plan]]", 9, "it", "Plan", "[[Plan|it]]");
    changed("[[Plan|our plan]]", 9, "", "Home]", "[[Home]]");
    changed("[[Plan]]", 3, "Plan", "Home", "[[Home|Plan]]");
}

#[test]
fn a_new_link_is_made_from_two_fields() {
    changed(
        "see it now",
        5,
        "it",
        "https://x.org",
        "see [it](https://x.org) now",
    );
    changed("see ", 4, "it", "u", "see [it](u)");
}

#[test]
fn the_caret_is_behind_the_link_afterward() {
    let mut d = at("see [it](u) now", 6);
    let link = d.link_to_edit().expect("a link");
    d.set_link(&link, "that", "u");
    assert_eq!(d.caret(), Pos::new(0, 13));
}

#[test]
fn a_link_in_a_line_that_was_changed_is_left_alone() {
    let mut d = at("[a](u)", 2);
    let link = d.link_to_edit().expect("a link");
    d.change_from_outside("new\n[a](u)");
    assert!(d.set_link(&link, "b", "u"));
    assert_eq!(d.text(), "new\n[b](u)");
    assert!(!d.set_link(&link, "c", "u"));
}

/// Opened and saved without a change: not a byte of the text is another one, and there is nothing to undo.
#[test]
fn a_link_that_was_not_changed_is_untouched() {
    for (text, line, col) in [
        ("[[Plan#Cost|money]]", 0, 13),
        ("[[Plan#Cost]]", 0, 5),
        ("[[ Plan | money ]]", 0, 11),
        ("| a | b |\n|---|---|\n| [abc](https://x.org) | c |", 2, 4),
        ("[site](https://en.wikipedia.org/wiki/A_(b)) z", 0, 2),
        (r"[a](http://x/b_\(c\)\d) e", 0, 1),
        ("[x](url \"title\")", 0, 1),
        ("[x](<my file.md>)", 0, 1),
        ("[x](my file.md)", 0, 1),
        ("[x](lakecamp.org)", 0, 1),
        ("[a  **b**](u)", 0, 1),
        ("https://x.org/a_(b)", 0, 4),
        ("plain words", 0, 2),
        ("", 0, 0),
    ] {
        let mut d = signs(Document::with_syntax(text, SYNTAX));
        d.move_to(Pos::new(line, col));
        let link = d.link_to_edit().expect("a link");
        let (label, address) = (link.label.clone(), link.address.clone());
        assert!(d.set_link(&link, &label, &address), "{text}");
        assert_eq!((d.text().as_str(), d.can_undo()), (text, false));
    }
}

#[test]
fn what_was_not_changed_of_a_link_stays_as_it_is_written() {
    changed(
        "[[Plan#Cost|money]]",
        13,
        "it",
        "Plan#Cost",
        "[[Plan#Cost|it]]",
    );
    changed("[[Plan#Cost]]", 5, "it", "Plan#Cost", "[[Plan#Cost|it]]");
    changed("[[Plan#Cost|money]]", 13, "money", "Trip", "[[Trip|money]]");
    changed("[a](u_(b)) z", 1, "c", "u_(b)", "[c](u_(b)) z");
    changed("[a](u \"t\") z", 1, "c", "u", "[c](u \"t\") z");
    changed("[a](u \"t\") z", 1, "a", "v", "[a](v \"t\") z");
    changed("[a](<u v>) z", 1, "c", "u v", "[c](<u v>) z");
}

#[test]
fn a_link_in_a_table_is_changed_like_any_other() {
    let table = |cell: &str| format!("| a | b |\n|---|---|\n| {cell} | c |");
    let link = |cell: &str| {
        let mut d = signs(Document::with_syntax(&table(cell), SYNTAX));
        d.move_to(Pos::new(2, 4));
        let link = d.link_to_edit()?;
        Some((d, link))
    };
    let (mut d, abc) = link("[abc](https://x.org)").expect("a link");
    assert_eq!(
        (abc.label.as_str(), abc.address.as_str(), abc.kind),
        ("abc", "https://x.org", EditKind::Web)
    );
    assert!(d.set_link(&abc, "d|e", "https://y.org/a|b"));
    assert_eq!(d.text(), table(r"[d\|e](https://y.org/a%7Cb)"));
    let (mut d, abc) = link("abc").expect("words");
    assert!(d.set_link(&abc, "abc", "https://x.org/a|b"));
    assert_eq!(d.text(), table("[abc](https://x.org/a%7Cb)"));
    // Its own words would need a `|`.
    assert!(link("[[Plan]]").is_none());
}

#[test]
fn a_line_that_is_gone_is_not_written_to() {
    let mut d = signs(Document::with_syntax(
        "one\nsee [m](u) here\ntwo [n](v) here",
        SYNTAX,
    ));
    d.move_to(Pos::new(1, 5));
    let link = d.link_to_edit().expect("a link");
    d.change_from_outside("one\ntwo [n](v) here");
    assert!(!d.set_link(&link, "new", "w"));
    assert_eq!(d.text(), "one\ntwo [n](v) here");
    // The same in a link to a note, and when nothing was changed in the dialog.
    let mut d = signs(Document::with_syntax(
        "one\nsee [[Plan]]\ntwo [[Trip]]",
        SYNTAX,
    ));
    d.move_to(Pos::new(1, 7));
    let link = d.link_to_edit().expect("a link");
    d.change_from_outside("one\ntwo [[Trip]]");
    assert!(!d.set_link(&link, "new", "Plan"));
    assert!(!d.set_link(&link, "Plan", "Plan"));
    assert_eq!(d.text(), "one\ntwo [[Trip]]");
}

#[test]
fn a_selection_in_a_link_is_for_that_link() {
    let text = "see [the site](u) now";
    let link = |from, to| {
        let mut d = signs(Document::with_syntax(text, SYNTAX));
        d.select(Pos::new(0, from), Pos::new(0, to));
        let link = d.link_to_edit().expect("a link");
        (link.label, link.address, link.kind)
    };
    let site = ("the site".to_string(), "u".to_string(), EditKind::Web);
    assert_eq!(link(5, 8), site);
    assert_eq!(link(4, 17), site);
    assert_eq!(link(0, 3).2, EditKind::New);
    assert_eq!(link(0, 8).2, EditKind::New);
}

#[test]
fn a_typed_address_gets_its_scheme() {
    for (typed, written) in [
        ("lakecamp.org", "https://lakecamp.org"),
        (
            "www.lakecamp.org/map?a=1#b",
            "https://www.lakecamp.org/map?a=1#b",
        ),
        ("Lake-Camp.co.uk:8080/x", "https://Lake-Camp.co.uk:8080/x"),
        ("bücher.de", "https://bücher.de"),
        ("ann@lakecamp.org", "mailto:ann@lakecamp.org"),
        ("mailto:ann@lakecamp.org", "mailto:ann@lakecamp.org"),
        ("tel:+15551234", "tel:+15551234"),
        ("http://lakecamp.org", "http://lakecamp.org"),
        ("ftp://lakecamp.org", "ftp://lakecamp.org"),
        ("notes.txt", "notes.txt"),
        ("Packing.md", "Packing.md"),
        ("docs/map.pdf", "docs/map.pdf"),
        ("../a.b/c", "../a.b/c"),
        ("/etc/hosts.allow", "/etc/hosts.allow"),
        ("#part", "#part"),
        ("Plan", "Plan"),
        ("1.5", "1.5"),
        ("a..b", "a..b"),
    ] {
        changed("it", 1, "it", typed, &format!("[it]({written})"));
    }
    // With no words the address is shown, as it is then.
    changed("", 0, "", "lakecamp.org", "https://lakecamp.org");
    changed(
        "",
        0,
        "lakecamp.org",
        "lakecamp.org",
        "[lakecamp.org](https://lakecamp.org)",
    );
}
