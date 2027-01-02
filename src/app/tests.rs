//! The window's state machine driven without a window: messages in, note text and files out.

use std::path::Path;
use std::sync::Once;
use std::time::{Duration, SystemTime};

use cosmic::Application;
use cosmic::app::Core;
use cosmic::iced::core::keyboard::{Key, Modifiers, key::Named};
use cosmic::iced::keyboard::key::Physical;
use cosmic::iced::widget::text_editor::{Action, Edit};

use super::*;

/// Settings and the portal never touch the real home folder.
pub(crate) fn isolate() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let dir = std::env::temp_dir().join(format!("notes-app-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp home");
        // SAFETY: runs once before any test reads the environment.
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("config"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
            std::env::set_var("XDG_CACHE_HOME", dir.join("cache"));
            std::env::set_var("XDG_STATE_HOME", dir.join("state"));
        }
    });
}

/// Whether the tests run with the new editor.
pub(super) fn testing_new_editor() -> bool {
    std::env::var("JOTMARK_TEST_EDITOR").as_deref() != Ok("old")
}

/// A note's `# title` with `typed` put at its start. The new editor shows no `#`, so the start is behind it there.
pub(super) fn before_title(typed: &str, title: &str) -> String {
    if testing_new_editor() {
        format!("# {typed}{title}")
    } else {
        format!("{typed}# {title}")
    }
}

/// The window on the folder `vault`. Tests run side by side and share the saved settings, so the editor is not taken
/// from there: it is the new one, or the old one with JOTMARK_TEST_EDITOR=old cargo test.
pub(super) fn started(vault: &Path) -> App {
    isolate();
    let flags = Flags {
        vault: vault.to_path_buf(),
        ask: None,
    };
    let (mut app, _) = App::init(Core::default(), Cli { flags });
    let new = testing_new_editor();
    if app.new_editor() != new {
        app.use_editor(new);
    }
    app
}

pub(super) fn put(dir: &Path, rel: &str, text: &str, age_secs: u64) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
    std::fs::write(&p, text).expect("write");
    let t = SystemTime::now() - Duration::from_secs(age_secs);
    std::fs::File::options()
        .write(true)
        .open(&p)
        .expect("open")
        .set_modified(t)
        .expect("mtime");
}

pub(super) const KITCHEN: &str = "---\npinned: true\n---\n# Kitchen\n\n- [x] Measure\n- [ ] Pick a sample\n\n| A | B |\n| - | - |\n| 1 | 2 |\n";

/// Newest first: Kitchen (pinned), Paint colors, Plan.
pub(super) fn app() -> (tempfile::TempDir, App) {
    isolate();
    let dir = tempfile::tempdir().expect("tempdir");
    put(dir.path(), "Home/Kitchen.md", KITCHEN, 10);
    put(dir.path(), "Home/Paint colors.md", "# Paint colors\n", 20);
    put(dir.path(), "Garden/Plan.md", "# Plan\n", 30);
    let app = started(dir.path());
    (dir, app)
}

/// The same in the editor with two pages, for what only that one does.
pub(super) fn old_app() -> (tempfile::TempDir, App) {
    let (dir, mut app) = app();
    app.use_editor(false);
    (dir, app)
}

pub(super) fn read(dir: &tempfile::TempDir, rel: &str) -> String {
    std::fs::read_to_string(dir.path().join(rel)).expect("read")
}

pub(super) fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        let _ = app.update(if app.new_editor() {
            let edit = if c == '\n' {
                cosmic_ext_markdown::Edit::Enter
            } else {
                cosmic_ext_markdown::Edit::Insert(c)
            };
            Message::Page(PageMsg::Do(cosmic_ext_markdown::Action::Edit(edit)))
        } else {
            Message::Edit(Action::Edit(Edit::Insert(c)))
        });
    }
}

fn key(app: &mut App, k: Named) {
    let _ = app.update(Message::Key {
        key: Key::Named(k),
        physical: Physical::Unidentified(cosmic::iced::keyboard::key::NativeCode::Unidentified),
        modifiers: Modifiers::empty(),
        captured: false,
    });
}

#[test]
fn clicking_a_checkbox_flips_only_that_line_and_undo_restores_the_file() {
    let (dir, mut app) = app();
    let _ = app.update(Message::ToggleItem(3));
    app.save_now();
    assert_eq!(
        read(&dir, "Home/Kitchen.md"),
        KITCHEN.replace("- [ ] Pick a sample", "- [x] Pick a sample")
    );
    let _ = app.update(Message::ToggleItem(2));
    app.save_now();
    assert!(read(&dir, "Home/Kitchen.md").contains("- [ ] Measure\n- [x] Pick"));
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::Undo);
    app.save_now();
    assert_eq!(read(&dir, "Home/Kitchen.md"), KITCHEN);
    let _ = app.update(Message::Redo);
    app.save_now();
    assert!(read(&dir, "Home/Kitchen.md").contains("- [x] Pick"));
}

