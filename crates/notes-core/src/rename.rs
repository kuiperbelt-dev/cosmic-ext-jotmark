//! Renaming a note: the file moves and every `[[link]]` that named it is rewritten, with an undo.

use std::fs;
use std::io;
use std::ops::Range;

use markdown_text::{LineKind, Piece, PieceKind};

use crate::frontmatter;
use crate::markdown::Page;
use crate::reading::{self, Inline, Style};
use crate::vault::{LINK_LEN, Vault, file_stem_for, folder_of, join_rel, write_atomic};

/// One note whose text changed because a link in it was rewritten.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkEdit {
    /// Where the note is after the rename.
    pub rel: String,
    pub before: String,
    pub after: String,
}

/// What a rename did, enough to take it back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rename {
    pub old: String,
    pub new: String,
    pub edits: Vec<LinkEdit>,
}

/// Calls `map` with the target of each `[[target|label]]`, `[[target#heading]]` or `![alt](path)` outside code,
/// and puts back what it returns. `None` when nothing changed. Every other byte stays.
pub fn rewrite_links(text: &str, mut map: impl FnMut(&str) -> Option<String>) -> Option<String> {
    if !text.contains("[[") && !text.contains("![") {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut changed = false;
    let (front, body) = frontmatter::split(text);
    // Links in the frontmatter count too, each line by itself.
    for line in front.split_inclusive('\n') {
        changed |= rewrite_line(
            line,
            std::slice::from_ref(&(0..line.len())),
            &mut map,
            &mut out,
        );
    }
    for l in reading::read(body).lines() {
        changed |= rewrite_line(l.text(), &reading::stretches(l), &mut map, &mut out);
        out.push_str(l.ending().as_str());
    }
    changed.then_some(out)
}

/// Adds the line to `out` with the targets that `map` changed in some stretches of it. Returns whether any did.
fn rewrite_line(
    line: &str,
    stretches: &[Range<usize>],
    map: &mut impl FnMut(&str) -> Option<String>,
    out: &mut String,
) -> bool {
    let mut at = 0;
    let mut swap = |place: Range<usize>, new: &str| {
        out.push_str(&line[at..place.start]);
        out.push_str(new);
        at = place.end;
    };
    let mut changed = false;
    if line.contains("[[") || line.contains("![") {
        for part in stretches {
            let pieces = reading::pieces_and_pictures(line, part.clone());
            changed |= rewrite_pieces(line, &pieces, map, &mut swap);
        }
    }
    out.push_str(&line[at..]);
    changed
}

fn rewrite_pieces(
    line: &str,
    pieces: &[Piece],
    map: &mut impl FnMut(&str) -> Option<String>,
    swap: &mut impl FnMut(Range<usize>, &str),
) -> bool {
    let mut changed = false;
    for p in pieces {
        let new = match p.kind {
            PieceKind::Note => {
                let name = reading::note_name(line, p);
                map(line[name.clone()].trim()).map(|new| (name, new))
            }
            PieceKind::Web if reading::is_picture(line, p) => reading::picture_path(line, p)
                .and_then(|path| map(&path))
                .map(|new| (reading::address(line, p), as_address(&new))),
            // Its words can hold a picture.
            _ => {
                changed |= rewrite_pieces(line, &p.inside, map, swap);
                continue;
            }
        };
        if let Some((place, new)) = new {
            swap(place, &new);
            changed = true;
        }
    }
    changed
}

/// A path as the address of a Markdown link.
fn as_address(path: &str) -> String {
    let path = path.replace(' ', "%20");
    if reading::is_address(&path) {
        return path;
    }
    let mut out = String::with_capacity(path.len() + 2);
    for c in path.chars() {
        if matches!(c, '(' | ')' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The text with its first `# Heading` renamed when that heading reads exactly as `old` and has no looks of its own.
/// `None` otherwise.
fn retitle(text: &str, old: &str, new: &str) -> Option<String> {
    let (front, body) = frontmatter::split(text);
    let read = reading::read(body);
    let mut at = front.len();
    for l in read.lines() {
        if l.kind() == LineKind::Heading(1) {
            let heading = l.text()[l.prefix()..].trim_end();
            let inline = reading::inline(heading);
            let plain = |i: &Inline| i.text == old && i.style == Style::default();
            if !matches!(inline.as_slice(), [i] if plain(i)) {
                return None;
            }
            let from = at + l.prefix();
            let to = from + heading.len();
            let new = reading::as_text(new);
            return Some(format!("{}{new}{}", &text[..from], &text[to..]));
        }
        at += l.text().len() + l.ending().as_str().len();
    }
    None
}

/// The text of a note that the list shows under its first line of plain text, now under `name`. The line becomes the
/// name. A line with looks, a link or more words than a name has stays as it is, and the name gets a line above it.
/// `None` when nothing changes or the first line is no title.
fn name_first_line(text: &str, name: &str) -> Option<String> {
    let (front, body) = frontmatter::split(text);
    let shown = Page::read(body).first_line()?;
    if shown == name {
        return None;
    }
    let read = reading::read(body);
    let line = read.lines().first()?;
    let inline = reading::inline(line.text().trim());
    let plain = |i: &Inline| i.text == shown && i.style == Style::default();
    let is_name = shown.chars().count() <= LINK_LEN && matches!(inline.as_slice(), [i] if plain(i));
    let rest = if is_name {
        body[line.text().len()..].to_string()
    } else {
        let end = match line.ending().as_str() {
            "" => "\n",
            end => end,
        };
        format!("{end}{end}{body}")
    };
    let words = reading::as_text(name);
    let new = format!("{words}{rest}");
    // Such as a name that Markdown reads as a list item.
    if Page::read(&new).first_line().as_deref() != Some(name) {
        return Some(format!("{front}# {words}{rest}"));
    }
    Some(format!("{front}{new}"))
}

impl Vault {
    /// Gives the note a new file name (`name` is cleaned the way a title is) and rewrites the links to it in
    /// every note. A first heading that still reads as the old name follows it, and so does a first line of plain text
    /// that the list shows as the title. A name that is already taken is an `AlreadyExists` error and nothing changes.
    pub fn rename(&mut self, rel: &str, name: &str) -> io::Result<Rename> {
        let name = name.trim().trim_end_matches(".md");
        let stem = file_stem_for(name);
        let new = join_rel(folder_of(rel), &format!("{stem}.md"));
        let moves = new != rel;
        let first_line = |text: &str| {
            self.first_line_titles
                .then(|| name_first_line(text, name))
                .flatten()
        };
        let own = |r: &str| fs::read_to_string(self.abs(r)).ok();
        if !moves && own(rel).and_then(|t| first_line(&t)).is_none() {
            return Ok(Rename {
                old: rel.to_string(),
                new,
                edits: Vec::new(),
            });
        }
        // Held from the check to the last rewrite, so sync cannot write the new name or a linking
        // note in between.
        let _lock = crate::vault::write_lock();
        if moves && self.abs(&new).exists() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        // Links are resolved against the vault as it is now, then the file moves.
        let new_path_target = new.trim_end_matches(".md").to_string();
        let mut edits = Vec::new();
        for n in self.notes.keys().cloned().collect::<Vec<_>>() {
            let Ok(before) = fs::read_to_string(self.abs(&n)) else {
                continue;
            };
            let after = rewrite_links(&before, |target| {
                (self.resolve_link(target, &n).as_deref() == Some(rel)).then(|| {
                    if target.contains('/') {
                        new_path_target.clone()
                    } else {
                        stem.clone()
                    }
                })
            });
            let after = if n == rel {
                let cur = after.as_deref().unwrap_or(&before);
                let old_stem = rel
                    .rsplit('/')
                    .next()
                    .unwrap_or(rel)
                    .trim_end_matches(".md");
                first_line(cur)
                    .or_else(|| retitle(cur, old_stem, &stem))
                    .or(after)
            } else {
                after
            };
            if let Some(after) = after.filter(|a| *a != before) {
                let at = if n == rel { new.clone() } else { n };
                edits.push(LinkEdit {
                    rel: at,
                    before,
                    after,
                });
            }
        }
        if moves {
            self.shift(rel, &new)?;
        }
        // The rename is made: a link that cannot be rewritten stays as it was, and the rename is still reported.
        edits.retain(|e| {
            let written = write_atomic(&self.abs(&e.rel), &e.after).is_ok();
            if written {
                self.base.set(&e.rel, &e.after);
                self.index_file(&e.rel);
            }
            written
        });
        Ok(Rename {
            old: rel.to_string(),
            new,
            edits,
        })
    }

    /// Takes a rename or a move back: puts the old texts back in the notes that still hold what it wrote, then
    /// moves the file or folder to where it was. Returns how many notes were left alone because they changed since.
    pub fn undo_rename(&mut self, r: &Rename) -> io::Result<usize> {
        let _lock = crate::vault::write_lock();
        let moved = r.old != r.new;
        if moved && self.abs(&r.old).exists() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        // A note that has moved on has no links to put back either.
        if !self.abs(&r.new).exists() {
            return Err(io::ErrorKind::NotFound.into());
        }
        let mut skipped = 0;
        for e in &r.edits {
            if fs::read_to_string(self.abs(&e.rel)).is_ok_and(|t| t == e.after) {
                write_atomic(&self.abs(&e.rel), &e.before)?;
                self.base.set(&e.rel, &e.before);
                self.index_file(&e.rel);
            } else {
                skipped += 1;
            }
        }
        if moved {
            self.shift(&r.new, &r.old)?;
        }
        Ok(skipped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn put(dir: &Path, rel: &str, text: &str) {
        let p = dir.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn vault_with_links() -> (tempfile::TempDir, Vault) {
        let d = tempfile::tempdir().unwrap();
        put(
            d.path(),
            "Paint colors.md",
            "# Paint colors\nSee [[Paint colors]] too.\n",
        );
        put(
            d.path(),
            "Kitchen.md",
            "Pick from [[Paint colors]], or [[paint colors|the paints]] or [[Paint colors#Wall]] or [[Garden]].\n\
             Code: `[[Paint colors]]`\n```\n[[Paint colors]]\n```\nPath [[Home/Paint colors]]\n",
        );
        put(
            d.path(),
            "Home/Other.md",
            "[[Paint colors]] from the folder\n",
        );
        put(d.path(), "Home/Paint colors.md", "# Home paints\n");
        put(d.path(), "Garden.md", "# Garden\nNo links.\n");
        let v = Vault::open(d.path()).unwrap();
        (d, v)
    }

    #[test]
    fn links_to_the_note_are_rewritten_in_every_form_and_nothing_else() {
        let (d, mut v) = vault_with_links();
        let r = v.rename("Paint colors.md", "Wall colors").unwrap();
        assert_eq!(r.new, "Wall colors.md");
        assert!(d.path().join("Wall colors.md").exists());
        assert!(!d.path().join("Paint colors.md").exists());
        let k = fs::read_to_string(d.path().join("Kitchen.md")).unwrap();
        assert_eq!(
            k,
            "Pick from [[Wall colors]], or [[Wall colors|the paints]] or [[Wall colors#Wall]] or [[Garden]].\n\
             Code: `[[Paint colors]]`\n```\n[[Paint colors]]\n```\nPath [[Home/Paint colors]]\n"
        );
        // The note's own link follows it.
        let own = fs::read_to_string(d.path().join("Wall colors.md")).unwrap();
        assert_eq!(own, "# Wall colors\nSee [[Wall colors]] too.\n");
        // The same name in another folder is another note: its links are left alone.
        let other = fs::read_to_string(d.path().join("Home/Other.md")).unwrap();
        assert_eq!(other, "[[Wall colors]] from the folder\n");
        assert_eq!(r.edits.len(), 3);
    }

    #[test]
    fn a_first_line_that_is_the_title_follows_and_no_word_of_a_paragraph_is_lost() {
        let long = format!("{}end", "word ".repeat(30));
        let above = format!("---\npinned: true\n---\nTap\r\n\r\n{long}\r\nmore\r\n");
        let paragraph = format!("---\npinned: true\n---\n{long}\r\nmore\r\n");
        for (before, name, after) in [
            ("Call the plumber\nabout\n", "Tap", "Tap\nabout\n"),
            ("Call the plumber", "Tap: hot?", "Tap: hot?"),
            ("Call the plumber\r\nabout", "Tap", "Tap\r\nabout"),
            ("Call *Ann*\nabout\n", "Tap", "Tap\n\nCall *Ann*\nabout\n"),
            ("Call the plumber\n", "1. Tap", "# 1. Tap\n"),
            ("Call the plumber\n# Tap\n", "Shower", "Shower\n# Tap\n"),
            ("# Call\nx\n", "Tap", "# Call\nx\n"),
            ("- a\n", "Tap", "- a\n"),
            (&paragraph, "Tap", &above),
        ] {
            let d = tempfile::tempdir().unwrap();
            put(d.path(), "Untitled.md", before);
            let mut v = Vault::open(d.path()).unwrap();
            v.set_first_line_titles(true);
            let r = v.rename("Untitled.md", name).unwrap();
            let now = fs::read_to_string(d.path().join(&r.new)).unwrap();
            assert_eq!(now, after, "{before:?}");
            assert_eq!(v.undo_rename(&r).unwrap(), 0);
            let now = fs::read_to_string(d.path().join("Untitled.md")).unwrap();
            assert_eq!(now, before);
        }
    }

    #[test]
    fn the_heading_follows_only_when_it_was_the_old_name() {
        let d = tempfile::tempdir().unwrap();
        put(d.path(), "A.md", "---\npinned: true\n---\n\n# A\ntext\n");
        put(d.path(), "B.md", "# Something else\ntext\n");
        put(d.path(), "C.md", "text\n# C\n");
        put(
            d.path(),
            "D.md",
            "---\r\ntags: [x]\r\n---\r\n# D\r\ntext\r\n",
        );
        let mut v = Vault::open(d.path()).unwrap();
        let r = v.rename("A.md", "Alpha").unwrap();
        assert_eq!(
            fs::read_to_string(d.path().join("Alpha.md")).unwrap(),
            "---\npinned: true\n---\n\n# Alpha\ntext\n"
        );
        v.undo_rename(&r).unwrap();
        assert_eq!(
            fs::read_to_string(d.path().join("A.md")).unwrap(),
            "---\npinned: true\n---\n\n# A\ntext\n"
        );
        v.rename("B.md", "Beta").unwrap();
        assert_eq!(
            fs::read_to_string(d.path().join("Beta.md")).unwrap(),
            "# Something else\ntext\n"
        );
        v.rename("D.md", "Delta").unwrap();
        assert_eq!(
            fs::read_to_string(d.path().join("Delta.md")).unwrap(),
            "---\r\ntags: [x]\r\n---\r\n# Delta\r\ntext\r\n"
        );
        v.rename("C.md", "Gamma").unwrap();
        assert_eq!(
            fs::read_to_string(d.path().join("Gamma.md")).unwrap(),
            "text\n# Gamma\n"
        );
    }

    #[test]
    fn a_taken_name_changes_nothing() {
        let (d, mut v) = vault_with_links();
        let err = v.rename("Paint colors.md", "Garden").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert!(d.path().join("Paint colors.md").exists());
        let k = fs::read_to_string(d.path().join("Kitchen.md")).unwrap();
        assert!(k.starts_with("Pick from [[Paint colors]]"));
    }

    #[test]
    fn undo_puts_names_and_texts_back() {
        let (d, mut v) = vault_with_links();
        let before = fs::read_to_string(d.path().join("Kitchen.md")).unwrap();
        let r = v.rename("Paint colors.md", "Wall colors").unwrap();
        assert_eq!(v.undo_rename(&r).unwrap(), 0);
        assert!(d.path().join("Paint colors.md").exists());
        assert!(!d.path().join("Wall colors.md").exists());
        assert_eq!(
            fs::read_to_string(d.path().join("Kitchen.md")).unwrap(),
            before
        );
        assert_eq!(
            fs::read_to_string(d.path().join("Paint colors.md")).unwrap(),
            "# Paint colors\nSee [[Paint colors]] too.\n"
        );
    }

    #[test]
    fn undo_leaves_a_note_edited_since_alone() {
        let (d, mut v) = vault_with_links();
        let r = v.rename("Paint colors.md", "Wall colors").unwrap();
        put(
            d.path(),
            "Home/Other.md",
            "[[Wall colors]] and my new words\n",
        );
        assert_eq!(v.undo_rename(&r).unwrap(), 1);
        assert_eq!(
            fs::read_to_string(d.path().join("Home/Other.md")).unwrap(),
            "[[Wall colors]] and my new words\n"
        );
        assert!(d.path().join("Paint colors.md").exists());
    }
}
