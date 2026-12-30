//! A note file split into its frontmatter and its body.
//!
//! The frontmatter stays a list of raw lines. Reading looks at the keys this app knows and ignores
//! the rest; changing `pinned` or `color` edits only that line, so every other key, its order, comments and
//! quoting come back unchanged.

use crate::NoteColor;

/// Whether the lines between two fences are frontmatter, and not text between two rules: each is blank, a comment,
/// indented, an item of the list under a key, or a key, and the first that says something is a key. Two fences with
/// nothing between them are frontmatter too.
fn looks_like_front(lines: &[String]) -> bool {
    let mut seen_key = false;
    // Whether a list item may stand here: under a key with nothing behind it, or under another item.
    let mut list = false;
    for line in lines {
        if line.trim().is_empty() || line.starts_with('#') {
        } else if let Some(value) = after_key(line) {
            seen_key = true;
            list = value.trim().is_empty() || value.trim_start().starts_with('#');
        } else if !seen_key
            || !(line.starts_with([' ', '\t']) || list && (line == "-" || line.starts_with("- ")))
        {
            return false;
        }
    }
    seen_key || lines.is_empty()
}

/// What follows the `key:` that a line begins with. A colon ends a key only before a space or the end of the line, so
/// a web address or a clock time is none.
fn after_key(line: &str) -> Option<&str> {
    const NO_START: &[char] = &[
        ' ', '\t', '-', '#', '*', '&', '!', '|', '>', '%', '@', '`', '[', ']', '{', '}', ',', ':',
    ];
    let (key, value) = line.char_indices().find_map(|(i, c)| {
        let value = &line[i + c.len_utf8()..];
        (c == ':' && (value.is_empty() || value.starts_with([' ', '\t'])))
            .then(|| (&line[..i], value))
    })?;
    (!key.is_empty() && !key.starts_with(NO_START) && !key.contains("://")).then_some(value)
}

/// A note file: optional frontmatter lines (between the `---` fences) and the body after them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    /// The lines between the fences, without line endings. `None` when the file has no frontmatter.
    front: Option<Vec<String>>,
    /// The lines as they were read, and their text with the fences: what is not changed is written back as it was.
    read: Option<(Vec<String>, String)>,
    /// Everything after the closing fence's line, as written.
    body: String,
    /// The line ending of the fences, kept when the frontmatter is written back.
    eol: &'static str,
}

/// The text up to the end of the frontmatter, and the body after it.
pub(crate) fn split(text: &str) -> (&str, &str) {
    text.split_at(text.len() - Document::parse(text).body.len())
}

impl Document {
    /// Splits file text. A file whose first line is not `---`, whose frontmatter never closes, or where the lines up
    /// to the next `---` are not frontmatter, is all body.
    pub fn parse(text: &str) -> Document {
        let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let whole = |text: &str| Document {
            front: None,
            read: None,
            body: text.to_string(),
            eol,
        };
        let Some(rest) = text
            .strip_prefix("---\r\n")
            .or_else(|| text.strip_prefix("---\n"))
        else {
            return whole(text);
        };
        let mut front = Vec::new();
        let mut offset = 0;
        for line in rest.split_inclusive('\n') {
            let bare = line.trim_end_matches(['\n', '\r']);
            offset += line.len();
            if bare == "---" || bare == "..." {
                if !looks_like_front(&front) {
                    break;
                }
                let body = &rest[offset..];
                let written = text[..text.len() - body.len()].to_string();
                return Document {
                    read: Some((front.clone(), written)),
                    front: Some(front),
                    body: body.to_string(),
                    eol,
                };
            }
            front.push(bare.to_string());
        }
        whole(text)
    }

    /// The file text: fences, frontmatter lines and body.
    pub fn render(&self) -> String {
        let mut out = String::new();
        if let Some(front) = &self.front {
            if let Some((_, written)) = self.read.as_ref().filter(|(read, _)| read == front) {
                out.push_str(written);
                if !out.ends_with('\n') {
                    out.push_str(self.eol);
                }
                out.push_str(&self.body);
                return out;
            }
            out.push_str("---");
            out.push_str(self.eol);
            for line in front {
                out.push_str(line);
                out.push_str(self.eol);
            }
            out.push_str("---");
            out.push_str(self.eol);
        }
        out.push_str(&self.body);
        out
    }

    pub fn body(&self) -> &str {
        &self.body
    }

    /// The body with `\n` line endings, as an editor wants it.
    pub fn body_lf(&self) -> String {
        self.body.replace("\r\n", "\n")
    }

