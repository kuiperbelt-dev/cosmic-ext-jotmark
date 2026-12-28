//! What a person does with the keys and the pointer, and the text that must come out.

mod common;

use std::sync::Arc;

use common::signs;
use markdown_text::{Action, Document, Edit, Link, Motion, Plain, Point, Pos, Syntax};

const SYNTAX: Syntax = Syntax {
    note_links: true,
    tags: true,
    embed: None,
};

fn doc(text: &str) -> Document {
    signs(Document::with_syntax(text, SYNTAX))
}

fn at(line: usize, col: usize) -> Pos {
    Pos::new(line, col)
}

fn go(d: &mut Document, actions: impl IntoIterator<Item = Action>) {
    for a in actions {
        d.perform(a, &mut Plain::default());
    }
}

fn edit(d: &mut Document, e: Edit) {
    go(d, [Action::Edit(e)]);
}

fn typed(d: &mut Document, text: &str) {
    go(d, text.chars().map(|c| Action::Edit(Edit::Insert(c))));
}

fn mv(m: Motion) -> Action {
    Action::Move(m)
}

#[test]
fn typing_and_deleting_go_where_the_caret_is() {
    let mut d = doc("a **b** c");
    d.move_to(at(0, 5));
    typed(&mut d, "ig");
    assert_eq!(d.text(), "a **big** c");
    edit(&mut d, Edit::Backspace);
    edit(&mut d, Edit::Delete);
    assert_eq!(d.text(), "a **bi* c");
    assert_eq!(d.caret(), at(0, 6));
}

#[test]
fn one_backspace_takes_one_visible_character() {
    let mut d = doc("x\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}e\u{301}");
    go(&mut d, [mv(Motion::DocumentEnd)]);
    edit(&mut d, Edit::Backspace);
    edit(&mut d, Edit::Backspace);
    assert_eq!(d.text(), "x");
}

#[test]
fn enter_uses_the_line_ending_of_the_text_around_it() {
    let mut d = doc("one\r\ntwo\r\n");
    d.move_to(at(1, 1));
    edit(&mut d, Edit::Enter);
    edit(&mut d, Edit::Paste(Arc::new("x\ny\r\n".into())));
    assert_eq!(d.text(), "one\r\nt\r\nx\r\ny\r\nwo\r\n");
    let mut d = doc("one\ntwo\r\n");
    d.move_to(at(0, 3));
    edit(&mut d, Edit::Enter);
    assert_eq!(d.text(), "one\n\ntwo\r\n");
}

#[test]
fn enter_goes_on_with_a_list_and_leaves_code_alone() {
    let mut d = doc("- [x] tent");
    d.move_to(at(0, 10));
    edit(&mut d, Edit::Enter);
    assert_eq!(d.text(), "- [x] tent\n- [ ] ");
    edit(&mut d, Edit::Enter);
    assert_eq!(d.text(), "- [x] tent\n");
    // In the middle of the item, and in front of its bullet.
    d.move_to(at(0, 8));
    edit(&mut d, Edit::Enter);
    assert_eq!(d.text(), "- [x] te\n- [ ] nt\n");
    d.move_to(at(0, 0));
    edit(&mut d, Edit::Enter);
    assert_eq!(d.text(), "\n- [x] te\n- [ ] nt\n");
    let mut d = doc("```\n- a\n```");
    d.move_to(at(1, 3));
    edit(&mut d, Edit::Enter);
    assert_eq!(d.text(), "```\n- a\n\n```");
}

#[test]
fn backspace_after_a_hidden_bullet_takes_all_of_it() {
    let mut d = doc("  - [ ] a");
    d.move_to(at(0, 8));
    edit(&mut d, Edit::Backspace);
    assert_eq!(d.text(), "a");
    let mut d = doc("  - [ ] a");
    d.set_as_text(true);
    d.move_to(at(0, 8));
    edit(&mut d, Edit::Backspace);
    assert_eq!(d.text(), "  - [ ]a");
}

