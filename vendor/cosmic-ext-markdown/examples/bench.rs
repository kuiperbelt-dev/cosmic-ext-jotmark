//! Time for a key press, without a window, for this editor and for iced's `text_editor` on the same note; and how far
//! what is below a line moves when it opens. `cargo run --release --example bench`, and `SCALE=1.25` before it for a screen
//! with a scale.

#[path = "../tests/stage/mod.rs"]
mod stage;

use std::time::Duration;

use cosmic::Element;
use cosmic::iced::Length;
use cosmic::iced::advanced::text::LineHeight;
use cosmic::iced::keyboard::key::Named;
use cosmic::iced::widget::text_editor as old;
use cosmic::iced::{Event, mouse};
use cosmic::widget::{Id, container, text};
use cosmic_ext_markdown::{Action, Content, Editor, Pos, Syntax};
use stage::{App, Stage, Times, letter, named, to};

const NOTE: &str = include_str!("demo/note.md");

fn note(lines: usize) -> String {
    let mut out: Vec<&str> = NOTE.lines().cycle().take(lines).collect();
    // A table or code block that was cut off would run on.
    out.extend(["", "end"]);
    out.join("\n")
}

fn embed(line: &str) -> Option<f32> {
    if line.starts_with("![") {
        Some(180.0)
    } else {
        line.contains("](task:").then_some(44.0)
    }
}

/// The text, and the words of the bubble by a link.
struct New(Content, Id, &'static str);
struct Old(old::Content, Id);

impl App for New {
    type Message = Action;
    fn view(&self) -> Element<'_, Action> {
        Editor::new(&self.0)
            .id(self.1.clone())
            .on_action(|a| a)
            .on_link(|_| Action::ClearSelection)
            .link_bubble(self.2, self.2)
            .embed(|e| {
                let height = embed(&e.text).unwrap_or(44.0);
                container(text::body(e.text))
                    .height(Length::Fixed(height))
                    .into()
            })
            .into()
    }
    fn update(&mut self, action: Action) {
        self.0.perform(action);
    }
}

impl App for Old {
    type Message = old::Action;
    fn view(&self) -> Element<'_, old::Action> {
        old::TextEditor::new(&self.0)
            .id(self.1.clone())
            .on_action(|a| a)
            .line_height(LineHeight::Absolute(21.0.into()))
            .padding(0)
            .height(Length::Fill)
            .into()
    }
    fn update(&mut self, action: old::Action) {
        self.0.perform(action);
    }
}

fn stage<A: App>(app: A) -> Stage<A> {
    let scale = std::env::var("SCALE").ok().and_then(|s| s.parse().ok());
    Stage::scaled(app, 680, 656, scale.unwrap_or(1.0))
}

fn row(name: &str, mut all: Vec<Times>) {
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    let mut parts = [0.0; 3];
    for (i, p) in parts.iter_mut().enumerate() {
        all.sort_by_key(|t| t[i]);
        *p = ms(all[all.len() / 2][i]);
    }
    all.sort_by_key(|t| t.iter().sum::<Duration>());
    let at = |q: f64| ms(all[((all.len() - 1) as f64 * q) as usize].iter().sum());
    println!(
        "  {name:<18} median {:6.2} ms  p95 {:6.2} ms  max {:6.2} ms   (events and layout {:.2}, draw {:.2}, paint {:.2})  n={}",
        at(0.5),
        at(0.95),
        at(1.0),
        parts[0],
        parts[1],
        parts[2],
        all.len()
    );
}

fn time<A: App>(name: &str, app: A, id: Id, lines: usize, len: impl Fn(&A) -> usize) {
    let mut s = stage(app);
    s.focus(id);
    // Brings the caret into view and the letters into the cache.
    for _ in 0..5 {
        s.turn(&[named(Named::ArrowRight)]);
    }
    println!("{name}");
    let before = len(&s.app);
    let words = "the quick brown fox jumps over the lazy dog ";
    let letters: Vec<String> = words
        .chars()
        .cycle()
        .take(400)
        .map(|c| c.to_string())
        .collect();
    row(
        "letters",
        letters.iter().map(|c| s.turn(&[letter(c)])).collect(),
    );
    assert_eq!(len(&s.app), before + 400, "every key arrived");
    row(
        "Enter",
        (0..60).map(|_| s.turn(&[named(Named::Enter)])).collect(),
    );
    row(
        "Backspace",
        (0..60)
            .map(|_| s.turn(&[named(Named::Backspace)]))
            .collect(),
    );
    row(
        "Down",
        (0..(lines / 2).min(200))
            .map(|_| s.turn(&[named(Named::ArrowDown)]))
            .collect(),
    );
}

/// How far each part of `text` moves when the line at `line` opens at its end: itself, and what is `below` it.
fn moves(name: &str, text: &str, line: usize, below: usize) {
    let syntax = Syntax {
        note_links: true,
        tags: true,
        embed: Some(embed),
    };
    let id = Id::unique();
    let mut s = stage(New(Content::with_syntax(text, syntax), id.clone(), ""));
    s.focus(id);
    let last = s.app.0.document().lines().len() - 1;
    let go = |s: &mut Stage<New>, line: usize| {
        let end = s.app.0.document().lines()[line].text().len();
        s.app.0.document_mut().move_to(Pos::new(line, end));
        s.turn(&[]);
        s.turn(&[]);
    };
    let tops = |s: &Stage<New>| [line, below].map(|l| s.app.0.line_place(l).expect("a line").0);
    go(&mut s, last);
    let closed = tops(&s);
    go(&mut s, line);
    let open = tops(&s);
    go(&mut s, last);
    assert_eq!(tops(&s), closed, "closed again");
    println!(
        "  {name:<44} itself {:+.0} px, below {:+.0} px",
        open[0] - closed[0],
        open[1] - closed[1]
    );
}

