//! Making links, changing them and taking them off.

use std::ops::Range;

use crate::command::{Command, text_parts, word_around};
use crate::document::Document;
use crate::history::Run;
use crate::inline::{CODE, Letter, Letters};
use crate::lines::Pos;
use crate::pieces::{Link, Piece, PieceKind, pieces, title};
use crate::read::LineKind;

/// A link as an app shows it in two fields, to be handed back to [`Document::set_link`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditLink {
    /// The text that is shown.
    pub label: String,
    /// Where it leads: an address, or the name of a note with the `#heading` in it.
    pub address: String,
    pub kind: EditKind,
    /// Its place, with its hidden characters.
    pub from: Pos,
    pub to: Pos,
    /// The line it is in, which has another id once it was changed.
    id: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditKind {
    Web,
    Note,
    /// There is no link yet; it is to be made at the caret or on the selected words.
    New,
}

/// An address as it stands in the brackets of a link: without spaces and brackets, which would end it, and without `|`,
/// which would end the cell of a table.
pub(crate) fn written_address(address: &str) -> String {
    let mut out = String::with_capacity(address.len());
    for c in address.trim().chars() {
        match c {
            '(' => out.push_str("%28"),
            ')' => out.push_str("%29"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            '\\' => out.push_str("%5C"),
            '|' => out.push_str("%7C"),
            c if c.is_whitespace() || c.is_control() => out.push_str("%20"),
            c if turns_direction(c) => {
                let mut bytes = [0; 4];
                for b in c.encode_utf8(&mut bytes).bytes() {
                    out.push_str(&format!("%{b:02X}"));
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// Whether a character that is not seen makes the letters after it run the other way, so that a text or an address reads
/// as another one.
pub(crate) fn turns_direction(c: char) -> bool {
    matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Endings of names that are files and not places on the web, though some of them are countries too.
const FILES: [&str; 40] = [
    "7z", "avif", "bmp", "conf", "css", "csv", "doc", "docx", "epub", "gif", "gz", "heic", "htm",
    "html", "ini", "jpeg", "jpg", "js", "json", "log", "md", "mp3", "mp4", "odp", "ods", "odt",
    "pdf", "png", "ppt", "pptx", "py", "rs", "rtf", "sh", "svg", "txt", "webp", "xls", "xlsx",
    "zip",
];

/// An address as someone types it, with `https://` before one that begins with the name of a site and `mailto:` before
/// one of a mailbox. Everything else stays: what has a scheme, the name of a file, a path.
fn with_scheme(address: &str) -> String {
    let address = address.trim();
    let site = |host: &str| {
        let mut parts = host.split('.');
        let part = |p: &str| {
            !p.is_empty()
                && p.chars().all(|c| c.is_alphanumeric() || c == '-')
                && !p.starts_with('-')
        };
        let last = host.rsplit('.').next().unwrap_or("");
        parts.all(part)
            && host.contains('.')
            && last.chars().count() >= 2
            && last.chars().all(char::is_alphabetic)
    };
    let end = address.find(['/', '?', '#']).unwrap_or(address.len());
    let (host, rest) = address.split_at(end);
    let name = match host.split_once(':') {
        Some((name, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    };
    let last = host.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let file = rest.is_empty() && FILES.contains(&last.as_str()) && !host.starts_with("www.");
    if let Some((who, at)) = address.split_once('@')
        && !who.is_empty()
        && !who.contains([':', '/', ' '])
        && site(at)
    {
        format!("mailto:{address}")
    } else if site(name) && !file {
        format!("https://{address}")
    } else {
        address.to_string()
    }
}

impl Document {
    /// The words that a link command is for: the selection without spaces at its ends, or the word around the caret. It
    /// may be empty.
    fn words_to_link(&self) -> Option<(usize, Range<usize>, Range<usize>)> {
        let line = self.caret.line;
        let text = self.lines()[line].text();
        let Some((a, b)) = self.selection() else {
            let (part, _) = self.part_at_caret()?;
            let word = word_around(text, &part, self.caret.col);
            return Some((line, part, word.unwrap_or(self.caret.col..self.caret.col)));
        };
        if a.line != b.line {
            return None;
        }
        let holds = |r: &Range<usize>| r.start <= a.col && b.col <= r.end;
        let part = text_parts(&self.lines()[line]).into_iter().find(holds)?;
        let chosen = &text[a.col..b.col];
        let from = b.col - chosen.trim_start().len();
        let to = (a.col + chosen.trim_end().len()).max(from);
        Some((line, part, from..to))
    }

    pub(crate) fn in_web_link(&self) -> bool {
        matches!(self.link_around(self.caret), Some((r, Link::Web(_)))
            if self.lines()[self.caret.line].text()[r.start..].starts_with('['))
    }

    pub(crate) fn can_link(&self) -> bool {
        fn in_the_way(all: &[Piece], r: &Range<usize>) -> bool {
            all.iter()
                .filter(|p| p.all().start < r.end && r.start < p.all().end)
                .any(|p| match p.kind {
                    PieceKind::Note | PieceKind::Tag | PieceKind::Address => true,
                    PieceKind::Code => r.start > p.text.start || r.end < p.text.end,
                    _ => in_the_way(&p.inside, r),
                })
        }
        let Some((line, part, r)) = self.words_to_link() else {
            return false;
        };
        let found = pieces(self.lines()[line].text(), part, self.syntax());
        // A place within a piece is a range too.
        let r = if r.is_empty() {
            r.start.saturating_sub(1)..r.end + 1
        } else {
            r
        };
        !in_the_way(&found, &r)
    }

    /// Takes the links off that all of the selection, or the caret, is in. A new one needs an address, which the app asks
    /// for: see [`link_to_edit`](Self::link_to_edit).
    pub(crate) fn toggle_link(&mut self) {
        if self.formats().is_on(Command::Link) {
            self.unlink();
        }
    }

    /// Leaves the words of the selected links, or of the link that the caret is in.
    fn unlink(&mut self) {
        let caret = self.caret;
        if self.selection().is_some() {
            return self.rewrite_selection(false, &|l| l.link = None);
        }
        let (Some((part, _)), Some((all, _))) = (self.part_at_caret(), self.link_around(caret))
        else {
            return;
        };
        if let Some(new) = self.rewrite(caret.line, &part, all, &|l| l.link = None) {
            let place = Pos::new(caret.line, new.end(caret.col));
            self.take(vec![(caret.line, new)], None, place);
        }
    }

    /// The link that the caret or all of the selection is in, or else a new one for the selected words. `None` where there
    /// can be none, and for a link to a note in a table, where its own words cannot be written: `|` ends the cell.
    pub fn link_to_edit(&self) -> Option<EditLink> {
        let line = self.caret.line;
        let make = |r: Range<usize>, label: String, address: String, kind| EditLink {
            label,
            address,
            kind,
            from: Pos::new(line, r.start),
            to: Pos::new(line, r.end),
            id: self.lines()[line].id(),
        };
        let text = self.lines()[line].text();
        if let Some(p) = self.link_at_selection() {
            let (address, kind) = match p.link(text)? {
                Link::Web(a) => (a, EditKind::Web),
                Link::Note(_) if self.in_table(line) => return None,
                // With its `#heading`, which would be lost otherwise.
                Link::Note(_) => (p.target(text).trim().to_string(), EditKind::Note),
                Link::Tag(_) => return None,
            };
            return Some(make(p.all(), self.label(text, p.all()), address, kind));
        }
        let (_, _, r) = self.words_to_link().filter(|_| self.can_link())?;
        let label = self.label(text, r.clone());
        Some(make(r, label, String::new(), EditKind::New))
    }

    fn in_table(&self, line: usize) -> bool {
        matches!(
            self.lines()[line].kind(),
            LineKind::TableHead | LineKind::TableRow
        )
    }

    /// The link that holds the caret or the selection, in a cell of a table too.
    fn link_at_selection(&self) -> Option<Piece> {
        fn find(line: &str, all: Vec<Piece>, a: usize, b: usize) -> Option<Piece> {
            let holds = |p: &Piece| {
                let all = p.all();
                all.start <= a && b <= all.end && (a < all.end || a == p.text.end)
            };
            all.into_iter().filter(holds).find_map(|p| {
                if p.link(line).is_some() {
                    return Some(p);
                }
                find(line, p.inside, a, b)
            })
        }
        let (a, b) = self.selection().unwrap_or((self.caret, self.caret));
        let (_, found) = self.part_at_caret()?;
        let text = self.lines()[a.line].text();
        (a.line == b.line).then(|| find(text, found, a.col, b.col))?
    }

    /// The visible text of a part of a line.
    fn label(&self, line: &str, r: Range<usize>) -> String {
        let found = pieces(line, r.clone(), self.syntax());
        match found.first() {
            Some(p) if p.kind == PieceKind::Note && p.all() == r => {
                line[p.text.clone()].to_string()
            }
            _ => {
                let letters = Letters::read(line, r, self.syntax());
                letters.all.iter().map(Letter::shown).collect()
            }
        }
    }

    /// Gives a link from [`link_to_edit`](Self::link_to_edit) another label and address, one undo step. Of what is the
    /// same as it was not a byte is changed. Without an address the label stays as text, and without a label the address
    /// is shown. The name of a site gets `https://` before it.
    ///
    /// True when the text says now what was asked for. False when the line was changed since or no Markdown can say it
    /// there; then nothing is done, and the app should tell so and keep what was typed.
    pub fn set_link(&mut self, link: &EditLink, label: &str, address: &str) -> bool {
        let Some(line) = self.line_with_id(link.id) else {
            return false;
        };
        let one_line = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
        let (new_label, new_address) = (one_line(label), address.trim());
        let same_label = new_label == one_line(&link.label);
        let same_address = new_address == link.address.trim();
        if same_label && same_address {
            return true;
        }
        let r = link.from.col..link.to.col;
        if link.kind == EditKind::Note {
            let new = note_link(new_label.trim(), one_line(address).trim());
            let start = self.offset(Pos::new(line, 0));
            self.change(start + r.start..start + r.end, &new, Run::Alone, None);
            self.end_undo_run();
            return true;
        }
        let text = self.lines()[line].text();
        let holds = |p: &Range<usize>| p.start <= r.start && r.end <= p.end;
        let part = text_parts(&self.lines()[line]).into_iter().find(holds);
        let Some(part) = part else { return false };
        // As the address stands in the text, if it is one with words of its own.
        let own = pieces(text, r.clone(), self.syntax());
        let own = own
            .first()
            .filter(|p| p.kind == PieceKind::Web && p.all() == r);
        let own = own.map(|p| &text[p.close.start + 2..p.close.end - 1]);
        let address = if same_address {
            new_address.to_string()
        } else {
            with_scheme(new_address)
        };
        let written = match own {
            Some(own) if same_address => own.to_string(),
            own => written_address(&address) + own.map_or("", title),
        };
        let same_label = same_label && !new_label.is_empty();
        let label = if new_label.is_empty() {
            &address
        } else {
            &new_label
        };
        // The address says itself where it leads.
        let bare = *label == address
            && {
                let found = pieces(&address, 0..address.len(), self.syntax());
                matches!(&found[..], [p] if p.kind == PieceKind::Address && p.all() == (0..address.len()))
            };
        let new = self.rewrite_with(line, &part, &r, |letters| {
            let all = &mut letters.all;
            let from = all.partition_point(|l| l.source.end <= r.start);
            let to = all.partition_point(|l| l.source.start < r.end);
            letters.links.push(written.clone());
            let to_it = (!bare && !address.is_empty()).then_some(letters.links.len() - 1);
            if same_label && !bare && link.address != link.label {
                all[from..to].iter_mut().for_each(|l| l.link = to_it);
            } else {
                let looks = all[from..to].iter().map(|l| l.looks).reduce(|a, b| a & b);
                let looks = looks.unwrap_or(0) & if bare { !CODE } else { u8::MAX };
                let new = label.chars().map(|c| Letter::new(c, looks, to_it));
                all.splice(from..to, new);
            }
        });
        let Some(new) = new else { return false };
        let start = self.offset(Pos::new(line, 0));
        let (from, to) = (start + new.gone.start, start + new.gone.end);
        let end = new.gone.start + new.new.len();
        // Behind the link, where typing goes on.
        let after = new.end_of(label.len(), r.start).min(end);
        self.change(from..to, &new.new, Run::Alone, None);
        let mut caret = Pos::new(line, after);
        if let Some((all, _)) = self.link_around(caret) {
            caret.col = all.end;
        }
        self.move_to(caret);
        true
    }
}

/// `[[Name]]` or `[[Name|label]]`, without the signs that would end it. Space around the words stays.
pub(crate) fn note_link(label: &str, name: &str) -> String {
    let label = label.replace(['[', ']'], "");
    let name = name.replace(['[', ']', '|'], "");
    match (label.trim().is_empty(), name.trim().is_empty()) {
        (_, true) => label,
        (true, _) => format!("[[{name}]]"),
        _ if label == name => format!("[[{name}]]"),
        _ => format!("[[{name}|{label}]]"),
    }
}
