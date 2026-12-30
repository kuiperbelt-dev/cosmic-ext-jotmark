//! Writing at random through the window's own update function, with both editors: no letter is lost or changed.
//!
//! `JOTMARK_ROUNDS=2000 cargo test --lib random_tests` runs longer; a failure names its seed.

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;

use cosmic::iced::widget::text_editor as old;
use cosmic_ext_markdown::{Action, Command, Edit, Motion};

use super::tests::{app, put, type_text};
use super::*;

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % sides
    }

    fn pick<T: Clone>(&mut self, of: &[T]) -> T {
        of[self.roll(of.len())].clone()
    }
}

const NOTES: [&str; 4] = [
    "Home/Kitchen.md",
    "Home/Paint colors.md",
    "Garden/Plan.md",
    "Garden/Odd.md",
];
const ODD: &str = "---\nx: 1\n---\nWindows line\r\n**bold** and [[Plan|the plan]]\r\n\r\n1. a\r\n2. b\r\n   - [ ] c\r\n\r\n```\ncode  \n```\n![[none.png]]\r\n| a | b |\r\n|---|---|\r\n| 1 | 2 |\r\n[Buy milk](scrap://org.example.Todo/milk)\r\nlast";

struct Run {
    dir: tempfile::TempDir,
    app: App,
    dice: Dice,
    words: usize,
    /// The words typed or put in from outside, for runs that take nothing out.
    kept: Vec<String>,
    /// Whether anything is taken out again.
    undoing: bool,
    switching: bool,
    /// What the files of notes not written in hold.
    untouched: BTreeMap<&'static str, Vec<u8>>,
    locked: bool,
}

impl Run {
    fn new(seed: u64, new_editor: bool, undoing: bool, switching: bool) -> Run {
        let (dir, mut app) = app();
        put(dir.path(), "Garden/Odd.md", ODD, 40);
        let _ = app.update(Message::Fs(vec![dir.path().join("Garden/Odd.md")]));
        app.use_editor(new_editor);
        let read = |rel: &str| std::fs::read(dir.path().join(rel)).unwrap();
        let untouched = NOTES.iter().map(|n| (*n, read(n))).collect();
        Run {
            dir,
            app,
            dice: Dice(seed | 1),
            words: 0,
            kept: Vec::new(),
            undoing,
            switching,
            untouched,
            locked: false,
        }
    }

    fn word(&mut self) -> String {
        self.words += 1;
        let word = format!("w{}q", self.words);
        self.kept.push(word.clone());
        word
    }

    fn touch(&mut self) {
        if let Some(rel) = self.app.open_rel() {
            self.untouched.remove(rel);
        }
    }

