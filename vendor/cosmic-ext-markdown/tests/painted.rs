//! What is on screen after any input is what the text looks like. iced paints only the places that differ from the last
//! frame, so an old letter can stay where the text has another one; and what is kept of a line from before may be drawn
//! in place of what the line is now. The tests of the text see neither.

mod stage;

use std::time::Duration;

use cosmic::Element;
use cosmic::iced::advanced::input_method::Event as Ime;
use cosmic::iced::advanced::mouse::{self, Button};
use cosmic::iced::keyboard::key::Named;
use cosmic::iced::{Event, Length};
use cosmic::widget::{Id, container, text};
use cosmic_ext_markdown::text::{LinkMarks, Plain, Reveal};
use cosmic_ext_markdown::{
    Action, Command, Content, Document, Editor, Line, LineKind, Pos, Syntax,
};
use stage::{App, Stage, ctrl, down, letter, named, shift, to, up};

struct Page {
    content: Content,
    id: Id,
    marks: Vec<(Pos, Pos)>,
    bubble: bool,
    read_only: bool,
    element: f32,
    /// The first line is drawn as a title.
    titled: bool,
    /// There is room between two lines.
    spaced: bool,
}

#[derive(Clone, Debug)]
enum Message {
    Do(Action),
    Other,
}

fn embed(line: &str) -> Option<f32> {
    line.starts_with("pic").then_some(60.0)
}

fn gaps(_: &Line, below: &Line) -> f32 {
    match below.kind() {
        LineKind::Heading(_) => 12.0,
        _ => 3.0,
    }
}

const SYNTAX: Syntax = Syntax {
    note_links: true,
    tags: true,
    embed: Some(embed),
};

impl App for Page {
    type Message = Message;

    fn view(&self) -> Element<'_, Message> {
        Editor::new(&self.content)
            .signs_at_caret(stage::signs())
            .id(self.id.clone())
            .on_action(Message::Do)
            .on_link(|_| Message::Other)
            .link_bubble(
                if self.bubble { "Open link" } else { "" },
                if self.bubble { "Edit" } else { "" },
            )
            .marks(self.marks.iter().map(|m| m.0..m.1).collect())
            .placeholder("Write something")
            .read_only(self.read_only)
            .gaps(if self.spaced { gaps } else { |_, _| 0.0 })
            .first_line_is_title(self.titled)
            // The scroll bar has the last pixels for itself.
            .padding([0, 12, 0, 0])
            .embed(|e| {
                container(text::body(e.text))
                    .height(Length::Fixed(self.element))
                    .into()
            })
            .into()
    }

    fn update(&mut self, message: Message) {
        if let Message::Do(a) = message {
            self.content.perform(a);
        }
    }
}

const HEIGHT: u32 = 300;

/// The scales of a screen that the settings offer.
const SCALES: [f64; 5] = [1.0, 1.25, 1.5, 1.75, 2.0];

fn page(text: &str, width: u32) -> Stage<Page> {
    page_at(text, width, 1.0)
}

fn page_at(text: &str, width: u32, scale: f64) -> Stage<Page> {
    let page = Page {
        content: Content::with_syntax(text, SYNTAX),
        id: Id::unique(),
        marks: Vec::new(),
        bubble: true,
        read_only: false,
        element: 60.0,
        titled: false,
        spaced: true,
    };
    Stage::scaled(page, width, HEIGHT, scale)
}

fn focused(text: &str, width: u32, scale: f64) -> Stage<Page> {
    let mut s = page_at(text, width, scale);
    s.focus(s.app.id.clone());
    s
}

/// Pixels that are not the same in two pictures.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Other {
    pixels: usize,
    /// How far the worst of them is off, of 255.
    by: u8,
}

const NONE: Other = Other { pixels: 0, by: 0 };

