//! What is copied, in the ways that programs ask for it: the Markdown itself, HTML, and text without marks.

use std::ops::Range;

use crate::document::Document;
use crate::inline::{BOLD, CODE, HIGHLIGHT, ITALIC, Kind, Letters, Looks, STRUCK};
use crate::pieces::{Link, PieceKind, pieces};
use crate::read::{Align, Facts, Item, LineKind, Syntax, alignments, cells};

/// A selection as it goes to the clipboard.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Clip {
    pub markdown: String,
    pub html: String,
    /// As a person would type it into a program that knows no formatting: no marks, a link's address in brackets behind
    /// its words, tabs between the cells of a table.
    pub plain: String,
}

impl Clip {
    /// The same with the Markdown as the plain text, for a command such as "Copy as Markdown". There is no HTML, so
    /// that every program takes the text as it is written.
    pub fn as_source(self) -> Self {
        Clip {
            html: String::new(),
            plain: self.markdown.clone(),
            markdown: self.markdown,
        }
    }
}

/// A line of what was copied, with what it is in the document.
struct Copied {
    text: String,
    kind: LineKind,
    prefix: usize,
}

impl Document {
    /// The selection for the clipboard. Its Markdown is what [`copy`](Document::copy) gives.
    pub fn clip(&self) -> Option<Clip> {
        if let Some(cell) = self.open_cell() {
            return cell.inner.clip();
        }
        let markdown = self.copy()?;
        let first = self.selection()?.0.line;
        let texts: Vec<&str> = markdown
            .split('\n')
            .map(|l| l.trim_end_matches('\r'))
            .collect();
        let alone = texts.len() == 1;
        let lines: Vec<Copied> = texts
            .iter()
            .enumerate()
            .map(|(i, text)| self.copied(first + i, text, alone))
            .collect();
        Some(Clip {
            html: html(&lines, self.syntax()),
            plain: plain(&lines, self.syntax()),
            markdown,
        })
    }

    /// A line in a block of code or a table is one by the lines around it. The others may be there in part, and then
    /// are what is left of them.
    fn copied(&self, line: usize, text: &str, alone: bool) -> Copied {
        let there = self.line(line).map_or(LineKind::Text, |l| l.kind());
        let facts = Facts::of(text, self.syntax());
        let (kind, prefix) = match there {
            LineKind::Fence if !facts.opens_code() => (LineKind::Code, 0),
            LineKind::Fence | LineKind::Code => (there, 0),
            // Words out of one cell are no table.
            LineKind::TableHead | LineKind::TableRow if alone && cells(text).len() < 2 => {
                (LineKind::Text, 0)
            }
            LineKind::TableHead | LineKind::TableRow | LineKind::TableRule => (there, 0),
            // Lone dots of a line of dashes, or a line that is only part of a table, are text.
            _ if matches!(facts.kind, LineKind::Embed { .. }) => (LineKind::Text, 0),
            _ => (facts.kind, facts.prefix),
        };
        // How deep an item is depends on those above it.
        let kind = match (kind, there) {
            (LineKind::Item(i), LineKind::Item(Item { depth, .. })) => {
                LineKind::Item(Item { depth, ..i })
            }
            _ => kind,
        };
        Copied {
            text: text.to_string(),
            kind,
            prefix,
        }
    }
}

// Letters

/// Text in a line with the same looks and link.
struct Run {
    text: String,
    looks: Looks,
    /// Where it leads, and which link of the line it is.
    link: Option<(usize, String)>,
}

fn runs(line: &str, within: Range<usize>, syntax: &Syntax) -> Vec<Run> {
    let letters = Letters::read(line, within, syntax);
    let mut out: Vec<Run> = Vec::new();
    for (i, l) in letters.all.iter().enumerate() {
        let mut text = l.shown().to_string();
        let mut link = l.link.map(|n| (n, plain_address(&letters.links[n])));
        if l.kind == Kind::Whole
            && let [p] = &pieces(&l.text, 0..l.text.len(), syntax)[..]
        {
            text = l.text[p.text.clone()].to_string();
            if let (PieceKind::Address, Some(Link::Web(address))) = (p.kind, p.link(&l.text)) {
                link = Some((letters.links.len() + i, address));
            }
        }
        match out.last_mut() {
            Some(r) if r.looks == l.looks && r.link == link => r.text.push_str(&text),
            _ => out.push(Run {
                text,
                looks: l.looks,
                link,
            }),
        }
    }
    out
}

