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
    import(vault, &mut e, Options::default())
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
    let text = std::fs::read_to_string(v.root().join("Keep archive/Old list.md")).unwrap();
    assert!(text.contains("\ncolor: red\n"), "{text}");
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
    let s = import(&mut v, &mut e, Options::default());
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
    assert!(d.path().join("Keep/Plan (2).md").is_file());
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

/// A Keep note with this title, text and checklist item, as the body of the imported file.
fn imported(title: &str, body: &str, item: &str) -> (String, crate::Note) {
    let t = tempfile::tempdir().unwrap();
    let quoted = |s: &str| serde_json::to_string(s).unwrap();
    let extra = format!(
        r#","textContent":{},"listContent":[{{"text":{},"isChecked":false}}]"#,
        quoted(body),
        quoted(item)
    );
    let note = json("TITLE", &extra, CREATED).replace("\"TITLE\"", &quoted(title));
    let z = make_zip(t.path(), &[("Takeout/Keep/a.json", note.as_bytes())]);
    let (_d, mut v) = vault();
    assert_eq!(run(&mut v, &z).notes, 1);
    v.rescan();
    let note = v.list(&crate::Scope::All)[0].clone();
    let all = text(&v, &note.rel);
    let (_, body) = crate::frontmatter::split(&all);
    (body.to_string(), note)
}

#[test]
fn text_looks_as_it_did_in_keep() {
    let (body, note) = imported(
        "5 * 3 _x_ ==y==",
        "2 * 3 and *so* #home\n# no heading\n> no quote\n---\n- item __one__\n1. two\n\
         https://x.org/a_b_c ~~no~~ `code`\nC:\\*.txt and snake_case\n```\na | b\n--|--\n===",
        "milk **2 l**",
    );
    assert_eq!(
        body,
        "# 5 * 3 \\_x\\_ \\=\\=y\\=\\=\n\n\
         2 * 3 and \\*so\\* #home\n\\# no heading\n\\> no quote\n\\---\n- item \\_\\_one\\_\\_\n1. two\n\
         https://x.org/a_b_c \\~\\~no\\~\\~ \\`code\\`\nC:\\*.txt and snake_case\n\\`\\`\\`\na | b\n\\--|--\n\\===\n\n\
         - [ ] milk \\*\\*2 l\\*\\*\n"
    );
    assert_eq!(note.title, "5 * 3 _x_ ==y==");
    assert_eq!(note.preview, "2 * 3 and *so* #home");
    assert_eq!(note.tags, ["home"]);
}

/// The body of the file a note with this plain text and HTML becomes.
fn formatted(plain: &str, html: &str) -> String {
    let t = tempfile::tempdir().unwrap();
    let extra = format!(
        r#","textContent":{},"textContentHtml":{}"#,
        serde_json::to_string(plain).unwrap(),
        serde_json::to_string(html).unwrap()
    );
    let note = json("", &extra, CREATED);
    let z = make_zip(t.path(), &[("Takeout/Keep/a.json", note.as_bytes())]);
    let (_d, mut v) = vault();
    assert_eq!(run(&mut v, &z).notes, 1);
    let rel = files(v.root()).remove(0);
    let all = text(&v, &rel);
    crate::frontmatter::split(&all).1.to_string()
}

