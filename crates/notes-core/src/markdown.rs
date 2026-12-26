//! What the app needs to know about a note's Markdown: its title, preview line, tags, checklist
//! and how to style a line. It reads one line at a time; nothing here builds a document tree.

use std::ops::Range;

/// How a stretch of a line is styled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpanKind {
    /// Heading text, with the level 1 to 6.
    Heading(u8),
    /// Syntax characters: `#`, `**`, list bullets, `[ ]`, brackets, backticks.
    Marker,
    Bold,
    Italic,
    Code,
    /// A web link, or a `[[note link]]`.
    Link,
    Tag,
    Quote,
    /// The text of a checked checklist item.
    Done,
    /// A line inside a fenced code block, or a fence line.
    Fence,
}

/// A styled byte range of one line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub kind: SpanKind,
}

/// Checked and total checklist items of a note.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Checklist {
    pub done: usize,
    pub total: usize,
}

fn is_fence(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("```") || t.starts_with("~~~")
}

/// The level and text of an ATX heading line (`## Text`).
fn heading(line: &str) -> Option<(u8, &str)> {
    let hashes = line.bytes().take_while(|b| *b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = &line[hashes..];
    if rest.is_empty() {
        return Some((hashes as u8, ""));
    }
    rest.strip_prefix(' ').map(|t| (hashes as u8, t.trim()))
}

/// A list item's parts: indent length, bullet length including its space, the checkbox state if any.
struct Item {
    /// Byte length of the leading whitespace.
    indent: usize,
    /// Byte length of the bullet and the space after it (`- `, `1. `).
    bullet: usize,
    /// `Some(checked)` for `[ ]` / `[x]`.
    check: Option<bool>,
    /// Byte offset where the item text starts, after any checkbox.
    text: usize,
}

fn item(line: &str) -> Option<Item> {
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    let rest = &line[indent..];
    let bullet = if let Some(r) = rest.strip_prefix(['-', '*', '+']) {
        r.starts_with(' ').then_some(2)?
    } else {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let after = &rest[digits..];
        if digits == 0 || digits > 9 || !(after.starts_with(". ") || after.starts_with(") ")) {
            return None;
        }
        digits + 2
    };
    let after = &rest[bullet..];
    let check = match after.get(..3) {
        Some("[ ]") => Some(false),
        Some("[x]") | Some("[X]") => Some(true),
        _ => None,
    };
    let check = check.filter(|_| after.len() == 3 || after[3..].starts_with(' '));
    let text = indent
        + bullet
        + if check.is_some() {
            (3 + 1).min(after.len())
        } else {
            0
        };
    Some(Item {
        indent,
        bullet,
        check,
        text,
    })
}

/// A checklist line split into its marker (indent and bullet), whether it is checked, and its text:
/// `"  - [x] Coffee"` gives `("  - ", true, "Coffee")`. `None` for any other line.
pub fn checklist_parts(line: &str) -> Option<(&str, bool, &str)> {
    let it = item(line)?;
    let checked = it.check?;
    Some((&line[..it.indent + it.bullet], checked, &line[it.text..]))
}

/// Lines of `body` outside fenced code blocks, with their text.
fn prose_lines(body: &str) -> impl Iterator<Item = &str> {
    let mut fenced = false;
    body.lines().filter(move |l| {
        if is_fence(l) {
            fenced = !fenced;
            return false;
        }
        !fenced
    })
}

/// The first `# ` heading outside code, or `None`.
pub fn title(body: &str) -> Option<String> {
    prose_lines(body)
        .filter_map(|l| heading(l).filter(|(level, t)| *level == 1 && !t.is_empty()))
        .map(|(_, t)| plain(t))
        .next()
}

/// A line with its Markdown syntax removed: markers, emphasis, link targets.
pub fn plain(line: &str) -> String {
    let mut s = line.trim();
    if let Some((_, t)) = heading(s) {
        s = t;
    }
    if let Some(it) = item(s) {
        s = &s[it.text..];
    }
    s = s.trim_start_matches("> ").trim_start_matches('>').trim();
    let mut out = String::new();
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        // A picture reads as its name or description.
        if rest.starts_with("![") {
            rest = &rest[1..];
            continue;
        }
        if let Some(r) = rest.strip_prefix("[[") {
            if let Some(end) = r.find("]]") {
                out.push_str(r[..end].split('|').next_back().unwrap_or(""));
                rest = &r[end + 2..];
                continue;
            }
        } else if c == '['
            && let Some(close) = rest.find("](")
            && let Some(end) = rest[close..].find(')')
        {
            out.push_str(&rest[1..close]);
            rest = &rest[close + end + 1..];
            continue;
        }
        if !matches!(c, '*' | '_' | '`' | '~') {
            out.push(c);
        }
        rest = &rest[c.len_utf8()..];
    }
    out.trim().to_string()
}

