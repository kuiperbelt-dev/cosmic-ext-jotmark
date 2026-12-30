//! What another reader of Markdown, pulldown-cmark, sees in a text, and what the formatted view shows of it, in the
//! same terms: letters with formats, and what begins an item or is a rule. For the blocks and formats that both know.

use markdown_text::{Document, LineKind, Piece, PieceKind, cells, pieces};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

pub const BOLD: u16 = 1;
pub const ITALIC: u16 = 2;
pub const STRUCK: u16 = 4;
pub const CODE: u16 = 8;
pub const LINK: u16 = 16;
pub const HEADING: u16 = 32;
pub const BLOCK: u16 = 64;
pub const TABLE: u16 = 128;
/// Not a letter but the start of an item, its box, or a rule.
pub const THING: u16 = 256;

/// What is compared: no spaces, and no backslashes, which are on show in a path here.
pub type Seen = Vec<(char, u16)>;

fn push(out: &mut Seen, text: &str, has: u16) {
    // Of a table only what is in the cells, without its signs: it is on show as it is written here.
    let fits = |c: &char| match has & TABLE {
        0 => !c.is_whitespace() && *c != '\\',
        _ => c.is_alphanumeric(),
    };
    let has = if has & TABLE != 0 { TABLE } else { has };
    out.extend(text.chars().filter(fits).map(|c| (c, has)));
}

pub fn others(text: &str) -> Seen {
    let mut out = Seen::new();
    let mut on = [0usize; 9];
    let of = |t: &Tag| match t {
        Tag::Strong => Some(0),
        Tag::Emphasis => Some(1),
        Tag::Strikethrough => Some(2),
        Tag::Link { .. } | Tag::Image { .. } => Some(4),
        Tag::Heading { .. } => Some(5),
        Tag::CodeBlock(_) => Some(6),
        Tag::Table(_) => Some(7),
        _ => None,
    };
    let end = |t: &TagEnd| match t {
        TagEnd::Strong => Some(0),
        TagEnd::Emphasis => Some(1),
        TagEnd::Strikethrough => Some(2),
        TagEnd::Link | TagEnd::Image => Some(4),
        TagEnd::Heading(_) => Some(5),
        TagEnd::CodeBlock => Some(6),
        TagEnd::Table => Some(7),
        _ => None,
    };
    let options = Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TABLES
        | Options::ENABLE_WIKILINKS
        | Options::ENABLE_TASKLISTS;
    for e in Parser::new_ext(text, options) {
        let now = |on: &[usize; 9]| {
            let bits = (0..9).filter(|i| on[*i] > 0).map(|i| 1 << i);
            bits.sum::<u16>()
        };
        match e {
            Event::Start(t) => {
                if matches!(t, Tag::Item) {
                    out.push(('•', THING));
                }
                if let Some(i) = of(&t) {
                    on[i] += 1;
                }
            }
            Event::End(t) => {
                if let Some(i) = end(&t) {
                    on[i] -= 1;
                }
            }
            Event::Text(t) => push(&mut out, &t, now(&on)),
            Event::Code(t) => push(&mut out, &t, now(&on) | CODE),
            Event::Rule => out.push(('―', THING)),
            Event::TaskListMarker(_) => out.push(('☐', THING)),
            _ => {}
        }
    }
    out
}

pub fn ours(d: &Document) -> Seen {
    fn walk(line: &str, r: std::ops::Range<usize>, all: &[Piece], has: u16, out: &mut Seen) {
        let mut at = r.start;
        for p in all {
            push(out, &line[at..p.open.start], has);
            let own = match p.kind {
                PieceKind::Bold => BOLD,
                PieceKind::Italic => ITALIC,
                PieceKind::Struck => STRUCK,
                PieceKind::Code => CODE,
                PieceKind::Web | PieceKind::Note => LINK,
                _ => 0,
            };
            // Others do not know highlighted text and show its signs.
            let marks = p.kind == PieceKind::Highlight;
            push(out, if marks { "==" } else { "" }, has);
            walk(line, p.text.clone(), &p.inside, has | own, out);
            push(out, if marks { "==" } else { "" }, has);
            at = p.close.end;
        }
        push(out, &line[at..r.end], has);
    }
    let mut out = Seen::new();
    for (i, l) in d.lines().iter().enumerate() {
        let text = l.text();
        let mut heading = 0;
        match l.kind() {
            LineKind::Fence | LineKind::TableRule => continue,
            LineKind::Rule => {
                out.push(('―', THING));
                continue;
            }
            LineKind::Code => {
                push(&mut out, text, BLOCK);
                continue;
            }
            LineKind::TableHead | LineKind::TableRow => {
                for c in cells(text) {
                    let own = text[c].replace("\\|", "|");
                    let all = 0..own.len();
                    let found = pieces(&own, all.clone(), d.syntax());
                    walk(&own, all, &found, TABLE, &mut out);
                }
                continue;
            }
            LineKind::Embed { .. } => {
                let words = text.trim_start_matches("![");
                push(&mut out, words.split("](").next().unwrap_or(""), LINK);
                continue;
            }
            LineKind::Item(it) => {
                out.push(('•', THING));
                if it.check.is_some() {
                    out.push(('☐', THING));
                }
            }
            LineKind::Heading(_) => heading = HEADING,
            LineKind::Text | LineKind::Quote => {}
        }
        walk(
            text,
            l.prefix()..text.len(),
            &d.pieces(i),
            heading,
            &mut out,
        );
    }
    out
}

