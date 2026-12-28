//! Markdown typed by hand in the formatted view. A typed sign is a character; it becomes a mark only together with
//! another one that was typed by hand too, in the same line, without the caret having left that in between.

use std::ops::Range;

use crate::document::Document;
use crate::formatted::Sort;
use crate::history::Run;
use crate::inline::{BOLD, CODE, HIGHLIGHT, ITALIC, Kind, Letter, Letters, Looks, STRUCK};
use crate::lines::Pos;
use crate::links::written_address;
use crate::read::{Facts, Fence, LineKind};
use crate::seen::Seen;

/// The letters of a line that were typed by hand, as ranges of what is seen, as long as nothing else was changed.
#[derive(Clone, Debug)]
pub(crate) struct ByHand {
    pub line: usize,
    revision: u64,
    parts: Vec<Range<usize>>,
}

impl ByHand {
    fn covers(&self, r: Range<usize>) -> bool {
        self.parts
            .iter()
            .any(|p| p.start <= r.start && r.end <= p.end)
    }

    fn came(&mut self, at: usize, len: usize) {
        let mut parts = Vec::with_capacity(self.parts.len() + 2);
        for p in &self.parts {
            if p.end <= at {
                parts.push(p.clone());
            } else if at <= p.start {
                parts.push(p.start + len..p.end + len);
            } else {
                parts.push(p.start..at);
                parts.push(at + len..p.end + len);
            }
        }
        parts.push(at..at + len);
        parts.sort_by_key(|p| p.start);
        self.parts.clear();
        for p in parts {
            match self.parts.last_mut() {
                Some(last) if last.end == p.start => last.end = p.end,
                _ => self.parts.push(p),
            }
        }
    }

    fn went(&mut self, r: &Range<usize>) {
        let place = |p: usize| {
            if p <= r.start {
                p
            } else {
                p.max(r.end) - r.len()
            }
        };
        for p in &mut self.parts {
            *p = place(p.start)..place(p.end);
        }
        self.parts.retain(|p| !p.is_empty());
    }
}

/// Signs that make marks, and what as many of them on both sides are.
fn look_of_signs(sign: char, count: usize) -> Option<Looks> {
    Some(match (sign, count) {
        ('*' | '_', 1) => ITALIC,
        ('*' | '_', 2) => BOLD,
        ('*' | '_', 3) => BOLD | ITALIC,
        ('~', 2) => STRUCK,
        ('=', 2) => HIGHLIGHT,
        ('`', 1) => CODE,
        _ => return None,
    })
}

/// The start of a line that some typed letters with a space behind them are.
fn is_line_start(typed: &str) -> bool {
    let digits = typed.bytes().take_while(u8::is_ascii_digit).count();
    let number = (1..=9).contains(&digits) && matches!(&typed[digits..], "." | ")");
    let heading = (1..=6).contains(&typed.len()) && typed.bytes().all(|b| b == b'#');
    number || heading || matches!(typed, "-" | "*" | "+" | ">")
}

impl Document {
    /// Makes characters for good of all signs that were typed so far.
    pub fn clear_typed_by_hand(&mut self) {
        self.by_hand = None;
    }

    /// What was typed by hand so far in the line of the caret, if it still holds.
    pub(crate) fn take_by_hand(&mut self) -> Option<ByHand> {
        let (line, revision) = (self.caret.line, self.revision());
        let held = self.by_hand.take();
        held.filter(|h| h.line == line && h.revision == revision)
    }

    fn hold(&mut self, held: Option<ByHand>, line: usize, change: impl FnOnce(&mut ByHand)) {
        let mut held = held.unwrap_or(ByHand {
            line,
            revision: 0,
            parts: Vec::new(),
        });
        change(&mut held);
        held.revision = self.revision();
        self.by_hand = Some(held);
    }

    /// Goes on with what was typed by hand after a change that nobody sees. The line may be farther down by now.
    pub(crate) fn go_on_by_hand(&mut self, held: Option<ByHand>, down: usize) {
        let revision = self.revision();
        self.by_hand = held.map(|h| ByHand {
            line: h.line + down,
            revision,
            ..h
        });
    }

    pub(crate) fn note_typed(&mut self, held: Option<ByHand>, line: usize, at: usize, len: usize) {
        self.hold(held, line, |h| h.came(at, len));
    }

    pub(crate) fn note_gone(&mut self, held: Option<ByHand>, line: usize, r: Range<usize>) {
        if held.is_some() {
            self.hold(held, line, |h| h.went(&r));
        }
    }

