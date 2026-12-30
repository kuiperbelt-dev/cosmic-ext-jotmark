//! The formatted view: where the caret goes, what keys do there, and what the text is then. `‸` is the caret in the
//! Markdown, on its side of the hidden signs; `⟨` and `⟩` are the ends of a selection.

use markdown_text::{Action, Command, Document, Edit, Motion, Plain, Point, Pos, Syntax};

const SYNTAX: Syntax = Syntax {
    note_links: true,
    tags: true,
    embed: Some(|l| (l.starts_with("![") && l.ends_with(')')).then_some(5.0)),
};

fn open(marked: &str) -> Document {
    let clean = marked.replace(['‸', '⟨', '⟩'], "");
    let mut d = Document::with_syntax(&clean, SYNTAX);
    let place = |c: char| {
        let at = marked.find(c)?;
        Some(marked[..at].replace(['‸', '⟨', '⟩'], "").len())
    };
    let caret = place('‸').or(place('⟩')).unwrap_or(0);
    let anchor = place('⟨').map(|a| d.pos(a));
    d.select(anchor, d.pos(caret));
    d
}

fn marked(d: &Document) -> String {
    let mut text = d.text();
    text.insert(d.offset(d.caret()), '‸');
    text
}

fn act(d: &mut Document, key: &str) {
    let mv = Action::Move;
    let sel = Action::Select;
    let action = match key {
        "Left" => mv(Motion::Left),
        "Right" => mv(Motion::Right),
        "Up" => mv(Motion::Up),
        "Down" => mv(Motion::Down),
        "Home" => mv(Motion::Home),
        "End" => mv(Motion::End),
        "WordLeft" => mv(Motion::WordLeft),
        "WordRight" => mv(Motion::WordRight),
        "SelectRight" => sel(Motion::Right),
        "SelectLeft" => sel(Motion::Left),
        "SelectAll" => Action::SelectAll,
        "Enter" => Action::Edit(Edit::Enter),
        "Back" => Action::Edit(Edit::Backspace),
        "Del" => Action::Edit(Edit::Delete),
        "Undo" => Action::Undo,
        "Redo" => Action::Redo,
        other => {
            let command = Command::from_name(&other.to_lowercase());
            Action::Format(command.unwrap_or_else(|| panic!("no key {other}")))
        }
    };
    d.perform(action, &mut Plain::default());
}

/// Keys: letters are typed, `<Name>` is a key, `<Name*3>` is pressed three times.
fn keys(d: &mut Document, mut all: &str) {
    while let Some(c) = all.chars().next() {
        let named = all.strip_prefix('<').and_then(|r| r.split_once('>'));
        let Some((name, rest)) = named.filter(|(n, _)| n.starts_with(char::is_uppercase)) else {
            d.perform(Action::Edit(Edit::Insert(c)), &mut Plain::default());
            all = &all[c.len_utf8()..];
            continue;
        };
        let (name, times) = name.split_once('*').unwrap_or((name, "1"));
        for _ in 0..times.parse().expect("a number") {
            act(d, name);
        }
        all = rest;
    }
}

/// What keys make of a text. What was changed can be undone to the byte.
#[track_caller]
fn gives(start: &str, pressed: &str, end: &str) {
    let mut d = open(start);
    let was = d.text();
    keys(&mut d, pressed);
    assert_eq!(marked(&d), end, "{pressed} in {start}");
    let fresh = Document::with_syntax(&d.text(), SYNTAX);
    let shown = |d: &Document| {
        (0..d.lines().len())
            .map(|i| d.lines()[i].kind())
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(&d), shown(&fresh));
    while d.can_undo() {
        d.undo();
    }
    assert_eq!(d.text(), was, "undone after {pressed} in {start}");
}

#[track_caller]
fn pastes(start: &str, text: &str, end: &str) {
    let mut d = open(start);
    let was = d.text();
    d.perform(
        Action::Edit(Edit::Paste(std::sync::Arc::new(text.to_string()))),
        &mut Plain::default(),
    );
    assert_eq!(marked(&d), end, "{text:?} in {start}");
    d.undo();
    assert_eq!(d.text(), was);
    assert!(!d.can_undo());
}

fn bold(d: &Document) -> bool {
    d.formats().is_on(Command::Bold)
}

/// Whether Bold is lit after each press of a key, with the place.
fn walk(d: &mut Document, key: &str, times: usize) -> Vec<(usize, bool)> {
    (0..times)
        .map(|_| {
            keys(d, key);
            (d.caret().col, bold(d))
        })
        .collect()
}

#[test]
fn the_caret_keeps_to_the_side_that_it_came_from() {
    // a **big** b
    let mut d = open("a ‸**big** b");
    assert!(!bold(&d));
    assert_eq!(
        walk(&mut d, "<Right>", 4),
        [(5, true), (6, true), (7, true), (10, false)]
    );
    assert_eq!(walk(&mut d, "<Left>", 1), [(9, false)]);
    assert_eq!(
        walk(&mut d, "<Left>", 4),
        [(6, true), (5, true), (4, true), (1, false)]
    );
}

#[test]
fn a_backslash_and_its_sign_are_one_step() {
    let mut d = open("‸a \\*b");
    assert_eq!(
        walk(&mut d, "<Right>", 4),
        [(1, false), (2, false), (4, false), (5, false)]
    );
    assert_eq!(
        walk(&mut d, "<Left>", 3),
        [(4, false), (2, false), (1, false)]
    );
}

#[test]
fn home_and_end_know_the_format() {
    let mut d = open("**big** b‸");
    keys(&mut d, "<Home>");
    assert_eq!((d.caret().col, bold(&d)), (2, true));
    let mut d = open("‸a **big**");
    keys(&mut d, "<End>");
    assert_eq!((d.caret().col, bold(&d)), (7, true));
    let mut d = open("x\n# Tit‸le");
    keys(&mut d, "<Home>");
    assert_eq!(d.caret(), Pos::new(1, 2));
    keys(&mut d, "<Home>");
    assert_eq!(d.caret(), Pos::new(1, 2));
    keys(&mut d, "<Left>");
    assert_eq!(d.caret(), Pos::new(0, 1));
}