#[test]
fn enter_goes_to_the_editor_and_delete_trashes_with_undo() {
    let (dir, mut app) = old_app();
    key(&mut app, Named::ArrowDown);
    key(&mut app, Named::Enter);
    assert!(app.source_mode());
    let _ = app.update(Message::ToggleMarkdown);
    key(&mut app, Named::Delete);
    assert!(!dir.path().join("Home/Paint colors.md").exists());
    assert!(dir.path().join(".trash/Paint colors.md").exists());
    assert_eq!(
        app.open_rel(),
        Some("Garden/Plan.md"),
        "the next note opens"
    );
    let _ = app.update(Message::UndoTrash(vec![Gone {
        name: "Paint colors.md".into(),
        own: "Paint colors.md".into(),
        folder: "Home".into(),
        vault: dir.path().to_path_buf(),
        modified: None,
    }]));
    assert!(dir.path().join("Home/Paint colors.md").exists());
    assert_eq!(app.open_rel(), Some("Home/Paint colors.md"));
}

#[test]
fn choosing_another_folder_switches_the_vault_and_remembers_it() {
    let (_dir, mut app) = app();
    let other = tempfile::tempdir().expect("tempdir");
    put(other.path(), "Only note.md", "# Only note\n", 5);
    let _ = app.update(Message::VaultChosen(Some(other.path().to_path_buf())));
    assert_eq!(app.vault().len(), 1);
    assert_eq!(app.open_rel(), Some("Only note.md"));
    assert_eq!(app.vault_root(), other.path());
    assert_eq!(app.config.vault, other.path().to_string_lossy());
    let _ = app.update(Message::VaultChosen(None));
    assert_eq!(app.vault().len(), 1, "a canceled chooser changes nothing");
}

fn png_bytes() -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(4, 3, image::Rgba([200, 30, 30, 255]))
        .write_to(&mut out, image::ImageFormat::Png)
        .expect("png");
    out.into_inner()
}

#[test]
fn renaming_the_open_note_rewrites_links_and_undo_restores_everything() {
    let (dir, mut app) = app();
    put(
        dir.path(),
        "Garden/Plan.md",
        "# Plan\nColors: [[Paint colors]] and [[Paint colors|paint]]\n",
        30,
    );
    app.vault.rescan();
    app.refresh_list();
    let _ = app.update(Message::Select("Home/Paint colors.md".into()));
    let _ = app.update(Message::Menu(MenuAction::Rename));
    assert_eq!(app.x.rename_input.as_deref(), Some("Paint colors"));
    let _ = app.update(Message::RenameInput("Wall colors".into()));
    let _ = app.update(Message::RenameSubmit);
    assert!(app.x.rename_input.is_none());
    assert_eq!(app.open_rel(), Some("Home/Wall colors.md"));
    assert!(dir.path().join("Home/Wall colors.md").exists());
    assert!(!dir.path().join("Home/Paint colors.md").exists());
    assert_eq!(
        read(&dir, "Garden/Plan.md"),
        "# Plan\nColors: [[Wall colors]] and [[Wall colors|paint]]\n"
    );
    let _ = app.update(Message::UndoRename(app.x.renames[0].0));
    assert_eq!(app.open_rel(), Some("Home/Paint colors.md"));
    assert_eq!(
        read(&dir, "Garden/Plan.md"),
        "# Plan\nColors: [[Paint colors]] and [[Paint colors|paint]]\n"
    );
    assert!(!dir.path().join("Home/Wall colors.md").exists());
}

#[test]
fn renaming_onto_a_taken_name_keeps_the_dialog_open_and_changes_nothing() {
    let (dir, mut app) = app();
    let _ = app.update(Message::Select("Home/Paint colors.md".into()));
    let _ = app.update(Message::Menu(MenuAction::Rename));
    let _ = app.update(Message::RenameInput("Kitchen".into()));
    let _ = app.update(Message::RenameSubmit);
    assert!(app.x.rename_error.is_some());
    assert!(app.x.rename_input.is_some());
    assert!(dir.path().join("Home/Paint colors.md").exists());
    let _ = app.update(Message::RenameCancel);
    assert!(app.x.rename_input.is_none());
}