fn any(all: &[Piece], is: &dyn Fn(&Piece) -> bool) -> bool {
    all.iter().any(|p| is(p) || any(&p.inside, is))
}

/// Whether marks have a letter on the outside, and on the inside another mark, a link or a tag, or are right behind a tag.
fn parted(line: &str, all: &[Piece]) -> bool {
    let letter =
        |c: Option<char>| c.is_some_and(|c| !c.is_whitespace() && !c.is_ascii_punctuation());
    all.iter().enumerate().any(|(i, p)| {
        // A sign that loses its format would be a part of the tag.
        let behind_tag = i
            .checked_sub(1)
            .is_some_and(|i| all[i].kind == PieceKind::Tag && all[i].all().end == p.open.start);
        let own = matches!(
            p.kind,
            PieceKind::Bold | PieceKind::Italic | PieceKind::Struck
        );
        let (a, b) = (p.inside.first(), p.inside.last());
        let before = a.is_some_and(|a| a.all().start == p.text.start);
        let after = b.is_some_and(|b| b.all().end == p.text.end);
        // Behind any other signs that begin or end there.
        let signs = ['*', '_', '~'];
        let outside = (
            letter(
                line[..p.open.start]
                    .trim_end_matches(signs)
                    .chars()
                    .next_back(),
            ),
            letter(line[p.close.end..].trim_start_matches(signs).chars().next()),
        );
        own && (behind_tag || before && outside.0 || after && outside.1) || parted(line, &p.inside)
    })
}

/// Whether a backtick that is seen as one, or a `<`, has a partner for others in a line below it of the same paragraph.
fn meets_below(d: &Document) -> bool {
    fn code(all: &[Piece], out: &mut Vec<std::ops::Range<usize>>) {
        for p in all {
            if p.kind == PieceKind::Code {
                out.push(p.all());
            }
            code(&p.inside, out);
        }
    }
    // How long the runs of backticks are that are seen above, and whether there is a `<`.
    let (mut ticks, mut pointed) = (Vec::new(), false);
    for (i, l) in d.lines().iter().enumerate() {
        let own = l.prefix()..l.text().len();
        let is_text = matches!(
            l.kind(),
            LineKind::Text | LineKind::Quote | LineKind::Item(_) | LineKind::Embed { .. }
        );
        if !is_text
            || matches!(l.kind(), LineKind::Item(_))
            || l.text()[own.clone()].trim().is_empty()
        {
            (ticks, pointed) = (Vec::new(), false);
        }
        if !is_text {
            continue;
        }
        if pointed && l.text()[own.clone()].contains('>') {
            return true;
        }
        let mut drawn = Vec::new();
        code(&d.pieces(i), &mut drawn);
        let bytes = l.text().as_bytes();
        let escaped = |at: usize| {
            let before = bytes[..at].iter().rev();
            before.take_while(|b| **b == b'\\').count() % 2 == 1
        };
        let mut here = Vec::new();
        let mut at = own.start;
        while at < own.end {
            if let Some(r) = drawn.iter().find(|r| r.start == at) {
                // Any of these can be the partner too.
                let runs = l.text()[r.clone()].split(|c| c != '`');
                here.extend(runs.filter(|r| !r.is_empty()).map(|r| (r.len(), false)));
                at = r.end;
                continue;
            }
            let run = bytes[at..].iter().take_while(|b| **b == b'`').count();
            if run > 0 {
                let first = usize::from(escaped(at));
                here.push((run, first == 0));
                if run > 1 && first == 1 {
                    here.push((run - 1, true));
                }
            }
            pointed |= bytes[at] == b'<' && !escaped(at);
            at += run.max(1);
        }
        if here.iter().any(|(run, _)| ticks.contains(run)) {
            return true;
        }
        ticks.extend(here.iter().filter(|(_, opens)| *opens).map(|h| h.0));
    }
    false
}