#[test]
fn links_and_code_can_be_left_at_the_end_of_a_line() {
    gives("see `cod‸e`", "<Right>", "see `code‸`");
    gives("see `cod‸e`", "<Right*2>", "see `code`‸");
    gives("see `cod‸e`", "<End>", "see `code`‸");
    gives("`c‸ode` b", "<Left>", "`‸code` b");
    gives("`c‸ode` b", "<Left*2>", "‸`code` b");
    gives("`c‸ode` b", "<Home>", "‸`code` b");
    gives("see `cod‸e` b", "<Right*2>", "see `code` ‸b");
    gives("see `code` ‸b", "<Left>", "see `code`‸ b");
    gives("see `code‸`", "<Right> and", "see `code` and‸");
    gives("[site‸](u)", "<Right>.", "[site](u).‸");
    gives("[sit‸e](u)", "<End>.", "[site](u).‸");
}

fn click(d: &mut Document, x: f32, y: f32) {
    let mut shape = Plain::default();
    let at = Point { x, y };
    d.perform(Action::Click { at, select: false }, &mut shape);
    d.perform(Action::Release, &mut shape);
}

#[test]
fn a_click_is_as_the_letter_before() {
    // Seen: a big b
    let at = |text: &str, x: f32| {
        let mut d = open(text);
        click(&mut d, x, 0.0);
        marked(&d)
    };
    assert_eq!(at("a **big** b", 5.0), "a **big‸** b");
    assert_eq!(at("a **big** b", 2.0), "a ‸**big** b");
    assert_eq!(at("**big** b", 0.0), "**‸big** b");
    assert_eq!(at("a **big**", 40.0), "a **big‸**");
    assert_eq!(at("a `code`", 40.0), "a `code`‸");
    assert_eq!(at("a [site](u)", 40.0), "a [site](u)‸");
    assert_eq!(at("a \\* b", 3.0), "a \\*‸ b");
}

#[test]
fn up_and_down_land_like_a_click() {
    gives("abcde‸\nxx **big** b", "<Down>", "abcde\nxx **bi‸g** b");
    gives("abcdef‸\nxx **big** b", "<Down>", "abcdef\nxx **big‸** b");
    gives("# Title\nx‸", "<Up*2>", "# ‸Title\nx");
}

#[test]
fn typing_goes_on_in_the_format_of_the_side() {
    gives("a **big‸** b", "s", "a **bigs‸** b");
    gives("a **big**‸ b", "s", "a **big**s‸ b");
    gives("a **big‸** b", "<Bold>s", "a **big**s‸ b");
    gives("a **big**‸ b", "<Bold>s", "a **bigs‸** b");
    gives("**‸big** b", "x", "**x‸big** b");
    gives("a **bi‸g**", "<Bold>x", "a bix‸g");
    gives("a ‸b", "<Bold>new", "a **new‸**b");
    gives("*big* ‸x", "<Left>, y", "*big*, y‸ x");
}

#[test]
fn spaces_at_an_edge_keep_the_format_for_the_next_letter() {
    let mut d = open("**big‸**");
    keys(&mut d, " ");
    assert_eq!(marked(&d), "**big** ‸");
    assert!(bold(&d));
    keys(&mut d, "t");
    assert_eq!(marked(&d), "**big t‸**");
    gives("**big‸**", "  t", "**big  t‸**");
    gives("**big‸**", " <Bold>t", "**big** t‸");
    gives("*big‸*", " ", "*big* ‸");
    gives("*big‸*", " t", "*big t‸*");
    gives("a‸", "<Bold> b", "a **b‸**");
}

#[test]
fn a_letter_in_a_slanted_word_is_slanted() {
    gives("*big*‸ b", "s", "*bigs*‸ b");
    gives("big‸ b", "<Italic>s", "bigs‸ b");
    gives("*big*‸", "s, t", "*bigs*, t‸");
}

#[test]
fn a_selection_is_typed_over_in_its_first_format() {
    gives("a **⟨big⟩** b", "x", "a **x‸** b");
    gives("a **bi⟨g** b⟩", "x", "a **bix‸**");
    gives("a ⟨b **c⟩d**", "x", "a x‸**d**");
    gives("⟨one\ntwo⟩", "gone", "gone‸");
    gives("[⟨site⟩](u)", "page", "[page‸](u)");
}

#[test]
fn signs_are_characters() {
    gives("a‸ b", "*", "a*‸ b");
    gives("‸a*", "*", "\\*‸a*");
    gives("‸", "5 * 3 and snake_case", "5 * 3 and snake_case‸");
    gives("‸", "2*3*4", "2*3\\*4‸");
    gives("a **big‸** b", "*", "a **big\\*‸** b");
    gives("‸ a", "#", "\\#‸ a");
    gives("a [‸b](u)", "]", "a [\\]‸b](u)");
}

#[test]
fn backspace_and_delete_take_a_letter() {
    gives("a **big‸** b", "<Back>", "a **bi‸** b");
    gives("a **big**‸ b", "<Back>", "a **bi**‸ b");
    gives("a **big**‸ b", "<Del>", "a **big**‸b");
    gives("*a b‸*", "<Back>", "*a* ‸");
    gives("**a** ‸**b**", "<Back>", "**a‸b**");
    gives("*a* ‸b", "<Back>", "a‸b");
    gives("\\* ‸a*", "<Back>", "\\*‸a*");
    gives("a \\*‸ b", "<Back>", "a ‸ b");
    gives("a `b‸` c", "<Back>", "a ‸ c");
    gives("# *it‸* ", "<Back*2>", "#  ‸");
}

#[test]
fn a_format_without_text_goes_and_the_next_letter_has_it() {
    let mut d = open("a **b‸** c");
    keys(&mut d, "<Back>");
    assert_eq!(marked(&d), "a ‸ c");
    assert!(bold(&d));
    keys(&mut d, "d");
    assert_eq!(marked(&d), "a **d‸** c");
    keys(&mut d, "<Back><Left><Right>");
    assert!(!bold(&d));
}