    fn lock(&mut self, on: bool) {
        self.locked = on;
        for folder in ["Home", "Garden"] {
            let mode = if on { 0o555 } else { 0o755 };
            let p = self.dir.path().join(folder);
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode)).unwrap();
        }
    }

    /// Typing here would cut a word in two, which then could not be looked for.
    fn in_a_word(&self) -> bool {
        let (line, col) = self.app.open_text().unwrap().caret();
        let body = self.app.open_body().unwrap();
        let line = body.split('\n').nth(line).unwrap_or_default();
        let (before, after) = line.split_at(col.min(line.len()));
        before.ends_with(char::is_alphanumeric) && after.starts_with(char::is_alphanumeric)
    }

    /// Moves without a selection, so that typing takes nothing out.
    fn move_caret(&mut self) {
        if self.app.new_editor() {
            let m = self.dice.pick(&[
                Motion::Up,
                Motion::Down,
                Motion::Left,
                Motion::Right,
                Motion::WordRight,
                Motion::Home,
                Motion::End,
                Motion::DocumentStart,
                Motion::DocumentEnd,
            ]);
            let _ = self.app.update(Message::Page(PageMsg::Do(Action::Move(m))));
            if self.in_a_word() {
                // Rows have no ends where nothing is drawn, so it is put there.
                let (line, _) = self.app.open_text().unwrap().caret();
                self.app.page_mut_for_tests().put_caret(line, usize::MAX);
            }
        } else {
            let line = self.dice.roll(12);
            let _ = self.app.update(Message::EditAt(line));
            if self.dice.roll(2) == 0 {
                let end = old::Action::Move(old::Motion::End);
                let _ = self.app.update(Message::Edit(end));
            }
        }
    }

    fn write(&mut self) {
        self.move_caret();
        self.touch();
        let word = self.word();
        let text = match self.dice.roll(6) {
            0 => format!("{word}\n"),
            1 => format!(" **{word}** "),
            2 => format!("- [ ] {word}\n"),
            3 => format!("[[{word}"),
            _ => format!(" {word} "),
        };
        for c in text.chars() {
            if c == '\n' && !self.app.new_editor() {
                let _ = self.app.update(Message::EditorEnter);
            } else {
                type_text(&mut self.app, &c.to_string());
            }
        }
    }

    fn command(&mut self) {
        self.touch();
        let all = [
            Command::Bold,
            Command::Code,
            Command::Heading2,
            Command::BulletList,
            Command::NumberedList,
            Command::Quote,
            Command::Indent,
            Command::Outdent,
        ];
        let _ = match self.dice.roll(4) {
            0 => self.app.update(Message::Menu(MenuAction::Checklist)),
            1 => self.app.update(Message::ToggleCheck),
            _ => {
                let c = self.dice.pick(&all);
                self.app.update(Message::Menu(MenuAction::Format(c)))
            }
        };
    }

    fn take_out(&mut self) {
        self.touch();
        let new = self.app.new_editor();
        let _ = match self.dice.roll(6) {
            0 if new => self
                .app
                .update(Message::Page(PageMsg::Do(Action::Select(Motion::Down)))),
            1 if new => self
                .app
                .update(Message::Page(PageMsg::Do(Action::Edit(Edit::Delete)))),
            2 if new => self
                .app
                .update(Message::Page(PageMsg::Do(Action::Edit(Edit::Backspace)))),
            3 => self.app.update(Message::Redo),
            _ => self.app.update(Message::Undo),
        };
    }

    /// Another program adds a line of its own to a note.
    fn outside(&mut self) {
        let rel = self.dice.pick(&NOTES);
        if self.locked {
            return;
        }
        let path = self.dir.path().join(rel);
        let text = std::fs::read_to_string(&path).unwrap();
        let word = self.word();
        let mut lines: Vec<String> = text.split_inclusive('\n').map(String::from).collect();
        // Below the frontmatter.
        let at = 4 + self.dice.roll(lines.len().max(5) - 4);
        lines.insert(at.min(lines.len()), format!("{word}\n"));
        if at >= lines.len() - 1 && lines.len() > 1 {
            let before = lines.len() - 2;
            if !lines[before].ends_with('\n') {
                lines[before].push('\n');
            }
        }
        let now = lines.concat();
        std::fs::write(&path, &now).unwrap();
        if self.untouched.contains_key(rel) {
            self.untouched.insert(rel, now.into_bytes());
        }
        let _ = self.app.update(Message::Fs(vec![path]));
    }

    fn step(&mut self) {
        match self.dice.roll(20) {
            0..=7 => self.write(),
            8 | 9 => self.command(),
            10 | 11 => {
                let rel = self.dice.pick(&NOTES);
                let _ = self.app.update(Message::Select(rel.into()));
            }
            12 => {
                let _ = self.app.update(Message::ToggleMarkdown);
            }
            13 => self.outside(),
            14 => {
                let on = !self.locked && self.dice.roll(2) == 0;
                self.lock(on);
            }
            15 if self.switching => {
                let on = !self.app.new_editor();
                self.app.use_editor(on);
            }
            16 | 17 if self.undoing => self.take_out(),
            _ => self.rest(),
        }
    }

    /// Everything is saved: files and screen agree.
    fn rest(&mut self) {
        if self.locked {
            let _ = self.app.update(Message::Autosave(self.app.save_gen));
            return;
        }
        let _ = self.app.update(Message::RetrySave);
        let _ = self.app.update(Message::Autosave(self.app.save_gen));
        assert_eq!(self.app.save_state(), SaveState::Saved);
        let rel = self.app.open_rel().expect("a note is open").to_string();
        let file = std::fs::read_to_string(self.dir.path().join(&rel)).unwrap();
        let shown = self.app.open_body().unwrap();
        let mut in_file = notes_core::Document::parse(&file).body().to_string();
        if !self.app.new_editor() {
            in_file = in_file.replace("\r\n", "\n");
        }
        assert_eq!(shown.trim_end(), in_file.trim_end(), "screen and file");
        for (rel, bytes) in &self.untouched {
            let now = std::fs::read(self.dir.path().join(rel)).unwrap();
            assert!(now == *bytes, "a note nobody wrote in changed");
        }
        if !self.undoing {
            let all = everything(self.dir.path());
            for word in &self.kept {
                assert!(all.contains(word.as_str()), "{word} is lost");
            }
        }
    }
}

/// The text of every note, with the copies kept beside them.
fn everything(dir: &std::path::Path) -> String {
    let mut all = String::new();
    for folder in ["Home", "Garden"] {
        for e in std::fs::read_dir(dir.join(folder)).unwrap() {
            all += &std::fs::read_to_string(e.unwrap().path()).unwrap_or_default();
        }
    }
    all
}

fn run(new_editor: bool, undoing: bool, switching: bool) {
    let rounds = std::env::var("JOTMARK_ROUNDS").ok();
    let rounds: u64 = rounds.map_or(12, |r| r.parse().expect("a number"));
    for seed in 1..=rounds {
        let seed = seed * 0x9E37_79B9;
        let done = std::panic::catch_unwind(|| {
            let mut run = Run::new(seed, new_editor, undoing, switching);
            for _ in 0..120 {
                run.step();
            }
            run.lock(false);
            run.rest();
        });
        assert!(done.is_ok(), "seed {seed}, new editor {new_editor}");
    }
}

#[test]
fn undo_and_switching_the_editors_leave_file_and_screen_the_same() {
    run(true, true, true);
}

#[test]
fn nothing_typed_is_lost_when_the_editors_are_switched() {
    run(true, false, true);
}