    /// Makes Markdown of what was typed by hand if this was the last sign of it, as a step of undo of its own.
    pub(crate) fn take_for_markdown(&mut self, typed: &str) {
        // Below a table the letter can have made one more row of the line.
        let is_text = self.sort(self.caret.line) == Sort::Text;
        let Some(sign) = typed.chars().next().filter(|_| is_text) else {
            return;
        };
        match sign {
            ' ' => self.take_line_start(),
            ')' => self.take_marks(Self::web_link),
            ']' if self.syntax().note_links => self.take_marks(Self::note_link),
            '*' | '_' | '~' | '=' | '`' => self.take_marks(Self::pair),
            _ => {}
        }
    }

    fn take_line_start(&mut self) {
        let c = self.caret;
        let Some(held) = &self.by_hand else { return };
        let v = self.letters_of(c.line);
        let at = v.of(c.col);
        if !held.covers(0..at) {
            return;
        }
        let l = &self.lines()[c.line];
        let start = v.text[..at].strip_suffix(' ').unwrap_or("");
        let boxed = matches!(start, "[ ]" | "[x]" | "[X]");
        let fits = match l.kind() {
            LineKind::Text => is_line_start(start),
            LineKind::Item(i) => boxed && i.check.is_none(),
            _ => false,
        };
        if !fits {
            return;
        }
        let prefix = format!("{}{start} ", &l.text()[..l.prefix()]);
        let mut rest = &l.text()[v.source(at, true).max(l.prefix())..];
        if start.starts_with('#') {
            rest = rest.trim_start();
        }
        let facts = Facts::of(&format!("{prefix}x"), self.syntax());
        if facts.prefix != prefix.len() || facts.kind == LineKind::Text {
            return;
        }
        let new = self.write_line(&prefix, self.letters_beside(c, true), rest);
        let (len, looks) = (l.text().len(), self.looks_to_type());
        self.by_hand = None;
        self.swap_part(c.line, 0..len, &new, Run::Alone);
        self.also(|d| d.put_at_letter(c.line, 0, looks, false));
        self.end_undo_run();
    }

    /// Whether a line holds nothing but what was typed by hand.
    fn is_by_hand(&self, line: usize, len: usize) -> bool {
        self.by_hand
            .as_ref()
            .is_some_and(|h| h.line == line && h.revision == self.revision() && h.covers(0..len))
    }

    /// The fence that was typed by hand alone on the last line of a block of code, at Enter: the block ends there, and
    /// the caret goes on below it.
    pub(crate) fn closes_block_by_hand(&mut self) -> bool {
        let c = self.caret;
        let block = self.lines()[c.line].block();
        let text = |l: usize| self.lines()[l].text();
        let own = text(c.line);
        let is_fence = Fence::of(own).is_some_and(|f| f.bare && f.count == own.len());
        let is_last = (c.line + 1..block.end).all(|l| self.lines()[l].kind() == LineKind::Fence);
        if !is_fence || !is_last || c.col != own.len() || !self.is_by_hand(c.line, own.len()) {
            return false;
        }
        let code: Vec<&str> = (block.start + 1..c.line).map(text).collect();
        // The signs that were typed, if the block can have them.
        let open = text(block.start);
        let start = open.trim_start_matches([' ', '\t', '`', '~']);
        let typed = Fence::of(own).filter(|f| {
            let ends = |l: &&str| Fence::of(l).is_some_and(|l| f.ends_with(&l));
            !code.iter().any(ends) && (f.sign == b'~' || !start.contains('`'))
        });
        let has = Fence::of(open);
        let fence = typed
            .or(has)
            .map(|f| char::from(f.sign).to_string().repeat(f.count));
        let fence = fence.unwrap_or_default();
        let indent = &open[..open.len() - open.trim_start().len()];
        let mut lines = vec![format!("{indent}{fence}{start}")];
        lines.extend(code.iter().map(|l| l.to_string()));
        if code.is_empty() {
            lines.push(String::new());
        }
        lines.push(format!("{indent}{fence}"));
        let at = block.start + lines.len();
        if !self.lines().get(block.end).is_some_and(Self::is_blank) {
            lines.push(String::new());
        }
        self.end_undo_run();
        self.swap_lines(block, &lines, (at, 0), 0);
        self.end_undo_run();
        true
    }