#[test]
fn backspace_at_the_start_makes_plain_text() {
    gives("# ‸Title", "<Back>", "‸Title");
    gives("- ‸a", "<Back>", "‸a");
    gives("- [x] ‸a", "<Back>", "‸a");
    gives("> ‸a", "<Back>", "‸a");
    gives("- ‸\\# a", "<Back>", "‸\\# a");
    gives("- **‸a**", "<Back>", "**‸a**");
    gives("a\n‸b", "<Back>", "a‸b");
    gives("# a\n‸*b*", "<Back>", "# a‸b");
    gives("# a\n‸**b**", "<Back>", "# a‸**b**");
    gives("\n‸# b", "<Back*2>", "‸b");
    gives("- a‸\n- b", "<Del>", "- a‸b");
    gives("a **b‸**\n**c** d", "<Del>", "a **b‸c** d");
}

#[test]
fn enter_parts_a_line_and_backspace_takes_it_back() {
    gives("a **big‸ tent** z", "<Enter>", "a **big**\n‸ **tent** z");
    gives("a **big‸ tent** z", "<Enter><Back>", "a **big‸ tent** z");
    gives("a **bi‸g** z", "<Enter>x", "a **bi**\n**x‸g** z");
    gives("# ‸Title", "<Enter>", "\n# ‸Title");
    gives("# Ti‸tle", "<Enter>", "# Ti\n‸tle");
    gives("# Ti‸tle", "<Enter><Back>", "# Ti‸tle");
    gives("‸ab", "<Enter><Right><Back*2>", "‸b");
    gives("a ‸# x", "<Enter>", "a \n‸\\# x");
    gives("- a‸b", "<Enter>", "- a\n- ‸b");
    gives("- a\n- ‸", "<Enter>", "- a\n‸");
    gives("1. a‸\n2. b", "<Enter>c", "1. a\n2. c‸\n3. b");
    gives("- [x] a‸", "<Enter>", "- [x] a\n- [ ] ‸");
    gives("[[Plan]]‸ x", "<Enter>", "[[Plan]]\n‸ x");
}

#[test]
fn deleting_over_lines_leaves_no_signs() {
    gives("a **b⟨c**\nd **e⟩f** g", "<Back>", "a **b‸f** g");
    gives("- a\n⟨- b\n⟩- c", "<Back>", "- a\n- ‸c");
    gives("# a⟨b\n- c⟩d", "<Del>", "# a‸d");
    gives("⟨# ab\n- c⟩d", "<Del>", "- ‸d");
    gives("⟨a\n**b**⟩", "<Back>", "‸");
    gives("[[Plan]]‸\n[[Plan]] x", "<Del>", "[[Plan]]‸[[Plan]] x");
}

#[test]
fn copies_have_their_format() {
    let copy = |t: &str| open(t).clip().expect("letters").markdown;
    assert_eq!(copy("a **b⟨i⟩g**"), "**i**");
    assert_eq!(copy("a **⟨big⟩**"), "**big**");
    assert_eq!(copy("⟨a **bi⟩g**"), "a **bi**");
    assert_eq!(copy("- ⟨a\n- b⟩"), "- a\n- b");
    assert_eq!(copy("# ⟨a\nb⟩"), "# a\nb");
}

#[test]
fn pasted_markdown_is_read() {
    pastes("a ‸ b", "**x**", "a **x**‸ b");
    pastes("a **b‸** c", "x *y*", "a **bx *y*‸** c");
    pastes("‸", "# T\n- a", "# T\n- a‸");
    pastes("a‸b", "# x", "a# x‸b");
    pastes("‸b", "# x", "# x‸b");
    pastes("- a‸b", "- c\n- d", "- ac\n- d‸b");
    pastes("1. a\n2. ‸c", "2. b\n", "1. a\n2. b\n3. ‸c");
    pastes("a **b‸c** d", "x\ny", "a **bx**\n**y‸c** d");
    pastes(
        "a **b‸c** d",
        "```\nx\n```",
        "a **b**\n\n```\nx\n```\n‸\n**c** d",
    );
    pastes("```\na‸b\n```", "*x*\n- y", "```\na*x*\n- y‸b\n```");
    pastes("[si‸te](u)", "x", "[six‸te](u)");
}

#[test]
fn code_blocks_are_edited_without_their_fences() {
    gives("a‸\n```\nx\n```\nb", "<Right>", "a\n```\n‸x\n```\nb");
    gives("a\n```\n‸x\n```\nb", "<Left>", "a‸\n```\nx\n```\nb");
    gives("a\n```\nx‸\n```\nb", "<Right>", "a\n```\nx\n```\n‸b");
    gives("a‸\n```\nx\n```\nb", "<Down>", "a\n```\nx‸\n```\nb");
    gives("```\nx‸\n```\nb", "<Down>", "```\nx\n```\nb‸");
    gives("```\n‸\n```", "**a** # -", "```\n**a** # -‸\n```");
    gives("```\n‸\n```", "```", "~~~\n```‸\n~~~");
    gives("```\na\n\n‸\n```\nb", "<Enter>", "```\na\n```\n‸\nb");
    gives("```\na\n\n‸\n```", "<Enter>c", "```\na\n```\nc‸");
    gives("```\na\n\n‸", "<Enter>", "```\na\n```\n‸");
    gives("x\n```sh\n‸*a*\n# b\n```", "<Back>", "x\n‸\\*a\\*\n\\# b");
    gives("x\n```\n‸\n```", "<Back>", "x\n‸");
    gives("```\nx‸\n```", "<Right>y", "```\nx\n```\ny‸");
    gives("```\n‸x\n```", "<Left>y", "y‸\n```\nx\n```");
    gives("```\nx‸\n```\nb", "<Del>", "```\nx‸\n```\nb");
    gives("```\nx\n```\n‸b", "<Back>", "```\nx‸\n```\nb");
    gives("```\nx\n```\n‸\nb", "<Back>", "```\nx‸\n```\nb");
    gives("a⟨b\n```\nx⟩y\n```\nc", "<Back>", "a‸\n```\ny\n```\nc");
    gives("```\nx⟨y\n```\na⟩b", "<Back>", "```\nx‸\n```\nb");
    gives("a\n`⟨``\nx⟩y\n```", "z", "a\n```\nz‸y\n```");
    gives("a\n```\nx⟨y\n```⟩\nb", "<Back>", "a\n```\nx‸\n```\nb");
    gives("a⟨\n```\nxy\n```⟩\nb", "<Back>", "a‸\nb");
    gives("⟨a\n```\nx⟩\n```\nc", "<Back>", "```\n‸\n```\nc");
}