#[test]
fn a_selection_over_all_a_piece_shows_takes_its_marks_along() {
    let mut d = doc("a **bold** and [**x** y](u) z");
    let mut copied = |a: usize, b: usize| {
        d.select(at(0, a), at(0, b));
        d.copy().unwrap()
    };
    assert_eq!(copied(4, 8), "**bold**");
    assert_eq!(copied(8, 4), "**bold**");
    assert_eq!(copied(4, 7), "bol");
    assert_eq!(copied(0, 8), "a **bold**");
    // Half of a mark is closed.
    assert_eq!(copied(5, 11), "**old** ");
    // The bold word in the link, then all that the link shows.
    assert_eq!(copied(18, 19), "**x**");
    assert_eq!(copied(18, 23), "[**x** y](u)");
    d.set_as_text(true);
    d.select(at(0, 4), at(0, 8));
    assert_eq!(d.copy().unwrap(), "bold");

    let mut d = doc("**a**\nmid\n`c`");
    d.select(at(0, 2), at(2, 2));
    assert_eq!(d.copy().unwrap(), "**a**\nmid\n`c`");
}

#[test]
fn deleting_a_whole_bold_word_leaves_no_marks_and_typing_over_it_keeps_them() {
    let mut d = doc("a **bold** z");
    d.select(at(0, 4), at(0, 8));
    edit(&mut d, Edit::Delete);
    assert_eq!(d.text(), "a  z");
    d.undo();
    assert_eq!(d.text(), "a **bold** z");
    assert_eq!(d.selection(), Some((at(0, 4), at(0, 8))));
    typed(&mut d, "new");
    assert_eq!(d.text(), "a **new** z");
}

#[test]
fn typing_over_a_selection_is_one_undo_step() {
    let mut d = doc("one\ntwo");
    go(&mut d, [Action::SelectAll]);
    typed(&mut d, "gone");
    assert_eq!(d.text(), "gone");
    d.undo();
    assert_eq!(d.text(), "one\ntwo");
    assert!(!d.can_undo());
    d.redo();
    assert_eq!(d.text(), "gone");
}

#[test]
fn an_app_can_make_several_changes_one_step() {
    let mut d = doc("see [[Pai now");
    d.move_to(at(0, 9));
    d.step(|d| {
        d.replace(at(0, 4), at(0, 9), "[[Paint]]");
        d.replace(at(0, 0), at(0, 3), "See");
        d.insert("!");
    });
    assert_eq!(d.text(), "See [[Paint]]! now");
    d.undo();
    assert_eq!(d.text(), "see [[Pai now");
    assert_eq!(d.caret(), at(0, 9));
    assert!(!d.can_undo());
    d.redo();
    assert_eq!(d.text(), "See [[Paint]]! now");
    assert_eq!(d.caret(), at(0, 14));
}

#[test]
fn a_replacement_elsewhere_leaves_the_caret_in_its_text() {
    let mut d = doc("one\ntwo three");
    d.select(at(1, 4), at(1, 9));
    d.replace(at(0, 0), at(0, 3), "1\n1");
    assert_eq!(d.selection(), Some((at(2, 4), at(2, 9))));
}

#[test]
fn a_box_is_flipped_without_moving_anything() {
    let mut d = doc("para **b**\n- [ ] one\n```\n- [ ] code\n```");
    d.move_to(at(0, 7));
    let open = d.open_lines();
    let tick = |d: &mut Document, line: usize| {
        let id = d.lines()[line].id();
        edit(d, Edit::ToggleCheck { id });
    };
    tick(&mut d, 1);
    assert_eq!(d.lines()[1].text(), "- [x] one");
    assert_eq!((d.caret(), d.open_lines()), (at(0, 7), open));
    let text = d.text();
    for line in [0, 3] {
        tick(&mut d, line);
    }
    d.toggle_check(99);
    assert_eq!(d.text(), text);
}

#[test]
fn a_box_is_found_by_its_line_and_not_by_the_place_it_had() {
    let mut d = doc("top\n- [ ] one\n- [ ] two");
    let two = d.lines()[2].id();
    d.change_from_outside("new\ntop\n- [ ] one\n- [ ] two");
    edit(&mut d, Edit::ToggleCheck { id: two });
    let text = "new\ntop\n- [ ] one\n- [x] two";
    assert_eq!(d.text(), text);
    // The line is another one now, and another document has none of these lines.
    edit(&mut d, Edit::ToggleCheck { id: two });
    let mut other = doc(text);
    for l in d.lines() {
        edit(&mut other, Edit::ToggleCheck { id: l.id() });
    }
    assert_eq!((d.text(), other.text()), (text.into(), text.into()));
}

