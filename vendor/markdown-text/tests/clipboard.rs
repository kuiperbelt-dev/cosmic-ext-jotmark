//! Copying and pasting with formatting: where it goes, and that it comes back.
#![cfg(feature = "html")]

use std::sync::Arc;

use markdown_text::{Action, Document, Edit, Formatted, Plain, Pos, Syntax, from_html};

const SYNTAX: Syntax = Syntax {
    note_links: true,
    tags: true,
    embed: None,
};

/// A text with its caret at `|>`, or a selection from there to `<|`.
fn document(text: &str) -> Document {
    let clean = text.replace("|>", "").replace("<|", "");
    let mut d = Document::with_syntax(&clean, SYNTAX);
    let from = text.find("|>").expect("a caret");
    let place = d.pos(from);
    match text.find("<|") {
        Some(to) => {
            let to = d.pos(to - 2);
            d.select(place, to);
        }
        None => d.move_to(place),
    }
    d
}

fn paste(d: &mut Document, html: &str, plain: &str) {
    let new = Formatted {
        html: html.into(),
        plain: plain.into(),
    };
    let paste = Edit::PasteFormatted(Arc::new(new));
    d.perform(Action::Edit(paste), &mut Plain::default());
}

/// The text after a paste, with the caret in it. One undo gives back what was there.
fn pasted(text: &str, html: &str) -> String {
    let mut d = document(text);
    let old = d.text();
    paste(&mut d, html, "plain");
    let mut new = d.text();
    new.insert_str(d.offset(d.caret()), "|>");
    d.undo();
    assert_eq!((d.text(), d.can_undo()), (old, false));
    new
}

#[test]
fn words_go_into_the_line() {
    let html = "x <b>bold</b> and <a href=\"https://x.org\">link</a>";
    assert_eq!(
        pasted("one |>two", html),
        "one x **bold** and [link](https://x.org)|>two"
    );
    assert_eq!(pasted("one |>gone<| two", "<b>b</b>"), "one **b**|> two");
    assert_eq!(pasted("- |>", "<i>b</i>"), "- *b*|>");
    // Slanted text cannot begin within a word.
    assert_eq!(pasted("# a|>", "<i>b</i>*"), "# ab*|>");
    // In bold text and in the words of a link they do not break what is around them.
    assert_eq!(
        pasted("**one |>two**", "<i>b</i> c"),
        "**one** *b* c|>**two**"
    );
    assert_eq!(
        pasted("[one |>two](https://y.org)", html),
        "[one x **bold** and link|>two](https://y.org)"
    );
}

#[test]
fn blocks_get_lines_of_their_own() {
    let list = "<ul><li>a</li><li>b</li></ul>";
    assert_eq!(pasted("|>", list), "- a\n- b|>");
    assert_eq!(pasted("one\n|>\ntwo", list), "one\n\n- a\n- b|>\n\ntwo");
    assert_eq!(pasted("one\n\n|>\n\ntwo", list), "one\n\n- a\n- b|>\n\ntwo");
    assert_eq!(
        pasted("one| >".replace("| >", "|>").as_str(), list),
        "one\n\n- a\n- b|>"
    );
    assert_eq!(pasted("|>one", list), "- a\n- b|>\n\none");
    assert_eq!(pasted("one |>gone<|two", list), "one \n\n- a\n- b|>\n\ntwo");
    // A list goes on with a list.
    assert_eq!(pasted("- one|>\n- two", list), "- one\n- a\n- b|>\n- two");
    assert_eq!(
        pasted("- one\n- |>\n- two", list),
        "- one\n- a\n- b|>\n- two"
    );
    assert_eq!(pasted("- |>one", list), "- a\n- b|>\n- one");
    assert_eq!(pasted("- |>", "<h2>c</h2>"), "## c|>");
}

