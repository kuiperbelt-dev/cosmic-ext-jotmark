//! The new editor in the window.

use cosmic_ext_markdown::{Action, Command, Edit, Motion, Pos};

use super::tests::{app, put, read, type_text};
use super::*;

const KITCHEN: &str = "Home/Kitchen.md";
const PLAN: &str = "Garden/Plan.md";

pub(super) fn page_app() -> (tempfile::TempDir, App) {
    let (dir, mut app) = app();
    app.use_editor(true);
    (dir, app)
}

pub(super) fn act(app: &mut App, action: Action) {
    let _ = app.update(Message::Page(PageMsg::Do(action)));
}

pub(super) fn select(app: &mut App, from: (usize, usize), to: (usize, usize)) {
    let page = app.page_mut_for_tests();
    page.place();
    let document = page.content.document_mut();
    document.select(Pos::new(from.0, from.1), Pos::new(to.0, to.1));
}

pub(super) fn open(app: &mut App, rel: &str) {
    let _ = app.update(Message::Select(rel.into()));
    assert_eq!(app.open_rel(), Some(rel));
}

pub(super) fn body(app: &App) -> String {
    app.open_body().expect("a note is open")
}

/// The caret goes to the start of the open note, in either editor.
pub(super) fn to_the_start(app: &mut App) {
    if app.new_editor() {
        select(app, (0, 0), (0, 0));
    } else {
        let _ = app.update(Message::EditAt(0));
    }
}

pub(super) fn save(app: &mut App) {
    let _ = app.update(Message::Autosave(app.save_gen));
}

pub(super) fn outside(app: &mut App, dir: &tempfile::TempDir, rel: &str, text: &str) {
    put(dir.path(), rel, text, 5);
    let _ = app.update(Message::Fs(vec![dir.path().join(rel)]));
}

#[test]
fn what_is_typed_is_saved_and_every_other_byte_stays() {
    let (dir, mut app) = page_app();
    let text = "---\ntags: [a]\n---\nOne\r\nTwo\n\n* odd   list\r\n\tcode";
    outside(&mut app, &dir, PLAN, text);
    open(&mut app, PLAN);
    select(&mut app, (1, 3), (1, 3));
    type_text(&mut app, "!");
    save(&mut app);
    // The last line had no ending. It gets that of the file, as in the other editor.
    assert_eq!(
        read(&dir, PLAN),
        "---\ntags: [a]\n---\nOne\r\nTwo!\n\n* odd   list\r\n\tcode\r\n"
    );
}

#[test]
fn looking_at_notes_writes_nothing() {
    let (dir, mut app) = page_app();
    let odd = "One\r\nTwo\n\n\n* x\r\n\\*no end";
    outside(&mut app, &dir, PLAN, odd);
    let when = |rel: &str| {
        let meta = std::fs::metadata(dir.path().join(rel)).unwrap();
        meta.modified().unwrap()
    };
    let before = (when(PLAN), when(KITCHEN));
    for rel in [PLAN, KITCHEN, PLAN, "Home/Paint colors.md", KITCHEN] {
        open(&mut app, rel);
        act(&mut app, Action::Move(Motion::DocumentEnd));
        act(&mut app, Action::SelectAll);
        let _ = app.update(Message::ToggleMarkdown);
        save(&mut app);
    }
    let _ = app.update(Message::NewEditor(false));
    open(&mut app, PLAN);
    let _ = app.update(Message::Closed);
    assert_eq!((when(PLAN), when(KITCHEN)), before);
    assert_eq!(read(&dir, PLAN), odd);
}

#[test]
fn a_change_from_outside_keeps_the_caret_and_the_undo() {
    let (dir, mut app) = page_app();
    open(&mut app, PLAN);
    act(&mut app, Action::Move(Motion::DocumentEnd));
    type_text(&mut app, "beans");
    save(&mut app);
    outside(&mut app, &dir, PLAN, "# Plan\nfirst\nbeans\n");
    assert_eq!(body(&app), "# Plan\nfirst\nbeans");
    assert_eq!(app.open_text().unwrap().caret(), (2, 5));
    let _ = app.update(Message::Undo);
    save(&mut app);
    assert_eq!(read(&dir, PLAN), "# Plan\nfirst\n");
}

#[test]
fn a_note_changed_while_another_was_open_shows_what_its_file_holds() {
    let (dir, mut app) = page_app();
    open(&mut app, PLAN);
    open(&mut app, KITCHEN);
    outside(&mut app, &dir, PLAN, "# Plan\nfrom the phone\n");
    open(&mut app, PLAN);
    assert_eq!(body(&app), "# Plan\nfrom the phone\n");
}

