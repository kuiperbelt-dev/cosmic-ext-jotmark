//! One Keep note as Takeout writes it (JSON), and the Markdown it becomes.

use crate::NoteColor;
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::Value;

use super::format;
use crate::markdown;
use crate::reading::{as_text, as_text_line};
use crate::vault::file_stem_for;

#[derive(Debug, Default)]
pub(super) struct KeepNote {
    pub title: String,
    pub text: String,
    /// How the characters of `text` look, see [`format::looks`].
    looks: Vec<u8>,
    /// Checklist items: the text and whether it is ticked.
    pub items: Vec<(String, bool)>,
    pub labels: Vec<String>,
    /// Web links Keep showed under the note: address and page title.
    pub links: Vec<(String, String)>,
    /// File names next to the JSON file.
    pub attachments: Vec<String>,
    pub pinned: bool,
    pub archived: bool,
    pub trashed: bool,
    pub color: Option<NoteColor>,
    pub shared: bool,
    pub created: i64,
    pub edited: i64,
    /// The folder of the JSON file inside the export.
    pub dir: String,
}

fn str_of(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn flag(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn array<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map_or(&[], |a| a)
}

/// A tag the frontmatter list can hold: no list punctuation or line breaks, and no first character that means
/// something else in YAML, which would make the whole frontmatter unreadable for other programs.
fn tag(label: &str) -> String {
    let t: String = label
        .chars()
        .map(|c| match c {
            '[' | ']' | '{' | '}' | ',' | '"' | '\'' | '#' | ':' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    t.split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .trim_start_matches(['-', '?', '&', '*', '!', '|', '>', '%', '@', '`'])
        .to_string()
}

fn one_line(s: &str) -> String {
    s.split(['\n', '\r'])
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Keep's name for a color as the nearest here. Brown and gray are none of the eight, so their shade is taken.
fn color(keep: &str) -> Option<NoteColor> {
    Some(match keep {
        "RED" => NoteColor::Red,
        "ORANGE" => NoteColor::Orange,
        "YELLOW" => NoteColor::Yellow,
        "GREEN" => NoteColor::Green,
        "TEAL" => NoteColor::Teal,
        "BLUE" | "CERULEAN" => NoteColor::Blue,
        "PURPLE" => NoteColor::Purple,
        "PINK" => NoteColor::Pink,
        "BROWN" => NoteColor::Own([0x9c, 0x72, 0x5a]),
        "GRAY" => NoteColor::Own([0x8f, 0x93, 0x98]),
        _ => return None,
    })
}

impl KeepNote {
    /// `None` when the JSON is not a Keep note.
    pub(super) fn parse(json: &[u8], dir: &str) -> Option<KeepNote> {
        let v: Value = serde_json::from_slice(json).ok()?;
        let edited = v.get("userEditedTimestampUsec").and_then(Value::as_i64);
        let is_note = ["isPinned", "isTrashed", "isArchived"]
            .iter()
            .any(|k| v.get(k).is_some_and(Value::is_boolean));
        if !is_note || edited.is_none() {
            return None;
        }
        let mut labels: Vec<String> = Vec::new();
        for l in array(&v, "labels") {
            let t = tag(&str_of(l, "name"));
            if !t.is_empty() && !labels.contains(&t) {
                labels.push(t);
            }
        }
        let text = str_of(&v, "textContent").replace("\r\n", "\n");
        let looks = format::looks(&str_of(&v, "textContentHtml"), &text);
        Some(KeepNote {
            title: one_line(&str_of(&v, "title")),
            text,
            looks,
            items: array(&v, "listContent")
                .iter()
                .map(|i| (one_line(&str_of(i, "text")), flag(i, "isChecked")))
                .collect(),
            labels,
            links: array(&v, "annotations")
                .iter()
                .map(|a| (str_of(a, "url"), one_line(&str_of(a, "title"))))
                .filter(|(u, _)| u.starts_with("https://") || u.starts_with("http://"))
                .collect(),
            attachments: array(&v, "attachments")
                .iter()
                .map(|a| str_of(a, "filePath"))
                .filter(|p| !p.is_empty())
                .collect(),
            pinned: flag(&v, "isPinned"),
            archived: flag(&v, "isArchived"),
            trashed: flag(&v, "isTrashed"),
            color: color(&str_of(&v, "color")),
            shared: !array(&v, "sharees").is_empty(),
            created: v
                .get("createdTimestampUsec")
                .and_then(Value::as_i64)
                .unwrap_or(0),
            edited: edited.unwrap_or(0),
            dir: dir.to_string(),
        })
    }

    /// The same for the same note in a later export: its creation time, else what it holds.
    pub(super) fn identity(&self) -> String {
        if self.created > 0 {
            self.created.to_string()
        } else {
            format!("x{}", self.content_hash())
        }
    }

    /// FNV-1a over what the note holds, stable between runs and versions.
    pub(super) fn content_hash(&self) -> String {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let items = self.items.iter().map(|(t, _)| t.as_str());
        for part in [self.title.as_str(), self.text.as_str()]
            .into_iter()
            .chain(items)
        {
            for b in part.bytes().chain([0]) {
                h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
            }
        }
        format!("{h:016x}")
    }

    /// The text as Markdown that looks as the text did in Keep.
    fn text_markdown(&self) -> String {
        let lines: Vec<String> = self.text.trim_end().split('\n').map(as_text_line).collect();
        lines.join("\n")
    }

    /// The text with the bold, italic and struck words it had.
    fn text_as_formatted(&self) -> String {
        let mut looks = self.looks.as_slice();
        let lines: Vec<String> = self
            .text
            .trim_end()
            .split('\n')
            .map(|line| {
                let letters = line.chars().filter(|c| !c.is_whitespace()).count();
                let (own, rest) = looks.split_at(letters.min(looks.len()));
                looks = rest;
                format::marked(line, as_text_line(line), own)
            })
            .collect();
        lines.join("\n")
    }

    pub(super) fn file_stem(&self) -> String {
        let first = if !self.title.is_empty() {
            self.title.clone()
        } else {
            let line = markdown::preview(&self.text_markdown(), "");
            if line.is_empty() {
                self.items
                    .first()
                    .map(|(t, _)| t.clone())
                    .unwrap_or_default()
            } else {
                line
            }
        };
        let short: String = first.chars().take(60).collect();
        if !short.trim().is_empty() {
            return file_stem_for(&short);
        }
        match time(self.created).or_else(|| time(self.edited)) {
            Some(t) => format!("Keep note {}", t.format("%Y-%m-%d")),
            None => "Keep note".to_string(),
        }
    }

    /// The file's text. `embeds` are the lines that show the attachments, in order.
    pub(super) fn markdown(&self, identity: &str, embeds: &[String]) -> String {
        let mut front = vec![format!("keep: {identity}")];
        if let Some(t) = time(self.created) {
            front.push(format!("created: {}", iso(t)));
        }
        if let Some(t) = time(self.edited) {
            front.push(format!("modified: {}", iso(t)));
        }
        if self.pinned {
            front.push("pinned: true".to_string());
        }
        if !self.labels.is_empty() {
            front.push(format!("tags: [{}]", self.labels.join(", ")));
        }
        if let Some(color) = self.color {
            front.push(color.front_line());
        }
        let mut blocks: Vec<String> = Vec::new();
        if !self.title.is_empty() {
            blocks.push(format!("# {}", as_text(&self.title)));
        }
        let text = self.text_as_formatted();
        if !text.is_empty() {
            blocks.push(text);
        }
        if !self.items.is_empty() {
            let lines: Vec<String> = self
                .items
                .iter()
                .map(|(t, done)| format!("- [{}] {}", if *done { 'x' } else { ' ' }, as_text(t)))
                .collect();
            blocks.push(lines.join("\n"));
        }
        // A link already written in the text is not added again.
        let links: Vec<String> = self
            .links
            .iter()
            .filter(|(u, _)| !self.text.contains(u.as_str()))
            .map(|(u, t)| {
                let name = t.replace(['[', ']', '\\'], "");
                let name = if name.is_empty() {
                    u.clone()
                } else {
                    as_text(&name)
                };
                let address = u.replace(' ', "%20").replace('(', "%28");
                format!("[{name}]({})", address.replace(')', "%29"))
            })
            .collect();
        if !links.is_empty() {
            blocks.push(links.join("\n"));
        }
        if !embeds.is_empty() {
            blocks.push(embeds.join("\n"));
        }
        let mut out = format!("---\n{}\n---\n", front.join("\n"));
        if !blocks.is_empty() {
            out.push_str(&blocks.join("\n\n"));
            out.push('\n');
        }
        out
    }
}

/// The time of a Takeout timestamp in microseconds, when it is one.
pub(super) fn time(usec: i64) -> Option<DateTime<Utc>> {
    (usec > 0)
        .then(|| DateTime::from_timestamp_micros(usec))
        .flatten()
}

fn iso(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Secs, true)
}