#[test]
fn up_and_down_keep_the_place_across_wrapped_rows() {
    // Rows of ten. The bold word is drawn without its marks while the caret is away.
    let mut shape = Plain {
        columns: 10,
        rows: 5,
    };
    let mut d = doc("0123456789abcdefghij\nab\n**x**123456789\n- 0123456789");
    d.move_to(at(0, 7));
    let mut seen = Vec::new();
    for _ in 0..6 {
        d.perform(mv(Motion::Down), &mut shape);
        seen.push((d.caret().line, d.caret().col));
    }
    assert_eq!(seen, [(0, 17), (1, 2), (2, 11), (3, 9), (3, 12), (3, 12)]);
    let mut seen = Vec::new();
    d.move_to(at(3, 9));
    for _ in 0..4 {
        d.perform(mv(Motion::Up), &mut shape);
        seen.push((d.caret().line, d.caret().col));
    }
    assert_eq!(seen, [(2, 11), (1, 2), (0, 17), (0, 7)]);
}

#[test]
fn home_and_end_stay_in_the_row() {
    let mut shape = Plain {
        columns: 10,
        rows: 5,
    };
    let mut d = doc("- 0123456789abc");
    d.move_to(at(0, 6));
    d.perform(mv(Motion::End), &mut shape);
    assert_eq!((d.caret(), d.caret_before()), (at(0, 12), true));
    d.perform(mv(Motion::Home), &mut shape);
    assert_eq!(d.caret(), at(0, 2));
    // Again: in front of the bullet.
    d.perform(mv(Motion::Home), &mut shape);
    assert_eq!(d.caret(), at(0, 0));
}

#[test]
fn words_and_ends() {
    let mut d = doc("We leave **early** on\nFriday");
    let mut stops = Vec::new();
    for m in [Motion::WordRight; 5]
        .into_iter()
        .chain([Motion::WordLeft; 5])
    {
        go(&mut d, [mv(m)]);
        stops.push((d.caret().line, d.caret().col));
    }
    assert_eq!(
        stops,
        [
            (0, 2),
            (0, 8),
            (0, 16),
            (0, 21),
            (1, 0),
            (0, 21),
            (0, 19),
            (0, 11),
            (0, 3),
            (0, 0)
        ]
    );
    go(&mut d, [mv(Motion::DocumentEnd)]);
    assert_eq!(d.caret(), at(1, 6));
}

#[test]
fn a_page_moves_by_what_is_in_view() {
    let mut d = doc(&"x\n".repeat(50));
    let mut shape = Plain::default();
    d.perform(mv(Motion::PageDown), &mut shape);
    assert_eq!(d.caret().line, 18);
    d.perform(mv(Motion::PageUp), &mut shape);
    assert_eq!(d.caret().line, 0);
    // All of the text is in view, however tall that is.
    shape.rows = usize::MAX;
    d.perform(mv(Motion::PageDown), &mut shape);
    assert_eq!(d.caret(), at(50, 0));
}

#[test]
fn left_and_right_leave_a_selection_at_its_ends() {
    let mut d = doc("one two");
    d.select(at(0, 2), at(0, 5));
    go(&mut d, [mv(Motion::Left)]);
    assert_eq!((d.caret(), d.selection()), (at(0, 2), None));
    d.select(at(0, 2), at(0, 5));
    go(&mut d, [mv(Motion::Right)]);
    assert_eq!(d.caret(), at(0, 5));
    go(
        &mut d,
        [Action::Select(Motion::Home), Action::Select(Motion::Right)],
    );
    assert_eq!(d.selection(), Some((at(0, 1), at(0, 5))));
}

#[test]
fn nothing_opens_while_the_pointer_is_down() {
    let mut d = doc("# One\n**two**\nthree");
    go(&mut d, [mv(Motion::DocumentEnd)]);
    assert_eq!(d.open_lines(), 2..3);
    let point = |x, y| Point { x, y };
    // On the w of "two", which is drawn without its marks.
    go(
        &mut d,
        [Action::Click {
            at: point(1.0, 1.0),
            select: false,
        }],
    );
    assert_eq!((d.caret(), d.open_lines()), (at(1, 3), 2..3));
    go(&mut d, [Action::Drag(point(2.0, 0.0))]);
    assert_eq!(d.selection(), Some((at(0, 4), at(1, 3))));
    assert_eq!(d.open_lines(), 2..3);
    go(&mut d, [Action::Release]);
    assert_eq!(d.open_lines(), 0..1);
    go(
        &mut d,
        [
            Action::Click {
                at: point(1.0, 1.0),
                select: false,
            },
            Action::Release,
            Action::SelectWord,
        ],
    );
    assert_eq!(d.selection(), Some((at(1, 2), at(1, 5))));
    // Moves without a press select nothing.
    go(&mut d, [Action::Drag(point(0.0, 0.0))]);
    assert_eq!(d.selection(), Some((at(1, 2), at(1, 5))));
}