#[test]
fn tags_added_in_the_strip_land_in_the_frontmatter_and_removal_takes_them_out() {
    let (dir, mut app) = app();
    let _ = app.update(Message::ToggleTags);
    let _ = app.update(Message::TagInput("#Big Job".into()));
    let _ = app.update(Message::TagAdd);
    assert_eq!(
        read(&dir, "Home/Kitchen.md"),
        KITCHEN.replace("pinned: true\n", "pinned: true\ntags: [Big-Job]\n")
    );
    assert!(app.vault().tags().iter().any(|(t, _)| t == "Big-Job"));
    let _ = app.update(Message::TagInput("Big-Job".into()));
    let _ = app.update(Message::TagAdd);
    assert_eq!(
        read(&dir, "Home/Kitchen.md").matches("Big-Job").count(),
        1,
        "no duplicate"
    );
    let _ = app.update(Message::TagRemove("Big-Job".into()));
    assert_eq!(read(&dir, "Home/Kitchen.md"), KITCHEN);
}

#[test]
fn a_pasted_picture_is_saved_in_the_attachment_folder_and_linked_on_its_own_line() {
    let (dir, mut app) = app();
    std::fs::create_dir_all(dir.path().join(".obsidian")).expect("mkdir");
    std::fs::write(
        dir.path().join(".obsidian/app.json"),
        r#"{"attachmentFolderPath": "pics"}"#,
    )
    .expect("settings");
    let _ = app.update(Message::Pasted((png_bytes(), "png".into())));
    app.save_now();
    let files: Vec<String> = std::fs::read_dir(dir.path().join("pics"))
        .expect("pics folder")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(files.len(), 1);
    assert!(
        files[0].starts_with("Pasted image ") && files[0].ends_with(".png"),
        "{files:?}"
    );
    assert_eq!(
        std::fs::read(dir.path().join("pics").join(&files[0])).expect("file"),
        png_bytes()
    );
    let note = read(&dir, "Home/Kitchen.md");
    // The new editor adds it as a paragraph of its own, as nobody has put the caret anywhere.
    let blank = if app.new_editor() { "\n" } else { "" };
    assert!(
        note.ends_with(&format!("| 1 | 2 |\n{blank}![[{}]]\n", files[0])),
        "{note:?}"
    );
    assert!(app.x.images.contains_key(&files[0]), "decoded for drawing");
    // One undo step takes the link back.
    let _ = app.update(Message::Undo);
    app.save_now();
    assert_eq!(read(&dir, "Home/Kitchen.md"), KITCHEN);
}

#[test]
fn deleted_notes_are_listed_restored_to_their_folder_and_emptied() {
    let (dir, mut app) = app();
    let _ = app.update(Message::Menu(MenuAction::DeleteNote));
    let _ = app.update(Message::Select("Garden/Plan.md".into()));
    let _ = app.update(Message::Menu(MenuAction::DeleteNote));
    let _ = app.update(Message::Nav(Nav::Trash));
    assert_eq!(app.nav, Nav::Trash);
    assert!(
        app.open_rel().is_none(),
        "the trash view shows no editable note"
    );
    let names: Vec<&str> = app.x.trash.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, vec!["Plan.md", "Kitchen.md"]);
    assert_eq!(app.x.trash_count, 2);
    let _ = app.update(Message::TrashSelect("Kitchen.md".into()));
    let _ = app.update(Message::TrashRestore);
    assert_eq!(app.open_rel(), Some("Home/Kitchen.md"));
    assert_eq!(read(&dir, "Home/Kitchen.md"), KITCHEN);
    assert_eq!(app.nav, Nav::All);
    let _ = app.update(Message::Nav(Nav::Trash));
    assert_eq!(app.x.trash.len(), 1);
    let _ = app.update(Message::TrashAskEmpty);
    assert!(
        dir.path().join(".trash/Plan.md").exists(),
        "asking deletes nothing"
    );
    let _ = app.update(Message::TrashEmpty);
    assert!(app.x.trash.is_empty());
    assert!(!dir.path().join(".trash/Plan.md").exists());
}