/// A new note that gets the name of a deleted one is not that note.
#[test]
fn a_new_note_under_an_old_name_has_nothing_to_undo() {
    let (dir, mut app) = page_app();
    open(&mut app, PLAN);
    type_text(&mut app, "secret ");
    open(&mut app, KITCHEN);
    std::fs::remove_file(dir.path().join(PLAN)).unwrap();
    let _ = app.update(Message::Fs(vec![dir.path().join(PLAN)]));
    outside(&mut app, &dir, PLAN, "another\n");
    open(&mut app, PLAN);
    assert!(!app.can_undo());
    let _ = app.update(Message::Undo);
    assert_eq!(body(&app), "another\n");
}

pub(super) const MILK: &str =
    r#"{"card":1,"link":"scrap://org.example.Todo/milk","title":"Buy milk"}"#;
pub(super) const MILK_LINE: &str = "[Buy milk](scrap://org.example.Todo/milk)";

#[test]
fn a_card_goes_below_the_line_that_is_written_in_and_undo_takes_it_out() {
    let (_dir, mut app) = page_app();
    outside(&mut app, &_dir, PLAN, "# Plan\none two\nthree\n");
    open(&mut app, PLAN);
    select(&mut app, (1, 3), (1, 3));
    let _ = app.update(Message::PastedCard(MILK.into()));
    let with = format!("# Plan\none two\n{MILK_LINE}\n\nthree\n");
    assert_eq!(body(&app), with);
    assert_eq!(app.x.wanted.len(), 1, "it is followed");
    type_text(&mut app, "x");
    assert_eq!(body(&app), with.replace("\n\n", "\nx\n"));
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::Undo);
    assert_eq!(body(&app), "# Plan\none two\nthree\n");
}

#[test]
fn switching_the_editor_takes_along_what_is_not_saved_yet() {
    let (dir, mut app) = page_app();
    app.use_editor(false);
    open(&mut app, PLAN);
    let _ = app.update(Message::EditAt(0));
    type_text(&mut app, "a");
    app.use_editor(true);
    assert_eq!(app.save_state(), SaveState::Unsaved);
    select(&mut app, (0, 1), (0, 1));
    type_text(&mut app, "b");
    app.use_editor(false);
    let _ = app.update(Message::EditAt(0));
    type_text(&mut app, "c");
    save(&mut app);
    assert_eq!(read(&dir, PLAN), "cab# Plan\n");
}

#[test]
fn switching_the_editor_loses_no_text_that_waits_in_another_note() {
    let (dir, mut app) = page_app();
    open(&mut app, PLAN);
    let garden = dir.path().join("Garden");
    let mode = |m| {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&garden, std::fs::Permissions::from_mode(m)).unwrap();
    };
    mode(0o555);
    type_text(&mut app, "My ");
    open(&mut app, KITCHEN);
    app.use_editor(false);
    mode(0o755);
    let _ = app.update(Message::Focused);
    assert_eq!(read(&dir, PLAN), "# My Plan\n");
}

#[test]
fn a_deleted_note_is_read_and_not_changed() {
    let (dir, mut app) = page_app();
    open(&mut app, PLAN);
    let _ = app.update(Message::Menu(MenuAction::DeleteNote));
    let _ = app.update(Message::Nav(Nav::Trash));
    let shown = app.x.trash_text.as_ref().expect("it is shown");
    assert_eq!(shown.content.text(), "# Plan\n");
    // The commands of the menus have nothing to work on.
    let _ = app.update(Message::Menu(MenuAction::Format(Command::Bold)));
    let _ = app.update(Message::Menu(MenuAction::Cut));
    let _ = app.update(Message::TrashRestore);
    assert_eq!(read(&dir, PLAN), "# Plan\n");
}