/// An address without the backslashes that Markdown needs.
fn plain_address(written: &str) -> String {
    let line = format!("[a]({written})");
    let found = pieces(&line, 0..line.len(), &Syntax::default());
    match found.first().and_then(|p| p.link(&line)) {
        Some(Link::Web(address)) => address,
        _ => written.to_string(),
    }
}

fn is_known(address: &str) -> bool {
    let scheme = address.split_once(':').map(|(s, _)| s.to_ascii_lowercase());
    scheme.is_some_and(|s| ["http", "https", "mailto", "tel"].contains(&s.as_str()))
}

// Without marks

fn plain(lines: &[Copied], syntax: &Syntax) -> String {
    let words = |line: &str, within: Range<usize>| {
        let mut out = String::new();
        let runs = runs(line, within, syntax);
        let mut shown = String::new();
        for (i, r) in runs.iter().enumerate() {
            out.push_str(&r.text);
            let Some(link) = &r.link else { continue };
            shown.push_str(&r.text);
            if runs.get(i + 1).and_then(|n| n.link.as_ref()) != Some(link) {
                if shown != link.1 {
                    out.push_str(&format!(" ({})", link.1));
                }
                shown.clear();
            }
        }
        out
    };
    let mut out: Vec<String> = Vec::new();
    for l in lines {
        let all = l.prefix..l.text.len();
        out.push(match l.kind {
            LineKind::Fence | LineKind::TableRule => continue,
            LineKind::Code | LineKind::Rule => l.text.clone(),
            LineKind::TableHead | LineKind::TableRow => {
                let cells = cells(&l.text).into_iter().map(|c| words(&l.text, c));
                cells.collect::<Vec<_>>().join("\t")
            }
            LineKind::Item(item) => {
                let start = item.number.map_or("- ".to_string(), |n| format!("{n}. "));
                let check = match item.check {
                    Some(true) => "[x] ",
                    Some(false) => "[ ] ",
                    None => "",
                };
                format!(
                    "{}{start}{check}{}",
                    "  ".repeat(item.depth),
                    words(&l.text, all)
                )
            }
            _ => words(&l.text, all),
        });
    }
    out.join("\n")
}

// HTML

