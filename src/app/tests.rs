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
    let cli = Cli {
        flags: Flags {
            vault: dir.path().to_path_buf(),
        },
    };
    let (app, _) = App::init(Core::default(), cli);
    (dir, app)
}

pub(super) fn read(dir: &tempfile::TempDir, rel: &str) -> String {
    std::fs::read_to_string(dir.path().join(rel)).expect("read")
}

pub(super) fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        let _ = app.update(Message::Edit(Action::Edit(Edit::Insert(c))));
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
fn the_first_note_opens_in_the_rich_view_and_viewing_writes_nothing() {
    let (dir, mut app) = app();
    assert_eq!(app.open_rel(), Some("Home/Kitchen.md"));
    assert!(!app.source_mode());
    let _ = app.update(Message::Select("Garden/Plan.md".into()));
    let _ = app.update(Message::Select("Home/Kitchen.md".into()));
    assert_eq!(read(&dir, "Home/Kitchen.md"), KITCHEN);
}

#[test]
fn a_blank_note_and_the_markdown_choice_open_in_source() {
    let (_dir, mut app) = app();
    let _ = app.update(Message::NewNote);
    assert!(app.source_mode(), "a new note is typed into");
    let _ = app.update(Message::Select("Home/Kitchen.md".into()));
    assert!(!app.source_mode());
    let _ = app.update(Message::ToggleMarkdown);
    assert!(app.source_mode());
    let _ = app.update(Message::Select("Garden/Plan.md".into()));
    assert!(app.source_mode(), "the choice stays for other notes");
    let _ = app.update(Message::ToggleMarkdown);
    assert!(!app.source_mode());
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
fn typing_is_undone_in_runs_and_a_new_edit_drops_redo() {
    let (_dir, mut app) = app();
    let _ = app.update(Message::EditAt(0));
    let before = app.open_body().expect("body");
    type_text(&mut app, "hello");
    assert!(app.open_body().expect("body").starts_with("hello"));
    let _ = app.update(Message::Undo);
    assert_eq!(
        app.open_body().expect("body"),
        before,
        "one undo takes back the whole run"
    );
    assert!(app.can_redo());
    let _ = app.update(Message::Redo);
    assert!(app.open_body().expect("body").starts_with("hello"));
    let _ = app.update(Message::Undo);
    type_text(&mut app, "x");
    assert!(!app.can_redo());
}

#[test]
fn undo_is_for_the_search_box_when_it_has_the_keyboard() {
    let (_dir, mut app) = app();
    let _ = app.update(Message::ToggleItem(3));
    let _ = app.update(Message::Search("pa".into()));
    let _ = app.update(Message::Undo);
    assert!(app.can_undo(), "the note kept its history");
}

#[test]
fn typing_open_brackets_offers_notes_and_accepting_writes_the_link() {
    let (dir, mut app) = app();
    let _ = app.update(Message::Select("Garden/Plan.md".into()));
    let _ = app.update(Message::EditAt(1));
    type_text(&mut app, "see [[Pai");
    let titles: Vec<String> = app
        .popup()
        .expect("popup open")
        .choices
        .iter()
        .map(|c| c.target().to_string())
        .collect();
    assert_eq!(titles, vec!["Paint colors".to_string(), "Pai".to_string()]);
    let _ = app.update(Message::PopupAccept);
    assert!(app.popup().is_none());
    app.save_now();
    assert!(read(&dir, "Garden/Plan.md").contains("see [[Paint colors]]"));
    let _ = app.update(Message::Undo);
    assert!(app.open_body().expect("body").contains("see [[Pai"));
    assert!(!app.open_body().expect("body").contains("Paint colors"));
}

#[test]
fn the_popup_closes_when_the_link_is_left() {
    let (_dir, mut app) = app();
    let _ = app.update(Message::EditAt(1));
    type_text(&mut app, "[[Pa");
    assert!(app.popup().is_some());
    type_text(&mut app, "]]");
    assert!(app.popup().is_none());
    type_text(&mut app, " [[");
    assert!(app.popup().is_some());
    let _ = app.update(Message::PopupClose);
    assert!(app.popup().is_none());
}

#[test]
fn a_new_note_choice_links_to_a_note_that_does_not_exist_yet() {
    let (dir, mut app) = app();
    let _ = app.update(Message::EditAt(1));
    type_text(&mut app, "[[Brand new");
    let _ = app.update(Message::PopupPick(
        app.popup().expect("popup").choices.len() - 1,
    ));
    assert!(app.open_body().expect("body").contains("[[Brand new]]"));
    app.save_now();
    assert!(read(&dir, "Home/Kitchen.md").contains("[[Brand new]]"));
}

#[test]
fn clicking_a_note_link_opens_that_note_and_a_missing_one_makes_nothing() {
    let (dir, mut app) = app();
    let _ = app.update(Message::Link(Link::Note("paint COLORS".into())));
    assert_eq!(app.open_rel(), Some("Home/Paint colors.md"));
    let _ = app.update(Message::Link(Link::Note("Nowhere".into())));
    assert_eq!(app.open_rel(), Some("Home/Paint colors.md"));
    assert!(!dir.path().join("Home/Nowhere.md").exists());
    let _ = app.update(Message::CreateNote("Nowhere".into()));
    assert_eq!(app.open_rel(), Some("Home/Nowhere.md"));
    assert_eq!(read(&dir, "Home/Nowhere.md"), "# Nowhere\n");
}

#[test]
fn clicking_a_tag_shows_its_notes() {
    let (_dir, mut app) = app();
    let _ = app.update(Message::Link(Link::Tag("home".into())));
    assert_eq!(app.nav, Nav::Tag("home".into()));
}

#[test]
fn arrow_keys_move_through_the_list_and_stop_at_the_ends() {
    let (_dir, mut app) = app();
    assert_eq!(app.open_rel(), Some("Home/Kitchen.md"));
    key(&mut app, Named::ArrowUp);
    assert_eq!(app.open_rel(), Some("Home/Kitchen.md"));
    key(&mut app, Named::ArrowDown);
    assert_eq!(app.open_rel(), Some("Home/Paint colors.md"));
    key(&mut app, Named::ArrowDown);
    assert_eq!(app.open_rel(), Some("Garden/Plan.md"));
    key(&mut app, Named::ArrowDown);
    assert_eq!(app.open_rel(), Some("Garden/Plan.md"));
    key(&mut app, Named::ArrowUp);
    assert_eq!(app.open_rel(), Some("Home/Paint colors.md"));
}

#[test]
fn keys_a_widget_used_do_not_move_the_list() {
    let (_dir, mut app) = app();
    let _ = app.update(Message::Key {
        key: Key::Named(Named::ArrowDown),
        physical: Physical::Unidentified(cosmic::iced::keyboard::key::NativeCode::Unidentified),
        modifiers: Modifiers::empty(),
        captured: true,
    });
    assert_eq!(app.open_rel(), Some("Home/Kitchen.md"));
}

#[test]
fn enter_goes_to_the_editor_and_delete_trashes_with_undo() {
    let (dir, mut app) = app();
    key(&mut app, Named::ArrowDown);
    key(&mut app, Named::Enter);
    assert!(app.source_mode());
    let _ = app.update(Message::ToggleMarkdown);
    key(&mut app, Named::Delete);
    assert!(!dir.path().join("Home/Paint colors.md").exists());
    assert!(dir.path().join(".trash/Paint colors.md").exists());
    assert_eq!(
        app.open_rel(),
        Some("Home/Kitchen.md"),
        "the next note opens"
    );
    let _ = app.update(Message::UndoTrash("Paint colors.md".into(), "Home".into()));
    assert!(dir.path().join("Home/Paint colors.md").exists());
    assert_eq!(app.open_rel(), Some("Home/Paint colors.md"));
}

#[test]
fn a_narrow_window_shows_one_pane_and_back_returns_to_the_list() {
    let (_dir, mut app) = app();
    let _ = app.update(Message::Resized(500.0));
    assert!(app.narrow);
    assert!(!app.sidebar_open);
    assert_eq!(app.pane, Pane::List);
    let _ = app.update(Message::Select("Garden/Plan.md".into()));
    assert_eq!(app.pane, Pane::Editor);
    let _ = app.update(Message::Back);
    assert_eq!(app.pane, Pane::List);
    let _ = app.update(Message::Resized(1100.0));
    assert!(!app.narrow);
    assert!(app.sidebar_open);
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

#[test]
fn enter_in_a_narrow_list_opens_the_note_without_editing() {
    let (_dir, mut app) = app();
    let _ = app.update(Message::Resized(500.0));
    key(&mut app, Named::ArrowDown);
    key(&mut app, Named::Enter);
    assert_eq!(app.pane, Pane::Editor);
    assert!(!app.source_mode());
    // The keys belong to the note now, not the hidden list.
    key(&mut app, Named::ArrowDown);
    assert_eq!(app.open_rel(), Some("Home/Paint colors.md"));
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
    let _ = app.update(Message::Pasted(Some((png_bytes(), "png".into()))));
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
    assert!(
        note.ends_with(&format!("| 1 | 2 |\n![[{}]]\n", files[0])),
        "{note:?}"
    );
    assert!(app.x.images.contains_key(&files[0]), "decoded for drawing");
    // One undo step takes the link back.
    let _ = app.update(Message::Undo);
    app.save_now();
    assert_eq!(read(&dir, "Home/Kitchen.md"), KITCHEN);
}

#[test]
fn a_dropped_picture_keeps_its_name_and_other_files_are_ignored() {
    let (dir, mut app) = app();
    let src = dir.path().join("outside.png");
    std::fs::write(&src, png_bytes()).expect("write");
    let doc = dir.path().join("readme.txt");
    std::fs::write(&doc, "x").expect("write");
    let _ = app.update(Message::Dropped(vec![src, doc]));
    app.save_now();
    assert!(dir.path().join("attachments/outside.png").exists());
    assert!(!dir.path().join("attachments/readme.txt").exists());
    assert!(read(&dir, "Home/Kitchen.md").contains("![[outside.png]]\n"));
}

#[test]
fn deleted_notes_are_listed_restored_to_their_folder_and_emptied() {
    let (dir, mut app) = app();
    let _ = app.update(Message::DeleteNote);
    let _ = app.update(Message::Select("Garden/Plan.md".into()));
    let _ = app.update(Message::DeleteNote);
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
fn the_release_after_a_link_click_does_not_open_the_source() {
    let (_dir, mut app) = app();
    let _ = app.update(Message::Link(crate::rich::Link::Note("Plan".into())));
    assert_eq!(app.open_rel(), Some("Garden/Plan.md"));
    let _ = app.update(Message::EditAt(0));
    assert!(!app.source_mode(), "still the rich view");
    std::thread::sleep(Duration::from_millis(450));
    let _ = app.update(Message::EditAt(0));
    assert!(app.source_mode(), "a later click on text edits");
}

#[test]
fn f2_opens_the_rename_dialog_and_other_plain_keys_still_move_the_list() {
    let (_dir, mut app) = app();
    key(&mut app, Named::F2);
    assert_eq!(app.x.rename_input.as_deref(), Some("Kitchen"));
    let _ = app.update(Message::RenameCancel);
    key(&mut app, Named::ArrowDown);
    assert_eq!(app.open_rel(), Some("Home/Paint colors.md"));
}

#[test]
fn only_the_main_window_closing_ends_the_app() {
    use cosmic::iced::window::Id;
    let (main, popup) = (Id::unique(), Id::unique());
    assert!(closing_ends_app(main, Some(main)));
    assert!(
        !closing_ends_app(popup, Some(main)),
        "a popup menu closing must not end the app"
    );
    assert!(closing_ends_app(popup, None));
}

#[test]
fn the_quick_note_key_is_offered_until_answered_and_bound_only_on_set_up() {
    let (_vault, mut app) = app();
    let d = tempfile::tempdir().expect("tempdir");
    app.config.quick_note_key_answered = false;
    app.find_quick_key(Some(crate::keys::tests::scratch(d.path())));
    let setup = app.x.keys.clone().expect("setup");
    assert!(app.offers_quick_key());
    assert!(crate::keys::tests::custom(&setup).is_empty(), "no yes yet");

    let _ = app.update(Message::KeyNotNow);
    assert!(!app.offers_quick_key());
    assert!(crate::keys::tests::custom(&setup).is_empty());

    app.config.quick_note_key_answered = false;
    let _ = app.update(Message::KeyInstall);
    assert!(!app.offers_quick_key());
    assert_eq!(app.quick_key_state(), Some(&crate::keys::State::Ours));
    assert!(crate::keys::tests::custom(&setup).contains("quick-note"));

    let _ = app.update(Message::KeyRemove);
    assert_eq!(app.quick_key_state(), Some(&crate::keys::State::Free));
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
    let ImportState::Preview { summary, .. } = &app.x.import else {
        panic!("no preview");
    };
    assert_eq!(summary.notes, 1);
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
        app.open_content().expect("open").text().trim_end(),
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

#[test]
fn escape_closes_the_front_thing_one_at_a_time() {
    let (_dir, mut app) = app();
    let _ = app.update(Message::Menu(MenuAction::Shortcuts));
    let _ = app.update(Message::Search("plan".into()));
    assert!(app.core.window.show_context);
    let _ = app.escape();
    assert!(!app.core.window.show_context);
    assert_eq!(app.query, "plan");
    let _ = app.escape();
    assert_eq!(app.query, "");
}

#[test]
fn the_drawer_switches_pages_and_closes_on_a_second_ask() {
    let (_dir, mut app) = app();
    let _ = app.update(Message::Menu(MenuAction::Settings));
    let _ = app.update(Message::Menu(MenuAction::About));
    assert!(app.core.window.show_context);
    assert_eq!(app.x.drawer, Drawer::About);
    let _ = app.update(Message::Menu(MenuAction::About));
    assert!(!app.core.window.show_context);
}

#[test]
fn a_folder_that_cannot_be_opened_falls_back_to_the_default_one() {
    isolate();
    let d = tempfile::tempdir().expect("tempdir");
    // A file where the folder should be.
    std::fs::write(d.path().join("gone"), "").expect("write");
    let cli = Cli {
        flags: Flags {
            vault: d.path().join("gone"),
        },
    };
    let (app, _) = App::init(Core::default(), cli);
    assert_eq!(app.vault().root(), crate::default_vault());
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
    let _ = app.escape();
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
fn an_export_that_was_canceled_does_not_answer_for_the_next_one() {
    let (_dir, mut app) = app();
    let t = tempfile::tempdir().expect("tempdir");
    let pick = |app: &mut App| {
        let _ = app.update(Message::Menu(MenuAction::ImportKeep));
        let from = Some(t.path().to_path_buf());
        let _ = app.update(Message::Import(ImportMsg::Picked(from)));
    };
    pick(&mut app);
    let ImportState::Reading(first) = app.x.import else {
        panic!("not reading");
    };
    let _ = app.escape();
    pick(&mut app);
    let _ = app.update(Message::Import(ImportMsg::Read(first, Err("old".into()))));
    assert!(matches!(app.x.import, ImportState::Reading(_)));
}

#[test]
fn an_import_that_cannot_run_says_so() {
    let (_dir, mut app) = app();
    app.x.import = ImportState::Running;
    let _ = app.update(Message::Import(ImportMsg::Finished(None)));
    assert!(matches!(app.x.import, ImportState::Failed(_)));
}

#[test]
fn a_link_popup_does_not_outlive_the_text_it_was_opened_on() {
    let (dir, mut app) = app();
    let _ = app.update(Message::EditAt(1));
    type_text(&mut app, "see [[Pl");
    let _ = app.update(Message::Autosave(app.save_gen));
    assert!(app.popup().is_some());
    put(
        dir.path(),
        "Home/Kitchen.md",
        "# Kitchen\n\nother words\n",
        0,
    );
    let _ = app.update(Message::Fs(vec![dir.path().join("Home/Kitchen.md")]));
    let _ = app.update(Message::PopupAccept);
    assert_eq!(
        app.open_body().expect("open").trim_end(),
        "# Kitchen\n\nother words"
    );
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
fn text_the_folder_refuses_at_the_end_becomes_a_quick_note_next_time() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, mut a) = app();
    let _ = a.update(Message::Select("Garden/Plan.md".into()));
    type_text(&mut a, "seeds ");
    let garden = dir.path().join("Garden");
    let mode = |m| std::fs::set_permissions(&garden, std::fs::Permissions::from_mode(m));
    mode(0o500).expect("read only");
    let _ = a.update(Message::Closed);
    drop(a);
    mode(0o700).expect("writable");
    assert_eq!(read(&dir, "Garden/Plan.md"), "# Plan\n");

    assert!(crate::quick::recover(dir.path()));
    let saved: Vec<String> = std::fs::read_dir(dir.path().join("Quick Notes"))
        .expect("the folder")
        .map(|e| std::fs::read_to_string(e.expect("entry").path()).expect("read"))
        .collect();
    assert_eq!(saved.len(), 1, "{saved:?}");
    assert!(saved[0].contains("seeds "), "{saved:?}");
}

/// The View menu ends as COSMIC's own apps end theirs.
#[test]
fn the_view_menu_ends_with_settings_shortcuts_and_about() {
    use cosmic::widget::menu::Item;
    isolate();
    crate::fl::init();
    let tail: Vec<Option<(String, MenuAction)>> = crate::view::view_menu(true)
        .into_iter()
        .map(|item| match item {
            Item::Button(label, _, action) => Some((label, action)),
            Item::Divider => None,
            _ => panic!("only buttons and dividers at the end of View"),
        })
        .collect();
    let button = |label: &str, action| Some((label.to_string(), action));
    assert_eq!(
        tail[tail.len() - 4..],
        [
            button("Settings…", MenuAction::Settings),
            button("Keyboard shortcuts…", MenuAction::Shortcuts),
            None,
            button("About Jotmark…", MenuAction::About),
        ]
    );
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

const TAGGED: &str = "---\ntags:\n  - one\n  - two\n  - three\npinned: true\n---\n# Kitchen\n";

#[test]
fn undo_after_removing_a_tag_puts_the_frontmatter_back_as_it_was() {
    let (dir, mut app) = app();
    put(dir.path(), "Garden/Plan.md", TAGGED, 0);
    let _ = app.update(Message::Select("Garden/Plan.md".into()));
    let _ = app.update(Message::TagRemove("two".into()));
    assert!(!read(&dir, "Garden/Plan.md").contains("two"));
    let n = app.x.untagged.last().expect("an undo is offered").0;
    // Also from another note.
    let _ = app.update(Message::Select("Home/Kitchen.md".into()));
    let _ = app.update(Message::UndoTag(n));
    assert_eq!(read(&dir, "Garden/Plan.md"), TAGGED);
    assert_eq!(app.open_rel(), Some("Garden/Plan.md"));
}

#[test]
fn undoing_the_first_of_two_removed_tags_keeps_the_second_removed() {
    let (dir, mut app) = app();
    put(dir.path(), "Garden/Plan.md", TAGGED, 0);
    let _ = app.update(Message::Select("Garden/Plan.md".into()));
    let _ = app.update(Message::TagRemove("two".into()));
    let first = app.x.untagged.last().expect("first").0;
    let _ = app.update(Message::TagRemove("three".into()));
    let _ = app.update(Message::UndoTag(first));
    assert_eq!(
        read(&dir, "Garden/Plan.md"),
        "---\ntags: [one, two]\npinned: true\n---\n# Kitchen\n"
    );
}