    /// Replaces the body with editor text (`\n` endings); the file's own line ending is restored.
    pub fn set_body(&mut self, body: &str) {
        let lf = body.replace("\r\n", "\n");
        self.body = if self.eol == "\r\n" {
            lf.replace('\n', "\r\n")
        } else {
            lf
        };
    }

    /// Replaces the body with text that has the line endings it is to have in the file.
    pub fn set_body_as_is(&mut self, body: String) {
        self.body = body;
    }

    /// The line ending of the file.
    pub fn line_ending(&self) -> &'static str {
        self.eol
    }

    /// The raw frontmatter lines.
    pub fn front_lines(&self) -> &[String] {
        self.front.as_deref().unwrap_or(&[])
    }

    /// The frontmatter as it stands, to put back with `set_front`.
    pub fn front(&self) -> Option<Vec<String>> {
        self.front.clone()
    }

    pub fn set_front(&mut self, front: Option<Vec<String>>) {
        self.front = front;
    }

    /// The text after `key:` on a top-level line, trimmed, with an inline comment left in.
    fn scalar(&self, key: &str) -> Option<&str> {
        self.front_lines().iter().find_map(|l| {
            let rest = l.strip_prefix(key)?.strip_prefix(':')?;
            Some(rest.trim())
        })
    }

    pub fn pinned(&self) -> bool {
        self.scalar("pinned")
            .map(|v| {
                let v = v
                    .split('#')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .trim_matches(['"', '\'']);
                matches!(v.to_ascii_lowercase().as_str(), "true" | "yes" | "on")
            })
            .unwrap_or(false)
    }

    /// Sets or clears `pinned`. Unpinning removes the line, so a note never pinned has no `pinned` key.
    pub fn set_pinned(&mut self, pinned: bool) {
        self.set_line("pinned", pinned.then(|| "pinned: true".to_string()));
    }

    /// The `color` key: a name, or `"#rrggbb"`, which YAML wants in quotes.
    pub fn color(&self) -> Option<NoteColor> {
        let v = self.scalar("color")?;
        let quote = v.chars().next().filter(|c| matches!(c, '"' | '\''));
        let text = match quote {
            Some(q) => v[1..].split(q).next(),
            None => v.split_whitespace().next(),
        };
        NoteColor::read(text?)
    }

    pub fn set_color(&mut self, color: Option<NoteColor>) {
        self.set_line("color", color.map(NoteColor::front_line));
    }

    /// Puts `new` in place of the top-level line of `key`, or after the others when there is none. `None` takes the
    /// line out, and the frontmatter when nothing else is left.
    fn set_line(&mut self, key: &str, new: Option<String>) {
        let at = self
            .front_lines()
            .iter()
            .position(|l| l.strip_prefix(key).is_some_and(|r| r.starts_with(':')));
        if at.is_none() && new.is_none() {
            return;
        }
        let front = self.front.get_or_insert_with(Vec::new);
        match (at, new) {
            (Some(i), Some(line)) => front[i] = line,
            (Some(i), None) => {
                front.remove(i);
            }
            (None, Some(line)) => front.push(line),
            (None, None) => {}
        }
        if front.is_empty() {
            self.front = None;
        }
    }

    /// The `tags` key as a list: `tags: [a, b]`, `tags: a, b`, or a block of `- a` lines. A leading `#` is dropped.
    pub fn tags(&self) -> Vec<String> {
        let lines = self.front_lines();
        let Some(i) = lines
            .iter()
            .position(|l| l.strip_prefix("tags").is_some_and(|r| r.starts_with(':')))
        else {
            return Vec::new();
        };
        let inline = lines[i]["tags:".len()..].trim();
        let mut raw: Vec<&str> = Vec::new();
        if inline.is_empty() {
            for l in &lines[i + 1..] {
                match l.trim_start().strip_prefix("- ") {
                    Some(item) if l.starts_with([' ', '-']) => raw.push(item),
                    _ => break,
                }
            }
        } else {
            let inner = inline
                .strip_prefix('[')
                .map(|s| s.strip_suffix(']').unwrap_or(s))
                .unwrap_or(inline);
            raw.extend(inner.split(','));
        }
        raw.into_iter()
            .map(|t| t.trim().trim_matches(['"', '\'']).trim_start_matches('#'))
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .collect()
    }

    /// Writes the `tags` key as `tags: [a, b]`, replacing any form it had (a block list loses its `- ` lines).
    /// An empty list removes the key, and the frontmatter when nothing else is left.
    pub fn set_tags(&mut self, tags: &[String]) {
        let lines = self.front_lines();
        let at = lines
            .iter()
            .position(|l| l.strip_prefix("tags").is_some_and(|r| r.starts_with(':')));
        let mut end = at.map(|i| i + 1);
        if let (Some(i), Some(e)) = (at, end.as_mut())
            && lines[i]["tags:".len()..].trim().is_empty()
        {
            while lines
                .get(*e)
                .is_some_and(|l| l.starts_with([' ', '-']) && l.trim_start().starts_with('-'))
            {
                *e += 1;
            }
        }
        let new = (!tags.is_empty()).then(|| format!("tags: [{}]", tags.join(", ")));
        let front = self.front.get_or_insert_with(Vec::new);
        match (at, end, new) {
            (Some(i), Some(e), Some(n)) => {
                front.splice(i..e, [n]);
            }
            (Some(i), Some(e), None) => {
                front.drain(i..e);
            }
            (None, _, Some(n)) => front.push(n),
            _ => {}
        }
        if front.is_empty() {
            self.front = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unclosed_frontmatter_is_all_body() {
        let t = "---\npinned: true\nno end\n";
        let d = Document::parse(t);
        assert_eq!(d.body(), t);
        assert!(!d.pinned());
    }

    #[test]
    fn text_between_two_rules_is_body() {
        for t in [
            "---\nSome words\n---\nmore\n",
            "---\n\nSome words\n\n---\n",
            "---\n# A heading\n---\n",
            "---\n\n---\n",
            "---\n- milk\n- eggs\n---\n",
            "---\n10:30 call\n---\n",
            "---\nhttps://example.org/a: here\n---\n",
            "---\n**Note**: read\n---\n",
            "---\ndue: today\nand some words\n---\n",
            "---\nnote: buy\n- milk\n---\n",
            "---\r\nSome words\r\n---\r\n",
        ] {
            let d = Document::parse(t);
            assert_eq!(d.body(), t, "{t:?}");
            assert!(d.front_lines().is_empty(), "{t:?}");
            assert_eq!(d.render(), t);
        }
    }

    #[test]
    fn unknown_keys_survive_a_change_of_pin_or_color() {
        let t = "---\naliases: [one, \"two\"]\n# a comment\ncreated:   2026-12-01T10:00:00\ncustom:\n  nested: 1\n---\nBody\n";
        let mut d = Document::parse(t);
        assert!(!d.pinned());
        d.set_pinned(true);
        assert_eq!(
            d.render(),
            "---\naliases: [one, \"two\"]\n# a comment\ncreated:   2026-12-01T10:00:00\ncustom:\n  nested: 1\npinned: true\n---\nBody\n"
        );
        d.set_pinned(false);
        assert_eq!(d.render(), t);
        // Without quotes, YAML takes the shade for a comment.
        d.set_color(Some(NoteColor::Own([0x8a, 0x5c, 0x0f])));
        assert!(d.render().contains("\ncolor: \"#8a5c0f\"\n---\n"));
        assert_eq!(d.color(), Some(NoteColor::Own([0x8a, 0x5c, 0x0f])));
        d.set_color(None);
        assert_eq!(d.render(), t);
    }

    #[test]
    fn crlf_files_keep_their_line_endings() {
        let t = "---\r\nx: 1\r\n---\r\nBody\r\n";
        let mut d = Document::parse(t);
        assert_eq!(d.render(), t);
        d.set_pinned(true);
        assert_eq!(d.render(), "---\r\nx: 1\r\npinned: true\r\n---\r\nBody\r\n");
    }

    #[test]
    fn body_edit_keeps_frontmatter() {
        let mut d = Document::parse("---\nx: 1\n---\nold\n");
        d.set_body("new\n");
        assert_eq!(d.render(), "---\nx: 1\n---\nnew\n");
    }

    #[test]
    fn set_tags_replaces_every_form_and_keeps_other_keys() {
        let mut a = Document::parse("---\nwhat: 1\ntags:\n  - one\n  - two\nother: 2\n---\nbody\n");
        a.set_tags(&["x".into(), "y z".into()]);
        assert_eq!(
            a.render(),
            "---\nwhat: 1\ntags: [x, y z]\nother: 2\n---\nbody\n"
        );
        let mut b = Document::parse("---\ntags: [a]\n---\nbody\n");
        b.set_tags(&[]);
        assert_eq!(b.render(), "body\n");
        let mut c = Document::parse("plain\n");
        c.set_tags(&["new".into()]);
        assert_eq!(c.render(), "---\ntags: [new]\n---\nplain\n");
        c.set_tags(&["new".into(), "two".into()]);
        assert_eq!(c.tags(), vec!["new", "two"]);
    }
}