/// What is not the same, but for a rounding of the color, in the first `columns` of each row.
fn other_pixels(a: &[u8], b: &[u8], width: usize, columns: usize) -> Other {
    let row = width * 4;
    let part = columns * 4;
    let rows = a.chunks(row).zip(b.chunks(row));
    let pixels = rows.flat_map(|(a, b)| a[..part].chunks(4).zip(b[..part].chunks(4)));
    let off = |(a, b): (&[u8], &[u8])| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max();
    let off = pixels.filter_map(off).filter(|by| *by > 2);
    off.fold(NONE, |o, by| Other {
        pixels: o.pixels + 1,
        by: o.by.max(by),
    })
}

/// The pixels in the window that are not as when all of it is painted.
fn not_painted(s: &mut Stage<Page>) -> Other {
    let whole = s.painted_whole();
    let other = other_pixels(&s.pixels, &whole, s.columns(), s.columns());
    if other != NONE {
        eprintln!("around {:?}", s.changed(&whole).0);
    }
    other
}

/// The pixels that are not as in an editor that never showed anything but this text, with the same caret, selection
/// and scroll place.
fn unlike_a_new_one(s: &mut Stage<Page>, start: std::time::Instant) -> Other {
    let mut new = page_at(
        &s.app.content.text(),
        s.size.width.round() as u32,
        s.scale(),
    );
    let bubble = std::mem::replace(&mut s.app.bubble, false);
    let scrolled = s.app.content.scrolled();
    new.app.bubble = false;
    new.app.marks = s.app.marks.clone();
    new.app.read_only = s.app.read_only;
    new.app.element = s.app.element;
    new.app.titled = s.app.titled;
    let (caret, selection, as_text) = {
        let old = s.app.content.document();
        (old.caret(), old.selection(), old.is_as_text())
    };
    let put_places = |d: &mut Document| match selection {
        Some((a, b)) if caret == a => d.select(b, a),
        Some((a, b)) => d.select(a, b),
        None => d.move_to(caret),
    };
    for s in [&mut *s, &mut new] {
        let d = s.app.content.document_mut();
        d.set_as_text(as_text);
        // In the old one too: at the end of a row it can stand there or at the start of the next.
        put_places(d);
    }
    // A table or element that is open is as tall as it was drawn last, which a new editor cannot know.
    let line = s.app.content.document().caret().line;
    let kind = s.app.content.document().lines()[line].kind();
    let drawn = matches!(
        kind,
        LineKind::Embed { .. } | LineKind::TableHead | LineKind::TableRule | LineKind::TableRow
    );
    let away = to(5.0, HEIGHT as f32 + 50.0);
    // The clock stands before the last key, so the caret is on.
    let was = std::mem::replace(&mut s.now, start);
    new.now = start;
    for s in [&mut *s, &mut new] {
        let id = if drawn {
            Id::unique()
        } else {
            s.app.id.clone()
        };
        s.focus(id);
        s.turn(std::slice::from_ref(&away));
    }
    // A link that was opened as text stays so while the caret is in it. Only one with the keyboard says so.
    let open = s.app.content.document().reveal(caret.line);
    if let Reveal::At(_, LinkMarks::Of(at)) | Reveal::Link(at) = open {
        let d = new.app.content.document_mut();
        // With the caret where it is, or first within the link: behind a bold word it is in front of the link and not in it.
        d.perform(Action::ShowAddress, &mut Plain::default());
        if d.reveal(caret.line) != open {
            d.move_to(Pos::new(caret.line, at + 1));
            d.perform(Action::ShowAddress, &mut Plain::default());
            put_places(d);
        }
        new.turn(&[]);
    }
    // The caret was brought into view.
    let back = scrolled - s.app.content.scrolled();
    s.app.content.perform(Action::Scroll(back));
    s.turn(&[]);
    let lines = s.app.content.document().lines().len();
    let top = |s: &Stage<Page>, i| s.app.content.line_place(i).expect("a line").0;
    for _ in 0..20 {
        // One that begins in view, if there is any: how tall the new editor takes one above to be is a guess.
        let place = |i: &usize| s.app.content.line_place(*i).expect("a line");
        let begins = |i: &usize| (0.0..HEIGHT as f32).contains(&place(i).0);
        let first = (0..lines)
            .find(begins)
            .or_else(|| (0..lines).find(|i| place(i).1 > 0.0))
            .expect("a line in view");
        let by = top(&new, first) - top(s, first);
        if by == 0.0 {
            break;
        }
        new.app.content.perform(Action::Scroll(by));
        new.turn(&[]);
    }
    let (a, b) = (s.painted_whole(), new.painted_whole());
    let bar = (12.0 * s.scale()).ceil() as usize;
    let other = other_pixels(&a, &b, s.columns(), s.columns() - bar);
    if other != NONE {
        new.pixels.clone_from(&b);
        eprintln!("around {:?}", new.changed(&a).0);
        s.save(&format!("{}/painted-old.png", env!("CARGO_TARGET_TMPDIR")));
        new.save(&format!("{}/painted-new.png", env!("CARGO_TARGET_TMPDIR")));
    }
    s.app.bubble = bubble;
    s.now = was;
    s.focus(s.app.id.clone());
    other
}