/// The first line of text after the title, for the note list. `title_text` is the displayed title.
pub fn preview(body: &str, title_text: &str) -> String {
    let mut skipped_title = false;
    for line in prose_lines(body) {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        let text = plain(t);
        if text.is_empty() {
            continue;
        }
        if !skipped_title && heading(t).is_some() && text == title_text {
            skipped_title = true;
            continue;
        }
        if !skipped_title && text == title_text {
            skipped_title = true;
            continue;
        }
        return text;
    }
    String::new()
}

/// Checklist counts for the note.
pub fn checklist(body: &str) -> Checklist {
    let mut c = Checklist::default();
    for l in prose_lines(body) {
        if let Some(Item {
            check: Some(done), ..
        }) = item(l)
        {
            c.total += 1;
            c.done += usize::from(done);
        }
    }
    c
}

fn tag_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '/')
}

/// `#tag` words in the text, without the `#`, in order of first appearance, outside code.
pub fn inline_tags(body: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for line in prose_lines(body) {
        if heading(line).is_some() {
            continue;
        }
        for (range, kind) in inline_spans(line) {
            if kind == SpanKind::Tag {
                let tag = &line[range][1..];
                if !tags.iter().any(|t| t == tag) {
                    tags.push(tag.to_string());
                }
            }
        }
    }
    tags
}

/// Finds styled stretches inside a line of text. Ranges do not overlap.
pub(crate) fn inline_spans(line: &str) -> Vec<(Range<usize>, SpanKind)> {
    let mut out = Vec::new();
    let mut i = 0;
    let at = |i: usize| line[i..].chars().next();
    while i < line.len() {
        let rest = &line[i..];
        let prev = line[..i].chars().next_back();
        let c = at(i).unwrap_or(' ');
        let boundary = prev.is_none_or(|p| !p.is_alphanumeric());
        if c == '`' {
            if let Some(end) = rest[1..].find('`') {
                out.push((i..i + end + 2, SpanKind::Code));
                i += end + 2;
                continue;
            }
        } else if let Some(r) = rest.strip_prefix("[[") {
            if let Some(end) = r.find("]]") {
                out.push((i..i + end + 4, SpanKind::Link));
                i += end + 4;
                continue;
            }
        } else if c == '[' {
            if let Some(close) = rest.find("](")
                && let Some(end) = rest[close..].find(')')
            {
                out.push((i..i + close + end + 1, SpanKind::Link));
                i += close + end + 1;
                continue;
            }
        } else if let Some(r) = rest.strip_prefix("**") {
            if let Some(end) = r.find("**").filter(|e| *e > 0) {
                out.push((i..i + 2, SpanKind::Marker));
                out.push((i + 2..i + 2 + end, SpanKind::Bold));
                out.push((i + 2 + end..i + end + 4, SpanKind::Marker));
                i += end + 4;
                continue;
            }
        } else if (c == '*' || c == '_') && boundary {
            let r = &rest[1..];
            if let Some(end) = r.find(c).filter(|e| *e > 0) {
                let inner = &r[..end];
                let closes = r[end + 1..]
                    .chars()
                    .next()
                    .is_none_or(|n| !n.is_alphanumeric());
                if !inner.starts_with(' ') && !inner.ends_with(' ') && closes {
                    out.push((i..i + 1, SpanKind::Marker));
                    out.push((i + 1..i + 1 + end, SpanKind::Italic));
                    out.push((i + 1 + end..i + end + 2, SpanKind::Marker));
                    i += end + 2;
                    continue;
                }
            }
        } else if c == '#' && boundary {
            let len: usize = rest[1..]
                .chars()
                .take_while(|c| tag_char(*c))
                .map(char::len_utf8)
                .sum();
            let name = &rest[1..1 + len];
            if len > 0 && name.chars().any(|c| !c.is_ascii_digit()) {
                out.push((i..i + 1 + len, SpanKind::Tag));
                i += 1 + len;
                continue;
            }
        } else if rest.starts_with("http://") || rest.starts_with("https://") {
            let len = rest.find(char::is_whitespace).unwrap_or(rest.len());
            out.push((i..i + len, SpanKind::Link));
            i += len;
            continue;
        }
        i += c.len_utf8();
    }
    out
}