/// Turning the wheel through a note of long tables, and Down through their rows.
fn tables() {
    let row_of = |i: usize| format!("| Tile {i} | **{i}**.50 | a note on [it](https://x.org) |\n");
    let rows: String = (0..60).map(row_of).collect();
    let table = format!("## Costs\n\n| Item | Price | Note |\n| --- | ---: | --- |\n{rows}\n");
    let id = Id::unique();
    let mut s = stage(New(Content::with_text(&table.repeat(40)), id.clone(), ""));
    s.focus(id);
    s.turn(&[to(100.0, 100.0)]);
    println!("a note of 40 tables with 60 rows each");
    let delta = mouse::ScrollDelta::Lines { x: 0.0, y: -3.0 };
    let wheel = Event::Mouse(mouse::Event::WheelScrolled { delta });
    let turns = (0..300).map(|_| s.turn(std::slice::from_ref(&wheel)));
    row("wheel", turns.collect());
    let downs = (0..200).map(|_| s.turn(&[named(Named::ArrowDown)]));
    row("Down", downs.collect());
}

fn main() {
    // The first round loads the fonts.
    let warm = Id::unique();
    let mut s = stage(New(Content::with_text(NOTE), warm.clone(), ""));
    s.focus(warm);
    s.turn(&[letter("x")]);
    tables();
    for lines in [50, 5000] {
        let text = note(lines);
        let all: Vec<&str> = text.lines().collect();
        let near = (0..=all.len() / 2 + 2).rev();
        let line = near
            .into_iter()
            .find(|i| all[*i].starts_with("We leave"))
            .expect("a paragraph");
        println!("{lines} lines, {} bytes, typing in line {line}", text.len());
        let (a, b) = (Id::unique(), Id::unique());
        let mut content = old::Content::with_text(&text);
        content.move_to(old::Cursor {
            position: old::Position { line, column: 9 },
            selection: None,
        });
        time("text_editor", Old(content, a.clone()), a, lines, |o| {
            o.0.text().len()
        });
        let syntax = Syntax {
            note_links: true,
            tags: true,
            embed: Some(embed),
        };
        let mut content = Content::with_syntax(&text, syntax);
        content.document_mut().move_to(Pos::new(line, 9));
        time(
            "this editor",
            New(content, b.clone(), "Open link"),
            b,
            lines,
            |n| n.0.text().len(),
        );
    }
    println!(
        "typing at the start, the middle and the end of one line of 50,000 bytes with 2,500 bold words"
    );
    let text = "some **bold** words ".repeat(2500);
    for part in [0, 1, 2] {
        // Beside a bold word, whose Markdown is on show.
        let column = part * 1249 * 20 + 13;
        let (a, b) = (Id::unique(), Id::unique());
        let mut content = old::Content::with_text(&text);
        content.move_to(old::Cursor {
            position: old::Position { line: 0, column },
            selection: None,
        });
        let mut s = stage(Old(content, a.clone()));
        s.focus(a);
        s.turn(&[letter("x")]);
        row(
            "text_editor",
            (0..40).map(|_| s.turn(&[letter("x")])).collect(),
        );
        let mut content = Content::with_text(&text);
        content.document_mut().move_to(Pos::new(0, column));
        let mut s = stage(New(content, b.clone(), ""));
        s.focus(b);
        s.turn(&[letter("x")]);
        row(
            "this editor",
            (0..40).map(|_| s.turn(&[letter("x")])).collect(),
        );
    }
    println!("typing in one line of 20,000 bytes with marks that nothing closes");
    for mark in ["__a ", "**a *b ", "[[a ", "[a "] {
        let id = Id::unique();
        let mut content = Content::with_text(&mark.repeat(20_000 / mark.len()));
        content.document_mut().move_to(Pos::new(0, 10_000));
        let mut s = stage(New(content, id.clone(), ""));
        s.focus(id);
        s.turn(&[letter("x")]);
        row(mark, (0..20).map(|_| s.turn(&[letter("x")])).collect());
    }
    println!("typing in the words of a link");
    for (name, words) in [("without the bubble", ""), ("with the bubble", "Open link")] {
        let id = Id::unique();
        let mut content = Content::with_text(&note(50));
        let line = content.document().lines()[2].text().to_string();
        let at = line.find("the park page").expect("the link");
        content.document_mut().move_to(Pos::new(2, at));
        let mut s = stage(New(content, id.clone(), words));
        s.focus(id);
        for _ in 0..5 {
            s.turn(&[named(Named::ArrowRight)]);
        }
        let letters = (0..400).map(|i| s.turn(&[letter(["a", "b", " "][i % 3])]));
        row(name, letters.collect());
    }
    println!("what moves when a line opens");
    let after = |line: &str| format!("top\n{line}\n\nbelow\n\nend");
    moves("heading", &after("## Head"), 1, 3);
    moves("list item with a box", &after("- [ ] item"), 1, 3);
    moves("picture of 180 px", &after("![Lake](lake.png)"), 1, 3);
    moves("row of 44 px", &after("[Call](task:one)"), 1, 3);
    let table = "| a | b |\n| - | - |\n| 1 | 2 |\n| 3 | 4 |";
    moves("table", &after(table), 1, 6);
    moves("code block", &after("```\ncode\n```"), 1, 5);
    let long = format!(
        "{}[link](https://example.org/{})",
        "word ".repeat(16),
        "long/".repeat(6)
    );
    moves("line whose link needs another row", &after(&long), 1, 3);
    moves(
        "the same without an empty line after it",
        &format!("top\n{long}\nbelow\n\nend"),
        1,
        2,
    );
}