#[test]
fn an_inactive_document_shows_no_marks() {
    let mut d = doc("# One");
    assert_eq!(d.shown(0).text, "# One");
    d.set_active(false);
    assert_eq!(d.shown(0).text, "One");
    go(&mut d, [mv(Motion::Right)]);
    assert_eq!(d.shown(0).text, "One");
    d.set_as_text(true);
    assert_eq!(d.shown(0).text, "# One");
}

#[test]
fn tables_and_code_open_as_a_whole() {
    let mut d = doc("a\n|a|b|\n|-|-|\n|1|2|\nend");
    d.move_to(at(3, 1));
    assert_eq!(d.open_lines(), 1..4);
    assert_eq!(d.shown(1).text, "|a|b|");
    d.move_to(at(4, 0));
    assert_eq!(d.shown(1).text, "");
}

#[test]
fn a_change_from_outside_keeps_caret_selection_and_undo() {
    let mut d = doc("# List\n\n- milk\n- eggs\n\nlast line");
    d.move_to(at(3, 6));
    typed(&mut d, " x6");
    d.select(at(5, 0), at(5, 4));
    assert!(d.change_from_outside("# List\nnew line\n\n- oat milk\n- eggs x6\n\nlast line!"));
    assert_eq!(d.selection(), Some((at(6, 0), at(6, 4))));
    d.undo();
    assert_eq!(
        d.text(),
        "# List\nnew line\n\n- oat milk\n- eggs\n\nlast line!"
    );
    d.redo();
    assert_eq!(
        d.text(),
        "# List\nnew line\n\n- oat milk\n- eggs x6\n\nlast line!"
    );
    assert!(!d.change_from_outside(&d.text()));
}

#[test]
fn links_are_found_at_a_place() {
    let d = doc("go **to [x](https://x.org)** or [[Plan]] #home\n`[a](b)`");
    let link = |line, col| d.link_at(at(line, col));
    assert_eq!(link(0, 9), Some(Link::Web("https://x.org".into())));
    assert_eq!(link(0, 5), None);
    assert_eq!(link(0, 34), Some(Link::Note("Plan".into())));
    assert_eq!(link(0, 43), Some(Link::Tag("home".into())));
    assert_eq!(link(1, 3), None);
}

#[test]
fn the_link_around_the_caret_ends_where_typing_no_longer_changes_it() {
    let d = doc("a **[x](u)** b https://x.org c");
    let around = |col| d.link_around(at(0, col)).map(|(r, _)| r);
    assert_eq!(around(3), None);
    assert_eq!(around(4), Some(4..10));
    assert_eq!(around(9), Some(4..10));
    assert_eq!(around(10), None);
    assert_eq!(around(15), Some(15..28));
    assert_eq!(around(28), Some(15..28));
    assert_eq!(around(29), None);
}

#[test]
fn places_that_do_not_exist_go_to_the_nearest() {
    let mut d = doc("é\nab");
    d.move_to(at(0, 1));
    assert_eq!(d.caret(), at(0, 0));
    d.select(at(7, 7), at(1, 9));
    assert_eq!((d.caret(), d.selection()), (at(1, 2), None));
    d.replace(at(1, 2), at(0, 0), "x");
    assert_eq!(d.text(), "é\nabx");
}