#[test]
fn rules_and_pictures_are_one_thing() {
    gives("a‸\n---\nb", "<Right>", "a\n‸---\nb");
    gives("a‸\n---\nb", "<Right*2>", "a\n---‸\nb");
    gives("a‸\n---\nb", "<Right*3>", "a\n---\n‸b");
    gives("a\n---‸\nb", "x", "a\n---\nx‸\nb");
    gives("a\n‸---\nb", "x", "a\nx‸\n---\nb");
    gives("a\n---‸\nb", "<Back>", "a\n‸\nb");
    gives("a\n‸---\nb", "<Del>", "a\n‸\nb");
    gives("a\n---\n‸b", "<Back>", "a\n---‸\nb");
    gives("a\n---\n‸\nb", "<Back>", "a\n---‸\nb");
    gives("![a](b)‸", "x", "![a](b)\nx‸");
    gives("![a](b)‸", "<Back>", "‸");
}

#[test]
fn an_element_is_text_while_it_is_typed() {
    let mut d = open("‸");
    keys(&mut d, "![a](b)");
    assert_eq!(marked(&d), "![a](b)‸");
    assert_eq!(d.shown(0).text, "![a](b)");
    keys(&mut d, "<Enter>");
    assert_eq!(marked(&d), "![a](b)\n‸");
}

#[test]
fn writing_in_a_cell_changes_no_byte_of_another() {
    let head = "| Item  |  Price |\n|:------|-------:|\n";
    let all = |rows: &str| format!("{head}{rows}");
    let row = all("| Tiles |   12‸ |\n| Sink|90|");
    for (pressed, rows) in [
        ("0 kr", "| Tiles |   120 kr‸ |\n| Sink|90|"),
        ("|", "| Tiles |   12\\|‸ |\n| Sink|90|"),
        ("| b<Left*2><Back>", "| Tiles |   12‸ b |\n| Sink|90|"),
        ("<Bold>x", "| Tiles |   12**x‸** |\n| Sink|90|"),
        ("<Left*2><Back>", "| Tiles |   ‸12 |\n| Sink|90|"),
        ("<Del>", "| Tiles |   12‸ |\n| Sink|90|"),
        ("<Left*3>s", "| Tiless‸ |   12 |\n| Sink|90|"),
        ("<Left*3> *Fine*", "| Tiles *Fine*‸ |   12 |\n| Sink|90|"),
        ("<Down>\\", "| Tiles |   12 |\n| Sink|90\\‸ |"),
        ("<Enter*2>x", "| Tiles |   12 |\n| Sink|90|\n\nx‸"),
        ("<Indent*3>x", "| Tiles |   12 |\n| Sink|90|\n| x‸ |  |"),
        ("<SelectLeft*3>x", "x‸"),
    ] {
        let end = if rows == "x‸" {
            rows.into()
        } else {
            all(rows)
        };
        gives(&row, pressed, &end);
    }
    let mut d = open(&row);
    let two_lines = Edit::Paste("a | b\n\n  **c**".to_string().into());
    d.perform(Action::Edit(two_lines), &mut Plain::default());
    let end = "| Tiles |   12a \\| b **c**‸ |\n| Sink|90|";
    assert_eq!(marked(&d), all(end));
    d.insert("\n![](a.png)\n");
    let end = "| Tiles |   12a \\| b **c** |\n| Sink|90|\n\n![](a.png)\n‸";
    assert_eq!(marked(&d), all(end));
}

#[test]
fn rows_and_columns_come_and_go_with_their_alignments() {
    let table = "| a | b‸ |\n| :- | -: |\n| 1 | 2 |\n| 3 | 4 |";
    gives(
        table,
        "<Add-Row>x",
        "| a | b |\n| :- | -: |\n|  | x‸ |\n| 1 | 2 |\n| 3 | 4 |",
    );
    gives(
        table,
        "<Down><Delete-Row>",
        "| a | b |\n| :- | -: |\n| 3 | 4‸ |",
    );
    gives(table, "<Down><Delete-Row*2>", "‸");
    gives(table, "<Delete-Column>", "| a‸ |\n| :- |\n| 1 |\n| 3 |");
    gives(
        "a‸ | b\n-|:-:\n1 | 2",
        "<Add-Column>",
        "a | ‸ | b\n-| --- |:-:\n1 |  | 2",
    );
    gives(
        "one‸ two\nend",
        "<Insert-Table>",
        "one two\n\n| ‸ |  |\n| --- | --- |\n|  |  |\n|  |  |\n\nend",
    );
}

#[test]
fn no_sign_is_on_show_wherever_the_caret_is() {
    let text = "# A **b** *c*\n- [x] ~~d~~ [e](u) [[F|g]] \\*h `i`\n> ==j==\n\n```\nk\n```\n---";
    let mut d = open(text);
    let seen = ["A b c", "d e g *h i", "j", "", "", "k", "", ""];
    for at in 0..=text.len() {
        d.move_to(d.pos(at));
        for (i, line) in seen.iter().enumerate() {
            assert_eq!(d.shown(i).text, *line, "caret at {at}");
        }
    }
    assert_eq!(d.text(), text);
}

#[test]
fn a_line_joined_into_a_table_keeps_the_caret_at_its_letter() {
    let head = "| a |\n| - |\n";
    for (line, col, joined) in [
        ("[\u{e9}t\u{e9}](u)", 8, "[\u{e9}t\u{e9}](u)"),
        ("> \u{65e5}", 5, "> \u{65e5}"),
    ] {
        let mut d = Document::new(&format!("{head}{line}\n| 1 |"));
        d.move_to(Pos::new(2, line.len()));
        d.perform(Action::Edit(Edit::Delete), &mut Plain::default());
        assert_eq!(d.text(), format!("{head}{joined}| 1 |"));
        // Behind the last letter of the line that was there, which is one of its own places.
        let want = if line.starts_with('[') {
            [6, 9]
        } else {
            [col, col]
        };
        assert!(want.contains(&d.caret().col), "{:?}", d.caret());
    }
}

