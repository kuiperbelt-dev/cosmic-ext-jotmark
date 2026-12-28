//! What is cut comes back with a paste, and nothing goes that was not seen to be selected.

mod common;

use std::sync::Arc;

use common::signs;
use markdown_text::{
    Action, Document, Edit, LineKind, Motion, Piece, Plain, Pos, Reveal, Syntax, show,
};

const SYNTAX: Syntax = Syntax {
    note_links: true,
    tags: true,
    embed: Some(|l| (l.starts_with("![") && l.ends_with(')')).then_some(5.0)),
};

fn does(d: &mut Document, action: Action) {
    d.perform(action, &mut Plain::default());
}

fn paste(d: &mut Document, text: &str) {
    does(d, Action::Edit(Edit::Paste(Arc::new(text.to_string()))));
}

fn selected(text: &str, from: usize, to: usize) -> Document {
    let mut d = signs(Document::with_syntax(text, SYNTAX));
    let (from, to) = (d.pos(from), d.pos(to));
    d.select(from, to);
    d
}

/// Cuts a selection as the editor does: nothing is deleted where there is nothing to copy.
fn cut(d: &mut Document) -> Option<String> {
    let clip = d.clip()?;
    does(d, Action::Edit(Edit::Delete));
    Some(clip.markdown)
}

fn seen(d: &Document) -> Vec<(LineKind, String)> {
    let line = |l: &markdown_text::Line| (l.kind(), show(l, Reveal::Hidden, d.syntax()).text);
    d.lines().iter().map(line).collect()
}

/// Whether a place is among the signs of a piece. Half of a `**` is another sign, and what is cut there is not whole.
fn is_in_signs(d: &Document, at: Pos) -> bool {
    fn find(all: &[Piece], col: usize) -> bool {
        all.iter().any(|p| {
            let within = |r: &std::ops::Range<usize>| r.start < col && col < r.end;
            within(&p.open) || within(&p.close) || find(&p.inside, col)
        })
    }
    find(&d.pieces(at.line), at.col)
}

/// Whether a selection has one end in the words of a link and takes the signs of a mark around that link at one side.
/// Those signs are then text of their own, and the place where all came from is within the link.
fn parts_a_link_and_a_mark(d: &Document, a: Pos, b: Pos) -> bool {
    let one_side = |p: &Piece| {
        let has = |r: &std::ops::Range<usize>| a.col <= r.start && r.end <= b.col;
        has(&p.open) != has(&p.close)
    };
    a.line == b.line
        && d.pieces(a.line)
            .iter()
            .any(|p| one_side(p) && p.inside.iter().any(one_side))
}

#[test]
fn every_selection_can_be_cut_and_pasted_back() {
    for text in [
        "see [the site](https://x.org/a) now",
        "**bold** and *it* x",
        "**bold [link](u) b** end",
        "a [[Plan|our]] b",
        "[[Plan]] and [b](u)",
        "- [ ] one\n- [x] two **b**\n- three",
        "# Head\n\ntext `co` x",
        r"a \*no\* b",
        "1. a\n2. b\n  3. c",
        "> q *i*\n> r",
        "| a | [b](u) |\n|---|---|\n| 1 | `2` |",
        "x\n```\ncode\n```\ny",
        "a\r\nb **c**\r\nd",
        "[*all*](u) z",
        "x\n![p](q.png)\ny",
        "~~s~~ ==h== [~~t~~ u](v)",
    ] {
        for from in 0..text.len() {
            for to in from + 1..=text.len() {
                let mut d = selected(text, from, to);
                // Half of what is in front of an item is none.
                let in_front = |p: Pos| 0 < p.col && p.col < d.lines()[p.line].prefix();
                // Within a line ending there is none.
                let Some((a, b)) = d.selection() else {
                    continue;
                };
                if in_front(a) || in_front(b) {
                    continue;
                }
                if is_in_signs(&d, a) || is_in_signs(&d, b) || parts_a_link_and_a_mark(&d, a, b) {
                    continue;
                }
                let before = seen(&d);
                let Some(markdown) = cut(&mut d) else {
                    assert_eq!(d.text(), text);
                    continue;
                };
                let left = d.text();
                paste(&mut d, &markdown);
                let why = format!("{text:?} without {markdown:?} is {left:?}");
                assert_eq!(seen(&d), before, "{why}");
            }
        }
    }
}