    /// Three backticks or three dashes that are alone on their line, at Enter.
    pub(crate) fn takes_block_from_hand(&mut self) -> bool {
        let c = self.caret;
        let v = self.letters_of(c.line);
        let l = &self.lines()[c.line];
        let whole = v.of(c.col) == v.text.len() && l.kind() == LineKind::Text;
        if !whole || !self.is_by_hand(c.line, v.text.len()) {
            return false;
        }
        let language = v.text.strip_prefix("```");
        let word = |t: &str| !t.contains(|c: char| c == '`' || c.is_whitespace());
        let new = match language {
            Some(l) if word(l) => vec![v.text.clone(), String::new(), "```".to_string()],
            _ if v.text == "---" => vec![v.text.clone(), String::new()],
            _ => return false,
        };
        self.swap_lines(c.line..c.line + 1, &new, (c.line + 1, 0), 0);
        true
    }

    /// Makes a change to the letters of the line that `find` gives, if the text can say it.
    fn take_marks(
        &mut self,
        find: fn(&Self, &mut Letters, &Seen, &ByHand, usize) -> Option<Found>,
    ) {
        let c = self.caret;
        let Some(held) = self.by_hand.clone() else {
            return;
        };
        let at = self.letters_of(c.line).of(c.col);
        let mut letters = self.single_letters(c.line);
        let seen = Seen::of_letters(letters.all.iter());
        let Some(found) = find(self, &mut letters, &seen, &held, at) else {
            return;
        };
        let l = &self.lines()[c.line];
        let (text, prefix, looks) = (l.text(), l.prefix(), seen.at(at - 1).0);
        let want = Seen::of_letters(letters.all.iter());
        // The signs as they were typed, without the backslashes that kept them from being marks.
        let mut raw = String::with_capacity(text.len());
        let mut col = prefix;
        for r in &found.signs {
            for s in &found.sources {
                if r.contains(&s.0) && s.1.len() > 1 && text[s.1.clone()].starts_with('\\') {
                    raw.push_str(&text[col..s.1.start]);
                    col = s.1.start + 1;
                }
            }
        }
        raw.push_str(&text[col..]);
        let new = self.write_line(&text[..prefix], letters, &raw);
        let read = Seen::of(&new, prefix.min(new.len())..new.len(), self.syntax());
        if !read.is_same(&want) {
            // No Markdown says it here, so the signs stay what they are.
            return;
        }
        let gone: usize = found.signs.iter().map(Range::len).sum();
        let len = text.len();
        self.end_undo_run();
        self.by_hand = None;
        self.swap_part(c.line, 0..len, &new, Run::Alone);
        self.also(|d| d.put_at_letter(c.line, at - gone, looks, false));
        self.end_undo_run();
        let line = c.line;
        self.hold(Some(held), line, |h| {
            for r in found.signs.iter().rev() {
                h.went(r);
            }
        });
        if found.note {
            let c = self.caret;
            let mut links = self.drawn_links(line).into_iter();
            let own = links.find(|p| p.close.end == c.col);
            self.written_link = own.map(|p| Pos::new(line, p.open.start));
        }
    }

    /// Marks around words: as many signs behind them as before them.
    fn pair(&self, letters: &mut Letters, seen: &Seen, held: &ByHand, at: usize) -> Option<Found> {
        let text = &seen.text;
        let sign = text[..at].chars().next_back()?;
        let is_word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        let is_space = |c: Option<char>| c.is_none_or(char::is_whitespace);
        // A sign in the name of a note is a part of that.
        let is_letter = |r: Range<usize>| seen.at(r.start).0 & CODE != 0 || seen.has_note(r);
        if is_letter(at - 1..at) {
            return None;
        }
        let run = |end: usize| end - text[..end].trim_end_matches(sign).len();
        let count = run(at);
        let look = look_of_signs(sign, count)?;
        let end = at - count;
        let after = text[at..].chars().next();
        let whole_words = look & (ITALIC | HIGHLIGHT) != 0;
        if is_space(text[..end].chars().next_back())
            || !held.covers(end..at)
            || after == Some(sign)
            || (whole_words && is_word(after))
        {
            return None;
        }
        let mut from = end;
        let open = loop {
            let last = text[..from].rfind(sign)? + 1;
            let first = last - run(last);
            let before = text[..first].chars().next_back();
            let opens = last < end
                && held.covers(first..last)
                && !is_word(before)
                && !is_space(text[last..].chars().next())
                && !is_letter(first..last);
            if opens && last - first == count {
                break first..last;
            }
            if opens && last - first > count && look_of_signs(sign, last - first).is_some() {
                // This is the first sign of the marks for those, which are still open.
                return None;
            }
            from = first;
        };
        let sources = places(letters);
        letters.all = std::mem::take(&mut letters.all)
            .into_iter()
            .zip(&sources)
            .filter_map(|(mut l, (place, _))| {
                if open.contains(place) || (end..at).contains(place) {
                    return None;
                }
                if open.end <= *place && *place < end {
                    l.looks |= look;
                }
                Some(l)
            })
            .collect();
        Some(Found {
            signs: vec![open, end..at],
            sources,
            note: false,
        })
    }

