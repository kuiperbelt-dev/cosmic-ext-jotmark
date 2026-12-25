use std::fs;
use std::path::Path;

use super::*;
use crate::vault::Scope;

fn put(dir: &Path, rel: &str, text: &str) {
    let p = dir.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

fn read(dir: &Path, rel: &str) -> String {
    fs::read_to_string(dir.join(rel)).unwrap()
}

fn vault(files: &[(&str, &str)]) -> (tempfile::TempDir, Vault) {
    let d = tempfile::tempdir().unwrap();
    for (rel, text) in files {
        put(d.path(), rel, text);
    }
    let v = Vault::open(d.path()).unwrap();
    (d, v)
}

fn rows(v: &Vault) -> Vec<(String, usize, usize)> {
    v.folder_tree()
        .into_iter()
        .map(|r| (r.rel, r.depth, r.count))
        .collect()
}

fn row(rel: &str, depth: usize, count: usize) -> (String, usize, usize) {
    (rel.to_string(), depth, count)
}

#[test]
fn the_tree_lists_nested_and_empty_folders_but_not_picture_folders() {
    let (d, _) = vault(&[
        ("work/b.md", "b\n"),
        ("Home/Attic/a.md", "a\n"),
        ("Home-2/c.md", "c\n"),
        ("attachments/pic.png", "x"),
        ("Scans/scan.pdf", "x"),
        (".obsidian/app.json", "{}"),
    ]);
    fs::create_dir_all(d.path().join("Home/Empty")).unwrap();
    let v = Vault::open(d.path()).unwrap();
    assert_eq!(
        rows(&v),
        vec![
            row("Home", 0, 1),
            row("Home/Attic", 1, 1),
            row("Home/Empty", 1, 0),
            row("Home-2", 0, 1),
            row("work", 0, 1),
        ]
    );
}

#[test]
fn an_empty_attachment_folder_is_not_listed() {
    let (d, _) = vault(&[(".obsidian/app.json", r#"{"attachmentFolderPath":"files"}"#)]);
    fs::create_dir_all(d.path().join("files")).unwrap();
    fs::create_dir_all(d.path().join("Mine")).unwrap();
    let v = Vault::open(d.path()).unwrap();
    assert_eq!(rows(&v), vec![row("Mine", 0, 0)]);
}

#[test]
fn a_folder_is_made_where_asked_and_names_follow_the_note_rules() {
    let (d, mut v) = vault(&[("Home/a.md", "a\n"), ("Home/b.txt", "b")]);
    assert_eq!(
        v.create_folder("Home", " Trips: 2027 ").unwrap(),
        "Home/Trips- 2027"
    );
    assert!(d.path().join("Home/Trips- 2027").is_dir());
    assert!(rows(&v).contains(&row("Home/Trips- 2027", 1, 0)));
    assert!(matches!(
        v.create_folder("", "home"),
        Err(FolderError::Taken)
    ));
    assert!(matches!(
        v.create_folder("Home", "b.txt"),
        Err(FolderError::Taken)
    ));
    assert!(matches!(
        v.create_folder("", "  .. "),
        Err(FolderError::Empty)
    ));
    assert_eq!(v.create_folder("", ".secret").unwrap(), "secret");
}

const LINKS: &str = "[[Home/Paint]] [[Home/Sub/Deep|d]] [[Paint#Wall]] [[Other]] `[[Home/Paint]]`\n\
    ![[Home/Sub/wall.png|200]]\n![a](Home/Sub/my%20wall.png)\n";

fn linked() -> (tempfile::TempDir, Vault) {
    vault(&[
        (
            "Home/Paint.md",
            "---\npinned: true\n---\n# Paint\n![[Sub/wall.png]]\n",
        ),
        ("Home/Sub/Deep.md", "up [[Home/Paint]]\n"),
        ("Home/Sub/wall.png", "w"),
        ("Home/Sub/my wall.png", "m"),
        ("Index.md", LINKS),
        ("Other.md", "o\n"),
    ])
}

#[test]
fn renaming_a_folder_keeps_links_by_path_pictures_and_pins() {
    let (d, mut v) = linked();
    let r = v.rename_folder("Home", "House").unwrap();
    assert_eq!((r.old.as_str(), r.new.as_str()), ("Home", "House"));
    assert!(!d.path().join("Home").exists());
    assert_eq!(
        read(d.path(), "Index.md"),
        "[[House/Paint]] [[House/Sub/Deep|d]] [[Paint#Wall]] [[Other]] `[[Home/Paint]]`\n\
         ![[House/Sub/wall.png|200]]\n![a](House/Sub/my%20wall.png)\n"
    );
    assert_eq!(read(d.path(), "House/Sub/Deep.md"), "up [[House/Paint]]\n");
    // A reference relative to the note still works, so it stays as written.
    assert_eq!(
        read(d.path(), "House/Paint.md"),
        "---\npinned: true\n---\n# Paint\n![[Sub/wall.png]]\n"
    );
    assert!(v.note("House/Paint.md").unwrap().pinned);
    assert!(v.note("Home/Paint.md").is_none());
    assert_eq!(v.list(&Scope::Folder("House".into())).len(), 2);
    assert_eq!(v.undo_rename(&r).unwrap(), 0);
    assert_eq!(read(d.path(), "Index.md"), LINKS);
    assert_eq!(read(d.path(), "Home/Sub/Deep.md"), "up [[Home/Paint]]\n");
    assert!(v.note("Home/Sub/Deep.md").is_some());
}

#[test]
fn a_folder_rename_refuses_a_taken_or_empty_name_and_changes_nothing() {
    let (d, mut v) = vault(&[("Home/a.md", "a\n"), ("Work/b.md", "b\n")]);
    assert!(matches!(
        v.rename_folder("Home", "WORK"),
        Err(FolderError::Taken)
    ));
    assert!(matches!(
        v.rename_folder("Home", " "),
        Err(FolderError::Empty)
    ));
    assert!(d.path().join("Home/a.md").exists());
    assert_eq!(v.rename_folder("Home", "home").unwrap().new, "home");
    assert!(d.path().join("home/a.md").exists());
}

#[test]
fn a_folder_moves_into_another_but_never_into_itself() {
    let (d, mut v) = linked();
    fs::create_dir_all(d.path().join("Archive")).unwrap();
    v.rescan();
    assert!(matches!(
        v.move_folder("Home", "Home"),
        Err(FolderError::Inside)
    ));
    assert!(matches!(
        v.move_folder("Home", "Home/Sub"),
        Err(FolderError::Inside)
    ));
    let r = v.move_folder("Home/Sub", "Archive").unwrap();
    assert_eq!(r.new, "Archive/Sub");
    assert_eq!(
        read(d.path(), "Home/Paint.md").lines().last(),
        Some("![[Archive/Sub/wall.png]]")
    );
    assert!(read(d.path(), "Index.md").contains("[[Archive/Sub/Deep|d]]"));
    v.create_folder("", "Sub").unwrap();
    assert!(matches!(
        v.move_folder("Archive/Sub", ""),
        Err(FolderError::Taken)
    ));
}

#[test]
fn moving_a_note_numbers_a_taken_name_and_keeps_links_and_pictures() {
    let (d, mut v) = vault(&[
        (
            "Home/Plan.md",
            "# Home plan\n![[img/p.png]] ![[x]]\n\n![[img/p.png]]\n![c](img/p.png)\n",
        ),
        ("Home/img/p.png", "p"),
        ("Work/Plan.md", "work\n"),
        ("Index.md", "[[Home/Plan]] [[Work/Plan]]\n"),
    ]);
    let r = v.move_note("Home/Plan.md", "Work").unwrap();
    assert_eq!(r.new, "Work/Plan 2.md");
    assert_eq!(read(d.path(), "Work/Plan.md"), "work\n");
    assert_eq!(
        read(d.path(), "Work/Plan 2.md"),
        "# Home plan\n![[Home/img/p.png]] ![[x]]\n\n![[Home/img/p.png]]\n![c](Home/img/p.png)\n"
    );
    assert_eq!(
        read(d.path(), "Index.md"),
        "[[Work/Plan 2]] [[Work/Plan]]\n"
    );
    assert!(d.path().join("Home/img/p.png").exists());
    v.undo_rename(&r).unwrap();
    assert!(read(d.path(), "Home/Plan.md").contains("![c](img/p.png)"));
    assert_eq!(read(d.path(), "Index.md"), "[[Home/Plan]] [[Work/Plan]]\n");
}

#[test]
fn a_note_moved_to_where_it_is_stays() {
    let (d, mut v) = vault(&[("Home/a.md", "a\n")]);
    assert_eq!(v.move_note("Home/a.md", "Home").unwrap().new, "Home/a.md");
    assert!(d.path().join("Home/a.md").exists());
}

fn everything(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(d).unwrap().flatten() {
            let rel = e.path().strip_prefix(dir).unwrap().display().to_string();
            if e.path().is_dir() {
                out.push(format!("{rel}/"));
                stack.push(e.path());
            } else {
                out.push(format!("{rel}={}", fs::read_to_string(e.path()).unwrap()));
            }
        }
    }
    out.sort();
    out
}

fn full_folder() -> (tempfile::TempDir, Vault) {
    let (d, _) = vault(&[
        (
            "Trip/Plan.md",
            "---\npinned: true\n---\nplan ![[map.png]]\n",
        ),
        ("Trip/Day/Plan.md", "day\n"),
        ("Trip/map.png", "map"),
        ("Trip/.keep", ""),
        ("Stay.md", "s\n"),
    ]);
    fs::create_dir_all(d.path().join("Trip/Empty")).unwrap();
    let v = Vault::open(d.path()).unwrap();
    (d, v)
}

#[test]
fn a_deleted_folder_is_in_recently_deleted_and_undo_brings_back_everything() {
    let (d, mut v) = full_folder();
    // The empty trash folder that stays is no part of the folder.
    let files = |d: &Path| -> Vec<String> {
        everything(d)
            .into_iter()
            .filter(|f| f != ".trash/")
            .collect()
    };
    let before = files(d.path());
    let gone = v.delete_folder("Trip").unwrap();
    assert!(!d.path().join("Trip").exists());
    assert_eq!(v.len(), 1);
    assert_eq!(v.trash_count(), 2);
    let mut from: Vec<String> = v.trashed().into_iter().map(|t| t.folder).collect();
    from.sort();
    assert_eq!(from, vec!["Trip", "Trip/Day"]);
    v.undo_delete_folder(&gone).unwrap();
    assert_eq!(files(d.path()), before);
    assert!(v.note("Trip/Plan.md").unwrap().pinned);
    assert_eq!(rows(&v)[2], row("Trip/Empty", 1, 0));
}

#[test]
fn restoring_one_note_of_a_deleted_folder_brings_its_picture() {
    let (d, mut v) = full_folder();
    v.delete_folder("Trip").unwrap();
    let name = v
        .trashed()
        .into_iter()
        .find(|t| t.folder == "Trip")
        .unwrap()
        .name;
    assert_eq!(v.restore_trashed(&name).unwrap(), "Trip/Plan.md");
    assert_eq!(read(d.path(), "Trip/map.png"), "map");
}

#[test]
fn emptying_recently_deleted_removes_what_was_left_of_a_folder() {
    let (d, mut v) = full_folder();
    v.delete_folder("Trip").unwrap();
    v.empty_trash().unwrap();
    assert_eq!(everything(&d.path().join(".trash")), Vec::<String>::new());
}

#[test]
fn a_note_deleted_before_its_folder_was_renamed_restores_into_the_new_name() {
    let (_d, mut v) = vault(&[("Home/a.md", "a\n"), ("Home/b.md", "b\n")]);
    let name = v.trash("Home/a.md").unwrap();
    v.rename_folder("Home", "House").unwrap();
    assert_eq!(v.restore_trashed(&name).unwrap(), "House/a.md");
}
