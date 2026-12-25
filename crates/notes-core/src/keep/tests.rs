use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use zip::write::SimpleFileOptions;

use super::*;

/// 2024-03-05 10:22:00 UTC.
const CREATED: i64 = 1_709_634_120_000_000;
/// 2024-04-01 08:00:00 UTC.
const EDITED: i64 = 1_711_958_400_000_000;

fn json(title: &str, extra: &str, created: i64) -> String {
    format!(
        r#"{{"title":"{title}","isPinned":false,"isArchived":false,"isTrashed":false,"color":"DEFAULT",
        "createdTimestampUsec":{created},"userEditedTimestampUsec":{EDITED}{extra}}}"#
    )
}

fn make_zip(dir: &Path, entries: &[(&str, &[u8])]) -> PathBuf {
    let path = dir.join("takeout.zip");
    let mut z = zip::ZipWriter::new(fs::File::create(&path).unwrap());
    for (name, bytes) in entries {
        z.start_file(*name, SimpleFileOptions::default()).unwrap();
        z.write_all(bytes).unwrap();
    }
    z.finish().unwrap();
    path
}

fn vault() -> (tempfile::TempDir, Vault) {
    let d = tempfile::tempdir().unwrap();
    let v = Vault::open(d.path()).unwrap();
    (d, v)
}

fn run(vault: &mut Vault, export: &Path) -> Summary {
    let mut e = read(export, Limits::default()).unwrap();
    import(vault, &mut e)
}

fn text(vault: &Vault, rel: &str) -> String {
    fs::read_to_string(vault.root().join(rel)).unwrap()
}