#[test]
fn a_sign_behind_an_address_leaves_the_links_beside_it() {
    let mut d = Document::new("[a](u)[b](v) *https://z.org");
    d.move_to(Pos::new(0, 27));
    d.perform(Action::Edit(Edit::Insert('*')), &mut Plain::default());
    let text = d.text();
    assert!(text.starts_with("[a](u)[b](v) "), "{text:?}");
    let seen = text["[a](u)[b](v) ".len()..].replace('\\', "");
    assert_eq!(seen, "*https://z.org*");
}

#[test]
fn a_mark_of_exclamation_before_a_link_makes_no_picture_of_it() {
    let syntax = Syntax {
        note_links: true,
        ..Syntax::default()
    };
    let open = |text: &str, col: usize| {
        let mut d = Document::with_syntax(text, syntax);
        d.move_to(Pos::new(0, col));
        d
    };
    let edit = |d: &mut Document, e: Edit| d.perform(Action::Edit(e), &mut Plain::default());
    // Typed, or next to the link once what stood between is gone.
    for (text, col, e, want) in [
        ("a [b](u)", 2, Edit::Insert('!'), r"a \![b](u)"),
        ("a [[N]]", 2, Edit::Insert('!'), r"a \![[N]]"),
        ("a! [b](u)", 3, Edit::Backspace, r"a\![b](u)"),
        ("a! [[N]]", 2, Edit::Delete, r"a\![[N]]"),
        (
            "a [b](u)",
            2,
            Edit::Paste("so!".to_string().into()),
            r"a so\![b](u)",
        ),
        (
            "a!",
            2,
            Edit::Paste("[b](u)".to_string().into()),
            r"a\![b](u)",
        ),
        // Not beside a link it is a letter like others, and a picture that is there stays one.
        ("a [b](u)", 1, Edit::Insert('!'), "a! [b](u)"),
        ("![b](u) c", 9, Edit::Insert('x'), "![b](u) cx"),
        ("![[N]] c", 8, Edit::Insert('x'), "![[N]] cx"),
    ] {
        let mut d = open(text, col);
        edit(&mut d, e);
        assert_eq!(d.text(), want, "{text:?}");
        d.undo();
        assert_eq!(d.text(), text);
    }
    // A link typed by hand behind it, and one that the app makes there.
    for (typed, want) in [("so![b](u)", r"so\![b](u)"), ("so![[N]]", r"so\![[N]]")] {
        let mut d = open("", 0);
        for c in typed.chars() {
            edit(&mut d, Edit::Insert(c));
        }
        assert_eq!(d.text(), want);
    }
    let mut d = open("so!b", 3);
    d.select(Some(Pos::new(0, 3)), Pos::new(0, 4));
    let link = d.link_to_edit().unwrap();
    assert!(d.set_link(&link, "b", "https://x.org"));
    assert_eq!(d.text(), r"so\![b](https://x.org)");
    assert_eq!(d.caret().col, d.text().len());
    // One whose looks parted the two.
    let mut d = open("a!**[b](u)**", 5);
    d.select(Some(Pos::new(0, 5)), Pos::new(0, 6));
    d.perform(Action::Format(Command::Bold), &mut Plain::default());
    assert_eq!(d.text(), r"a\![b](u)");
}

#[test]
fn a_selection_that_ends_behind_a_backslash_leaves_it() {
    let mut d = Document::new("one\ntwo\\![b](u)");
    d.select(Some(Pos::new(0, 2)), Pos::new(1, 4));
    d.perform(Action::Edit(Edit::Delete), &mut Plain::default());
    assert_eq!(d.text(), r"on\![b](u)");
}

#[test]
fn a_link_to_a_note_goes_with_the_marks_around_it() {
    gives("~~⟨[[Note⟩]]~~\n## Two", "<Back>", "‸\n## Two");
    gives("~~⟨[[Note⟩]]~~\n## Two", "x", "~~x‸~~\n## Two");
    gives("**[[Note‸]]** b", "<Back*4>z", "**z‸** b");
    gives("==⟨[[Note⟩]]== b", "z", "==z‸== b");
    gives("~~⟨[[A]] and [[B⟩]]~~ c", "<Back>", "‸ c");
    gives("**a ⟨b [[Note⟩]]** c", "<Back>", "**a** ‸ c");
    // Of links that stay, the words that are left still lead there.
    gives(
        "[[One⟨ two]] and [[Three⟩ four]]",
        "<Back>",
        "[[One two|One‸]][[Three four| four]]",
    );
    gives("x⟨ y [[Plan⟩ B]]", "<Del>", "x‸[[Plan B| B]]");
}

#[test]
fn what_stood_behind_a_link_begins_no_other_kind_of_line() {
    gives("⟨[[Plan⟩]] - the big one", "<Back>", "‸ \\- the big one");
    gives("[[A‸]]# x", "<Back>", "‸\\# x");
    gives("⟨[[A⟩]]> x", "y", "y‸> x");
    gives("x⟨[[A⟩]]*b*", "<Back>", "x‸b");
}

#[test]
fn a_sign_behind_an_address_is_a_character() {
    gives("*see http://x.y‸", "*", "\\*see http://x.y*‸");
    gives("`see http://x.y‸", "`", "\\`see http://x.y`‸");
    gives("~~see https://x.y‸", "~~", "\\~\\~see https://x.y~~‸");
}

#[test]
fn text_over_a_rule_gets_an_empty_line_between_them() {
    gives(
        "Shopping\n‸\n---\nend",
        "milk",
        "Shopping\nmilk‸\n\n---\nend",
    );
    gives("milk‸", "<Enter>---<Enter>", "milk\n\n---\n‸");
    gives("‸\n---", "a", "a‸\n\n---");
    gives(
        "**Note:** a‸\n\n---",
        "<Enter>b<Back>",
        "**Note:** a\n‸\n\n---",
    );
    // A line of `=` or one `-` is a mark for others too.
    gives("a\n‸", "===", "a\n\\===‸");
    gives("a\n‸", "-", "a\n\\-‸");
    gives("a\n‸", "-b", "a\n-b‸");
    gives("a\n‸", "- b", "a\n- b‸");
    gives("```\n\\+‸\n```", "x", "```\n\\+x‸\n```");
    // One undo takes the letter and the line back, and one that was so before stays.
    gives("a\n‸\n---", "b<Undo>", "a\n‸\n---");
    gives("a‸\n---", "b", "ab‸\n---");
    // What needs no empty line gets none.
    gives("- a\n‸\n---", "<Back>", "- a‸\n---");
    gives("‸\n***", "a", "a‸\n***");
}