fn dice(seed: u64) -> impl FnMut(usize) -> usize {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    move |n| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as usize % n
    }
}

const NOTE: &str = "# A trip to the lake\n\
    \n\
    We leave at **eight** in the morning, and take the [long way](https://example.org/a/road) round the lake.\n\
    - [ ] Tent with *all* of its pegs\n\
    - [x] Stove, total 100\n\
    12. Something `in code` with a number\n\
    pic of the lake\n\
    > Quoted from [[Another note|a note]] with #tags\n\
    | What | Cost |\n\
    | --- | --- |\n\
    | ==Boat== | ~~50~~ **40** |\n\
    \n\
    ```\n\
    let x = 1;\n\
    ```\n\
    שלום עולם and some more\n\
    ---\n\
    Not ~~this one~~ but ==the **other** one== we ==~~had~~==\n\
    Five \\* four is **not \\** bold\n\
    The end, with 👨‍👩‍👧 and e\u{301} at https://example.org for all of us to read again later.\n";

/// Lists whose numbers change, marks that go on in the next line, names of notes that get words, and signs of our own.
const LISTS: &str = "8. Pack the **big and blue** tent\n\
    9. See [[Plan]] and [[Boat ramps|the ramps]]\n\
    \x20  1. Fuel, *all of it*\n\
    \x20  2. Matches at \\\\server\\share\n\
    10. Go by the ==[long way](https://example.org/a) round==\n\
    11. Home\n\
    - [ ] Call ~~them~~ us\n\
    \x20 - at eight, total 100\n\
    \n\
    1. Other\n\
    2. List [[Plan]]\n";

/// A note that begins with its title.
const TITLED: &str = "The **big** trip to the lake at eight, total 100\n\
    We leave [early](https://example.org/a) and stay\n\
    \n\
    - [ ] Tent\n\
    - Stove\n\
    Home again, to rest\n";