#[test]
fn undo_and_outside_changes_within_a_step_end_it() {
    let mut d = doc("one two");
    d.move_to(at(0, 7));
    d.insert(" three");
    d.move_to(at(0, 0));
    d.step(|d| {
        d.insert("é");
        assert!(d.can_undo());
        d.undo();
        assert_eq!(d.text(), "one two three");
        d.insert("0 ");
        d.insert("1 ");
    });
    assert_eq!(d.text(), "0 1 one two three");
    d.undo();
    assert_eq!(d.text(), "one two three");
    d.undo();
    assert_eq!((d.text(), d.can_undo()), ("one two".into(), false));

    // What is typed leaves nothing to do again.
    d.step(|d| {
        d.insert("0 ");
        d.redo();
    });
    assert_eq!((d.text(), d.can_redo()), ("one two0 ".into(), false));

    let mut d = doc("one two");
    d.move_to(at(0, 7));
    d.step(|d| {
        d.insert("!");
        d.change_from_outside("zero one two!");
    });
    d.undo();
    assert_eq!((d.text(), d.can_undo()), ("zero one two".into(), false));
}

#[test]
fn a_slice_goes_to_the_nearest_places() {
    let mut d = doc("one\ntwo\nthree");
    assert_eq!(d.slice(at(1, 1), at(2, 2)), "wo\nth");
    d.change_from_outside("one");
    assert_eq!(d.slice(at(2, 0), at(2, 5)), "");
    assert_eq!(d.slice(at(0, 1), at(9, 9)), "ne");
    assert_eq!(d.slice(at(0, 2), at(0, 1)), "");
    assert_eq!(doc("éé").slice(at(0, 1), at(0, 3)), "é");
    assert_eq!(d.shown(7).text, "");
}

#[test]
fn own_edits_are_counted_apart_from_changes_from_outside() {
    let mut d = doc("one");
    let seen = |d: &Document| (d.revision(), d.edits());
    let start = seen(&d);
    d.change_from_outside("one two");
    assert_eq!(seen(&d), (start.0 + 1, start.1));
    d.insert("0 ");
    d.undo();
    d.redo();
    assert_eq!(seen(&d), (start.0 + 4, start.1 + 3));
    d.move_to(at(0, 1));
    d.change_from_outside(&d.text());
    assert_eq!(seen(&d), (start.0 + 4, start.1 + 3));
}

#[test]
fn deleting_the_text_of_an_open_link_leaves_its_address() {
    let line = "see [site](https://x.org) and [[Note|name]] and [[Note]].";
    let delete = |from, to| {
        let mut d = doc(line);
        d.set_links_as_text(true);
        d.select(at(0, from), at(0, to));
        edit(&mut d, Edit::Backspace);
        d.text()
    };
    assert_eq!(
        delete(5, 9),
        "see [](https://x.org) and [[Note|name]] and [[Note]]."
    );
    assert_eq!(
        delete(37, 41),
        "see [site](https://x.org) and [[Note|]] and [[Note]]."
    );
    // A note's own name is its address, so nothing is left to keep.
    assert_eq!(
        delete(50, 54),
        "see [site](https://x.org) and [[Note|name]] and ."
    );
    // From elsewhere the address is not on show.
    let mut d = doc(line);
    d.select(at(0, 9), at(0, 3));
    edit(&mut d, Edit::Backspace);
    assert_eq!(d.text(), "see and [[Note|name]] and [[Note]].");
}

#[test]
fn pasting_nothing_keeps_the_selection() {
    let mut d = doc("keep this");
    d.select(at(0, 0), at(0, 4));
    edit(&mut d, Edit::Paste(Arc::new(String::new())));
    assert_eq!(
        (d.text(), d.selection()),
        ("keep this".into(), Some((at(0, 0), at(0, 4))))
    );
}

#[test]
fn redo_ends_at_a_step_whose_text_is_gone() {
    let mut d = doc("one two three");
    d.replace(at(0, 4), at(0, 7), "2");
    d.end_undo_run();
    d.replace(at(0, 0), at(0, 0), "zero ");
    d.end_undo_run();
    d.replace(at(0, 6), at(0, 8), "");
    d.undo();
    d.undo();
    d.undo();
    assert_eq!(d.text(), "one two three");
    // The first step took "two" away; now someone else has.
    d.change_from_outside("one three");
    d.redo();
    assert_eq!((d.text(), d.can_redo()), ("one three".into(), false));
}

