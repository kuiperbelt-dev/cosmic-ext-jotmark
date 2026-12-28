//! The samples in `tests/clipboard` were copied in Chromium, LibreOffice Writer and LibreOffice Calc.

use std::time::{Duration, Instant};

use super::dom::Dom;
use super::*;

const SYNTAX: Syntax = Syntax {
    note_links: true,
    tags: true,
    embed: None,
};

fn md(html: &str) -> String {
    from_html(html.as_bytes(), &SYNTAX).map_or("nothing".to_string(), |f| f.markdown)
}

#[track_caller]
fn gives(html: &str, markdown: &str) {
    assert_eq!(md(html), markdown, "{html}");
}

#[test]
fn a_page_from_a_browser() {
    assert_eq!(
        md(include_str!("../../tests/clipboard/chromium.html")),
        r"# Renting a boat

The **small boats** are *free* on Mondays, see the prices. Use snake_case and 2 * 3 * 4, or \*stars\*.

**Bring a jacket.**
**And a hat.**

## What to bring

- Water
  - two **full** bottles
  - a cup
- Sun cream
- Keys

3. Pay
4. Sign

> Best day of the year.
>
> We came twice.

```sh
cd boats
ls -l *.txt
```

Run `boat --help` or ~~call~~ ==write==.

| Boat                                   | Price    |
| -------------------------------------- | -------- |
| Canoe \| kayak                         | 12 **€** |
| [Rowing boat](https://example.org/row) | 20 €     |

---

The end."
    );
}

/// Writer breaks its lines, says in a style sheet what is bold, and puts a NUL behind it all.
#[test]
fn a_text_from_writer() {
    let html = include_str!("../../tests/clipboard/writer.html");
    assert!(html.ends_with('\0'));
    assert_eq!(
        md(html),
        r"# Renting a boat

The **small boats** are *free* on Mondays, see the prices. Never seenUse snake_case and 2 * 3 * 4, or \*stars\*.

Bring a jacket.
And a hat.

## What to bring

- Water
  - two **full** bottles
  - a cup
- Sun cream
- Keys

3. Pay
4. Sign

> Best day of the year.

> We came twice.

```
cd boats
ls -l *.txt
```

Run `boat --help` or ~~call~~ write.

| Boat                                   | Price |
| -------------------------------------- | ----- |
| Canoe \| kayak                         | 12 €  |
| [Rowing boat](https://example.org/row) | 20 €  |

---

The end."
    );
}

#[test]
fn cells_from_a_spreadsheet() {
    assert_eq!(
        md(include_str!("../../tests/clipboard/calc.html")),
        r"| Item         | Count | Price |
| ------------ | ----: | ----: |
| Canoe        | 2     | 12.5  |
| Rowing boat  |       | 20    |
| Life \| vest | 10    | 3     |"
    );
}

#[test]
fn looks_come_from_tags_and_styles() {
    gives(
        "<b>a</b> <i>b</i> <s>c</s> <mark>d</mark> <kbd>e</kbd>",
        "**a** *b* ~~c~~ ==d== `e`",
    );
    gives(
        "<span style='font-weight: 700'>a</span> <span style='font-style:italic'>b</span> \
         <span style='text-decoration: line-through'>c</span>",
        "**a** *b* ~~c~~",
    );
    // Google Docs puts all of a text into such a tag.
    gives(
        "<b style='font-weight:normal;'><p>a</p><p><span style='font-weight:700'>b</span></p></b>",
        "a\n\n**b**",
    );
    gives("a<b> b </b>c", "a **b** c");
    gives("<h2><b>a</b> <i>b</i></h2>", "## a *b*");
}

#[test]
fn signs_that_would_be_marks_are_only_signs() {
    gives(
        "<b>a</b> *b* [c](d) ~~e~~ `f`",
        r"**a** \*b\* \[c](d) \~\~e\~\~ \`f\`",
    );
    gives(
        "<p># a</p><p>- b</p><p>1. c</p><p><b>d</b></p>",
        "\\# a\n\n\\- b\n\n1\\. c\n\n**d**",
    );
    gives("<ul><li>[ ] a</li></ul>", r"- \[ ] a");
    gives("<p>a</p><p>---</p><p><i>b</i></p>", "a\n\n\\---\n\n*b*");
}

#[test]
fn only_known_links_are_taken() {
    gives(
        "<a href='https://x.org/a (b)'>c</a>",
        "[c](https://x.org/a%20%28b%29)",
    );
    gives(
        "<a href='https://x.org'>https://x.org</a> <b>b</b>",
        "https://x.org **b**",
    );
    gives("<a href='mailto:a@x.org'>c</a>", "[c](mailto:a@x.org)");
    for bad in [
        "javascript:run()",
        "JavaScript:run()",
        " data:text/html,x",
        "file:///etc/passwd",
        "/a",
        "#b",
        "",
    ] {
        gives(&format!("<a href='{bad}'>c</a> <b>d</b>"), "c **d**");
    }
    gives(
        "<a href='https://x.org'><img src='p.png' alt='A boat'></a>",
        "[A boat](https://x.org)",
    );
}

#[test]
fn what_is_not_seen_is_not_taken() {
    for hidden in [
        "<script>x</script>",
        "<style>x</style>",
        "<p hidden>x</p>",
        "<p style='display:none'>x</p>",
        "<!-- x -->",
        "<template>x</template>",
        "<svg><text>x</text></svg>",
        "<iframe>x</iframe>",
        "<title>x</title>",
        "<p style='opacity: 0'>x</p>",
        "<p style='position:absolute; left:-9999px'>x</p>",
        "<p style='font-size:0'>x</p>",
        "<p aria-hidden='true'>x</p>",
        "<p style='visibility:hidden'>x</p>",
        "<button>x</button>",
        "<img src='https://x.org/p.png' alt='a long name'>",
    ] {
        gives(&format!("<b>a</b>{hidden}"), "**a**");
    }
    gives(
        "<b>a</b> <img alt='😀' src='https://x.org/1f600.png'>",
        "**a** 😀",
    );
}

#[test]
fn lists_of_all_makers() {
    // A list in a list without an item around it.
    gives(
        "<ul><li>a</li><ul><li>b</li></ul><li>c</li></ul>",
        "- a\n  - b\n- c",
    );
    gives(
        "<ul><li><input type=checkbox checked> a</li><li><input type=checkbox> b</li></ul>",
        "- [x] a\n- [ ] b",
    );
    gives("<ul><li>☐ a</li><li>☑ b</li></ul>", "- [ ] a\n- [x] b");
    gives(
        "<ul><li>a<br>b</li><li><p>c</p><p>d</p></li></ul>",
        "- a\n  b\n- c\n  d",
    );
    gives(
        "<ol><li>a</li><li value=5>b</li><li>c</li></ol>",
        "1. a\n5. b\n6. c",
    );
    gives("<li>a</li><li>b</li>", "- a\n- b");
}

#[test]
fn tables_of_all_shapes() {
    gives(
        "<table><tr><td colspan=2>a</td><td>b</td></tr><tr><td rowspan=2>c</td><td>d</td><td>e</td></tr>\
         <tr><td>f</td><td>g</td></tr></table>",
        "| a   |     | b   |\n| --- | --- | --- |\n| c   | d   | e   |\n|     | f   | g   |",
    );
    // One column is lines, and a table for the layout of a page is what is in it.
    gives(
        "<table><tr><td><b>a</b></td></tr><tr><td>b</td></tr></table>",
        "**a**\nb",
    );
    gives(
        "<table><tr><td><h1>a</h1></td><td><p>b</p></td></tr></table>",
        "# a\n\nb",
    );
    gives(
        "<table><tr><td>a<br>b</td><td><p>c</p><p>d</p></td></tr></table>",
        "| a b | c d |\n| --- | --- |",
    );
}

#[test]
fn code_stays_as_it_is() {
    gives("<pre>a\n  *b*\n</pre>", "```\na\n  *b*\n```");
    gives("<pre>```\na\n```</pre>", "~~~\n```\na\n```\n~~~");
    let line = "margin-top:0px; margin-bottom:0px";
    gives(
        &format!(
            "<pre style='{line}'>a</pre><pre style='{line}'><br></pre><pre style='{line}'>  b</pre>"
        ),
        "```\na\n\n  b\n```",
    );
    // An editor's code: its plain text is exact, and its colors are no formatting.
    gives(
        "<meta charset='utf-8'><div style=\"font-family: 'Fira Mono', monospace; white-space: pre;\">\
         <div><span style='font-weight: bold'>fn</span> a()</div></div>",
        "nothing",
    );
}

#[test]
fn html_without_formatting_is_left_to_its_plain_text() {
    for html in [
        "",
        "a",
        "<p>a</p><p>b</p>",
        "<div>a<br>b</div>",
        "<img src=x.png>",
        "\0",
    ] {
        gives(html, "nothing");
    }
}

#[test]
fn a_quote_is_lines_of_words() {
    gives(
        "<blockquote><h2>a</h2><ul><li>b</li></ul><pre>c</pre><p>d</p></blockquote>",
        "> **a**\n>\n> - b\n\n```\nc\n```\n\n> d",
    );
}

#[test]
fn other_ways_to_write_letters() {
    let letters = "<b>é</b>".encode_utf16().flat_map(u16::to_le_bytes);
    let wide: Vec<u8> = [0xff, 0xfe].into_iter().chain(letters).collect();
    let read = |html: &[u8]| from_html(html, &SYNTAX).expect("text").markdown;
    assert_eq!(read(&wide), "**é**");
    assert_eq!(read(b"<b>a\xff</b>"), "**a\u{fffd}**");
}

/// What someone could put on the clipboard to stop the app.
#[test]
fn no_html_takes_long() {
    let many = |s: &str, n: usize| s.repeat(n);
    let names: String = (0..100_000).map(|i| format!("a{i} ")).collect();
    let cases = [
        ("deep", many("<div>", 100_000)),
        ("deep looks", many("<b><i>", 100_000)),
        ("unclosed", many("<b>a<p>", 20_000)),
        ("tables", many("<table><tr><td>", 50_000)),
        ("text before cells", many("<table>a", 20_000)),
        (
            "wide",
            format!(
                "<table>{}</table>",
                many("<tr><td colspan=1000 rowspan=65000>a", 20_000)
            ),
        ),
        (
            "one long line",
            format!("<b>a</b>{}", many("*a_b ", 100_000)),
        ),
        ("a long line of looks", many("<b>a</b><i>b</i>`", 50_000)),
        ("links", many("<a href=https://x.org>a</a> ", 50_000)),
        ("many attributes", format!("<b {names}>a</b>")),
        (
            "one long style",
            format!("<b style='{}'>a</b>", many("a:b;", 500_000)),
        ),
        ("lists", many("<ul><li>a", 100_000)),
        ("signs", format!("<b>a</b>{}", many("[`*", 100_000))),
        ("lines", format!("<b>a</b>{}", many("<br>", 200_000))),
        ("paragraphs", many("<p><b>a</b> c", 100_000)),
        (
            "a sheet",
            format!(
                "<table>{}</table>",
                many(&format!("<tr>{}</tr>", many("<td>12.5</td>", 10)), 10_000)
            ),
        ),
        ("too large", many("<b>a</b>", 1_000_000)),
        (
            "signs far in",
            format!(
                "<b>a</b> {}{}",
                many("word ", 200_000),
                many("2*3 ", 250_000)
            ),
        ),
        (
            "rows under a wide one",
            format!(
                "<table><tr>{}</tr>{}",
                many("<td>1", 60),
                many("<tr><td>", 50_000)
            ),
        ),
        (
            "a long address on many lines",
            format!(
                "<a href='https://x.org/{}'>{}",
                many("a", 3000),
                many("a<br>", 50_000)
            ),
        ),
        (
            "tables around much",
            format!(
                "{}{}",
                many("<table><tr><td>", 60),
                many("<b>a</b>*", 100_000)
            ),
        ),
    ];
    for (name, html) in cases {
        let start = Instant::now();
        let got = from_html(html.as_bytes(), &SYNTAX);
        let took = start.elapsed();
        let size = got.map(|g| g.markdown.len());
        println!("{name}: {} KB in {took:?}, {size:?}", html.len() / 1000);
        assert!(size.is_none_or(|s| s <= 1_000_000), "{name}: {size:?}");
        assert!(took < Duration::from_secs(2), "{name}: {took:?}");
    }
}

/// Twice the text takes twice the time and not four times. This much took 9 seconds where it did not.
#[test]
fn many_signs_in_a_line_take_no_longer_each() {
    let limit = Limit::new(Duration::from_secs(4), 1_000_000);
    let html = format!(
        "<b>a</b> {}{}",
        "word ".repeat(30_000),
        "2*3 ".repeat(37_500)
    );
    let got = super::read(html.as_bytes(), &SYNTAX, &limit).expect("in time");
    assert_eq!(got.markdown.len(), 5 + 1 + 150_000 + 37_500 * 5 - 1);
}

#[test]
fn rows_are_not_filled_with_cells_that_they_do_not_have() {
    let wide = "<td>1".repeat(4);
    gives(
        &format!("<table><tr>{wide}</tr><tr></tr><tr><td>a</tr><tr><td><td>b</table>"),
        "| 1   | 1   | 1   | 1   |\n| --- | --- | --- | --- |\n| a   |\n|     | b   |",
    );
    // The first row says how many columns there are.
    gives(
        "<table><tr><td>a</tr><tr><td>b<td>c</table>",
        "| a   |     |\n| --- | --- |\n| b   | c   |",
    );
    let html = format!(
        "<table><tr>{}</tr>{}<tr><td>e</table>",
        "<td>1".repeat(60),
        "<tr>".repeat(50_000)
    );
    let size = md(&html).len();
    assert!(size < 1000, "{size}");
}

#[test]
fn every_part_of_the_way_stops_when_the_time_is_over() {
    let html = "<p><b>a</b></p>".repeat(400);
    let late = || Limit::new(Duration::ZERO, 1_000_000);
    let limit = Limit::none();
    assert!(Dom::read(&html, &late()).is_none());
    let dom = Dom::read(&html, &limit).expect("a tree");
    assert!(blocks::read(&dom, &late()).is_none());
    let read = || blocks::read(&dom, &limit).expect("blocks");
    assert!(write::write(read(), &SYNTAX, &late()).is_none());
    assert!(write::write(read(), &SYNTAX, &limit).is_some());
}

#[test]
fn every_part_of_the_way_stops_when_the_text_is_too_long() {
    let html = "<p><b>a</b></p>".repeat(400);
    // 400 letters, and with their signs and empty lines 400 * 7 - 2 bytes.
    let most = |bytes| Limit::new(Duration::from_secs(60), bytes);
    let dom = Dom::read(&html, &Limit::none()).expect("a tree");
    assert!(blocks::read(&dom, &most(399)).is_none());
    let read = || blocks::read(&dom, &most(400)).expect("blocks");
    assert!(write::write(read(), &SYNTAX, &most(2797)).is_none());
    assert!(write::write(read(), &SYNTAX, &most(2798)).is_some());
}

#[test]
fn more_than_four_megabytes_are_not_read() {
    let html = |spaces: usize| format!("<b>a</b>{}", " ".repeat(spaces));
    assert!(from_html(html(1000).as_bytes(), &SYNTAX).is_some());
    assert!(from_html(html(4 << 20).as_bytes(), &SYNTAX).is_none());
}

/// What KaTeX, Wikipedia, MathJax and plain MathML write. KaTeX and Wikipedia have each formula twice.
#[test]
fn a_formula_leaves_its_text() {
    gives(
        "<p>The <b>area</b> is <span class='katex'><span class='katex-mathml'><math><semantics><mrow><mi>A</mi></mrow>\
         <annotation encoding='application/x-tex'>A=\\pi r^2</annotation></semantics></math></span>\
         <span class='katex-html' aria-hidden='true'>A=πr2</span></span>.</p>",
        r"The **area** is A=\pi r^2.",
    );
    gives(
        "<b>area</b> <span><span style='display: none;'><math><mi>r</mi></math></span>\
         <img src='x' alt='{\\displaystyle \\pi r^{2}}'></span> of",
        r"**area** \pi r^{2} of",
    );
    gives(
        "<b>a</b> <img class='latex' src=x alt='E=mc^2'>",
        "**a** E=mc^2",
    );
    gives(
        "<b>a</b> <math><mi>E</mi><mo>=</mo><mi>m</mi><msup><mi>c</mi><mn>2</mn></msup></math>",
        "**a** E=mc^2",
    );
    gives(
        "<b>a</b> <math><mfrac><mrow><mi>x</mi><mo>+</mo><mn>1</mn></mrow><msub><mi>y</mi><mn>10</mn></msub></mfrac></math>",
        r"**a** (x+1)/(y_10)",
    );
    gives(
        "<b>a</b> <math alttext='x^2'><mi>y</mi></math>",
        "**a** x^2",
    );
}

#[test]
fn letters_without_a_size_are_not_seen_but_those_in_them_with_one_are() {
    gives(
        "<table><tr><td style='font-size:0px'>x<b style='font-size:14px'>a</b></td></tr></table>",
        "**a**",
    );
}

#[test]
fn nothing_turns_the_direction_of_reading() {
    gives("<b>a\u{202e}b\u{2066}c\u{200f}</b>", "**abc\u{200f}**");
    gives(
        "<a href='https://good.org\u{202e}gro.live'>f</a>",
        "[f](https://good.org%E2%80%AEgro.live)",
    );
}

#[test]
fn what_is_in_an_item_begins_under_its_text() {
    let ten = "<li>a</li>".repeat(9);
    let list =
        format!("<ol>{ten}<li><p>j</p><p>more</p><ul><li>x<ol><li>y</li></ol></li></ul></li></ol>");
    let all = from_html(list.as_bytes(), &SYNTAX)
        .expect("a list")
        .markdown;
    let end: Vec<&str> = all.lines().skip(9).collect();
    assert_eq!(end, ["10. j", "    more", "    - x", "      1. y"]);
}

#[test]
fn spaces_that_do_not_break_stay_beside_others() {
    gives("<b>a</b>&nbsp;&nbsp; b", "**a**   b");
    gives("<b>a</b> &nbsp;b", "**a**  b");
    gives("<b>a</b>  \n b&nbsp;", "**a** b");
}

/// As Word writes lists: made after its form, not copied from it.
#[test]
fn lists_of_word_are_lists() {
    let item = |level: u8, sign: &str, text: &str| {
        format!(
            "<p class=MsoListParagraphCxSpMiddle style='margin-left:.5in;text-indent:-.25in;mso-list:l0 level{level} lfo1'>\
             <![if !supportLists]><span style='font-family:Symbol'><span style='mso-list:Ignore'>{sign}\
             <span style='font:7.0pt \"Times New Roman\"'>&nbsp;&nbsp;&nbsp; </span></span></span><![endif]>{text}<o:p></o:p></p>"
        )
    };
    let html = [
        "<p class=MsoNormal>Take:</p>".to_string(),
        item(1, "·", "a <b>tent</b>"),
        item(2, "o", "poles"),
        item(1, "·", "food"),
    ];
    gives(
        &(html.concat() + "<p>end</p>"),
        "Take:\n\n- a **tent**\n  - poles\n- food\n\nend",
    );
    let html = [
        item(1, "1.", "one"),
        item(2, "1)", "in"),
        item(1, "2.", "two"),
    ];
    gives(&html.concat(), "1. one\n   1. in\n2. two");
}