/// One thing that a person, the app or a sync does. Tells what it was, and what is not painted after a letter.
fn anything(s: &mut Stage<Page>, pick: &mut impl FnMut(usize) -> usize) -> (usize, Other) {
    const WORDS: [&str; 18] = [
        "a",
        "W",
        " ",
        "*",
        "**",
        "_",
        "`",
        "é",
        "[",
        "](u) ",
        "- ",
        "\n",
        "~~",
        "==",
        "\\",
        "[[",
        " C:\\",
        "\\\\nas\\_",
    ];
    const KEYS: [Named; 13] = [
        Named::ArrowLeft,
        Named::ArrowRight,
        Named::ArrowUp,
        Named::ArrowDown,
        Named::Home,
        Named::End,
        Named::PageUp,
        Named::PageDown,
        Named::Enter,
        Named::Backspace,
        Named::Delete,
        Named::Escape,
        Named::Tab,
    ];
    let place = |s: &Stage<Page>, pick: &mut dyn FnMut(usize) -> usize| {
        let d = s.app.content.document();
        let line = pick(d.lines().len());
        let text = d.lines()[line].text();
        Pos::new(line, text.floor_char_boundary(pick(text.len() + 1)))
    };
    let (w, h) = (s.size.width as usize, HEIGHT as usize);
    let kind = pick(28);
    match kind {
        0..=6 => {
            for _ in 0..=pick(3) {
                s.turn(&[letter(WORDS[pick(3)])]);
                let other = not_painted(s);
                if other != NONE {
                    return (kind, other);
                }
            }
        }
        7 => {
            let word = WORDS[pick(WORDS.len())];
            s.turn(&[Event::InputMethod(Ime::Commit(word.into()))]);
        }
        8 | 9 => {
            s.turn(&[named(KEYS[pick(KEYS.len())])]);
        }
        10 => {
            let key = if pick(4) == 0 {
                Named::Tab
            } else {
                KEYS[pick(8)]
            };
            s.turn(&[shift(key)]);
        }
        11 | 12 => {
            let redo = pick(3) == 0;
            s.turn(&[ctrl(if redo { "y" } else { "z" })]);
        }
        13 => {
            s.turn(&[ctrl(["c", "x", "v", "a"][pick(4)])]);
        }
        14 | 15 => {
            let (x, y) = (pick(w) as f32, pick(h) as f32);
            s.turn(&[to(x, y), down(Button::Left)]);
            if pick(3) == 0 {
                s.turn(&[to(pick(w) as f32, pick(h) as f32)]);
            }
            s.turn(&[up()]);
        }
        16 => {
            let y = (pick(9) as f32 - 4.0) * 37.0;
            let delta = mouse::ScrollDelta::Pixels { x: 0.0, y };
            s.turn(&[
                to(30.0, 100.0),
                Event::Mouse(mouse::Event::WheelScrolled { delta }),
            ]);
        }
        17..=19 => {
            // A sync: a word in the place of another of the same width or not, lines that come or go.
            let mut text = s.app.content.text();
            let at = text.floor_char_boundary(pick(text.len() + 1));
            match pick(4) {
                0 => text = text.replacen("100", "200", 1),
                1 => text = text.replacen("eight", "night", 1),
                2 => text.insert_str(at, ["x", "\nnew\n", "**b**"][pick(3)]),
                _ => {
                    let end = text.floor_char_boundary(at + pick(12));
                    text.replace_range(at..end.max(at), "");
                }
            }
            s.app.content.document_mut().change_from_outside(&text);
        }
        20 => {
            let (a, b) = (place(s, pick), place(s, pick));
            s.app.marks = if pick(3) == 0 {
                Vec::new()
            } else {
                vec![(a.min(b), a.max(b))]
            };
        }
        21 => {
            let p = place(s, pick);
            s.app.content.document_mut().move_to(p);
            s.app.content.show_caret();
        }
        24..=26 => {
            let command = Command::ALL[pick(Command::ALL.len())];
            s.app.content.perform(Action::Format(command));
        }
        27 => s.app.content.perform(Action::ShowAddress),
        22 => s.wait(Duration::from_millis(300 * pick(4) as u64)),
        _ => match pick(6) {
            0 => s.app.element = [40.0, 60.0, 95.0][pick(3)],
            1 => {
                let on = s.app.content.document().is_as_text();
                s.app.content.document_mut().set_as_text(!on);
            }
            2 => s.app.read_only = !s.app.read_only,
            3 => {
                let on = s.app.content.document().is_completing_note();
                s.app.content.document_mut().set_completing_note(!on);
            }
            _ => s.resize([240, 330, 420][pick(3)]),
        },
    }
    s.turn(&[]);
    (kind, NONE)
}

fn rounds(seeds: std::ops::Range<u64>, text: &str) {
    rounds_with(seeds, text, false);
}