/// A span as Keep writes it.
fn span(style: &str, words: &str) -> String {
    let all = format!("font-weight:400;font-style:normal;text-decoration:none;{style}");
    format!(r#"<span style="{all}">{words}</span>"#)
}

fn p(inside: &str) -> String {
    format!(r#"<p dir="ltr" style="line-height:1.38;">{inside}</p>"#)
}

const B: &str = "font-weight:700";
const I: &str = "font-style:italic";
const S: &str = "text-decoration:line-through";

#[test]
fn bold_italic_and_struck_words_are_marked() {
    for (plain, html, body) in [
        (
            "Buy oat milk today",
            p(&(span("", "Buy ") + &span(B, "oat milk ") + &span("", "today"))),
            "Buy **oat milk** today\n",
        ),
        (
            "one two three",
            p(&(span(I, "one")
                + &span("", " ")
                + &span(S, "two")
                + " "
                + &span("text-decoration:underline", "three"))),
            "*one* ~~two~~ three\n",
        ),
        // Both at once, and one kind going on past the other.
        (
            "all of it",
            p(&(span(&format!("{B};{I}"), "all of") + &span(B, " it"))),
            "***all of* it**\n",
        ),
    ] {
        assert_eq!(formatted(plain, &html), body);
    }
}

#[test]
fn odd_html_never_panics() {
    const PARTS: [&str; 22] = [
        "<",
        ">",
        "</",
        "p",
        "span",
        " style=",
        "\"",
        "'",
        "=",
        ";",
        ":",
        "&",
        "#",
        "x",
        "é",
        " ",
        "\n",
        "<!--",
        "-->",
        "/",
        "font-weight",
        "<b>",
    ];
    let mut seed = 11u64;
    let mut next = |n: usize| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as usize % n
    };
    for _ in 0..50_000 {
        let html: String = (0..next(20)).map(|_| PARTS[next(PARTS.len())]).collect();
        format::looks(&html, "x é");
    }
}

#[test]
fn any_marked_text_reads_as_the_same_words() {
    const PARTS: [&str; 20] = [
        "a",
        "b",
        " ",
        "é",
        "*",
        "**",
        "_",
        "~~",
        "`",
        "[",
        "]",
        "\\",
        "#t",
        "https://x.org",
        "|",
        "- ",
        "==",
        ".",
        "[[",
        "]]",
    ];
    let mut seed = 5u64;
    let mut next = |n: usize| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as usize % n
    };
    let shown = |line: &str| -> String {
        crate::reading::inline(line)
            .into_iter()
            .map(|i| i.text)
            .collect()
    };
    for _ in 0..2_000 {
        let line: String = (0..1 + next(9)).map(|_| PARTS[next(PARTS.len())]).collect();
        let looks: Vec<u8> = line
            .chars()
            .filter(|c| !c.is_whitespace())
            .map(|_| next(8) as u8)
            .collect();
        let plain = crate::reading::as_text_line(&line);
        let marked = format::marked(&line, plain.clone(), &looks);
        assert_eq!(shown(&marked), shown(&plain), "{line:?} {marked:?}");
    }
}

const PART_1: &str = "takeout-20261227T162503Z-1-001.zip";
const PART_2: &str = "takeout-20261227T162503Z-1-002.zip";

fn zip_as(dir: &Path, name: &str, entries: &[(&str, &[u8])]) -> PathBuf {
    let made = make_zip(dir, entries);
    fs::rename(made, dir.join(name)).unwrap();
    dir.join(name)
}

#[test]
fn an_export_in_several_parts_is_not_offered() {
    let note = json("A", "", 1);
    let with: &[(&str, &[u8])] = &[("Takeout/Keep/a.json", note.as_bytes())];
    let without: &[(&str, &[u8])] = &[("Takeout/Keep/p.png", b"picture")];
    let look = |dir: &Path| find(dir, &mut Seen::default());

    // Both parts, the notes in either of them.
    for (first, second) in [(with, without), (without, with), (with, with)] {
        let t = tempfile::tempdir().unwrap();
        let a = zip_as(t.path(), PART_1, first);
        let b = zip_as(t.path(), PART_2, second);
        assert_eq!(look(t.path()), Some(Found::Parts));
        assert!(in_parts(&a) && in_parts(&b));
    }
    // A later part alone, and a first part with the next one still arriving.
    let t = tempfile::tempdir().unwrap();
    let b = zip_as(t.path(), PART_2, with);
    assert_eq!(look(t.path()), Some(Found::Parts));
    assert!(in_parts(&b));
    // A later part that was downloaded twice.
    let t = tempfile::tempdir().unwrap();
    let copy = zip_as(t.path(), "takeout-20261227T162503Z-1-002 (1).zip", with);
    assert!(in_parts(&copy));
    for arriving in [".crdownload", ".part"] {
        let t = tempfile::tempdir().unwrap();
        let a = zip_as(t.path(), PART_1, with);
        fs::write(t.path().join(format!("{PART_2}{arriving}")), "x").unwrap();
        assert_eq!(look(t.path()), Some(Found::Parts), "{arriving}");
        assert!(in_parts(&a));
    }
}

#[test]
fn the_unpacked_parts_of_an_export_bring_all_notes_and_pictures() {
    let t = tempfile::tempdir().unwrap();
    let one = json("One", r#","attachments":[{"filePath":"p.png"}]"#, 1);
    let two = json("Two", "", 2);
    let parts = [
        zip_as(
            t.path(),
            PART_1,
            &[
                ("Takeout/Keep/two.json", two.as_bytes()),
                ("Takeout/Keep/p.png", b"picture"),
            ],
        ),
        zip_as(
            t.path(),
            PART_2,
            &[("Takeout/Keep/one.json", one.as_bytes())],
        ),
    ];
    let folder = t.path().join("unpacked");
    for part in parts {
        zip::ZipArchive::new(fs::File::open(part).unwrap())
            .unwrap()
            .extract(&folder)
            .unwrap();
    }
    let (_d, mut v) = vault();
    let s = run(&mut v, &folder);
    assert_eq!((s.notes, s.files, s.skipped.len()), (2, 1, 0));
}