#[test]
fn an_empty_line_that_others_need_stays() {
    gives("a\n‸\n---", "<Back>", "a‸\n\n---");
    gives("a‸\n\n---", "<Del>", "a\n\n‸---");
    gives("a\n‸\n---", "<Del>", "a\n\n‸---");
    gives("a\n\n‸---", "<Back>", "a‸\n\n---");
    gives("a\n\n‸\n---", "<Back>", "a\n‸\n---");
    gives("|a|\n|---|\n\n‸b", "<Back>", "|a‸|\n|---|\n\nb");
}

#[test]
fn text_below_a_table_gets_an_empty_line_between_them() {
    let table = "| a | b |\n|---|---|\n| 1 | 2 |";
    let below = |rest: &str| format!("{table}\n{rest}");
    gives(&below("‸\ny"), "milk", &below("\nmilk‸\ny"));
    gives(&format!("{table}‸"), "<Enter>x", &below("\nx‸"));
    gives(&below("‸"), "- x", &below("\n- x‸"));
}

#[test]
fn a_sign_that_others_pair_gets_a_backslash() {
    gives("‸", "2*3*4 = 24", "2*3\\*4 = 24‸");
    gives("**Total 5‸** a", " * net", "**Total 5 \\* net‸** a");
    gives("**Total‸ 5** a", "*", "**Total\\*‸ 5** a");
    gives("a ‸b~ c", "~", "a \\~‸b~ c");
    gives("Dear ‸", "<name>, 5 &lt; 6", "Dear \\<name>, 5 \\&lt; 6‸");
    gives("‸", "a < b & c", "a < b & c‸");
    // Of two lines too, as they are one paragraph.
    gives("*a\nb‸ c", "*", "*a\nb\\*‸ c");
    // A line that the edit is not for keeps its bytes, also where only a backslash there would part the two.
    gives("`a\nb‸ c", "`", "`a\nb`‸ c");
    // What a line begins with within an item.
    gives("- ‸", "2. Platz", "- 2\\. Platz‸");
    gives("- ‸", "* b", "- \\* b‸");
}

#[test]
fn a_format_in_a_word_ends_with_a_letter() {
    gives("**Note:**‸ text", "<Del>", "**Note**:‸text");
    gives("a‸(b) c", "x", "ax‸(b) c");
}

#[test]
fn what_was_read_otherwise_stays_so() {
    for text in [
        "2*3*4 x",
        "a\n---\nb",
        "**Note:**text x",
        "`a\nb` x",
        "- 2. x",
    ] {
        let mut d = Document::with_syntax(text, SYNTAX);
        d.move_to(d.end());
        keys(&mut d, "y");
        assert_eq!(d.text(), format!("{text}y"));
    }
}

#[test]
fn a_quote_without_a_space_loses_its_first_letter() {
    gives(">‸I think so", "<Del>", "> ‸ think so");
    gives(">I‸ think so", "<Back>", "> ‸ think so");
    gives(">>‸ deep", "<Back>", "> ‸ deep");
    gives(">*‸a b*", " ", ">  *‸a b*");
}

#[test]
fn a_block_with_both_fences_gets_longer_ones() {
    gives(
        "```\n~~~\nx‸\n```\nafter",
        "<Enter>```",
        "````\n~~~\nx\n```‸\n````\nafter",
    );
    gives(
        "```\nx‸\n```\nafter",
        "<Enter>~~~",
        "```\nx\n~~~‸\n```\nafter",
    );
    gives(
        "```\nx‸\n```\nafter",
        "<Enter>```",
        "~~~\nx\n```‸\n~~~\nafter",
    );
    // One with a word behind it ends nothing.
    gives("```\nx‸\n```", "<Enter>```sh", "~~~\nx\n```sh‸\n~~~");
    pastes("‸\nafter", "```\nx", "```\nx‸\n```\nafter");
}

#[test]
fn a_fence_typed_by_hand_ends_its_block() {
    gives(
        "‸",
        "```sh<Enter>ls<Enter>```<Enter>b",
        "```sh\nls\n```\nb‸",
    );
    gives(
        "```\nx‸\n```\nafter",
        "<Enter>```<Enter>b",
        "```\nx\n```\nb‸\nafter",
    );
    gives(
        "```\nx‸\n```\n\nafter",
        "<Enter>~~~<Enter>",
        "~~~\nx\n~~~\n‸\nafter",
    );
    // One undo, and they are code again. Then Enter is one in the code.
    gives(
        "```\nx‸\n```",
        "<Enter>```<Enter><Undo>",
        "~~~\nx\n```‸\n~~~",
    );
    gives(
        "```\nx‸\n```",
        "<Enter>```<Enter><Undo><Enter>",
        "~~~\nx\n```\n‸\n~~~",
    );
    // Not in the middle, not with more in the line, and not when it was there.
    gives(
        "```\nx‸\ny\n```",
        "<Enter>```<Enter>",
        "~~~\nx\n```\n‸\ny\n~~~",
    );
    gives("```\nx‸\n```", "```<Enter>", "```\nx```\n‸\n```");
    gives("~~~\nx\n```‸\n~~~", "<Enter>", "~~~\nx\n```\n‸\n~~~");
}

#[test]
fn marks_in_marks_typed_by_hand() {
    gives("‸", "*a **b** c*", "*a **b** c*‸");
    gives("‸", "**a *b* c**", "**a *b* c**‸");
    gives("‸", "*a **b***", "*a **b***‸");
    gives("*a [[N|b‸]]", "*", "\\*a [[N|b*‸]]");
}

#[test]
fn delete_goes_before_a_picture_first() {
    gives("a‸\n![p](u)", "<Del>", "a\n‸![p](u)");
    gives("a‸\n![p](u)", "<Del*2>", "a\n‸");
}

#[test]
fn a_block_taken_apart_makes_no_table() {
    gives("```\n‸| a |\n|---|\n```", "<Back>", "‸| a |\n\\|---|");
}

