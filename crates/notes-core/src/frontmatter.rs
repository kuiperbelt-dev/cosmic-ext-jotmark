//! A note file split into its frontmatter and its body.
//!
//! The frontmatter stays a list of raw lines. Reading looks at the keys this app knows and ignores
//! the rest; changing `pinned` edits only that line, so every other key, its order, comments and
//! quoting come back unchanged.

/// A note file: optional frontmatter lines (between the `---` fences) and the body after them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    /// The lines between the fences, without line endings. `None` when the file has no frontmatter.
    front: Option<Vec<String>>,
    /// Everything after the closing fence's line, as written.
    body: String,
    /// The line ending of the fences, kept when the frontmatter is written back.
    eol: &'static str,
}

impl Document {
    /// Splits file text. A file whose first line is not `---`, or whose frontmatter never closes, is all body.
    pub fn parse(text: &str) -> Document {
        let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let whole = |text: &str| Document {
            front: None,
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
                return Document {
                    front: Some(front),
                    body: rest[offset..].to_string(),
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
        let at = self
            .front_lines()
            .iter()
            .position(|l| l.strip_prefix("pinned").is_some_and(|r| r.starts_with(':')));
        match (pinned, at) {
            (true, Some(i)) => {
                if let Some(f) = self.front.as_mut() {
                    f[i] = "pinned: true".to_string();
                }
            }
            (true, None) => {
                self.front
                    .get_or_insert_with(Vec::new)
                    .push("pinned: true".to_string());
            }
            (false, Some(i)) => {
                if let Some(f) = self.front.as_mut() {
                    f.remove(i);
                    if f.is_empty() {
                        self.front = None;
                    }
                }
            }
            (false, None) => {}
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
    fn no_frontmatter_is_all_body() {
        let d = Document::parse("# Title\n\ntext\n");
        assert_eq!(d.body(), "# Title\n\ntext\n");
        assert!(d.front_lines().is_empty());
        assert!(!d.pinned());
        assert_eq!(d.render(), "# Title\n\ntext\n");
    }

    #[test]
    fn unclosed_frontmatter_is_all_body() {
        let t = "---\npinned: true\nno end\n";
        let d = Document::parse(t);
        assert_eq!(d.body(), t);
        assert!(!d.pinned());
    }

    #[test]
    fn unknown_keys_survive_a_pin_change() {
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
    }

    #[test]
    fn pinning_a_plain_note_adds_frontmatter_and_unpinning_removes_it() {
        let mut d = Document::parse("Body\n");
        d.set_pinned(true);
        assert_eq!(d.render(), "---\npinned: true\n---\nBody\n");
        assert!(Document::parse(&d.render()).pinned());
        d.set_pinned(false);
        assert_eq!(d.render(), "Body\n");
    }

    #[test]
    fn pinned_false_line_is_rewritten_not_duplicated() {
        let mut d = Document::parse("---\npinned: false\nx: 1\n---\nB\n");
        assert!(!d.pinned());
        d.set_pinned(true);
        assert_eq!(d.render(), "---\npinned: true\nx: 1\n---\nB\n");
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
    fn editor_text_gets_the_files_line_ending_back() {
        let mut d = Document::parse("a\r\nb\r\n");
        assert_eq!(d.body_lf(), "a\nb\n");
        d.set_body("a\nb\nc\n");
        assert_eq!(d.render(), "a\r\nb\r\nc\r\n");
    }

    #[test]
    fn body_edit_keeps_frontmatter() {
        let mut d = Document::parse("---\nx: 1\n---\nold\n");
        d.set_body("new\n");
        assert_eq!(d.render(), "---\nx: 1\n---\nnew\n");
    }

    #[test]
    fn tags_in_three_forms() {
        let a = Document::parse("---\ntags: [home, \"#trip\"]\n---\n");
        assert_eq!(a.tags(), vec!["home", "trip"]);
        let b = Document::parse("---\ntags: a, b\n---\n");
        assert_eq!(b.tags(), vec!["a", "b"]);
        let c = Document::parse("---\ntags:\n  - one\n  - two\nother: 1\n---\n");
        assert_eq!(c.tags(), vec!["one", "two"]);
    }

    #[test]
    fn a_key_that_only_starts_with_pinned_is_not_pinned() {
        let d = Document::parse("---\npinned_at: true\n---\n");
        assert!(!d.pinned());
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
