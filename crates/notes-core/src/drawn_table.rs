//! Tables that programs draw in a terminal with lines, such as `┌──┬──┐` or `+--+--+`, as Markdown.

use std::borrow::Cow;

use crate::reading;

fn is_upright(c: char) -> bool {
    matches!(c, '│' | '┃' | '║' | '┆' | '┊' | '╎' | '|')
}

fn is_level(c: char) -> bool {
    matches!(c, '─' | '━' | '═' | '┄' | '┈' | '╌' | '-' | '=')
}

fn is_box(c: char) -> bool {
    ('\u{2500}'..='\u{257f}').contains(&c)
}

enum Drawn<'a> {
    /// A line across: the top, the bottom, or between two rows.
    Rule,
    Row(Vec<&'a str>),
}

/// What a line of a drawn table is, `None` for any other line. A Markdown table has no line across that begins with a
/// box sign or a `+`, and is none of these.
fn read(line: &str) -> Option<Drawn<'_>> {
    let t = line.trim();
    let first = t.chars().next()?;
    let across = |c: char| is_box(c) || matches!(c, '+' | '-' | '=');
    if (is_box(first) || first == '+')
        && t.chars().all(across)
        && t.chars().filter(|c| is_level(*c)).count() > 2
    {
        return Some(Drawn::Rule);
    }
    // Between box signs a `|` is a letter of the text.
    let parts = |c: char| is_upright(c) && (first == '|') == (c == '|');
    let inner = t.strip_prefix(parts)?.strip_suffix(parts)?;
    Some(Drawn::Row(inner.split(parts).map(str::trim).collect()))
}

/// The rows of the table that `lines` draw, or `None` when it is not whole or its rows differ in their cells.
fn rows(lines: &[Drawn<'_>]) -> Option<Vec<Vec<String>>> {
    let mut groups: Vec<Vec<&Vec<&str>>> = vec![Vec::new()];
    for l in lines {
        match l {
            Drawn::Rule => groups.push(Vec::new()),
            Drawn::Row(cells) => groups.last_mut()?.push(cells),
        }
    }
    groups.retain(|g| !g.is_empty());
    let columns = groups.first()?.first()?.len();
    if columns < 2 || groups.iter().flatten().any(|r| r.len() != columns) {
        return None;
    }
    // With a line between all rows, several lines within one are its wrapped text. Else each line is a row, but for one
    // that has nothing in its first column.
    let ruled = groups.len() > 2;
    let mut out: Vec<Vec<String>> = Vec::new();
    for (i, group) in groups.iter().enumerate() {
        for (n, line) in group.iter().enumerate() {
            let goes_on = n > 0 && (ruled || i == 0 && groups.len() > 1 || line[0].is_empty());
            match out.last_mut().filter(|_| goes_on) {
                Some(row) => {
                    for (cell, more) in row.iter_mut().zip(line.iter()) {
                        if !cell.is_empty() && !more.is_empty() {
                            cell.push(' ');
                        }
                        cell.push_str(more);
                    }
                }
                None => out.push(line.iter().map(ToString::to_string).collect()),
            }
        }
    }
    Some(out)
}

fn html(rows: &[Vec<String>]) -> String {
    let safe = |t: &str| {
        t.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let mut out = String::from("<table>");
    for (i, row) in rows.iter().enumerate() {
        let tag = if i == 0 { "th" } else { "td" };
        out.push_str("<tr>");
        for cell in row {
            out.push_str(&format!("<{tag}>{}</{tag}>", safe(cell)));
        }
        out.push_str("</tr>");
    }
    out + "</table>"
}

/// `text` with the tables in it that are drawn with lines written as Markdown, each with an empty line around it.
/// `None` when it has none. A table that cannot be read for sure stays as it is.
pub fn to_markdown(text: &str) -> Option<String> {
    if !text.contains(|c| is_box(c) || c == '+') {
        return None;
    }
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<Cow<'_, str>> = Vec::with_capacity(lines.len());
    let (mut at, mut found, mut fenced) = (0, false, false);
    while at < lines.len() {
        let mut drawn: Vec<Drawn<'_>> = Vec::new();
        if !fenced {
            drawn.extend(lines[at..].iter().map_while(|l| read(l)));
        }
        let ruled = drawn.iter().any(|d| matches!(d, Drawn::Rule));
        let table = rows(&drawn)
            .filter(|_| ruled)
            .and_then(|rows| reading::from_html(&html(&rows)));
        if let Some(table) = table {
            if out.last().is_some_and(|l| !l.trim().is_empty()) {
                out.push("".into());
            }
            out.push(table.into());
            at += drawn.len();
            if lines.get(at).is_some_and(|l| !l.trim().is_empty()) {
                out.push("".into());
            }
            found = true;
            continue;
        }
        for l in &lines[at..at + drawn.len().max(1)] {
            let t = l.trim_start();
            fenced ^= t.starts_with("```") || t.starts_with("~~~");
            out.push((*l).into());
        }
        at += drawn.len().max(1);
    }
    let end = if text.ends_with('\n') { "\n" } else { "" };
    found.then(|| out.join("\n") + end)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Markdown without the room that fills its cells up.
    fn made(text: &str) -> Option<String> {
        let out = to_markdown(text)?;
        let line = |l: &str| l.split_whitespace().collect::<Vec<_>>().join(" ");
        Some(out.lines().map(line).collect::<Vec<_>>().join("\n"))
    }

    #[test]
    fn drawn_tables_become_markdown_and_everything_else_stays() {
        let boxes = "\
┌──────────┬──────────┐
│   Try    │  Result  │
├──────────┼──────────┤
│ @ # { }, │ a|b, *x* │
│ and hold │          │
├──────────┼──────────┤
│ Alt+Tab  │ Windows  │
└──────────┴──────────┘";
        let ascii =
            "+----+-----+\n| id | n   |\n+----+-----+\n| 1  | one |\n| 2  | two |\n+----+-----+";
        let table = made(boxes).unwrap();
        let lines: Vec<&str> = table.lines().collect();
        assert_eq!(lines.len(), 4, "{table}");
        assert_eq!(lines[0], "| Try | Result |");
        assert!(
            lines[2].contains("and hold") && lines[2].contains("a\\|b"),
            "{table}"
        );
        assert_eq!(lines[3], "| Alt+Tab | Windows |");
        assert_eq!(
            made(&format!("See:\n{ascii}\n- [ ] next\n")).unwrap(),
            "See:\n\n| id | n |\n| --- | --- |\n| 1 | one |\n| 2 | two |\n\n- [ ] next"
        );
        for other in [
            "| a | b |\n| --- | --- |\n| 1 | 2 |",
            "1 + 1\n+ item\n+ item",
            "┌──┐\n│ note │\n└──┘",
            "┌──┬──┐\n│ a │ b │\n├──┴──┤\n│ both │\n└─────┘",
            &format!("```\n{ascii}\n```"),
            "├── src\n│   └── main.rs\n└── Cargo.toml",
        ] {
            assert_eq!(to_markdown(other), None, "{other}");
        }
    }
}