/// Styles one line of the body. `in_fence` says whether a fenced code block is open before the
/// line; the second value is the same after it.
pub fn spans(line: &str, in_fence: bool) -> (Vec<Span>, bool) {
    let whole = |kind| {
        if line.is_empty() {
            Vec::new()
        } else {
            vec![Span {
                range: 0..line.len(),
                kind,
            }]
        }
    };
    if is_fence(line) {
        return (whole(SpanKind::Fence), !in_fence);
    }
    if in_fence {
        return (whole(SpanKind::Fence), true);
    }
    let mut out: Vec<Span> = Vec::new();
    if let Some((level, _)) = heading(line) {
        let hashes = level as usize;
        let after = &line[hashes..];
        let text_start = hashes + (after.len() - after.trim_start().len());
        out.push(Span {
            range: 0..text_start,
            kind: SpanKind::Marker,
        });
        if text_start < line.len() {
            out.push(Span {
                range: text_start..line.len(),
                kind: SpanKind::Heading(level),
            });
        }
        return (out, false);
    }
    let mut from = 0;
    let mut inline_ok = true;
    let mut base: Option<SpanKind> = None;
    if let Some(it) = item(line) {
        out.push(Span {
            range: it.indent..it.text,
            kind: SpanKind::Marker,
        });
        from = it.text;
        if it.check == Some(true) {
            base = Some(SpanKind::Done);
            inline_ok = false;
        }
    } else if line.starts_with('>') {
        let m = if line.starts_with("> ") { 2 } else { 1 };
        out.push(Span {
            range: 0..m,
            kind: SpanKind::Marker,
        });
        from = m;
        base = Some(SpanKind::Quote);
        inline_ok = false;
    } else if matches!(line.trim(), "---" | "***" | "___") {
        return (whole(SpanKind::Marker), false);
    }
    if let Some(kind) = base {
        if from < line.len() {
            out.push(Span {
                range: from..line.len(),
                kind,
            });
        }
    } else if inline_ok {
        out.extend(
            inline_spans(&line[from..])
                .into_iter()
                .map(|(r, kind)| Span {
                    range: r.start + from..r.end + from,
                    kind,
                }),
        );
    }
    (out, false)
}

/// Where a list line continues after Enter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Continue {
    /// Start the next line with this text (indent, bullet, unchecked box).
    Prefix(String),
    /// The item is empty: remove the marker and end the list.
    End,
}

/// What Enter does at the end of `line`, if it is a list item.
pub fn continue_list(line: &str) -> Option<Continue> {
    let it = item(line)?;
    if line[it.text.min(line.len())..].trim().is_empty() {
        return Some(Continue::End);
    }
    let marker = &line[it.indent..it.indent + it.bullet];
    let next = match marker.trim_end().strip_suffix(['.', ')']) {
        Some(num) if num.bytes().all(|b| b.is_ascii_digit()) => {
            let n: u64 = num.parse().unwrap_or(0) + 1;
            format!("{n}{}", &marker[num.len()..])
        }
        _ => marker.to_string(),
    };
    let boxed = if it.check.is_some() { "[ ] " } else { "" };
    Some(Continue::Prefix(format!(
        "{}{}{}",
        &line[..it.indent],
        next,
        boxed
    )))
}

/// The line as a checklist item and back: text becomes `- [ ] text`, a bullet gains a box, an item
/// with a box loses it.
pub fn toggle_checklist(line: &str) -> String {
    match item(line) {
        Some(it) if it.check.is_some() => {
            format!(
                "{}{}{}",
                &line[..it.indent],
                &line[it.indent..it.indent + it.bullet],
                &line[it.text..]
            )
        }
        Some(it) => format!(
            "{}[ ] {}",
            &line[..it.indent + it.bullet],
            &line[it.indent + it.bullet..]
        ),
        None => {
            let indent = line.len() - line.trim_start().len();
            format!("{}- [ ] {}", &line[..indent], &line[indent..])
        }
    }
}