#[test]
fn a_hidden_backslash_goes_with_its_sign() {
    let mut d = doc(r"2 \* 3 \*");
    d.select(at(0, 3), at(0, 4));
    assert_eq!(d.copy().unwrap(), r"\*");
    edit(&mut d, Edit::Delete);
    assert_eq!(d.text(), r"2  3 \*");
    d.undo();
    assert_eq!(d.text(), r"2 \* 3 \*");
    // Beside the sign the backslash is on show, and each goes by itself.
    d.move_to(at(0, 4));
    assert_eq!(d.shown(0).text, r"2 \* 3 *");
    edit(&mut d, Edit::Backspace);
    assert_eq!(d.text(), r"2 \ 3 \*");
    let d = doc(r"\*https://x.org");
    let around = d.link_around(at(0, 2)).map(|(r, _)| r);
    assert_eq!(around, Some(2..15));
}

/// Performs edits at a place of a line and gives the text and the caret.
fn after(line: &str, col: usize, edits: &[Edit]) -> (String, usize) {
    let mut d = doc(line);
    d.move_to(at(0, col));
    for e in edits {
        edit(&mut d, e.clone());
    }
    (d.text(), d.caret().col)
}

#[test]
fn typing_at_the_ends_of_a_drawn_link_goes_where_the_caret_came_from() {
    let line = "a [bc](u) d";
    let mut d = doc(line);
    let mut places = vec![0];
    for _ in 0..7 {
        go(&mut d, [mv(Motion::Right)]);
        places.push(d.caret().col);
    }
    // The bracket and the address are stepped over.
    assert_eq!(places, [0, 1, 2, 4, 5, 10, 11, 11]);
    let mut places = vec![];
    for _ in 0..7 {
        go(&mut d, [mv(Motion::Left)]);
        places.push(d.caret().col);
    }
    assert_eq!(places, [10, 9, 4, 3, 1, 0, 0]);
    let x = [Edit::Insert('x')];
    assert_eq!(after(line, 2, &x), ("a x[bc](u) d".into(), 3));
    assert_eq!(after(line, 3, &x), ("a [xbc](u) d".into(), 4));
    assert_eq!(after(line, 5, &x), ("a [bcx](u) d".into(), 6));
    assert_eq!(after(line, 9, &x), ("a [bc](u)x d".into(), 10));
    assert_eq!(after("a [bc](u)", 5, &[]).1, 5);
}

#[test]
fn the_end_of_a_line_is_behind_a_link_there() {
    let mut d = doc("a [bc](u)\n[de](v)");
    go(&mut d, [mv(Motion::End)]);
    assert_eq!(d.caret(), at(0, 9));
    d.move_to(at(0, 5));
    go(&mut d, [mv(Motion::Right)]);
    assert_eq!(d.caret(), at(0, 9));
    go(&mut d, [mv(Motion::Right)]);
    assert_eq!(d.caret(), at(1, 0));
    d.move_to(at(1, 2));
    go(&mut d, [mv(Motion::Home)]);
    assert_eq!(d.caret(), at(1, 0));
    // A click on the last letter is in the link, one beside the text is not.
    let click = |x, y| Action::Click {
        at: Point { x, y },
        select: false,
    };
    go(&mut d, [click(4.0, 0.0), Action::Release]);
    assert_eq!(d.caret(), at(0, 5));
    go(&mut d, [click(9.0, 0.0), Action::Release]);
    assert_eq!(d.caret(), at(0, 9));
}

#[test]
fn deleting_in_a_drawn_link_leaves_its_marks_until_nothing_is_left() {
    let line = "a [bc](u) d";
    let back = Edit::Backspace;
    assert_eq!(
        after(line, 9, std::slice::from_ref(&back)),
        ("a [b](u) d".into(), 4)
    );
    assert_eq!(
        after(line, 9, &[back.clone(), back.clone()]),
        ("a  d".into(), 2)
    );
    assert_eq!(
        after(line, 3, std::slice::from_ref(&back)),
        ("a[bc](u) d".into(), 1)
    );
    assert_eq!(after(line, 5, &[Edit::Delete]), ("a [bc](u)d".into(), 5));
    // A selection from the text before into the link, and out of it.
    let over = |from, to, e: Edit| {
        let mut d = doc(line);
        d.select(at(0, from), at(0, to));
        edit(&mut d, e);
        d.text()
    };
    assert_eq!(over(0, 4, back.clone()), "[c](u) d");
    assert_eq!(over(4, 11, back), "a [b](u)");
    assert_eq!(over(0, 4, Edit::Insert('x')), "x[c](u) d");
    assert_eq!(over(3, 5, Edit::Insert('x')), "a [x](u) d");
    assert_eq!(over(2, 9, Edit::Insert('x')), "a x d");
    assert_eq!(over(2, 11, Edit::Insert('x')), "a x");
}

