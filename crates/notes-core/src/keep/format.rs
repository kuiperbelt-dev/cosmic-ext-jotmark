//! Bold, italic and struck text of a Keep note, from the HTML that Takeout writes beside the plain text. The words
//! always come from the plain text; the HTML only says how they look. Underline has no form in Markdown.
//!
//! The HTML is not trusted: it is read in one pass without recursion, and where it is odd, too deep or says other words
//! than the plain text, the note stays plain.

use crate::reading::{self, Piece, PieceKind};

const BOLD: u8 = 1;
const ITALIC: u8 = 2;
const STRUCK: u8 = 4;
const MARKS: [(u8, PieceKind, &str); 3] = [
    (BOLD, PieceKind::Bold, "**"),
    (ITALIC, PieceKind::Italic, "*"),
    (STRUCK, PieceKind::Struck, "~~"),
];

/// Elements within elements.
const DEPTH: usize = 64;
/// A longer line, or one with more marked stretches, stays plain: each stretch is checked by reading the line again.
const LINE: usize = 8 << 10;
const RUNS: usize = 64;

/// The looks of each character of `text` that is no white space, in order. Empty when nothing is marked or the HTML
/// does not say the same words.
pub(super) fn looks(html: &str, text: &str) -> Vec<u8> {
    let Some(read) = read(html) else {
        return Vec::new();
    };
    let said: String = read.iter().map(|(c, _)| *c).collect();
    if !said.split_whitespace().eq(text.split_whitespace()) {
        return Vec::new();
    }
    let looks: Vec<u8> = read
        .iter()
        .filter(|(c, _)| !c.is_whitespace())
        .map(|(_, l)| *l)
        .collect();
    if looks.iter().all(|l| *l == 0) {
        return Vec::new();
    }
    looks
}

/// The text of the HTML with the looks of each character. Paragraphs and breaks end lines.
fn read(html: &str) -> Option<Vec<(char, u8)>> {
    let mut out = Vec::new();
    let mut open: Vec<(String, u8)> = Vec::new();
    let mut rest = html;
    while !rest.is_empty() {
        let looks = open.last().map_or(0, |o| o.1);
        let tag = rest.strip_prefix('<').filter(|after| {
            after.starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?'))
        });
        let Some(after) = tag else {
            let (c, len) = character(rest)?;
            out.push((c, looks));
            rest = &rest[len..];
            continue;
        };
        if let Some(comment) = after.strip_prefix("!--") {
            rest = &comment[comment.find("-->")? + 3..];
            continue;
        }
        let end = tag_end(after)?;
        let tag = &after[..end];
        rest = &after[end + 1..];
        let closing = tag.starts_with('/');
        let tag = tag.trim_start_matches('/');
        let len = tag
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(tag.len());
        let name = tag[..len].to_ascii_lowercase();
        if matches!(
            name.as_str(),
            "p" | "div" | "br" | "li" | "h1" | "h2" | "h3"
        ) {
            out.push(('\n', 0));
        }
        if closing {
            if let Some(at) = open.iter().rposition(|o| o.0 == name) {
                open.truncate(at);
            }
            continue;
        }
        let void = matches!(name.as_str(), "" | "br" | "hr" | "img" | "meta" | "wbr");
        if void || tag.ends_with('/') {
            continue;
        }
        if open.len() == DEPTH {
            return None;
        }
        let own = match name.as_str() {
            "b" | "strong" => looks | BOLD,
            "i" | "em" => looks | ITALIC,
            "s" | "strike" | "del" => looks | STRUCK,
            _ => looks,
        };
        open.push((name, styled(&tag[len..], own)));
    }
    Some(out)
}

/// Where the `>` of a tag is; one within quotes is not it.
fn tag_end(tag: &str) -> Option<usize> {
    let mut quote = None;
    for (at, b) in tag.bytes().enumerate() {
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(at),
            None => {}
        }
    }
    None
}

/// The first character of a text, a character reference read as what it stands for, and its length in bytes.
fn character(text: &str) -> Option<(char, usize)> {
    let first = text.chars().next()?;
    let plain = (first, first.len_utf8());
    if first != '&' {
        return Some(plain);
    }
    let Some(end) = text.bytes().take(12).position(|b| b == b';') else {
        return Some(plain);
    };
    let c = match &text[1..end] {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some('\u{a0}'),
        name => match name.strip_prefix('#') {
            Some(n) => match n.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => n.parse().ok(),
            }
            .and_then(char::from_u32),
            None => None,
        },
    };
    Some(c.map_or(plain, |c| (c, end + 1)))
}