/// The line with its checkbox flipped, or `None` when it has no checkbox.
pub fn toggle_check(line: &str) -> Option<String> {
    let it = item(line)?;
    let done = it.check?;
    let at = it.indent + it.bullet + 1;
    let mark = if done { " " } else { "x" };
    Some(format!("{}{}{}", &line[..at], mark, &line[at + 1..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(line: &str) -> Vec<(&str, SpanKind)> {
        spans(line, false)
            .0
            .into_iter()
            .map(|s| (&line[s.range], s.kind))
            .collect()
    }

    #[test]
    fn title_is_the_first_level_one_heading_outside_code() {
        assert_eq!(
            title("intro\n# Kitchen renovation\ntext\n# Second\n"),
            Some("Kitchen renovation".into())
        );
        assert_eq!(title("```\n# not a title\n```\ntext\n"), None);
        assert_eq!(title("## Only level two\n"), None);
        assert_eq!(title("#hashtag\n"), None);
        assert_eq!(title("# **Bold** title\n"), Some("Bold title".into()));
    }

    #[test]
    fn preview_skips_the_title_and_strips_markup() {
        let body =
            "# Kitchen\n\nNew **cabinets** and [counter](http://x.test) before [[Spring]].\nmore\n";
        assert_eq!(
            preview(body, "Kitchen"),
            "New cabinets and counter before Spring."
        );
        assert_eq!(preview("# Only title\n", "Only title"), "");
        assert_eq!(preview("- [ ] buy milk\n", "x"), "buy milk");
        assert_eq!(
            preview("plain first line\nsecond\n", "plain first line"),
            "second"
        );
    }

    #[test]
    fn checklist_counts_boxes_outside_code() {
        let body = "- [x] a\n- [ ] b\n  - [X] c\n* [ ] d\n- plain\n```\n- [ ] code\n```\n1. [ ] e\n-[ ] no space\n";
        assert_eq!(
            checklist(body),
            Checklist {
                done: 2,
                total: 4 + 1
            }
        );
    }

    #[test]
    fn inline_tags_skip_headings_code_and_numbers() {
        let body = "# Title #nottag\nA #home and #trip/2027 note. Not#this. #123 `#code`\n```\n#fenced\n```\n#home\n";
        assert_eq!(inline_tags(body), vec!["home", "trip/2027"]);
    }

    #[test]
    fn heading_styles() {
        assert_eq!(
            kinds("## Budget"),
            vec![("## ", SpanKind::Marker), ("Budget", SpanKind::Heading(2))]
        );
    }

    #[test]
    fn inline_styles_with_byte_ranges_after_multibyte_text() {
        assert_eq!(
            kinds("é **b** `c` [[N]]"),
            vec![
                ("**", SpanKind::Marker),
                ("b", SpanKind::Bold),
                ("**", SpanKind::Marker),
                ("`c`", SpanKind::Code),
                ("[[N]]", SpanKind::Link),
            ]
        );
    }

    #[test]
    fn list_and_checkbox_styles() {
        assert_eq!(
            kinds("  - [x] done thing"),
            vec![("- [x] ", SpanKind::Marker), ("done thing", SpanKind::Done)]
        );
        assert_eq!(
            kinds("- [ ] see *this*"),
            vec![
                ("- [ ] ", SpanKind::Marker),
                ("*", SpanKind::Marker),
                ("this", SpanKind::Italic),
                ("*", SpanKind::Marker)
            ]
        );
        assert_eq!(
            kinds("> quoted"),
            vec![("> ", SpanKind::Marker), ("quoted", SpanKind::Quote)]
        );
    }

    #[test]
    fn snake_case_is_not_italic() {
        assert_eq!(kinds("a snake_case_name here"), vec![]);
    }

    #[test]
    fn fences_carry_state_across_lines() {
        let (s, open) = spans("```rust", false);
        assert_eq!(s.len(), 1);
        assert!(open);
        let (s, open) = spans("# not a heading", true);
        assert_eq!(s[0].kind, SpanKind::Fence);
        assert!(open);
        let (_, open) = spans("```", true);
        assert!(!open);
    }

    #[test]
    fn enter_continues_lists() {
        assert_eq!(
            continue_list("- [x] a"),
            Some(Continue::Prefix("- [ ] ".into()))
        );
        assert_eq!(
            continue_list("  * item"),
            Some(Continue::Prefix("  * ".into()))
        );
        assert_eq!(
            continue_list("9. nine"),
            Some(Continue::Prefix("10. ".into()))
        );
        assert_eq!(continue_list("- [ ] "), Some(Continue::End));
        assert_eq!(continue_list("- "), Some(Continue::End));
        assert_eq!(continue_list("plain"), None);
    }

    #[test]
    fn checklist_parts_split_marker_box_and_text() {
        assert_eq!(
            checklist_parts("  - [x] Coffee"),
            Some(("  - ", true, "Coffee"))
        );
        assert_eq!(checklist_parts("1. [ ] Call"), Some(("1. ", false, "Call")));
        assert_eq!(checklist_parts("- [ ]"), Some(("- ", false, "")));
        assert_eq!(checklist_parts("- plain"), None);
        assert_eq!(checklist_parts("- [y] odd"), None);
    }

    #[test]
    fn checklist_toggling() {
        assert_eq!(toggle_checklist("text"), "- [ ] text");
        assert_eq!(toggle_checklist("  text"), "  - [ ] text");
        assert_eq!(toggle_checklist("- bullet"), "- [ ] bullet");
        assert_eq!(toggle_checklist("- [x] boxed"), "- boxed");
        assert_eq!(toggle_checklist("1. [ ] n"), "1. n");
        assert_eq!(toggle_check("- [ ] a"), Some("- [x] a".into()));
        assert_eq!(toggle_check("  - [X] a"), Some("  - [ ] a".into()));
        assert_eq!(toggle_check("- a"), None);
    }
}
