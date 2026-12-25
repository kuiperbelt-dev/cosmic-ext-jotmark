//! The keyboard stays where it is while the parts around a field, or the buttons of a dialog, change.

use std::sync::{Arc, Mutex};

use cosmic::Application;
use notes_core::keep::Summary;

use super::keep_import::ImportState;
use super::sync_ops::Stop;
use super::tests::{app, type_text};
use super::*;
use crate::named::screen::Screen;
use crate::syncing::MergeInfo;

fn screen() -> Screen {
    Screen::new(1100.0, 720.0)
}

#[test]
fn a_second_tag_can_be_typed_after_the_first() {
    let (_dir, mut app) = app();
    let _ = app.update(Message::ToggleTags);
    let field = app.x.tag_id.clone();
    let mut screen = screen();
    screen.show(app.view(), Some(&field));
    for tag in ["one", "two"] {
        let _ = app.update(Message::TagInput(tag.into()));
        let _ = app.update(Message::TagAdd);
        assert_eq!(screen.show(app.view(), None), Some(field.clone()), "{tag}");
        assert_eq!(screen.show(app.view(), None), Some(field.clone()), "{tag}");
    }
    let _ = app.update(Message::TagRemove("one".into()));
    assert_eq!(screen.show(app.view(), None), Some(field));
}

#[test]
fn the_text_keeps_the_keyboard_when_the_line_about_a_merge_comes_and_goes() {
    let (_dir, mut app) = app();
    let _ = app.update(Message::ToggleMarkdown);
    let text = app.editor_id.clone();
    let mut screen = screen();
    screen.show(app.view(), Some(&text));
    let open = app.open.as_ref().expect("a note");
    let merge = MergeInfo {
        time: 0,
        result: open.on_disk.clone(),
        changes: vec!["a line".into()],
    };
    app.s.merges.insert(open.rel.clone(), merge);
    assert!(app.open_merge().is_some());
    assert_eq!(screen.show(app.view(), None), Some(text.clone()));
    assert_eq!(screen.show(app.view(), None), Some(text.clone()));
    // The line goes with the first character typed.
    type_text(&mut app, "a");
    assert!(app.open_merge().is_none());
    assert_eq!(screen.show(app.view(), None), Some(text));
}

#[test]
fn a_dialogs_button_has_the_keyboard_after_every_step() {
    let (dir, mut app) = app();
    let summary = |notes| {
        Box::new(Summary {
            notes,
            ..Summary::default()
        })
    };
    let preview = |notes| ImportState::Preview {
        root: dir.path().to_path_buf(),
        summary: summary(notes),
        export: Arc::new(Mutex::new(None)),
    };
    let steps: [fn(&mut App); 3] = [
        |a| a.s.stop = Some(Stop::Empty),
        |a| a.s.stop = Some(Stop::ServerChanged),
        |a| a.s.stop = None,
    ];
    let imports = || {
        [
            ImportState::Choose,
            ImportState::Reading(1),
            preview(3),
            preview(0),
            ImportState::Done(summary(3)),
            ImportState::Failed("no".into()),
        ]
    };
    let count = imports().len();
    let set = |app: &mut App, n: usize| {
        app.s.ask_open = n >= count;
        app.x.import = ImportState::Closed;
        app.s.ask = Some(notes_sync::engine::Deletions {
            remote: vec!["a.md".into()],
            local: Vec::new(),
        });
        match n.checked_sub(count) {
            Some(n) => steps[n](app),
            None => app.x.import = imports().into_iter().nth(n).expect("a step"),
        }
    };
    let main = &*DIALOG_FOCUS;
    for a in 0..count + steps.len() {
        for b in 0..count + steps.len() {
            let mut screen = screen();
            set(&mut app, a);
            screen.show(app.dialog().expect("a dialog"), Some(main));
            set(&mut app, b);
            for focus in [Some(main), None] {
                let has = screen.show(app.dialog().expect("a dialog"), focus);
                assert_eq!(has.as_ref(), Some(main), "{a} to {b}, {focus:?}");
            }
        }
    }
}

#[test]
fn a_folders_name_field_keeps_the_keyboard_when_rows_above_it_come_and_go() {
    let (dir, mut app) = app();
    let field = app.x.folder_id.clone();
    for renaming in [false, true] {
        let _ = app.update(Message::Folder(if renaming {
            FolderMsg::Rename("Home".into())
        } else {
            FolderMsg::New("Home".into())
        }));
        let mut screen = screen();
        screen.show(app.view(), Some(&field));
        // Sync makes folders, and lists conflicts, while a name is being typed.
        let other = dir.path().join(format!("Arrived {renaming}"));
        std::fs::create_dir(&other).unwrap();
        for step in 0..3 {
            match step {
                1 => app.vault.rescan(),
                2 => app.s.conflicts.push(notes_sync::Conflict {
                    path: "Ideas.md".into(),
                    kind: notes_sync::ConflictKind::Edited,
                    copy: None,
                    base: String::new(),
                    local: String::new(),
                    remote: String::new(),
                    time: 0,
                }),
                _ => {}
            }
            assert_eq!(
                screen.show(app.view(), None),
                Some(field.clone()),
                "renaming {renaming}, step {step}"
            );
        }
        app.s.conflicts.clear();
    }
}
