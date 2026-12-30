//! Looking at notes changes nothing: every file keeps its name, its bytes and its time.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::SystemTime;

use cosmic_ext_markdown::{Action, Motion};
use notes_sync::MemoryRemote;

use super::page_tests::{act, open, page_app};
use super::sync_tests::{sync, with_account};
use super::tests::{put, started};
use super::*;

/// Notes that are written in ways that a rewrite would not keep.
const NOTES: &[(&str, &str)] = &[
    ("Rules.md", "---\nText\n---\nmore\n***\n___\n- - -\n\n---\n"),
    ("Setext.md", "Title\n=====\n\nSub\n---\n===\n\ntext\n==\n"),
    (
        "Table.md",
        "|a|b  |\n|:--|--:|\n| 1\\|2 | `|` |\nloose row |\n\n| only |\n| - |",
    ),
    (
        "Code.md",
        "# Code\n\n```rust\nfn a() {}   \n```\n\n~~~\n```\n~~~\n\n    indented\n\n````\n```\n````\n\n```\nnever closed",
    ),
    (
        "Windows.md",
        "# Windows\r\n\r\nOne \r\n- two\r\n> three\r\n",
    ),
    ("Mixed endings.md", "Mixed\r\none\ntwo\rthree\r\n\r\n\r\n"),
    ("No end.md", "# No end\n**bold** and _slanted_"),
    ("Empty.md", ""),
    ("Blank.md", "\n\n\n"),
    (
        "Front.md",
        "---\ntags:   [ a,b ]\n# comment\npinned: false\nx: \"y\"\n---\n\n\n# Front\n",
    ),
    (
        "Html.md",
        "<div align=\"center\">\n  <b>hi</b>\n</div>\n\n<!-- note -->\nA&amp;B &lt; C<br/>\n<http://a.example>\n",
    ),
    (
        "Ticks.md",
        "Ticks ``a`b`` and ``` three ``` and ` one\n`` \n````x\n",
    ),
    (
        "Links.md",
        "[[Plan]] [[Plan|the plan]] [[Plan#Beds]] [[nowhere]] [t](u \"title\") <b> [ref][1] [[\n\n[1]: http://a.example  'x'\n",
    ),
    (
        "Pictures.md",
        "![[pic.png]]\n![a](pic.png)\n![a|300](pic.png) beside\n![gone](gone.png)\n",
    ),
    (
        "Card.md",
        "# Card\n\n[Buy milk](scrap://org.example.Todo/milk)\n\n- [Buy milk](scrap://org.example.Todo/milk)\n",
    ),
    (
        "Lists.md",
        "3. three\n7. seven\n1. one\n\n* a\n+ b\n-   c\n\t- d\n- [X] e\n- [ ]\n-\n1)\n",
    ),
    (
        "Signs.md",
        "\u{feff}# Signs\n2*3*4 snake_case \\* ==mark== ~~gone~~ **a **b\ntrailing  \nbreak\\\n\ttab\n  \n#tag #2024 cafe\u{301} \u{1F332}\n",
    ),
    (
        "Untitled.md",
        "A first line that could be a name\nand more\n",
    ),
    ("Untitled 2.md", "---\npinned: true\n---\n"),
];

type Files = BTreeMap<String, (Vec<u8>, SystemTime)>;

fn files(dir: &Path) -> Files {
    let mut all = Files::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).expect("list") {
            let path = entry.expect("entry").path();
            let name = path.strip_prefix(dir).expect("inside").to_string_lossy();
            if name.starts_with('.') {
                continue;
            }
            if path.is_dir() {
                folders.push(path);
            } else {
                let time = path.metadata().and_then(|m| m.modified()).expect("time");
                let bytes = std::fs::read(&path).expect("read");
                all.insert(name.into_owned(), (bytes, time));
            }
        }
    }
    all
}

/// Everything that can be done to the open note without a change.
fn look_at(app: &mut App) {
    use Motion::*;
    let moves = [
        Down,
        Down,
        End,
        Right,
        Right,
        Home,
        Left,
        Left,
        WordRight,
        WordRight,
        WordLeft,
        PageDown,
        DocumentEnd,
        End,
        Right,
        Up,
        PageUp,
        DocumentStart,
        Home,
        Left,
    ];
    for m in moves {
        act(app, Action::Move(m));
    }
    act(app, Action::SelectAll);
    let _ = app.update(Message::Menu(MenuAction::Copy));
    let _ = app.update(Message::Menu(MenuAction::CopyMarkdown));
    act(app, Action::Move(DocumentStart));
    for _ in 0..80 {
        act(app, Action::Move(Right));
    }
    app.save_now();
}

#[test]
fn opening_reading_switching_syncing_and_closing_change_no_file() {
    let (dir, mut app) = page_app();
    for (rel, text) in NOTES {
        put(dir.path(), rel, text, 100);
    }
    std::fs::write(dir.path().join("pic.png"), b"not really a picture").expect("picture");
    let there = NOTES.iter().map(|(rel, _)| dir.path().join(rel)).collect();
    let _ = app.update(Message::Fs(there));
    let before = files(dir.path());

    for (rel, _) in NOTES {
        open(&mut app, rel);
        look_at(&mut app);
        let _ = app.update(Message::ToggleMarkdown);
        assert!(app.source_mode(), "{rel}");
        look_at(&mut app);
        let _ = app.update(Message::Menu(MenuAction::ShowFormatted));
        assert!(!app.source_mode(), "{rel}");
        look_at(&mut app);
        app.use_editor(false);
        app.save_now();
        app.use_editor(true);
        app.save_now();
        assert_eq!(files(dir.path()), before, "after {rel}");
    }

    let remote = MemoryRemote::new();
    with_account(&mut app, &dir, &remote);
    sync(&mut app);
    for (rel, text) in NOTES {
        assert_eq!(remote.read(rel).as_deref(), Some(*text), "{rel}");
    }
    assert_eq!(files(dir.path()), before, "after syncing");

    // The window comes back to the note that was open, and closes on it.
    for (rel, _) in NOTES {
        open(&mut app, rel);
        let _ = app.update(Message::Closed);
        drop(app);
        app = started(dir.path());
        app.use_editor(true);
        look_at(&mut app);
    }
    let _ = app.update(Message::Closed);
    drop(app);
    assert_eq!(files(dir.path()), before, "after closing");
}