/// Each seed in both views, at one of the scales in turn. Another number of them with `ROUNDS=500`, from another one on with `SEED=281`,
/// which alone is one round, and all at one scale with `SCALE=1.25`.
fn rounds_with(seeds: std::ops::Range<u64>, text: &str, titled: bool) {
    fn set<T: std::str::FromStr>(name: &str) -> Option<T> {
        std::env::var(name).ok().and_then(|n| n.parse().ok())
    }
    let (from, count) = match set("SEED") {
        Some(seed) => (seed, 1),
        None => (seeds.start, seeds.end - seeds.start),
    };
    let seeds = from..from + set("ROUNDS").unwrap_or(count);
    let mut wrong = Vec::new();
    for (seed, signs) in seeds.clone().flat_map(|s| [(s, false), (s, true)]) {
        let scale = set("SCALE").unwrap_or(SCALES[seed as usize % SCALES.len()]);
        stage::show_signs(signs);
        if let Err(what) = round(seed, text, titled, scale) {
            eprintln!("round {seed} at {scale}, signs {signs}: {what}");
            wrong.push((seed, signs));
        }
    }
    assert!(wrong.is_empty(), "{} of {seeds:?}: {wrong:?}", wrong.len());
}

fn round(seed: u64, text: &str, titled: bool, scale: f64) -> Result<(), String> {
    let mut pick = dice(seed);
    let mut s = focused(text, 330, scale);
    s.app.titled = titled;
    let html =
        "<h2>two</h2><ul><li><b>li</b>nes</li></ul><table><tr><td>a</td><td>b</td></tr></table>";
    s.clip = match seed % 3 {
        0 => stage::Clip::plain("two\nlines "),
        1 => stage::Clip::of(&[("text/html", html), ("text/plain", "two")]),
        _ => stage::Clip::of(&[("text/html", "<i>two</i> <a href='https://x.org'>b</a>")]),
    };
    let start = s.now;
    for turn in 0..60 {
        let (what, mut other) = anything(&mut s, &mut pick);
        if other == NONE {
            other = not_painted(&mut s);
        }
        if other != NONE {
            return Err(format!("turn {turn}: not painted after {what}: {other:?}"));
        }
        if turn % 6 == 5 {
            let other = unlike_a_new_one(&mut s, start);
            if other != NONE {
                return Err(format!(
                    "turn {turn}: unlike a new one after {what}: {other:?}"
                ));
            }
        }
    }
    Ok(())
}

#[test]
fn what_is_painted_bit_by_bit_is_all_there() {
    rounds(0..12, NOTE);
    rounds(200..208, LISTS);
}

#[test]
fn a_title_is_all_there() {
    rounds_with(300..312, TITLED, true);
}

#[test]
fn a_very_long_line_is_all_there() {
    let line = "Some **bold** words, a [link](https://x.org) and `code`, total 100 at eight; ";
    rounds(100..104, &format!("top\n{}\nend\n", line.repeat(70)));
}

#[test]
fn a_very_long_line_takes_on_another_look_where_its_text_stays() {
    // What changes is out of view; the words in view are the same before and after.
    let words = "Some words that go on and on for a while. ".repeat(220);
    let check = |before: &str, change: &dyn Fn(&mut Stage<Page>)| {
        let mut s = page("", 330);
        let no_tags = Syntax {
            tags: false,
            ..SYNTAX
        };
        s.app.content = Content::with_syntax(&format!("top\n{before}\nend"), no_tags);
        s.focus(s.app.id.clone());
        let start = s.now;
        s.app.content.perform(Action::Scroll(2500.0));
        s.turn(&[]);
        change(&mut s);
        s.app.content.document_mut().set_syntax(SYNTAX);
        s.turn(&[]);
        assert_eq!(unlike_a_new_one(&mut s, start), NONE);
        s.app.content.perform(Action::Scroll(-9000.0));
        assert_eq!(unlike_a_new_one(&mut s, start), NONE, "its first rows");
        s.resize(250);
        assert_eq!(unlike_a_new_one(&mut s, start), NONE, "another width");
    };
    check(&format!("# {words}"), &|s| {
        let d = s.app.content.document_mut();
        d.change_from_outside(&format!("top\n## {words}\nend"));
    });
    // Tags become links, in another color.
    check(&words.replace("while", "#while"), &|_| {});
}