/// `looks` as changed by the `style` among a tag's attributes.
fn styled(attributes: &str, mut looks: u8) -> u8 {
    let space = |c: char| c.is_ascii_whitespace() || c == '/';
    let mut rest = attributes.trim_start_matches(space);
    while !rest.is_empty() {
        let len = rest
            .find(|c: char| space(c) || c == '=')
            .unwrap_or(rest.len());
        // A `=` without a name before it is passed over.
        let (name, after) = rest.split_at(len.max(1));
        rest = after.trim_start_matches(space);
        let Some(value) = rest.strip_prefix('=') else {
            continue;
        };
        let value = value.trim_start();
        let (value, after) = match value.chars().next() {
            Some(q @ ('"' | '\'')) => value[1..].split_once(q).unwrap_or((&value[1..], "")),
            _ => value.split_at(value.find(space).unwrap_or(value.len())),
        };
        rest = after.trim_start_matches(space);
        if !name.eq_ignore_ascii_case("style") {
            continue;
        }
        for declaration in value.split(';') {
            let Some((property, value)) = declaration.split_once(':') else {
                continue;
            };
            let value = value.trim().to_ascii_lowercase();
            let mut set = |bit: u8, on: bool| looks = if on { looks | bit } else { looks & !bit };
            match property.trim().to_ascii_lowercase().as_str() {
                "font-weight" => set(
                    BOLD,
                    matches!(value.as_str(), "bold" | "bolder")
                        || value.parse::<u16>().is_ok_and(|w| w >= 600),
                ),
                "font-style" => set(ITALIC, value.starts_with("italic") || value == "oblique"),
                // A line through an outer element goes through what is in it, whatever that says.
                "text-decoration" | "text-decoration-line" if value.contains("line-through") => {
                    set(STRUCK, true)
                }
                _ => {}
            }
        }
    }
    looks
}

/// Where a character of a line that is no white space stands in the line as written.
struct Letter {
    /// Where its sign begins: at the backslash before it, if it has one.
    lead: usize,
    start: usize,
    end: usize,
    looks: u8,
}

/// One kind of mark over the letters from `from` to `to`, both included.
#[derive(Clone, Copy)]
struct Run {
    bit: u8,
    from: usize,
    to: usize,
}

/// `plain`, the Markdown that shows `line` as it is, with marks for the looks of its letters. A stretch that Markdown
/// would read otherwise than meant gets none.
pub(super) fn marked(line: &str, plain: String, looks: &[u8]) -> String {
    if looks.iter().all(|l| *l == 0) || plain.len() > LINE {
        return plain;
    }
    let prefix = reading::read(&plain).lines()[0].prefix();
    // `plain` is `line` with backslashes added. Matched from the end, an added one stands before its sign.
    let mut letters = Vec::with_capacity(looks.len());
    let mut at = plain.len();
    let mut own = looks.iter().rev();
    for c in line.chars().rev() {
        let Some(found) = plain[..at].rfind(c) else {
            return plain;
        };
        at = found;
        if !c.is_whitespace() {
            let looks = own.next().copied().unwrap_or(0);
            letters.push(Letter {
                lead: found,
                start: found,
                end: found + c.len_utf8(),
                looks: if found < prefix { 0 } else { looks },
            });
        }
    }
    letters.reverse();
    let mut end = 0;
    for l in &mut letters {
        let between = &plain[end..l.start];
        l.lead = end + between.len() - between.trim_start().len();
        end = l.end;
    }
    let mut runs = Vec::new();
    for (bit, ..) in MARKS {
        let mut from = None;
        for i in 0..=letters.len() {
            let on = letters.get(i).is_some_and(|l| l.looks & bit != 0);
            match from {
                None if on => from = Some(i),
                Some(f) if !on => {
                    runs.extend(flanked(&plain, &letters, bit, f, i));
                    from = None;
                }
                _ => {}
            }
        }
    }
    if runs.len() > RUNS {
        return plain;
    }
    if let Some(all) = written(&plain, prefix, &letters, &runs) {
        return all;
    }
    let mut taken = Vec::new();
    let mut best = None;
    for run in runs {
        taken.push(run);
        match written(&plain, prefix, &letters, &taken) {
            Some(more) => best = Some(more),
            None => {
                taken.pop();
            }
        }
    }
    best.unwrap_or(plain)
}

/// Punctuation and symbols, as CommonMark has them.
fn is_punctuation(c: char) -> bool {
    !c.is_alphanumeric() && !c.is_whitespace() && !c.is_control()
}

/// CommonMark's rule for a sign that opens a mark: `outer` is the character before it, `inner` the one after it. For a
/// sign that closes one it is the other way around.
fn flanks(outer: Option<char>, inner: Option<char>) -> bool {
    let apart = |c: Option<char>| c.is_none_or(char::is_whitespace);
    !apart(inner)
        && (!inner.is_some_and(is_punctuation) || apart(outer) || outer.is_some_and(is_punctuation))
}

/// The run over the letters `from..to`, with the punctuation at its ends left outside where other programs would
/// otherwise show the signs: `**Note**:buy`. None when nothing is left.
fn flanked(
    plain: &str,
    letters: &[Letter],
    bit: u8,
    mut from: usize,
    mut to: usize,
) -> Option<Run> {
    let closes = |i: usize| {
        let l = &letters[i];
        flanks(
            plain[l.end..].chars().next(),
            plain[..l.end].chars().next_back(),
        )
    };
    let opens = |i: usize| {
        let l = &letters[i];
        flanks(
            plain[..l.lead].chars().next_back(),
            plain[l.lead..].chars().next(),
        )
    };
    while from < to && !closes(to - 1) {
        to -= 1;
    }
    while from < to && !opens(from) {
        from += 1;
    }
    (from < to).then(|| Run {
        bit,
        from,
        to: to - 1,
    })
}