#[test]
fn a_new_note_gets_its_first_line_for_a_file_name_and_one_from_before_keeps_its_own() {
    for new_editor in [true, false] {
        let (dir, mut app) = app();
        app.use_editor(new_editor);
        put(dir.path(), "Untitled.md", "Old words\n", 50);
        put(
            dir.path(),
            "Links.md",
            "See [[Untitled]] and [[Untitled (2)]].\n",
            50,
        );
        let there = ["Untitled.md", "Links.md"].map(|n| dir.path().join(n));
        let _ = app.update(Message::Fs(there.to_vec()));

        // The one from before is written in and stays what it is.
        open(&mut app, "Untitled.md");
        to_the_start(&mut app);
        type_text(&mut app, "My ");
        save(&mut app);
        assert_eq!(app.open_rel(), Some("Untitled.md"));

        // Signs may become a list, and a list item is no title. The note is left and opened again in between.
        let _ = app.update(Message::Menu(MenuAction::NewNote));
        assert_eq!(app.open_rel(), Some("Untitled (2).md"));
        type_text(&mut app, "-");
        save(&mut app);
        assert_eq!(app.open_rel(), Some("Untitled (2).md"));
        open(&mut app, PLAN);
        open(&mut app, "Untitled (2).md");
        to_the_start(&mut app);
        type_text(&mut app, "Call: the plumber ");
        save(&mut app);
        open(&mut app, PLAN);
        open(&mut app, "Call- the plumber -.md");
        to_the_start(&mut app);
        assert_eq!(
            app.open_rel(),
            Some("Call- the plumber -.md"),
            "{new_editor}"
        );
        // A lone `-` is written as `\-`, or it would be a list, and it keeps that with words before it.
        let kept = if new_editor { "\\-" } else { "-" };
        assert_eq!(
            read(&dir, "Call- the plumber -.md"),
            format!("Call: the plumber {kept}\n")
        );
        assert!(!dir.path().join("Untitled (2).md").exists());

        // Once: the name does not follow the line from then on.
        type_text(&mut app, "today ");
        save(&mut app);
        assert_eq!(app.open_rel(), Some("Call- the plumber -.md"));

        // A file that gets the name Untitled (2) later is not the one that was made.
        outside(&mut app, &dir, "Untitled (2).md", "Other words\n");
        open(&mut app, "Untitled (2).md");
        to_the_start(&mut app);
        type_text(&mut app, "x");
        save(&mut app);
        assert_eq!(app.open_rel(), Some("Untitled (2).md"));
        assert_eq!(read(&dir, "Untitled.md"), "My Old words\n");
        assert_eq!(
            read(&dir, "Links.md"),
            "See [[Untitled]] and [[Untitled (2)]].\n"
        );
    }
}

#[test]
fn a_file_under_the_name_of_a_deleted_new_note_keeps_its_name() {
    let (dir, mut app) = page_app();
    let _ = app.update(Message::Menu(MenuAction::NewNote));
    type_text(&mut app, "- milk");
    save(&mut app);
    assert_eq!(app.open_rel(), Some("Untitled.md"));
    let _ = app.update(Message::Menu(MenuAction::DeleteNote));
    outside(&mut app, &dir, "Untitled.md", "Other words\n");
    open(&mut app, "Untitled.md");
    to_the_start(&mut app);
    type_text(&mut app, "x");
    save(&mut app);
    assert_eq!(app.open_rel(), Some("Untitled.md"));
    assert_eq!(read(&dir, "Untitled.md"), "xOther words\n");
}

pub(super) fn files(dir: &tempfile::TempDir) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".md"))
        .collect();
    names.sort();
    names
}

pub(super) fn enter(app: &mut App) {
    if app.new_editor() {
        act(app, Action::Edit(Edit::Enter));
    } else {
        let _ = app.update(Message::EditorEnter);
    }
}

/// A new note in either editor, plain and with a heading, with "Shop" typed and saved.
fn half_a_title(with: impl Fn(&tempfile::TempDir, &mut App, &str)) {
    for (new_editor, sign) in [(true, ""), (true, "# "), (false, ""), (false, "# ")] {
        let (dir, mut app) = app();
        app.use_editor(new_editor);
        let _ = app.update(Message::NewNote);
        type_text(&mut app, &format!("{sign}Shop"));
        save(&mut app);
        assert_eq!(files(&dir), ["Untitled.md"], "half a title is no name");
        assert_eq!(read(&dir, "Untitled.md"), format!("{sign}Shop\n"));
        with(&dir, &mut app, sign);
    }
}

#[test]
fn nothing_is_named_in_another_folder_that_took_the_place_of_the_opened_one() {
    half_a_title(|dir, app, sign| {
        let away = tempfile::tempdir().unwrap();
        let ours = away.path().join("ours");
        std::fs::rename(dir.path(), &ours).unwrap();
        std::fs::create_dir(dir.path()).unwrap();
        std::fs::write(dir.path().join("Untitled.md"), "Theirs\n").unwrap();
        app.finish();
        assert_eq!(files(dir), ["Untitled.md"]);
        assert_eq!(read(dir, "Untitled.md"), "Theirs\n");
        let text = std::fs::read_to_string(ours.join("Untitled.md")).unwrap();
        assert_eq!(text, format!("{sign}Shop\n"));
    });
}