#[test]
fn both_ends_of_a_selection_are_at_visible_places() {
    let mut d = Document::with_syntax("é**è**ê\nab", SYNTAX);
    d.select(Pos::new(0, 3), Pos::new(1, 1));
    assert_eq!(d.selection(), Some((Pos::new(0, 2), Pos::new(1, 1))));
    keys(&mut d, "<Del>");
    assert_eq!(d.text(), "éb");
}

#[test]
fn signs_of_a_fence_that_come_to_the_start_of_a_line_open_no_code() {
    gives("x‸~~~ y\nb", "<Back>", "‸\\~~~ y\nb");
    gives("a x‸~~~\nb", "<Left><Enter><Del>", "a \n‸\\~~~\nb");
    gives("a\n‸\nb", "~~~", "a\n\\~~~‸\nb");
}

#[test]
fn a_heading_without_a_text_stays_one_at_enter() {
    gives("#‸", "<Enter>", "#\n‸");
    gives("## ‸\na", "<Enter>", "## \n‸\na");
}

#[test]
fn marks_that_others_pair_with_the_next_line_are_written_anew() {
    gives("**b‸**a t\n__c**d**__", "[", "**b**[‸a t\n__c**d**__");
}

#[test]
fn the_words_of_an_address_on_two_lines_stay_on_show() {
    gives("- [a\nb‸", "]: c", "- [a\nb\\]: c‸");
}

#[test]
fn code_that_loses_all_its_letters_goes_also_within_other_marks() {
    gives("# **`⟨a` `b⟩`** c", "<Back>", "#  ‸c");
}

#[test]
fn a_sign_of_the_first_half_that_others_pair_with_the_second_gets_a_backslash() {
    gives(
        "**b>e*old *both‸;* bold**1*",
        "<Enter>",
        "**b>e\\*old *both***\n***‸;* bold**1*",
    );
}

#[test]
fn a_format_in_a_word_ends_before_a_space_too() {
    gives("**- :.**‸ text", "<Del>", "**-** :.‸text");
}

#[test]
fn a_line_of_a_quote_that_would_underline_the_one_above_gets_an_empty_line() {
    let mut d = open("- a‸\n> =");
    d.perform(Action::Format(Command::Quote), &mut Plain::default());
    assert_eq!(d.text(), "> a\n\n> =");
}

#[test]
fn a_selection_within_a_picture_has_all_of_it() {
    let mut d = Document::with_syntax("a\n![pic](u)\nb", SYNTAX);
    d.select(Pos::new(1, 3), Pos::new(1, 5));
    assert_eq!(d.selection(), Some((Pos::new(1, 0), Pos::new(1, 9))));
    d.select(Pos::new(1, 3), Pos::new(0, 1));
    assert_eq!(d.selection(), Some((Pos::new(0, 1), Pos::new(1, 9))));
}

#[test]
fn a_sign_is_out_of_its_marks_in_a_heading_that_begins_with_a_link_too() {
    gives("# [ a](u) x**y‸**z", "-", "# [ a](u) x**y**-‸z");
}

#[test]
fn a_format_that_a_sign_in_a_word_cannot_have_leaves_nothing_to_undo() {
    let mut d = open("a⟨-⟩b‸");
    d.select(Pos::new(0, 1), Pos::new(0, 2));
    d.perform(
        Action::Format(Command::Strikethrough),
        &mut Plain::default(),
    );
    assert_eq!((d.text().as_str(), d.can_undo()), ("a-b", false));
}

#[test]
fn signs_as_far_in_as_the_text_of_an_item_do_not_underline_it() {
    gives("- a\n  ‸", "=", "- a\n  \\=‸");
}

#[test]
fn an_old_line_of_signs_stays_as_it_is_when_a_sign_is_typed_near_it() {
    gives(
        "Shopping\n-----\nmilk\n‸",
        "- eggs",
        "Shopping\n-----\nmilk\n- eggs‸",
    );
    gives(
        "Shopping\n-----\n- milk\n‸",
        "-<Back>-<Back>-",
        "Shopping\n-----\n- milk\n\\-‸",
    );
    gives("-----\nx\n‸", "- y", "-----\nx\n- y‸");
    gives("Title\n===\ntext\n‸", "- a", "Title\n===\ntext\n- a‸");
    gives("a\n-----\nb‸--", "<Enter>", "a\n-----\nb\n‸\\--");
}

#[test]
fn an_empty_line_goes_beside_the_line_of_the_edit() {
    gives("T\n---\n‸\n---\nz", "milk", "T\n---\nmilk‸\n\n---\nz");
    gives(
        "| a |b|\n|---|---|\ny\n‸\n---",
        "milk",
        "| a |b|\n|---|---|\ny\nmilk‸\n\n---",
    );
    gives("-\n‸\n===", "Q", "-\nQ‸\n\n===");
    // An edit makes one and no more.
    gives(
        "| a |b|\n|---|---|\n‸\n---",
        "yz",
        "| a |b|\n|---|---|\n\nyz‸\n---",
    );
}

#[test]
fn an_empty_line_that_would_not_help_is_not_made() {
    let mut d = open("- item‸\nmore\n---");
    d.perform(Action::Format(Command::BulletList), &mut Plain::default());
    assert_eq!(d.text(), "item\nmore\n---");
}

#[test]
fn text_that_others_take_for_a_row_of_a_table_already_gets_no_empty_line() {
    gives("| a |b|\n|---|---|\ny‸", "z", "| a |b|\n|---|---|\nyz‸");
}

#[test]
fn backspace_at_an_empty_line_that_is_needed_leaves_nothing_to_undo() {
    for below in ["= ", "=", "---", "== ", "-- "] {
        for (key, at) in [("<Back>", Pos::new(2, 0)), ("<Del>", Pos::new(0, 1))] {
            let mut d = open(&format!("a\n\n{below}"));
            d.move_to(at);
            let edits = d.edits();
            keys(&mut d, key);
            assert_eq!(d.text(), format!("a\n\n{below}"));
            assert_eq!((d.can_undo(), d.edits()), (false, edits), "{key} {below}");
        }
    }
}