#[test]
fn each_letter_typed_in_a_paragraph_is_painted() {
    let text = "We leave at **eight** and take the `long` way round the lake. ".repeat(4);
    for scale in SCALES {
        let mut s = focused(&text, 300, scale);
        for col in (0..text.len()).step_by(7) {
            s.app.content.document_mut().move_to(Pos::new(0, col));
            for c in ["a", "b", "c"] {
                s.turn(&[letter(c)]);
                assert_eq!(not_painted(&mut s), NONE, "{c} at {col}, scale {scale}");
            }
        }
        s.turn(&[named(Named::Backspace)]);
        assert_eq!(not_painted(&mut s), NONE, "scale {scale}");
    }
}

/// A letter that leans over the end of its row has ink outside of what is painted again when the color behind it changes.
#[test]
fn the_edge_of_a_last_letter_is_painted_once() {
    let words = ["W", "off", "tagsW", "leaf", "Y", "half of"];
    for (word, scale) in words.iter().flat_map(|w| SCALES.map(|s| (w, s))) {
        for more in ["", "i", "ii", "iii", "l i", "a"] {
            let line = format!("> {more}{word}");
            let mut s = page_at(&format!("one\n{line}\n{line} and more\nend"), 330, scale);
            for _ in 0..4 {
                s.app.marks = vec![(Pos::new(1, 0), Pos::new(1, line.len()))];
                s.turn(&[]);
                assert_eq!(not_painted(&mut s), NONE, "{line} marked, scale {scale}");
                s.app.marks.clear();
                s.turn(&[]);
                assert_eq!(not_painted(&mut s), NONE, "{line} plain, scale {scale}");
            }
        }
    }
}

/// The largest letters lean out the farthest.
#[test]
fn a_slanted_letter_at_the_end_of_a_title_is_painted_whole() {
    for (word, scale) in ["*`W`*", "*f*", "*W*"]
        .iter()
        .flat_map(|w| SCALES.map(|s| (w, s)))
    {
        let mut s = focused(&format!("# a {word}"), 330, scale);
        s.app.content.document_mut().move_to(Pos::new(0, 3));
        for _ in 0..8 {
            s.turn(&[letter("i")]);
            assert_eq!(not_painted(&mut s), NONE, "{word}, scale {scale}");
        }
    }
}

/// A row that is painted again ends at the soft edge of what is behind the row below it, where the scale puts that between
/// two pixels of the screen. Scrolled by quarters of a pixel, the rows get to all places between them. The caret is
/// elsewhere, or more is painted around it.
#[test]
fn the_edges_of_the_rows_beside_a_change_are_painted_once() {
    let code = "```\nlet x = 1;\nlet y = 2;\nlet z = 3;\n```\n";
    let text = format!("top\n{code}> four\n==five==\n{}", "more\n".repeat(12));
    for (scale, by) in SCALES.iter().flat_map(|s| (0..16).map(|by| (*s, by))) {
        let mut s = focused(&text, 330, scale);
        s.app.content.perform(Action::Scroll(by as f32 / 4.0));
        s.turn(&[]);
        for (old, new) in [
            ("x", "b"),
            ("y", "b"),
            ("z", "b"),
            ("four", "for"),
            ("five", "fin"),
        ] {
            let changed = s.app.content.text().replace(old, new);
            s.app.content.document_mut().change_from_outside(&changed);
            s.turn(&[]);
            let place = format!("{old}, {by} quarters down, scale {scale}");
            assert_eq!(not_painted(&mut s), NONE, "{place}");
        }
    }
}