#[test]
fn a_new_line_in_a_drawn_link_makes_two() {
    assert_eq!(
        after("a [bc](u) d", 4, &[Edit::Enter]),
        ("a [b](u)\n[c](u) d".into(), 0)
    );
    assert_eq!(
        after("- [bc](u)", 4, &[Edit::Enter]),
        ("- [b](u)\n- [c](u)".into(), 2)
    );
    // At its ends it stays one.
    assert_eq!(
        after("a [bc](u)", 5, &[Edit::Enter]),
        ("a [bc](u)\n".into(), 0)
    );
    assert_eq!(after("[bc](u)", 1, &[Edit::Enter]), ("\n[bc](u)".into(), 0));
}

#[test]
fn a_bracket_in_a_drawn_link_does_not_end_it() {
    assert_eq!(
        after("[bc](u)", 2, &[Edit::Insert(']')]),
        (r"[b\]c](u)".into(), 4)
    );
    assert_eq!(after("[bc](u)", 3, &[Edit::Insert('\\')]).0, r"[bc\\](u)");
}

#[test]
fn a_part_of_a_drawn_link_is_copied_without_its_marks() {
    let mut d = doc("a [bcd](u) e");
    let mut copy = |from, to| {
        d.select(at(0, from), at(0, to));
        d.copy().unwrap()
    };
    assert_eq!(copy(0, 4), "a b");
    assert_eq!(copy(5, 12), "d e");
    assert_eq!(copy(3, 6), "[bcd](u)");
    assert_eq!(copy(0, 12), "a [bcd](u) e");
}

#[test]
fn a_link_is_text_until_the_caret_leaves_it() {
    let mut d = doc("a [bc](u) d");
    d.move_to(at(0, 4));
    assert_eq!(d.shown(0).text, "a bc d");
    go(&mut d, [Action::ShowAddress]);
    assert_eq!(d.shown(0).text, "a [bc](u) d");
    d.move_to(at(0, 8));
    typed(&mut d, "v");
    assert_eq!(d.shown(0).text, "a [bc](uv) d");
    // Also while something is changed elsewhere.
    d.change_from_outside("new\na new [bc](uv) d");
    assert_eq!(d.shown(1).text, "a new [bc](uv) d");
    go(&mut d, [mv(Motion::DocumentStart)]);
    assert_eq!(d.shown(1).text, "a new bc d");
    // A caret that the app puts into an address opens it.
    d.move_to(at(1, 12));
    assert_eq!(d.shown(1).text, "a new [bc](uv) d");
    // Also where brackets were typed into the open link, and what they begin is no link yet.
    let mut d = doc("a [bc](u) d");
    d.move_to(at(0, 3));
    go(&mut d, [Action::ShowAddress]);
    go(&mut d, [Action::Edit(Edit::Paste(Arc::new("[[".into())))]);
    d.move_to(at(0, 9));
    assert_eq!(d.text(), "a [[[bc](u) d");
    assert_eq!(d.shown(0).text, "a [[[bc](u) d");
}

#[test]
fn a_link_that_is_typed_is_drawn_when_it_is_complete() {
    let mut d = doc("");
    typed(&mut d, "[bc](u");
    assert_eq!(d.shown(0).text, "[bc](u");
    typed(&mut d, ")");
    assert_eq!(d.shown(0).text, "bc");
    typed(&mut d, " x");
    assert_eq!(d.shown(0).text, "bc x");
    // Without a text there would be nothing to see, so it is none.
    let mut d = doc("a [](u) [[]] b");
    go(&mut d, [mv(Motion::DocumentEnd)]);
    assert_eq!(d.shown(0).text, "a [](u) [[]] b");
}

#[test]
fn words_are_those_that_are_seen() {
    let mut d = doc("see [the site](https://x.org) now");
    let mut places = vec![];
    for m in [Motion::WordRight; 4]
        .into_iter()
        .chain([Motion::WordLeft; 4])
    {
        go(&mut d, [mv(m)]);
        places.push(d.caret().col);
    }
    assert_eq!(places, [3, 8, 13, 33, 30, 9, 5, 0]);
    d.move_to(at(0, 13));
    d.move_to(at(0, 10));
    go(&mut d, [Action::SelectWord]);
    assert_eq!(d.copy().as_deref(), Some("site"));
}