/// Why both cannot see the same in a text that is read here in this way. These are the known differences; everything
/// else has to be the same.
pub fn known_difference(d: &Document) -> Option<&'static str> {
    let lines = d.lines();
    if meets_below(d) {
        return Some(
            "a backtick or `<` with its partner in a line below: that line cannot part them",
        );
    }
    let mut cells_of_head = 0;
    let has_signs = |t: &str| t.contains(['*', '_', '~', '`', '\\', '<', '&', '[', ']']);
    fn notes(all: &[Piece], out: &mut Vec<std::ops::Range<usize>>) {
        for p in all {
            if p.kind == PieceKind::Note {
                out.push(p.all());
            }
            notes(&p.inside, out);
        }
    }
    for (i, l) in lines.iter().enumerate() {
        let own = &l.text()[l.prefix()..];
        let mut names = Vec::new();
        notes(&d.pieces(i), &mut names);
        if names
            .iter()
            .any(|n| has_signs(&l.text()[n.start + 2..n.end - 2]))
        {
            return Some("signs in the name of a note are a part of it here");
        }
        for (at, _) in l.text().match_indices("://") {
            let end = l.text()[at..].split_whitespace().next().unwrap_or("");
            let is_in = |p: &Piece| p.kind == PieceKind::Web && p.all().contains(&at);
            if has_signs(end) && !any(&d.pieces(i), &is_in) {
                return Some("signs in a bare address are a part of it here");
            }
        }
        if parted(l.text(), &d.pieces(i)) {
            return Some(
                "marks right beside other marks, a link or a tag within a word are none for others",
            );
        }
        let above = i.checked_sub(1).map(|i| &lines[i]);
        let is_text = |l: &markdown_text::Line| {
            matches!(l.kind(), LineKind::Text | LineKind::Embed { .. })
                && !l.text().trim().is_empty()
        };
        if l.text().contains('|') && ["- -", "-:-"].iter().any(|s| l.text().contains(s)) {
            return Some("pulldown-cmark takes dashes with other signs between them for a table");
        }
        let is_row = matches!(l.kind(), LineKind::TableHead | LineKind::TableRow);
        let has_tag = l.text().contains('<') && l.text().contains('>');
        if is_row && (has_tag || l.text().contains("](") || l.text().ends_with('\\')) {
            return Some("the row of a table is on show here with all that is in it");
        }
        if l.text().contains("\\~~") {
            return Some("pulldown-cmark takes a `~` behind an escaped one for an end too");
        }
        let signs = l.text().match_indices("~~").any(|(at, _)| {
            let before = l.text()[..at].chars().next_back();
            let after = l.text()[at + 2..].chars().next();
            before.is_some_and(char::is_alphanumeric)
                && after.is_some_and(|c| !c.is_alphanumeric() && !c.is_whitespace())
        });
        if signs {
            return Some(
                "pulldown-cmark begins struck text also between a letter and a sign, where CommonMark has no mark",
            );
        }
        let rest = l.text().find("<!").map(|at| &l.text()[at..]);
        if rest.is_some_and(|r| !r.contains('>'))
            && lines[i + 1..].iter().any(|l| l.text().starts_with('>'))
        {
            return Some("pulldown-cmark ends a `<!` with the sign at the start of a quoted line");
        }
        let starts = l.text().trim_start();
        if matches!(l.kind(), LineKind::TableRow | LineKind::TableHead)
            && starts.starts_with(['>', '#', '`', '~', '<'])
        {
            return Some(
                "a row without a bar at its start can begin another block, and ends the table",
            );
        }
        if l.kind() == LineKind::TableHead
            && above.is_some_and(|l| is_text(l) && l.text().starts_with(' '))
        {
            return Some(
                "a line farther in can belong to an item above, and a table below it is a part of its text",
            );
        }
        let meet = |all: &[Piece]| {
            let is_lit = |p: &Piece| p.kind == PieceKind::Highlight;
            all.windows(2)
                .any(|p| (is_lit(&p[0]) || is_lit(&p[1])) && p[0].all().end == p[1].all().start)
        };
        if meet(&d.pieces(i)) {
            return Some(
                "highlighted text right beside other marks cannot be written anew, so signs in those stay",
            );
        }
        let starts_number = own
            .trim_start()
            .trim_start_matches(|c: char| c.is_ascii_digit());
        if own.starts_with(|c: char| c.is_ascii_digit())
            && ["**)", "**."].iter().any(|s| starts_number.starts_with(s))
        {
            return Some(
                "a number at the start of a line would begin a list if the sign behind it lost its format",
            );
        }
        let next = lines.get(i + 1);
        let one_column = l.text().matches('|').count() < 2;
        let dashes = |t: &str| {
            t.contains('-')
                && t.contains(['|', ':'])
                && t.trim_matches(['-', ':', '|', ' ']).is_empty()
        };
        if one_column && next.is_some_and(|n| dashes(n.text())) {
            return Some(
                "a table of one column is not one for everybody when it has fewer than two bars",
            );
        }
        if matches!(l.kind(), LineKind::Quote | LineKind::Item(_))
            && next.is_some_and(|n| {
                let own = &n.text()[n.prefix()..];
                own.contains('-')
                    && own.trim().trim_matches(['-', ':', '|', ' ']).is_empty()
                    && own.contains('|')
            })
        {
            return Some("a table within a quote or an item is text here");
        }
        let open = l.text().rfind("[[").map(|at| &l.text()[at..]);
        if open.is_some_and(|o| !o.contains("]]")) && next.is_some_and(|n| n.text().contains("]]"))
        {
            return Some("pulldown-cmark reads the name of a note over two lines");
        }
        let odd_dashes = |c: &str| {
            let c = c.trim();
            c.contains([':', ' '])
                && c.contains(['-', ':'])
                && c.trim_matches(['-', ':', ' ']).is_empty()
                && {
                    let inner = c.strip_prefix(':').unwrap_or(c);
                    let inner = inner.strip_suffix(':').unwrap_or(inner);
                    inner.is_empty() || inner.contains([' ', ':'])
                }
        };
        if l.text().contains("|-") && l.text().split('|').any(odd_dashes) {
            return Some(
                "pulldown-cmark takes a colon alone, or signs that are apart, for the dashes of a column",
            );
        }
        let is_dashes = |c: &str| !c.is_empty() && c.trim_matches(['-', ':', '|', ' ']).is_empty();
        if l.kind() == LineKind::TableRow && is_dashes(l.text()) && l.text().contains('-') {
            return Some("pulldown-cmark begins another table at a row of dashes");
        }
        let count = markdown_text::cells(l.text()).len();
        match l.kind() {
            LineKind::TableHead if above.is_some_and(is_text) && !own.starts_with('|') => {
                return Some(
                    "pulldown-cmark takes a line below text for a head only when it begins with a bar",
                );
            }
            LineKind::TableHead
                if above.is_some_and(is_text)
                    && lines.get(i + 1).is_some_and(|l| !l.text().contains('|')) =>
            {
                return Some(
                    "pulldown-cmark takes a line below text for a head only with a bar in the dashes",
                );
            }
            LineKind::TableHead | LineKind::TableRow if l.text().trim() == "|" => {
                return Some("a row of a table with nothing but a bar ends it");
            }
            LineKind::TableHead => cells_of_head = count,
            LineKind::TableRow if count > cells_of_head => {
                return Some("cells for which the head has none are left out");
            }
            _ => {}
        }
        if let LineKind::Item(it) = l.kind() {
            if own.trim().is_empty() {
                return Some(
                    "an item without a text: a line under it or above it takes it for something else",
                );
            }
            let is_above = |l: &markdown_text::Line| match l.kind() {
                LineKind::Item(above) => above.depth < it.depth,
                _ => is_text(l),
            };
            if it.number.is_some_and(|n| n != 1) && above.is_some_and(is_above) {
                return Some(
                    "a number other than 1 begins no list right below a text, that of an item above it included",
                );
            }
            let marker = l.text().trim_start();
            let marker = marker.trim_start_matches(|c: char| !c.is_whitespace());
            if marker.starts_with("     ") {
                return Some("five spaces behind a bullet or number begin code");
            }
        }
        let goes_on = |l: &markdown_text::Line| {
            matches!(l.kind(), LineKind::Quote | LineKind::Item(_))
                && !l.text()[l.prefix()..].trim().is_empty()
        };
        if l.kind() == LineKind::TableHead
            && lines[..i]
                .iter()
                .rev()
                .find(|l| !is_text(l))
                .is_some_and(goes_on)
        {
            return Some("a table right below a quote or an item is a part of its text");
        }
        let far_in =
            l.text().starts_with("    ") || l.text().trim_start_matches(' ').starts_with('\t');
        let far_in = far_in || (l.kind() == LineKind::Quote && own.starts_with("    "));
        if far_in && !matches!(l.kind(), LineKind::Code) {
            return Some(
                "a line that begins with four spaces is code, or belongs to an item above it",
            );
        }
    }
    None
}