/// The colors in one column of the picture between two heights, all in logical pixels, without the pixels that the ends
/// cut.
fn column(s: &Stage<Page>, x: f32, from: f32, to: f32) -> Vec<[u8; 3]> {
    let scale = s.scale() as f32;
    let (x, from, to) = (
        (x * scale) as usize,
        (from * scale).ceil() as usize + 1,
        (to * scale).floor() as usize - 1,
    );
    let at = |y: usize| (y * s.columns() + x) * 4;
    (from..to)
        .map(|y| s.pixels[at(y)..][..3].try_into().expect("a pixel"))
        .collect()
}

/// What rows have behind them in common is one even area, wherever their edges are between the pixels of the screen.
#[test]
fn a_ground_that_rows_share_has_no_lines_between_them() {
    // Rows with room without a letter in the middle: a word is more than half as wide as what it is in.
    let gap = "\u{a0}".repeat(50);
    let word = format!("a{gap}b");
    let words = [word.as_str(); 4].join(" ");
    let in_cell = [format!("a{}b", "\u{a0}".repeat(25)).as_str(); 4].join(" ");
    let table = format!("| =={in_cell}== | b |\n| --- | --- |\n| a | b |");
    // The text, whether all of it is selected or marked, a column to look at, and the rows there.
    let cases = [
        (
            "code",
            format!("```\n{gap}\n{gap}\n{gap}\n```"),
            false,
            false,
            200.0,
            0.0..5.0,
        ),
        ("quote", ["> a"; 5].join("\n"), false, false, 1.4, 0.0..5.0),
        (
            "highlight",
            format!("=={words}=="),
            false,
            false,
            50.0,
            0.0..4.0,
        ),
        (
            "selection",
            [word.as_str(); 5].join("\n"),
            true,
            false,
            50.0,
            0.0..5.0,
        ),
        (
            "marks",
            [word.as_str(); 5].join("\n"),
            false,
            true,
            50.0,
            0.0..5.0,
        ),
    ];
    let even = |s: &Stage<Page>, x: f32, from: f32, to: f32, what: &str| {
        let seen = column(s, x, from, to);
        let back = column(s, 325.0, from, to);
        assert!(seen.iter().all(|c| *c == seen[0]), "{what}: {seen:?}");
        assert_ne!(seen[0], back[0], "{what}");
    };
    for (scale, by) in SCALES.iter().flat_map(|s| (0..4).map(|by| (*s, by))) {
        for (name, text, selected, marked, x, rows) in &cases {
            // Lines below to scroll by a part of a pixel, and one above.
            let mut s = page_at(
                &format!("top\n{text}\n\n{}", "more\n".repeat(20)),
                330,
                scale,
            );
            s.app.spaced = false;
            let last = text.lines().count();
            let ends = (Pos::new(1, 0), Pos::new(last + 1, 0));
            if *selected {
                s.app.content.document_mut().select(ends.0, ends.1);
            }
            if *marked {
                s.app.marks = vec![ends];
            }
            s.app.content.perform(Action::Scroll(by as f32 / 4.0));
            s.turn(&[]);
            let top = s.app.content.line_place(1).expect("the line").0;
            let what = format!("{name}, {by} quarters down, scale {scale}");
            even(
                &s,
                *x,
                top + rows.start * 21.0,
                top + rows.end * 21.0,
                &what,
            );
        }
        let mut s = page_at(
            &format!("top\n{table}\n{}", "more\n".repeat(20)),
            330,
            scale,
        );
        s.app.content.perform(Action::Scroll(by as f32 / 4.0));
        s.turn(&[]);
        let (top, _) = s.app.content.line_place(1).expect("the table");
        // A cell has 8 px above its text.
        let what = format!("table, {by} quarters down, scale {scale}");
        even(&s, 60.0, top + 8.0, top + 8.0 + 4.0 * 21.0, &what);
    }
}