/// Every file below `root`, sorted.
fn files(root: &Path) -> Vec<String> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            if e.path().is_dir() {
                walk(&e.path(), root, out);
            } else {
                out.push(e.path().strip_prefix(root).unwrap().display().to_string());
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

#[test]
fn text_checklist_labels_pin_dates_and_pictures_are_carried_over() {
    let t = tempfile::tempdir().unwrap();
    let note = json(
        "Camp: what to pack?",
        r#","textContent":"For the lake","labels":[{"name":"Trips 2024"},{"name":"a,b"}],
        "listContent":[{"text":"tent","isChecked":true},{"text":"stove\nfuel","isChecked":false}],
        "attachments":[{"filePath":"map.jpg","mimetype":"image/jpeg"}],
        "annotations":[{"url":"https://example.org/lake","title":"The lake"}]"#,
        CREATED,
    )
    .replace(r#""isPinned":false"#, r#""isPinned":true"#);
    // The export names the picture .jpg and holds a .jpeg.
    let z = make_zip(
        t.path(),
        &[
            ("Takeout/Keep/camp.json", note.as_bytes()),
            ("Takeout/Keep/map.jpeg", b"picture"),
            ("Takeout/Keep/camp.html", b"<html>"),
        ],
    );
    let (_d, mut v) = vault();
    let s = run(&mut v, &z);
    assert_eq!((s.notes, s.pinned, s.files), (1, 1, 1));
    assert_eq!(s.skipped, vec![]);
    let rel = "Keep/Camp- what to pack-.md";
    assert_eq!(
        text(&v, rel),
        "---\nkeep: 1709634120000000\ncreated: 2024-03-05T10:22:00Z\nmodified: 2024-04-01T08:00:00Z\n\
         pinned: true\ntags: [Trips-2024, a-b]\n---\n# Camp: what to pack?\n\nFor the lake\n\n\
         - [x] tent\n- [ ] stove fuel\n\n[The lake](https://example.org/lake)\n\n![[map.jpg]]\n"
    );
    assert_eq!(text(&v, "attachments/map.jpg"), "picture");
    let when = fs::metadata(v.root().join(rel))
        .unwrap()
        .modified()
        .unwrap();
    let secs = when
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    assert_eq!(secs, 1_711_958_400);
}

#[test]
fn archived_notes_go_to_their_folder_and_trashed_ones_are_counted_only() {
    let t = tempfile::tempdir().unwrap();
    let archived = json("Old list", r#","color":"RED","sharees":[{"email":"a"}]"#, 1)
        .replace(r#""isArchived":false"#, r#""isArchived":true"#)
        .replace(r#""color":"DEFAULT","#, "");
    let trashed = json("Gone", "", 2).replace(r#""isTrashed":false"#, r#""isTrashed":true"#);
    let z = make_zip(
        t.path(),
        &[
            ("Takeout/Keep/a.json", archived.as_bytes()),
            ("Takeout/Keep/b.json", trashed.as_bytes()),
        ],
    );
    let (_d, mut v) = vault();
    let s = run(&mut v, &z);
    assert_eq!(
        (s.notes, s.archived, s.trashed, s.colored, s.shared),
        (1, 1, 1, 1, 1)
    );
    assert_eq!(files(v.root()), vec!["Keep archive/Old list.md"]);
}

#[test]
fn importing_again_adds_only_what_is_new() {
    let t = tempfile::tempdir().unwrap();
    let one = json("Plan", r#","textContent":"first""#, CREATED);
    let two = json("Plan", r#","textContent":"second""#, CREATED + 1);
    let z = make_zip(t.path(), &[("Takeout/Keep/1.json", one.as_bytes())]);
    let (_d, mut v) = vault();
    assert_eq!(run(&mut v, &z).notes, 1);
    // The note was edited here and moved; it is still known.
    let moved = text(&v, "Keep/Plan.md") + "more\n";
    fs::create_dir(v.root().join("Home")).unwrap();
    fs::write(v.root().join("Home/Renamed.md"), &moved).unwrap();
    fs::remove_file(v.root().join("Keep/Plan.md")).unwrap();

    let z = make_zip(
        t.path(),
        &[
            ("Takeout/Keep/1.json", one.as_bytes()),
            ("Takeout/Keep/2.json", two.as_bytes()),
        ],
    );
    let s = run(&mut v, &z);
    assert_eq!((s.notes, s.present), (1, 1));
    assert_eq!(text(&v, "Home/Renamed.md"), moved);
    assert_eq!(files(v.root()), vec!["Home/Renamed.md", "Keep/Plan.md"]);

    // Deleted here: it stays deleted.
    v.rescan();
    v.trash("Keep/Plan.md").unwrap();
    let s = run(&mut v, &z);
    assert_eq!((s.notes, s.present), (0, 2));
}

#[test]
fn notes_made_at_the_same_moment_are_both_kept_and_neither_twice() {
    let t = tempfile::tempdir().unwrap();
    let a = json("A", "", CREATED);
    let b = json("B", "", CREATED);
    let z = make_zip(
        t.path(),
        &[
            ("Takeout/Keep/a.json", a.as_bytes()),
            ("Takeout/Keep/b.json", b.as_bytes()),
        ],
    );
    let (_d, mut v) = vault();
    assert_eq!(run(&mut v, &z).notes, 2);
    assert_eq!(run(&mut v, &z).notes, 0);
}

#[test]
fn names_that_leave_the_archive_are_refused_and_nothing_is_written_outside() {
    let t = tempfile::tempdir().unwrap();
    let out = t.path().join("outside");
    let inner = out.join("vault");
    fs::create_dir_all(&inner).unwrap();
    let bad_attachment = json(
        "../../escape",
        r#","attachments":[{"filePath":"../../../secret.png"}]"#,
        CREATED,
    );
    let z = make_zip(
        t.path(),
        &[
            ("../evil.json", json("Evil", "", 7).as_bytes()),
            ("Takeout/Keep/../../x.json", json("Evil", "", 8).as_bytes()),
            ("/abs.json", json("Evil", "", 9).as_bytes()),
            ("Takeout/Keep/n.json", bad_attachment.as_bytes()),
        ],
    );
    let mut v = Vault::open(&inner).unwrap();
    let s = run(&mut v, &z);
    assert_eq!(s.notes, 1);
    let refused: Vec<Why> = s.skipped.iter().map(|k| k.why).collect();
    assert_eq!(refused, vec![Why::Unsafe; 4]);
    assert_eq!(files(&out), vec!["vault/Keep/-..-escape.md"]);
}

#[test]
fn oversized_and_broken_entries_are_listed_and_the_rest_still_come() {
    let t = tempfile::tempdir().unwrap();
    let big = json(
        "Big",
        &format!(r#","textContent":"{}""#, "a".repeat(2000)),
        1,
    );
    let with_picture = json(
        "Ok",
        r#","attachments":[{"filePath":"p.png"},{"filePath":"gone.png"}]"#,
        2,
    );
    let z = make_zip(
        t.path(),
        &[
            ("Takeout/Keep/big.json", big.as_bytes()),
            ("Takeout/Keep/broken.json", b"{not json"),
            ("Takeout/Keep/ok.json", with_picture.as_bytes()),
            ("Takeout/Keep/p.png", &[0u8; 5000]),
            ("Takeout/Mail/settings.json", b"{}"),
        ],
    );
    let (_d, mut v) = vault();
    let limits = Limits {
        note: 1000,
        attachment: 1000,
        ..Limits::default()
    };
    let mut e = read(&z, limits).unwrap();
    let s = import(&mut v, &mut e);
    assert_eq!((s.notes, s.files), (1, 0));
    let listed: Vec<(&str, Why)> = s.skipped.iter().map(|k| (k.name.as_str(), k.why)).collect();
    assert_eq!(
        listed,
        vec![
            ("Takeout/Keep/big.json", Why::TooLarge),
            ("Takeout/Keep/broken.json", Why::NotANote),
            ("p.png", Why::TooLarge),
            ("gone.png", Why::Missing),
        ]
    );
    assert_eq!(files(v.root()), vec!["Keep/Ok.md"]);
}

#[test]
fn too_many_files_and_a_file_that_is_no_zip_are_errors() {
    let t = tempfile::tempdir().unwrap();
    let z = make_zip(t.path(), &[("a.json", b"{}"), ("b.json", b"{}")]);
    let limits = Limits {
        entries: 1,
        ..Limits::default()
    };
    assert!(read(&z, limits).is_err());
    fs::write(t.path().join("x.zip"), "not a zip").unwrap();
    assert!(read(&t.path().join("x.zip"), Limits::default()).is_err());
}

#[test]
fn an_unpacked_folder_works_and_links_in_it_are_not_followed() {
    let t = tempfile::tempdir().unwrap();
    let keep = t.path().join("export/Takeout/Keep");
    fs::create_dir_all(&keep).unwrap();
    fs::write(keep.join("a.json"), json("From a folder", "", CREATED)).unwrap();
    let outside = t.path().join("secret.json");
    fs::write(&outside, json("Secret", "", 5)).unwrap();
    std::os::unix::fs::symlink(&outside, keep.join("link.json")).unwrap();
    let (_d, mut v) = vault();
    let s = run(&mut v, &t.path().join("export"));
    assert_eq!(s.notes, 1);
    assert_eq!(s.skipped.len(), 1);
    assert_eq!(s.skipped[0].why, Why::Unsafe);
    assert_eq!(files(v.root()), vec!["Keep/From a folder.md"]);
}

#[test]
fn a_note_already_in_the_folder_is_not_replaced() {
    let t = tempfile::tempdir().unwrap();
    let z = make_zip(
        t.path(),
        &[("Takeout/Keep/a.json", json("Plan", "", CREATED).as_bytes())],
    );
    let (d, mut v) = vault();
    fs::create_dir_all(d.path().join("Keep")).unwrap();
    fs::write(d.path().join("Keep/Plan.md"), "mine\n").unwrap();
    assert_eq!(run(&mut v, &z).notes, 1);
    assert_eq!(text(&v, "Keep/Plan.md"), "mine\n");
    assert!(d.path().join("Keep/Plan 2.md").is_file());
}

#[test]
fn an_older_and_a_newer_export_side_by_side_give_each_note_once() {
    let t = tempfile::tempdir().unwrap();
    let old = json("Plan", r#","textContent":"first""#, CREATED);
    let new = json("Plan", r#","textContent":"second""#, CREATED)
        .replace(&EDITED.to_string(), &(EDITED + 1).to_string());
    let same = json("Same", "", CREATED + 5);
    for (dir, note) in [("Takeout", &old), ("Takeout 2", &new)] {
        let keep = t.path().join("both").join(dir).join("Keep");
        fs::create_dir_all(&keep).unwrap();
        fs::write(keep.join("plan.json"), note).unwrap();
        fs::write(keep.join("same.json"), &same).unwrap();
    }
    let (_d, mut v) = vault();
    assert_eq!(run(&mut v, &t.path().join("both")).notes, 2);
    assert_eq!(files(v.root()), vec!["Keep/Plan.md", "Keep/Same.md"]);
    assert!(text(&v, "Keep/Plan.md").contains("second"));

    // Notes an earlier import brought from one of them do not come again.
    let (_d, mut v) = vault();
    assert_eq!(run(&mut v, &t.path().join("both/Takeout")).notes, 2);
    assert_eq!(run(&mut v, &t.path().join("both")).notes, 0);
}

#[test]
fn labels_make_a_tag_list_yaml_can_read() {
    let t = tempfile::tempdir().unwrap();
    let labels = r#","labels":[{"name":"@home"},{"name":"*urgent*"},{"name":"{x} & y"},{"name":"- z"},{"name":"R&D"}]"#;
    let note = json("Tags", labels, CREATED);
    let z = make_zip(t.path(), &[("Takeout/Keep/a.json", note.as_bytes())]);
    let (_d, mut v) = vault();
    run(&mut v, &z);
    assert!(
        text(&v, "Keep/Tags.md").contains("\ntags: [home, urgent*, x-&-y, z, R&D]\n"),
        "{}",
        text(&v, "Keep/Tags.md")
    );
}

#[test]
fn the_text_of_all_notes_together_is_limited() {
    let t = tempfile::tempdir().unwrap();
    let body = format!(r#","textContent":"{}""#, "a".repeat(600));
    let (a, b) = (json("A", &body, 1), json("B", &body, 2));
    let z = make_zip(
        t.path(),
        &[
            ("Takeout/Keep/a.json", a.as_bytes()),
            ("Takeout/Keep/b.json", b.as_bytes()),
        ],
    );
    let limits = Limits {
        notes: 1000,
        ..Limits::default()
    };
    let (_d, mut v) = vault();
    let s = import(&mut v, &mut read(&z, limits).unwrap());
    assert_eq!(s.notes, 1);
    assert_eq!(
        s.skipped,
        vec![Skipped::new("Takeout/Keep/b.json", Why::TooLarge)]
    );
}

#[test]
fn a_picture_that_cannot_be_written_holds_its_note_back_for_the_next_import() {
    let t = tempfile::tempdir().unwrap();
    let note = json("Lake", r#","attachments":[{"filePath":"p.png"}]"#, CREATED);
    let z = make_zip(
        t.path(),
        &[
            ("Takeout/Keep/a.json", note.as_bytes()),
            ("Takeout/Keep/p.png", b"picture"),
        ],
    );
    let (d, mut v) = vault();
    // A file where the attachment folder should be.
    fs::write(d.path().join("attachments"), "").unwrap();
    let s = run(&mut v, &z);
    assert_eq!((s.notes, s.files), (0, 0));
    assert_eq!(s.skipped, vec![Skipped::new("Lake", Why::NotWritten)]);
    fs::remove_file(d.path().join("attachments")).unwrap();
    let s = run(&mut v, &z);
    assert_eq!((s.notes, s.files), (1, 1));
}

#[test]
fn a_note_that_cannot_be_written_leaves_no_picture_behind() {
    let t = tempfile::tempdir().unwrap();
    let note = json("Lake", r#","attachments":[{"filePath":"p.png"}]"#, CREATED);
    let z = make_zip(
        t.path(),
        &[
            ("Takeout/Keep/a.json", note.as_bytes()),
            ("Takeout/Keep/p.png", b"picture"),
        ],
    );
    let (d, mut v) = vault();
    fs::write(d.path().join("Keep"), "").unwrap();
    let s = run(&mut v, &z);
    assert_eq!((s.notes, s.files), (0, 0));
    assert_eq!(files(v.root()), vec!["Keep"]);
}

#[test]
fn one_damaged_entry_does_not_refuse_the_whole_zip() {
    let t = tempfile::tempdir().unwrap();
    let (a, b) = (json("A", "", 1), json("B", "", 2));
    let z = make_zip(
        t.path(),
        &[
            ("Takeout/Keep/a.json", a.as_bytes()),
            ("Takeout/Keep/b.json", b.as_bytes()),
        ],
    );
    // The first entry's own header, at the start of the file.
    let mut bytes = fs::read(&z).unwrap();
    bytes[0] = b'X';
    fs::write(&z, bytes).unwrap();
    let (_d, mut v) = vault();
    let s = run(&mut v, &z);
    assert_eq!(s.notes, 1);
    assert_eq!(
        s.skipped,
        vec![Skipped::new("Takeout/Keep/a.json", Why::Unreadable)]
    );
}

#[test]
fn a_folder_lists_names_that_are_not_utf8() {
    use std::os::unix::ffi::OsStrExt;
    let t = tempfile::tempdir().unwrap();
    let keep = t.path().join("Keep");
    fs::create_dir_all(&keep).unwrap();
    fs::write(keep.join("a.json"), json("A", "", 1)).unwrap();
    let odd = std::ffi::OsStr::from_bytes(b"caf\xe9.json");
    fs::write(keep.join(odd), json("B", "", 2)).unwrap();
    let (_d, mut v) = vault();
    let s = run(&mut v, t.path());
    assert_eq!(s.notes, 1);
    assert_eq!(
        s.skipped,
        vec![Skipped::new("Keep/caf\u{fffd}.json", Why::Unreadable)]
    );
}

#[test]
fn a_title_never_makes_a_hidden_file() {
    let t = tempfile::tempdir().unwrap();
    let note = json(". .bashrc tricks", "", CREATED);
    let z = make_zip(t.path(), &[("Takeout/Keep/a.json", note.as_bytes())]);
    let (_d, mut v) = vault();
    run(&mut v, &z);
    assert_eq!(files(v.root()), vec!["Keep/bashrc tricks.md"]);
}