#[test]
fn a_keep_import_previews_then_adds_the_notes_to_the_list() {
    let (dir, mut app) = app();
    app.s.inline = true;
    let export = tempfile::tempdir().expect("tempdir");
    put(
        export.path(),
        "Takeout/Keep/a.json",
        r#"{"title":"Gift ideas","textContent":"socks","isPinned":false,"isTrashed":false,
        "isArchived":false,"createdTimestampUsec":5,"userEditedTimestampUsec":1700000000000000}"#,
        0,
    );
    let _ = app.update(Message::Menu(MenuAction::ImportKeep));
    let _ = app.update(Message::Import(ImportMsg::Picked(Some(
        export.path().to_path_buf(),
    ))));
    let ImportState::Preview {
        previews, archived, ..
    } = &app.x.import
    else {
        panic!("no preview");
    };
    assert!(*archived);
    assert_eq!(previews.with.notes, 1);
    assert!(!dir.path().join("Keep").exists(), "looking writes nothing");
    let _ = app.update(Message::Import(ImportMsg::Start));
    // Nothing was left out, so no window stays.
    assert!(matches!(app.x.import, ImportState::Closed));
    assert!(app.vault().note("Keep/Gift ideas.md").is_some());
}

#[test]
fn the_open_note_reloads_when_its_folder_is_copied_back_over_it() {
    let (dir, mut app) = app();
    assert_eq!(app.open_rel(), Some("Home/Kitchen.md"));
    // A restore puts an older text in place and reports the folder along with the file.
    put(
        dir.path(),
        "Home/Kitchen.md",
        "# Kitchen\n\nas it was\n",
        500,
    );
    let _ = app.update(Message::Fs(vec![
        dir.path().join("Home"),
        dir.path().join("Home/Kitchen.md"),
    ]));
    assert_eq!(
        app.open_body().expect("open").trim_end(),
        "# Kitchen\n\nas it was"
    );
    // Typing after it keeps the restored text and adds to it.
    let _ = app.update(Message::EditAt(2));
    type_text(&mut app, "now ");
    let _ = app.update(Message::Menu(MenuAction::Quit));
    assert_eq!(
        read(&dir, "Home/Kitchen.md"),
        "# Kitchen\n\nnow as it was\n"
    );
}

fn press(app: &mut App, n: Named) {
    let _ = app.update(Message::Key {
        key: Key::Named(n),
        physical: Physical::Unidentified(cosmic::iced::keyboard::key::NativeCode::Unidentified),
        modifiers: Modifiers::empty(),
        captured: false,
    });
}

#[test]
fn keys_do_not_reach_the_notes_behind_a_dialog() {
    let (dir, mut app) = app();
    let _ = app.update(Message::Menu(MenuAction::ImportKeep));
    press(&mut app, Named::Delete);
    assert_eq!(app.open_rel(), Some("Home/Kitchen.md"));
    assert!(dir.path().join("Home/Kitchen.md").is_file());
    let _ = app.escape(false);
    press(&mut app, Named::Delete);
    assert!(!dir.path().join("Home/Kitchen.md").exists());
}

#[test]
fn an_import_that_is_writing_is_not_started_again() {
    let (_dir, mut app) = app();
    app.x.import = ImportState::Running;
    let _ = app.update(Message::Menu(MenuAction::ImportKeep));
    assert!(matches!(app.x.import, ImportState::Running));
}

#[test]
fn the_open_note_reloads_when_it_changed_during_an_import() {
    let (dir, mut app) = app();
    app.s.inline = true;
    let export = tempfile::tempdir().expect("tempdir");
    put(
        export.path(),
        "Keep/a.json",
        r#"{"title":"Gift ideas","isPinned":false,"createdTimestampUsec":5,"userEditedTimestampUsec":6}"#,
        0,
    );
    let _ = app.update(Message::Menu(MenuAction::ImportKeep));
    let _ = app.update(Message::Import(ImportMsg::Picked(Some(
        export.path().to_path_buf(),
    ))));
    put(
        dir.path(),
        "Home/Kitchen.md",
        "# Kitchen\n\nother words\n",
        0,
    );
    let _ = app.update(Message::Import(ImportMsg::Start));
    // The watcher's word on the change arrives after the import is done.
    let _ = app.update(Message::Fs(vec![dir.path().join("Home/Kitchen.md")]));
    assert_eq!(
        app.open_body().expect("open").trim_end(),
        "# Kitchen\n\nother words"
    );
}

/// A lost compositor or a crash unwinding ends the process with the window never asked to close.
#[test]
fn text_typed_just_before_the_window_goes_away_is_saved() {
    let (dir, mut a) = app();
    let _ = a.update(Message::Select("Garden/Plan.md".into()));
    type_text(&mut a, "seeds ");
    assert_eq!(read(&dir, "Garden/Plan.md"), "# Plan\n");
    drop(a);
    assert!(read(&dir, "Garden/Plan.md").contains("seeds "));
}