    /// `[words](address)`.
    fn web_link(
        &self,
        letters: &mut Letters,
        seen: &Seen,
        held: &ByHand,
        at: usize,
    ) -> Option<Found> {
        let before = &seen.text[..at];
        let middle = before.rfind("](")?;
        let address = &before[middle + 2..at - 1];
        let start = before[..middle].rfind(['[', ']'])?;
        let ok = before[start..].starts_with('[')
            && !before[start + 1..middle].trim().is_empty()
            && !address.is_empty()
            && !address.contains(|c: char| c.is_whitespace() || "<>".contains(c))
            && has_pairs(address)
            && held.covers(start..start + 1)
            && held.covers(middle..at)
            && seen.at(start).0 & CODE == 0
            && !seen.has_note(start..at);
        if !ok || (start..middle).any(|i| seen.text.is_char_boundary(i) && seen.at(i).1.is_some()) {
            return None;
        }
        let address = address.to_string();
        let sources = places(letters);
        // Those behind it count one more.
        let number = letters.all.iter().zip(&sources);
        let number = number.filter(|(_, (place, _))| *place < start);
        let number = number
            .filter_map(|(l, _)| l.link)
            .max()
            .map_or(0, |k| k + 1);
        for l in &mut letters.all {
            l.link = l.link.map(|k| if k >= number { k + 1 } else { k });
        }
        letters.links.insert(number, written_address(&address));
        letters.all = std::mem::take(&mut letters.all)
            .into_iter()
            .zip(&sources)
            .filter_map(|(mut l, (place, _))| {
                if *place == start || (middle..at).contains(place) {
                    return None;
                }
                if start < *place && *place < middle {
                    l.link = Some(number);
                }
                Some(l)
            })
            .collect();
        Some(Found {
            signs: vec![start..start + 1, middle..at],
            sources,
            note: false,
        })
    }

    /// `[[Note]]` and `[[Note|words]]`.
    fn note_link(
        &self,
        letters: &mut Letters,
        seen: &Seen,
        held: &ByHand,
        at: usize,
    ) -> Option<Found> {
        let inner = seen.text[..at].strip_suffix("]]")?;
        let start = inner.rfind("[[")?;
        let name = &inner[start + 2..];
        let words = name.find('|').map_or(0, |b| b + 1);
        let ok = !name.contains(['[', ']'])
            && name[..words].trim_end_matches('|').is_empty() != (words > 0)
            && !name[words..].is_empty()
            && held.covers(start..start + 2)
            && held.covers(inner.len()..at)
            && seen.at(start).0 & CODE == 0
            && !seen.has_note(start..at);
        if !ok {
            return None;
        }
        let sources = places(letters);
        let text = seen.text[start..at].to_string();
        let looks = seen.at(start).0;
        let from = sources.partition_point(|(place, _)| *place < start);
        let to = sources.partition_point(|(place, _)| *place < at);
        let link = letters.all[from].link;
        let whole = Letter {
            text,
            kind: Kind::Whole,
            ..Letter::new(' ', looks, link)
        };
        letters.all.splice(from..to, [whole]);
        Some(Found {
            signs: vec![start..start + 2 + words, inner.len()..at],
            sources,
            note: true,
        })
    }
}

/// Whether each round bracket has its partner. While one has none, the next `)` is a part of the address.
fn has_pairs(address: &str) -> bool {
    let mut open = 0;
    let fits = address.chars().all(|c| {
        open += i32::from(c == '(') - i32::from(c == ')');
        open >= 0
    });
    fits && open == 0
}

/// What typed signs make.
struct Found {
    /// The signs, which are not seen any more, as ranges of what was seen.
    signs: Vec<Range<usize>>,
    /// Where each letter is seen, and where it is in the line.
    sources: Vec<(usize, Range<usize>)>,
    /// A link to a note, whose name can still be changed.
    note: bool,
}

/// Where each letter is seen, and where it is in the line.
fn places(letters: &Letters) -> Vec<(usize, Range<usize>)> {
    let mut at = 0;
    let all = letters.all.iter().map(|l| {
        let here = (at, l.source.clone());
        at += Seen::of_letters(std::iter::once(l)).text.len();
        here
    });
    all.collect()
}