fn escaped(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

const TAGS: [(Looks, &str); 5] = [
    (BOLD, "strong"),
    (ITALIC, "em"),
    (STRUCK, "s"),
    (HIGHLIGHT, "mark"),
    (CODE, "code"),
];

fn words(line: &str, within: Range<usize>, syntax: &Syntax, out: &mut String) {
    let mut open: Option<(usize, String)> = None;
    for r in runs(line, within, syntax) {
        let link = r.link.filter(|l| is_known(&l.1));
        if link != open {
            if open.is_some() {
                out.push_str("</a>");
            }
            if let Some((_, address)) = &link {
                out.push_str("<a href=\"");
                escaped(address, out);
                out.push_str("\">");
            }
            open = link;
        }
        let on = |t: &&(Looks, &str)| r.looks & t.0 != 0;
        TAGS.iter()
            .filter(on)
            .for_each(|t| out.push_str(&format!("<{}>", t.1)));
        escaped(&r.text, out);
        TAGS.iter()
            .rev()
            .filter(on)
            .for_each(|t| out.push_str(&format!("</{}>", t.1)));
    }
    if open.is_some() {
        out.push_str("</a>");
    }
}

/// What is open around the lines so far.
#[derive(Default)]
struct Open {
    /// For each list around, how far in it is and whether it is numbered. Its last item is open too.
    lists: Vec<(usize, bool)>,
    block: Option<&'static str>,
    align: Vec<Align>,
}

impl Open {
    fn end_lists(&mut self, down_to: usize, out: &mut String) {
        while self.lists.len() > down_to {
            let numbered = self.lists.pop().is_some_and(|l| l.1);
            out.push_str(if numbered { "</li></ol>" } else { "</li></ul>" });
        }
    }

    /// Goes on with a block of lines, or begins one after what was open.
    fn block(&mut self, tag: Option<&'static str>, out: &mut String) -> bool {
        self.end_lists(0, out);
        if self.block == tag && tag.is_some() {
            return false;
        }
        if let Some(t) = std::mem::replace(&mut self.block, tag) {
            out.push_str(&format!("</{t}>"));
        }
        if let Some(t) = tag {
            out.push_str(&format!("<{t}>"));
        }
        true
    }
}

fn html(lines: &[Copied], syntax: &Syntax) -> String {
    let mut out = "<meta charset=\"utf-8\">".to_string();
    // Words out of a line go into a line, not on one of their own.
    if let [l] = lines
        && l.kind == LineKind::Text
    {
        words(&l.text, 0..l.text.len(), syntax, &mut out);
        return out;
    }
    let mut open = Open::default();
    for (i, l) in lines.iter().enumerate() {
        let all = l.prefix..l.text.len();
        let out = &mut out;
        match l.kind {
            LineKind::Text | LineKind::Embed { .. } if l.text.trim().is_empty() => {
                open.block(None, out);
            }
            LineKind::Text | LineKind::Embed { .. } => {
                if !open.block(Some("p"), out) {
                    out.push_str("<br>");
                }
                words(&l.text, all, syntax, out);
            }
            LineKind::Quote => {
                if !open.block(Some("blockquote"), out) {
                    out.push_str("<br>");
                }
                words(&l.text, all, syntax, out);
            }
            LineKind::Heading(n) => {
                open.block(None, out);
                out.push_str(&format!("<h{n}>"));
                words(&l.text, all, syntax, out);
                out.push_str(&format!("</h{n}>"));
            }
            LineKind::Rule => {
                open.block(None, out);
                out.push_str("<hr>");
            }
            LineKind::Fence => {
                // The first one ends what was before, the last one the code.
                open.block(None, out);
            }
            LineKind::Code => {
                if !open.block(Some("pre"), out) {
                    out.push('\n');
                }
                escaped(&l.text, out);
            }
            LineKind::Item(item) => {
                if open.lists.is_empty() {
                    open.block(None, out);
                }
                let numbered = item.number.is_some();
                let list = (item.depth, numbered);
                let deeper =
                    |l: &(usize, bool)| l.0 > item.depth || (l.0 == item.depth && *l != list);
                while open.lists.last().is_some_and(deeper) {
                    open.end_lists(open.lists.len() - 1, out);
                }
                if open.lists.last() == Some(&list) {
                    out.push_str("</li>");
                } else {
                    open.lists.push(list);
                    match item.number {
                        Some(n) if n != 1 => out.push_str(&format!("<ol start=\"{n}\">")),
                        Some(_) => out.push_str("<ol>"),
                        None => out.push_str("<ul>"),
                    }
                }
                out.push_str("<li>");
                match item.check {
                    Some(true) => out.push_str("☑ "),
                    Some(false) => out.push_str("☐ "),
                    None => {}
                }
                words(&l.text, all, syntax, out);
            }
            LineKind::TableHead | LineKind::TableRow | LineKind::TableRule => {
                if open.block(Some("table"), out) {
                    let rule = lines[i..].iter().find(|l| l.kind == LineKind::TableRule);
                    open.align = rule.and_then(|r| alignments(&r.text)).unwrap_or_default();
                }
                if l.kind != LineKind::TableRule {
                    row(l, &open.align, syntax, out);
                }
            }
        }
    }
    open.block(None, &mut out);
    out
}

fn row(l: &Copied, align: &[Align], syntax: &Syntax, out: &mut String) {
    let cell = if l.kind == LineKind::TableHead {
        "th"
    } else {
        "td"
    };
    out.push_str("<tr>");
    for (i, c) in cells(&l.text).into_iter().enumerate() {
        let style = match align.get(i) {
            Some(Align::Center) => " style=\"text-align: center\"",
            Some(Align::Right) => " style=\"text-align: right\"",
            _ => "",
        };
        out.push_str(&format!("<{cell}{style}>"));
        words(&l.text, c, syntax, out);
        out.push_str(&format!("</{cell}>"));
    }
    out.push_str("</tr>");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lines::Pos;

    fn clip(text: &str) -> Clip {
        let syntax = Syntax {
            note_links: true,
            tags: true,
            embed: None,
        };
        // The part between two `|>` and `<|`, or all.
        let (a, b) = (text.find("|>"), text.find("<|"));
        let clean = text.replace("|>", "").replace("<|", "");
        let mut d = Document::with_syntax(&clean, syntax);
        let from = a.unwrap_or(0);
        let to = b.map_or(clean.len(), |b| b - 2);
        let (from, to): (Pos, Pos) = (d.pos(from), d.pos(to));
        d.select(from, to);
        d.clip().expect("a selection")
    }

    fn html(text: &str) -> String {
        let html = clip(text).html;
        html.strip_prefix("<meta charset=\"utf-8\">")
            .expect("its start")
            .to_string()
    }

    #[test]
    fn words_in_a_line_are_no_paragraph() {
        assert_eq!(
            html("a |>b **c** _d_<| e"),
            "b <strong>c</strong> <em>d</em>"
        );
        assert_eq!(
            html("`a<b` ~~c~~ ==d== \\*"),
            "<code>a&lt;b</code> <s>c</s> <mark>d</mark> *"
        );
        assert_eq!(html("| x | y |\n|---|---|\n| |>ab<|c | d |"), "ab");
    }

    #[test]
    fn only_links_that_lead_somewhere_for_all_are_links() {
        let web = "[a *b*](https://x.org/?a=1&b=2) https://y.org";
        assert_eq!(
            html(web),
            "<a href=\"https://x.org/?a=1&amp;b=2\">a <em>b</em></a> <a href=\"https://y.org\">https://y.org</a>"
        );
        assert_eq!(
            html("[[Plan#Cost|the plan]], [[Plan]], #tag"),
            "the plan, Plan, #tag"
        );
        assert_eq!(html("[a](javascript:x) [b](notes/b.md)"), "a b");
    }

    #[test]
    fn lines_become_blocks() {
        assert_eq!(
            html("# A\nb\nc\n\nd\n> e\n> f\n---\n```sh\n# g\n<h>\n```\ni"),
            "<h1>A</h1><p>b<br>c</p><p>d</p><blockquote>e<br>f</blockquote><hr><pre># g\n&lt;h&gt;</pre><p>i</p>"
        );
        assert_eq!(
            html("- a\n  - b\n    1. c\n- [x] d\n- [ ] e\n3. f\n4. g\nh"),
            "<ul><li>a<ul><li>b<ol><li>c</li></ol></li></ul></li><li>☑ d</li><li>☐ e</li></ul>\
             <ol start=\"3\"><li>f</li><li>g</li></ol><p>h</p>"
        );
        assert_eq!(
            html("| a | b |\n|---|--:|\n| **c** | 1 |"),
            "<table><tr><th>a</th><th style=\"text-align: right\">b</th></tr>\
             <tr><td><strong>c</strong></td><td style=\"text-align: right\">1</td></tr></table>"
        );
        // Items that were moved in, copied without the one above them.
        assert_eq!(html("    - a\n    - b"), "<ul><li>a</li><li>b</li></ul>");
        // Lines out of the middle of a block of code are code, whatever they look like.
        assert_eq!(html("```\n|># a\n- b<|\n```"), "<pre># a\n- b</pre>");
    }

    #[test]
    fn plain_text_has_no_marks() {
        let text = "# A\nsome **b** and `c`, [d *e*](https://x.org) https://y.org [[Plan|f]] \\*\n\n\
                    - g\n  - [x] h\n2. i\n> j\n```sh\n*k*\n```\n| l | m |\n|---|---|\n| n | **o** |";
        assert_eq!(
            clip(text).plain,
            "A\nsome b and c, d e (https://x.org) https://y.org f *\n\n\
             - g\n  - [x] h\n2. i\nj\n*k*\nl\tm\nn\to"
        );
        assert_eq!(clip(text).markdown, text);
    }
}