#[test]
fn paragraphs_fill_an_empty_item_and_make_more_of_its_kind() {
    let three = "<p>a <b>b</b></p><p>c</p><p>[ ] d</p>";
    assert_eq!(
        pasted("- [ ] |>", three),
        "- [ ] a **b**\n- [ ] c\n- [ ] [ ] d|>"
    );
    assert_eq!(
        pasted("x\n- |>\ny", three),
        "x\n- a **b**\n- c\n- \\[ ] d|>\ny"
    );
    assert_eq!(
        pasted("1. x\n2. |>\n3. y", three),
        "1. x\n2. a **b**\n3. c\n4. \\[ ] d|>\n5. y"
    );
    // Other blocks take the place of the item.
    assert_eq!(pasted("- [ ] |>", "<h1>a</h1><p>b</p>"), "# a\n\nb|>");
    // Plain text does the same, and also where the HTML says nothing more.
    let mut d = document("- [ ] |>");
    paste(&mut d, "<p>a</p><p>b</p>", "a\n\nb");
    assert_eq!(d.text(), "- [ ] a\n- [ ] b");
    let mut d = document("  - [x] |>");
    let plain = Edit::Paste(Arc::new("a\nb\n".into()));
    d.perform(Action::Edit(plain), &mut Plain::default());
    assert_eq!(d.text(), "  - [x] a\n  - [ ] b");
    // One line goes in as it is, and so does all in the words of an item.
    let mut d = document("- a|>");
    paste(&mut d, "", "b\nc");
    assert_eq!(d.text(), "- ab\nc");
}

/// With the caret in it a table would be on show as text.
#[test]
fn the_caret_goes_below_a_table_or_code() {
    let table = "<table><tr><td>a</td><td>b</td></tr></table>";
    let new = "| a   | b   |\n| --- | --- |";
    assert_eq!(pasted("|>", table), format!("{new}\n|>"));
    assert_eq!(pasted("|>\ntwo", table), format!("{new}\n|>\ntwo"));
    assert_eq!(pasted("one|>two", table), format!("one\n\n{new}\n|>\ntwo"));
    assert_eq!(pasted("|>\n\ntwo", "<pre>a</pre>"), "```\na\n```\n|>\ntwo");
}

#[test]
fn code_and_tables_take_plain_text() {
    let list = "<ul><li>a</li><li>b</li></ul>";
    assert_eq!(pasted("```\n|>\n```", list), "```\nplain|>\n```");
    assert_eq!(
        pasted("| a|> | b |\n|---|---|", list),
        "| aplain|> | b |\n|---|---|"
    );
}

#[test]
fn plain_text_is_taken_where_html_says_nothing_more() {
    for html in [
        "",
        "<p>one</p><p>two</p>",
        "<img src=\"https://x.org/a.png\" alt=\"a\">",
        "<script>b</script>",
    ] {
        assert_eq!(pasted("|>", html), "plain|>", "{html}");
    }
    let mut d = document("one |>two<|");
    paste(&mut d, "", "");
    assert_eq!(d.text(), "one two");
}

#[test]
fn new_lines_are_those_of_the_file() {
    let mut d = document("one\r\n|>");
    paste(&mut d, "<h1>a</h1><p>b</p>", "");
    assert_eq!(d.text(), "one\r\n\r\n# a\r\n\r\nb");
}

struct Chance(u64);