#[test]
fn a_keep_import_that_leaves_something_out_keeps_its_window() {
    let (_dir, mut app) = app();
    app.s.inline = true;
    let export = tempfile::tempdir().expect("tempdir");
    put(
        export.path(),
        "Takeout/Keep/a.json",
        r#"{"title":"Gift ideas","textContent":"socks","isPinned":false,"isTrashed":false,
        "isArchived":false,"createdTimestampUsec":5,"userEditedTimestampUsec":1700000000000000}"#,
        0,
    );
    put(export.path(), "Takeout/Keep/b.json", "not a note", 0);
    let _ = app.update(Message::Menu(MenuAction::ImportKeep));
    let _ = app.update(Message::Import(ImportMsg::Picked(Some(
        export.path().to_path_buf(),
    ))));
    let _ = app.update(Message::Import(ImportMsg::Start));
    assert!(matches!(&app.x.import, ImportState::Done(s) if s.skipped.len() == 1));
}

#[test]
fn a_folder_that_is_gone_is_said_to_be_missing_and_never_made_again() {
    let (dir, mut app) = app();
    let root = dir.path().to_path_buf();
    let away = root.with_extension("away");
    std::fs::rename(&root, &away).expect("rename");

    let mut next = started(&root);
    assert!(next.folder_missing());
    let _ = next.update(Message::NewNote);
    assert_eq!(next.open_rel(), None);
    assert!(!root.exists());

    // A window that was open when the folder went says the same.
    let _ = app.update(Message::Focused);
    assert!(app.folder_missing());
    let _ = app.update(Message::NewNote);
    assert!(!root.exists());

    std::fs::rename(&away, &root).expect("rename back");
    let _ = next.update(Message::RetryFolder);
    assert!(!next.folder_missing());
    assert_eq!(next.open_rel(), Some("Home/Kitchen.md"));
}

/// Newest first: A, B, C, D.
fn four() -> (tempfile::TempDir, App) {
    let (dir, mut app) = app();
    for (i, n) in ["A", "B", "C", "D"].iter().enumerate() {
        put(dir.path(), &format!("Q/{n}.md"), n, 5 + i as u64);
    }
    let _ = app.update(Message::Fs(
        ["A", "B", "C", "D"]
            .iter()
            .map(|n| dir.path().join(format!("Q/{n}.md")))
            .collect(),
    ));
    let _ = app.update(Message::Nav(Nav::Folder("Q".into())));
    (dir, app)
}

#[test]
fn delete_selects_the_next_note_and_ctrl_z_brings_back_every_one() {
    let (dir, mut app) = four();
    let _ = app.update(Message::Select("Q/B.md".into()));
    let _ = app.update(Message::Menu(MenuAction::DeleteNote));
    assert_eq!(app.open_rel(), Some("Q/C.md"));
    let _ = app.update(Message::Menu(MenuAction::DeleteNote));
    assert_eq!(app.open_rel(), Some("Q/D.md"));
    let _ = app.update(Message::Undo);
    assert!(dir.path().join("Q/B.md").is_file() && dir.path().join("Q/C.md").is_file());
    assert_eq!(app.open_rel(), Some("Q/B.md"));
    assert_eq!(
        app.listed(),
        ["Q/A.md", "Q/B.md", "Q/C.md", "Q/D.md"],
        "dates come back"
    );
    // The last one of a list leaves the one before it.
    let _ = app.update(Message::Select("Q/D.md".into()));
    let _ = app.update(Message::Menu(MenuAction::DeleteNote));
    assert_eq!(app.open_rel(), Some("Q/C.md"));
}

#[test]
fn a_double_click_or_a_held_key_deletes_one_note() {
    let (dir, mut app) = four();
    let _ = app.update(Message::Select("Q/B.md".into()));
    let _ = app.update(Message::DeleteNote);
    let _ = app.update(Message::DeleteNote);
    assert!(dir.path().join("Q/C.md").is_file());
    assert!(held_delete(&Key::Named(Named::Delete), true));
    assert!(!held_delete(&Key::Named(Named::Delete), false));
    assert!(!held_delete(&Key::Named(Named::ArrowDown), true));
}

#[test]
fn closing_a_large_card_saves_what_was_typed() {
    let (dir, mut app) = app();
    app.config.cards = true;
    let _ = app.update(Message::Select("Garden/Plan.md".into()));
    type_text(&mut app, "X");
    let _ = app.update(Message::CloseCard);
    assert_eq!(
        read(&dir, "Garden/Plan.md"),
        before_title("X", "Plan") + "\n"
    );
}