#[test]
fn what_is_not_seen_to_be_selected_is_not_taken() {
    // Before the first letter of a link, Shift+Left selects its hidden bracket.
    let mut d = signs(Document::with_syntax("[ab](u)", SYNTAX));
    d.move_to(Pos::new(0, 1));
    does(&mut d, Action::Select(Motion::Left));
    assert!(d.selection().is_some());
    assert_eq!((d.copy(), d.clip()), (None, None));
    // The end of a link's words and the place behind the link look the same too.
    for (text, from, to) in [
        ("[ab](u) c", 3, 7),
        ("[[N|ab]] c", 6, 8),
        ("[a](u)[b](v)", 2, 7),
    ] {
        assert_eq!(selected(text, from, to).clip(), None, "{text}");
    }
    let mut d = selected("[ab](u) c", 3, 7);
    d.set_as_text(true);
    assert_eq!(d.copy().as_deref(), Some("](u)"));
}

#[test]
fn a_link_that_is_open_as_text_is_cut_whole_and_comes_back_once() {
    let text = "see [site](https://x.org) now";
    let mut d = signs(Document::with_syntax(text, SYNTAX));
    d.move_to(Pos::new(0, 6));
    does(&mut d, Action::ShowAddress);
    let (from, to) = (Pos::new(0, 5), Pos::new(0, 9));
    d.select(from, to);
    let markdown = cut(&mut d).expect("words are selected");
    assert_eq!(
        (markdown.as_str(), d.text().as_str()),
        ("site", "see [](https://x.org) now")
    );
    paste(&mut d, &markdown);
    assert_eq!(d.text(), text);
}

#[test]
fn text_behind_a_link_does_not_come_back_into_it() {
    let text = "[the site](u) now";
    let mut d = selected(text, 9, 17);
    assert_eq!(cut(&mut d).as_deref(), Some(" now"));
    assert_eq!(d.text(), "[the site](u)");
    paste(&mut d, " now");
    assert_eq!(d.text(), text);
    let mut d = selected(text, 9, 17);
    does(&mut d, Action::Edit(Edit::Insert('x')));
    assert_eq!(d.text(), "[the site](u)x");
}

#[test]
fn a_list_from_its_first_letter_on_has_its_first_bullet() {
    for (text, from, to, copied, left) in [
        ("- a\n- b\n- c", 2, 7, "- a\n- b", "\n- c"),
        ("x\n  1. a\n  2. b\ny", 7, 15, "  1. a\n  2. b", "x\n\ny"),
        ("- [x] a\n- [ ] b", 6, 14, "- [x] a\n- [ ] ", "b"),
        // Words of one item, from within the first one, and other lines have none.
        ("- a b\n- c", 2, 5, "a b", "- \n- c"),
        ("- ab\n- c", 3, 8, "b\n- c", "- a"),
        ("# a\nb", 2, 5, "a\nb", "# "),
    ] {
        let mut d = selected(text, from, to);
        assert_eq!(d.clip().expect("letters").markdown, copied);
        assert_eq!(cut(&mut d).as_deref(), Some(copied));
        assert_eq!(d.text(), left);
        paste(&mut d, copied);
        assert_eq!(d.text(), text);
    }
}

#[test]
fn the_source_can_be_copied_as_plain_text() {
    let d = selected("a **b** `c` [d](u)", 2, 18);
    let clip = d.clip().expect("letters").as_source();
    assert_eq!(
        (clip.plain.as_str(), clip.html.as_str()),
        ("**b** `c` [d](u)", "")
    );
    assert_eq!(clip.markdown, clip.plain);
}

#[test]
fn an_address_adds_nothing_to_the_html() {
    let text = "[a](https://x.org/\"onclick=\"b'<c>&d)";
    let d = selected(text, 0, text.len());
    assert_eq!(
        d.clip().expect("a link").html,
        "<meta charset=\"utf-8\"><a href=\"https://x.org/&quot;onclick=&quot;b'&lt;c&gt;&amp;d\">a</a>"
    );
}