#[test]
fn a_bracket_in_the_name_of_a_note_parts_the_link() {
    gives("see [[Pl‸an]]", "[", "see [[Plan|Pl]][‸[[Plan|an]]");
    gives("see [[Pl‸an]]", "]x", "see [[Plan|Pl]]]x‸[[Plan|an]]");
    gives("[[Plan‸]] x", "]", "[[Plan]]]‸ x");
    pastes(
        "see [[Pl‸an]]",
        "a [b] c",
        "see [[Plan|Pl]]a [b] c‸[[Plan|an]]",
    );
    gives("[[Plan|Plan‸]] x", "]", "[[Plan|Plan]]]‸ x");
    gives("a [[‸Plan]] x", "[", "a [‸[[Plan]] x");
}

#[test]
fn one_pasted_line_that_begins_code_leaves_what_is_below_as_text() {
    pastes("a\n‸\nb", "```", "a\n```‸\n```\nb");
    pastes("a\n‸\nb", "~~~", "a\n~~~‸\n~~~\nb");
    pastes("a\n‸\nb", "```rust", "a\n```rust‸\n```\nb");
}

#[test]
fn backspace_right_behind_enter_brings_the_first_bytes_back() {
    gives("Title‸\n---", "<Enter><Back>", "Title‸\n---");
    gives("# a‸ b\n===", "<Enter><Back>", "# a‸ b\n===");
}

#[test]
fn enter_over_the_end_of_a_line_leaves_nothing_to_undo() {
    let mut d = open("a⟨\n⟩b");
    keys(&mut d, "<Enter>");
    assert_eq!((d.text().as_str(), d.can_undo()), ("a\nb", false));
}

/// What is seen of the first line.
fn seen(d: &Document) -> String {
    d.shown(0).text
}

#[test]
fn a_sign_that_some_programs_pair_over_another_one_gets_a_backslash() {
    gives("~a ~~‸~", "x", "~a ~~x‸\\~");
}

#[test]
fn several_backticks_in_a_row_are_signs() {
    for line in [
        "a `` b", "a ``` b", "a ```` b", "a ```", "`` a", "``a`` b", "a ``b` c", "`a``", "a ~~~ b",
        "~~ a", "a ~~~~",
    ] {
        assert_eq!(seen(&open(line)), line);
    }
    for (line, want) in [
        ("`a``b` c", "a``b c"),
        ("`a` ``` `b`", "a ``` b"),
        ("**a ``` b**", "a ``` b"),
        ("**```** b", "``` b"),
        ("- ``` b", "``` b"),
        ("- a ~~~", "a ~~~"),
    ] {
        let d = open(line);
        assert!(seen(&d).ends_with(want), "{line}: {}", seen(&d));
    }
}

#[test]
fn no_sign_of_a_row_is_lost_where_it_is_typed_or_pasted() {
    let rows = ["``", "```", "````", "~~", "~~~", "~~~~"];
    let lines = [
        "‸ab cd",
        "a‸b cd",
        "ab cd‸",
        "**‸ab cd**",
        "**a‸b cd**",
        "**ab cd‸**",
        "- ‸ab cd",
        "- a‸b cd",
        "- ab cd‸",
        "`a‸b` cd",
        "`ab`‸ cd",
        "x ‸`ab`",
        "[[a‸b]] c",
        "` [[a‸b]] c",
        "[a‸b](u) c",
    ];
    for (line, row) in lines.iter().flat_map(|l| rows.map(|r| (*l, r))) {
        let start = open(line);
        let at = start.shown(0).to_shown(start.caret().col);
        let mut want = seen(&start);
        want.insert_str(at, row);
        let mut typed = start.clone();
        keys(&mut typed, row);
        assert_eq!(seen(&typed), want, "{row} typed in {line}");
        let mut pasted = start.clone();
        let paste = Edit::Paste(std::sync::Arc::new(row.to_string()));
        pasted.perform(Action::Edit(paste), &mut Plain::default());
        assert_eq!(seen(&pasted), want, "{row} pasted in {line}");
        pasted.undo();
        assert_eq!(pasted.text(), start.text());
    }
}

#[test]
fn text_behind_a_selection_that_begins_with_a_row_of_a_table_stays_text() {
    gives("| a |\n|---|\n⟨| 1 |\nb⟩~~~\nc", "<Back>", "‸\\~~~\nc");
}

#[test]
fn a_heading_with_a_line_under_it_is_pasted_as_it_is() {
    pastes("x\n\n‸\n\ny", "T\n---\nz", "x\n\nT\n---\nz‸\n\ny");
}

#[test]
fn pasted_backticks_stay_beside_text_and_in_a_name() {
    pastes("x ‸", "```", "x ```‸");
    pastes("x ‸", "```js", "x ```js‸");
    pastes("x ‸", "~~~", "x ~~~‸");
    pastes("[[Pl‸an]]", "`", "[[Plan|Pl`‸an]]");
}

#[test]
fn signs_in_a_name_make_no_marks_with_those_beside_the_link() {
    gives("a _[[N|b ,_‸c]] d", ".", r"a \_[[N|b ,_.‸c]] d");
    // With a bar in it the name would lose its first letters.
    gives("**[[A]]** [[C#d‸]]", "|", "**[[A]]** [[C#d|C#d|‸]]");
}

#[test]
fn an_item_that_only_gets_another_number_keeps_its_words() {
    gives(
        "a\n1. b‸\n2. ``c`` and ``d` x",
        "<Enter>",
        "a\n1. b\n2. ‸\n3. ``c`` and ``d` x",
    );
    gives(
        "1. **Notsee http://x.y/z now‸*s**\n2. **(lanted* and bol#.e:** text#-*",
        "<Enter>",
        "1. **Notsee http://x.y/z now**\n2. **‸\\*s**\n3. **(lanted* and bol#.e:** text#-*",
    );
    gives(
        "# a ~~**b** c~~ d‸\n1. **[[A]] b** [[C#d]]\n2. ``two`` and ```th,ree``` x",
        "<Del>",
        "# a ~~**b** c~~ d‸**[[A]] b** [[C#d]]\n1. ``two`` and ```th,ree``` x",
    );
}

#[test]
fn a_bracket_typed_into_a_name_that_is_being_completed_parts_no_link() {
    let mut d = open("[[Pl‸]] x");
    d.set_completing_note(true);
    keys(&mut d, "[");
    assert_eq!(d.text(), "[[Pl[]] x");
}
