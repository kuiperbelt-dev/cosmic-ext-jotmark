//! Renaming a note: the file moves and every `[[link]]` that named it is rewritten, with an undo.

use std::fs;
use std::io;

use crate::vault::{Vault, file_stem_for, folder_of, join_rel, write_atomic};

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
/// and puts back what it returns. `None` when nothing changed.
pub fn rewrite_links(text: &str, mut map: impl FnMut(&str) -> Option<String>) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut changed = false;
    let mut fenced = false;
    for line in text.split_inclusive('\n') {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            fenced = !fenced;
            out.push_str(line);
            continue;
        }
        if fenced {
            out.push_str(line);
            continue;
        }
        rewrite_line(line, &mut map, &mut out, &mut changed);
    }
    changed.then_some(out)
}

fn rewrite_line(
    line: &str,
    map: &mut impl FnMut(&str) -> Option<String>,
    out: &mut String,
    changed: &mut bool,
) {
    let mut rest = line;
    let mut in_code = false;
    while let Some(i) = rest.find(['`', '[']) {
        out.push_str(&rest[..i]);
        let at = &rest[i..];
        if let Some(after) = at.strip_prefix('`') {
            in_code = !in_code;
            out.push('`');
            rest = after;
            continue;
        }
        if !in_code
            && out.ends_with('!')
            && !at.starts_with("[[")
            && let Some((alt, path, len)) = markdown_picture(at)
        {
            match map(&path) {
                Some(new) => {
                    *changed = true;
                    out.push_str(&format!("[{alt}]({})", new.replace(' ', "%20")));
                }
                None => out.push_str(&at[..len]),
            }
            rest = &at[len..];
            continue;
        }
        let close = at
            .strip_prefix("[[")
            .filter(|_| !in_code)
            .and_then(|r| r.find("]]").filter(|c| !r[..*c].contains(['[', '\n'])));
        let Some(c) = close else {
            out.push('[');
            rest = &at[1..];
            continue;
        };
        let inner = &at[2..2 + c];
        let split = inner.find(['|', '#']).unwrap_or(inner.len());
        let (target, suffix) = inner.split_at(split);
        match map(target.trim()) {
            Some(new) => {
                *changed = true;
                out.push_str(&format!("[[{new}{suffix}]]"));
            }
            None => out.push_str(&at[..c + 4]),
        }
        rest = &at[c + 4..];
    }
    out.push_str(rest);
}

/// `[alt](path)` at the start of `at`, after a `!`: the alt text, the path as a file name, and the length
/// taken. A web address is not one.
fn markdown_picture(at: &str) -> Option<(&str, String, usize)> {
    let mid = at.find("](")?;
    let alt = &at[1..mid];
    let end = mid + 2 + at[mid + 2..].find(')')?;
    let path = &at[mid + 2..end];
    if alt.contains(['[', ']']) || path.contains("://") {
        return None;
    }
    let path = path.trim().trim_matches(['<', '>']).replace("%20", " ");
    Some((alt, path, end + 1))
}

/// The text with its first `# Heading` renamed when that heading is exactly `old`. `None` otherwise.
fn retitle(text: &str, old: &str, new: &str) -> Option<String> {
    let doc = crate::frontmatter::Document::parse(text);
    let body = doc.body().to_string();
    let want = format!("# {old}");
    let mut at = 0;
    for line in body.split_inclusive('\n') {
        let t = line.trim_end_matches(['\n', '\r']);
        if t.trim_start().starts_with("# ") || t == "#" {
            if t.trim_end() != want {
                return None;
            }
            let tail = &line[t.len()..];
            let mut d = doc;
            d.set_body(&format!(
                "{}# {new}{tail}{}",
                &body[..at],
                &body[at + line.len()..]
            ));
            return Some(d.render());
        }
        at += line.len();
    }
    None
}

impl Vault {
    /// Gives the note a new file name (`name` is cleaned the way a title is) and rewrites the links to it in
    /// every note. A first heading that still reads as the old name follows it. A name that is already taken is an
    /// `AlreadyExists` error and nothing changes.
    pub fn rename(&mut self, rel: &str, name: &str) -> io::Result<Rename> {
        let stem = file_stem_for(name.trim().trim_end_matches(".md"));
        let new = join_rel(folder_of(rel), &format!("{stem}.md"));
        if new == rel {
            return Ok(Rename {
                old: rel.to_string(),
                new,
                edits: Vec::new(),
            });
        }
        // Held from the check to the last rewrite, so sync cannot write the new name or a linking
        // note in between.
        let _lock = crate::vault::write_lock();
        if self.abs(&new).exists() {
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
                retitle(cur, old_stem, &stem).or(after)
            } else {
                after
            };
            if let Some(after) = after {
                let at = if n == rel { new.clone() } else { n };
                edits.push(LinkEdit {
                    rel: at,
                    before,
                    after,
                });
            }
        }
        self.shift(rel, &new)?;
        for e in &edits {
            write_atomic(&self.abs(&e.rel), &e.after)?;
            self.base.set(&e.rel, &e.after);
            self.index_file(&e.rel);
        }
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
        if self.abs(&r.old).exists() {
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
        self.shift(&r.new, &r.old)?;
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
    fn a_link_by_path_keeps_the_path() {
        let (d, mut v) = vault_with_links();
        v.rename("Home/Paint colors.md", "Home paints").unwrap();
        let k = fs::read_to_string(d.path().join("Kitchen.md")).unwrap();
        assert!(k.contains("Path [[Home/Home paints]]"), "{k}");
        // A bare name resolves to the note at the top level first, so that link was never to the Home note.
        let other = fs::read_to_string(d.path().join("Home/Other.md")).unwrap();
        assert_eq!(other, "[[Paint colors]] from the folder\n");
    }

    #[test]
    fn the_index_follows_the_rename() {
        let (_d, mut v) = vault_with_links();
        v.rename("Paint colors.md", "Wall colors").unwrap();
        assert!(v.note("Wall colors.md").is_some());
        assert!(v.note("Paint colors.md").is_none());
        assert_eq!(
            v.resolve_link("Wall colors", "Kitchen.md").as_deref(),
            Some("Wall colors.md")
        );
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
    fn the_same_name_is_no_change() {
        let (_d, mut v) = vault_with_links();
        let r = v.rename("Paint colors.md", "Paint colors.md").unwrap();
        assert_eq!(
            (r.old.as_str(), r.new.as_str()),
            ("Paint colors.md", "Paint colors.md")
        );
        assert!(r.edits.is_empty());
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

    #[test]
    fn rewrite_keeps_text_without_links_and_odd_brackets() {
        assert_eq!(rewrite_links("a [b] [[c\nd]] [[x]]", |_| None), None);
        let out = rewrite_links("a [b] [[x]]", |t| Some(format!("{t}2"))).unwrap();
        assert_eq!(out, "a [b] [[x2]]");
    }
}