/// The line with marks for these runs, when every mark is read as one and all else is read as before.
fn written(plain: &str, prefix: usize, letters: &[Letter], runs: &[Run]) -> Option<String> {
    let mut wanted = vec![0u8; letters.len()];
    for r in runs {
        wanted[r.from..=r.to].iter_mut().for_each(|w| *w |= r.bit);
    }
    // How many letters from each one on keep a mark: the longest is opened first, around the others.
    let lasts = |bit: u8, i: usize| wanted[i..].iter().take_while(|w| *w & bit != 0).count();
    let sign = |bit: u8| MARKS.iter().find(|m| m.0 == bit).map_or("", |m| m.2);

    let mut out = String::with_capacity(plain.len() + 8 * runs.len());
    // The bytes of the signs added, each with the mark it is for.
    let mut added: Vec<(usize, u8)> = Vec::new();
    // Where each sign begins and ends, and whether it opens its mark.
    let mut signs: Vec<(usize, usize, bool)> = Vec::new();
    let mut put = |out: &mut String, bit: u8, opens: bool| {
        let s = sign(bit);
        signs.push((out.len(), out.len() + s.len(), opens));
        added.extend((out.len()..out.len() + s.len()).map(|at| (at, bit)));
        out.push_str(s);
    };
    let mut open: Vec<u8> = Vec::new();
    let mut at = 0;
    for (i, letter) in letters.iter().enumerate() {
        let want = wanted[i];
        if let Some(first) = open.iter().position(|b| want & b == 0) {
            for bit in open.drain(first..).rev() {
                put(&mut out, bit, false);
            }
        }
        // Marks open behind the space between two letters, and before the backslash of a sign.
        let between = &plain[at..letter.start];
        let space = between.len() - between.trim_start().len();
        out.push_str(&between[..space]);
        let mut new: Vec<u8> = MARKS
            .iter()
            .map(|m| m.0)
            .filter(|b| want & b != 0 && !open.contains(b))
            .collect();
        new.sort_by_key(|b| std::cmp::Reverse(lasts(*b, i)));
        for bit in new {
            put(&mut out, bit, true);
            open.push(bit);
        }
        out.push_str(&between[space..]);
        out.push_str(&plain[letter.start..letter.end]);
        at = letter.end;
    }
    for bit in open.into_iter().rev() {
        put(&mut out, bit, false);
    }
    out.push_str(&plain[at..]);
    // Signs of one character that stand together are one run to CommonMark.
    let bytes = out.as_bytes();
    let flanked = signs.iter().all(|&(mut start, mut end, opens)| {
        let c = bytes[start];
        while added
            .binary_search_by_key(&start.wrapping_sub(1), |a| a.0)
            .is_ok()
            && bytes[start - 1] == c
        {
            start -= 1;
        }
        while added.binary_search_by_key(&end, |a| a.0).is_ok() && bytes[end] == c {
            end += 1;
        }
        let (before, after) = (out[..start].chars().next_back(), out[end..].chars().next());
        match opens {
            true => flanks(before, after),
            false => flanks(after, before),
        }
    });
    if !flanked {
        return None;
    }
    reads_as_meant(plain, &out, prefix, &added).then_some(out)
}

fn reads_as_meant(plain: &str, out: &str, prefix: usize, added: &[(usize, u8)]) -> bool {
    let (was, is) = (reading::read(plain), reading::read(out));
    let (was, is) = (&was.lines()[0], &is.lines()[0]);
    if was.kind() != is.kind() || was.prefix() != is.prefix() {
        return false;
    }
    // The signs that are read as marks, and every other piece by where it stands in the plain line.
    fn walk(
        pieces: &[Piece],
        back: &dyn Fn(usize) -> usize,
        signs: &mut Vec<(usize, u8)>,
        others: &mut Vec<(usize, usize, usize, usize)>,
    ) {
        for p in pieces {
            match MARKS.iter().find(|m| m.1 == p.kind) {
                Some(m) => signs.extend(p.open.clone().chain(p.close.clone()).map(|i| (i, m.0))),
                None => others.push((
                    back(p.open.start),
                    back(p.text.start),
                    back(p.text.end),
                    back(p.close.end),
                )),
            }
            walk(&p.inside, back, signs, others);
        }
    }
    let back = |i: usize| i - added.partition_point(|a| a.0 < i);
    let (mut signs, mut others) = (Vec::new(), Vec::new());
    walk(
        &reading::pieces(out, prefix..out.len()),
        &back,
        &mut signs,
        &mut others,
    );
    let (mut own_signs, mut own_others) = (Vec::new(), Vec::new());
    walk(
        &reading::pieces(plain, prefix..plain.len()),
        &|i| i,
        &mut own_signs,
        &mut own_others,
    );
    signs.sort_unstable();
    others.sort_unstable();
    own_others.sort_unstable();
    own_signs.is_empty() && signs == added && others == own_others
}