impl Chance {
    fn pick(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// What the clipboard's HTML says is read as the same text again, wherever Markdown has one way to write it.
#[test]
fn what_was_copied_comes_back_from_html() {
    let blocks = [
        "# Head *it*",
        "a **b** c\n*d* `e*` ~~f~~ ==g==",
        "- a\n- **b** c\n  - d\n    - e\n- f",
        "1. a\n2. b\n   ",
        "- [ ] a\n- [x] b",
        "> a **b**\n> c",
        "---",
        "```\n# a\n\n  b *c*\n```",
        "[a *b*](https://x.org/?a=1&b=%28c%29) and https://y.org/a_b_c",
        "| a   | b \\| c |\n| --- | -----: |\n| **d** | 1      |",
        "\\# a \\* b\\_c \\[d](e) 1 < 2 & 3",
        "1\\. a",
        "\\- a",
        "### x",
        "a ☐ b",
    ];
    let blocks = blocks.map(|b| b.trim_end_matches(' ').trim_end());
    let mut chance = Chance(0x2545_F491_4F6C_DD1D);
    for round in 0..400 {
        let some: Vec<&str> = (0..1 + chance.pick(5))
            .map(|_| blocks[chance.pick(blocks.len())])
            .collect();
        let text = some.join("\n\n");
        let mut d = Document::with_syntax(&text, SYNTAX);
        d.select(Pos::default(), d.end());
        let clip = d.clip().expect("all");
        assert_eq!(clip.markdown, text);
        let mut again = Document::with_syntax("", SYNTAX);
        paste(&mut again, &clip.html, &text);
        again.select(Pos::default(), again.end());
        let second = again.clip().expect("all");
        assert_eq!(
            second.html,
            clip.html,
            "round {round}: {text}\n->\n{}",
            again.text()
        );
        assert_eq!(second.plain.trim_end(), clip.plain, "round {round}");
    }
}

/// Any HTML at all, cut anywhere: nothing breaks, nothing that runs or loads comes along, and undo works.
#[test]
fn any_html_can_be_pasted() {
    let parts = [
        "<b>",
        "</b>",
        "<i>",
        "</i>",
        "<s>x</s>",
        "<p>",
        "</p>",
        "<div>",
        "</div>",
        "<ul>",
        "</ul>",
        "<ol start=7>",
        "</ol>",
        "<li>",
        "</li>",
        "<table>",
        "</table>",
        "<tr>",
        "<td colspan=900 rowspan=9999>",
        "<th>",
        "</td>",
        "<pre>",
        "</pre>",
        "<code>",
        "</code>",
        "<br>",
        "<hr>",
        "<a href='https://x.org/(a b)'>",
        "<a href='javascript:alert(1)'>",
        "</a>",
        "<img src=https://x.org/p.png alt='pic'>",
        "<h2>",
        "</h2>",
        "<blockquote>",
        "</blockquote>",
        "<script>run()</script>",
        "<style>p{}</style>",
        "<input type=checkbox checked>",
        "a",
        "**",
        "*",
        "_",
        "`",
        "```",
        "~~",
        "==",
        "[x](y)",
        "[[n]]",
        "#t",
        "- ",
        "1. ",
        "|",
        "\\",
        "C:\\",
        "\\\\nas\\",
        " ",
        "\n",
        "é",
        "👍🏽",
        "&nbsp;",
        "&#0;",
        "☑ ",
        "<",
        "&",
        "---",
        "<svg><a href=x>s</a></svg>",
        "<template>t",
        "<!-- c",
        "-->",
        "<select><option>o",
        "<span style='font-weight:700'>",
        "</span>",
    ];
    let texts = [
        "|>",
        "one |>two",
        "- a\n- |>b",
        "**a |>b**",
        "> q|>",
        "# h|>\nx",
        "[a|>b](https://z.org)",
        "|>a<|\n\nb",
        "```\n|>\n```",
    ];
    let mut chance = Chance(0x9E37_79B9_7F4A_7C15);
    let rounds = std::env::var("ROUNDS").map_or(4000, |r| r.parse().expect("a number"));
    for round in 0..rounds {
        let html: String = (0..1 + chance.pick(25))
            .map(|_| parts[chance.pick(parts.len())])
            .collect();
        let mut d = document(texts[chance.pick(texts.len())]);
        let old = d.text();
        paste(&mut d, &html, "p");
        let new = d.text();
        for bad in ["javascript", "p.png"] {
            assert!(!new.contains(bad), "round {round}: {html}\n->\n{new}");
        }
        d.undo();
        assert_eq!(d.text(), old, "round {round}: {html}\n->\n{new}");
        // What was made of it is read as what it was made from.
        if let Some(first) = from_html(html.as_bytes(), &SYNTAX) {
            let mut made = Document::with_syntax(&first.markdown, SYNTAX);
            made.select(Pos::default(), made.end());
            if let Some(clip) = made.clip() {
                let Some(second) = from_html(clip.html.as_bytes(), &SYNTAX) else {
                    continue;
                };
                let mut again = Document::with_syntax(&second.markdown, SYNTAX);
                again.select(Pos::default(), again.end());
                let plain = again.clip().map_or(String::new(), |c| c.plain);
                let words = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
                assert_eq!(
                    words(&plain),
                    words(&clip.plain),
                    "round {round}: {html}\n->\n{}",
                    first.markdown
                );
            }
        }
    }
}

#[test]
fn a_paste_that_is_too_much_is_its_plain_text() {
    let mut d = document("a|>b");
    let start = std::time::Instant::now();
    let html = format!("<b>x</b> {}", "2*3 ".repeat(300_000));
    paste(&mut d, &html, "plain");
    assert_eq!(d.text(), "aplainb");
    let took = start.elapsed();
    assert!(took.as_secs() < 2, "{took:?}");
}

/// A paste into an empty item takes the place of all of its line, which nobody has selected.
#[test]
fn undo_of_a_paste_into_an_item_gives_the_caret_back() {
    for text in ["- [ ] |>", "a\n- |>\nb", "1. |>\r\n", "- [ ]|>"] {
        for html in ["", "<p>one</p><p>two</p>"] {
            let mut d = document(text);
            let (old, caret) = (d.text(), d.caret());
            paste(&mut d, html, "one\ntwo");
            assert_ne!(d.text(), old);
            assert_eq!(d.selection(), None);
            d.undo();
            assert_eq!((d.text(), d.caret(), d.selection()), (old, caret, None));
        }
    }
}