#[test]
fn a_path_keeps_its_backslashes_when_a_letter_comes_behind_them() {
    for (line, col, new) in [(r"C:\\_x", 4, r"C:\\a_x"), (r"\\nas\\.b", 7, r"\\nas\\a.b")] {
        let mut d = doc(line);
        d.move_to(at(0, col));
        typed(&mut d, "a");
        assert_eq!(d.text(), new);
        d.undo();
        assert_eq!(d.text(), line);
    }
}

#[test]
fn backslashes_look_as_they_did_when_a_letter_comes_behind_them() {
    let seen = |d: &Document| {
        markdown_text::show(&d.lines()[0], markdown_text::Reveal::Hidden, d.syntax()).text
    };
    // In front of the end of the link two stand for one.
    let mut d = doc(r"[a\\](u)");
    d.move_to(at(0, 4));
    assert_eq!(seen(&d), r"a\");
    typed(&mut d, "b");
    assert_eq!(d.text(), r"[a\b](u)");
    let mut d = doc("[a](u)");
    d.move_to(at(0, 2));
    typed(&mut d, r"\\x");
    assert_eq!(d.text(), r"[a\\x](u)");
    assert_eq!(seen(&d), r"a\\x");
    // The sign goes, and a letter is next.
    let mut d = doc(r"a\\\*b");
    d.move_to(at(0, 5));
    edit(&mut d, Edit::Backspace);
    // The one before the sign was on show with the caret at it.
    assert_eq!(d.text(), r"a\\b");
    // Typed signs are what they are.
    let mut d = doc("");
    typed(&mut d, r"\\server\share");
    assert_eq!(d.text(), r"\\server\share");
    assert_eq!(seen(&d), r"\\server\share");
}

#[test]
fn a_sign_right_before_a_link_leaves_it_a_link() {
    for (sign, text) in [('\\', r"a\\[b](u)"), ('!', r"a\![b](u)"), ('*', "a*[b](u)")] {
        let mut d = doc("a[b](u)");
        d.move_to(at(0, 1));
        edit(&mut d, Edit::Insert(sign));
        assert_eq!(d.text(), text);
        assert!(d.link_at(at(0, text.len() - 1)).is_some());
        edit(&mut d, Edit::Backspace);
        assert_eq!(d.text(), "a[b](u)");
    }
}

/// In a path every backslash is on show, so a sign there that needs one for a link makes it a path no longer.
#[test]
fn a_sign_typed_in_a_path_beside_a_link_shows_once() {
    let types = |line: &str, col: usize, signs: &str, shown: &str, text: &str| {
        let mut d = doc(line);
        d.move_to(at(0, col));
        for c in signs.chars() {
            edit(&mut d, Edit::Insert(c));
        }
        let seen = |d: &Document| {
            let mut other = Document::new(&d.text());
            other.set_active(false);
            other.shown(0).text
        };
        assert_eq!((seen(&d).as_str(), d.text().as_str()), (shown, text));
        assert!(d.link_at(at(0, text.len() - 2)).is_some(), "{text}");
        while d.can_undo() {
            d.undo();
        }
        assert_eq!(d.text(), line);
    };
    // Right before a link.
    types(r"C:\a[b](u)", 4, r"\", r"C:\a\b", r"C\:\a\\[b](u)");
    types(r"in C:\[b](u)", 6, "x\\", r"in C:\x\b", r"in C\:\x\\[b](u)");
    // Into the words of one, within them and at their end.
    types(r"[C:\ab](u)", 5, "]", r"C:\a]b", r"[C\:\a\]b](u)");
    types(r"[C:\ab](u)", 6, r"\", r"C:\ab\", r"[C\:\ab\\](u)");
    types(r"[C:\ab](u)", 6, "]", r"C:\ab]", r"[C\:\ab\]](u)");
    // What needs none leaves the path as it is.
    types(r"[C:\ab](u)", 5, r"\", r"C:\a\b", r"[C:\a\b](u)");
    types(r"C:\a [b](u)", 4, r"\", r"C:\a\ b", r"C:\a\ [b](u)");
}
