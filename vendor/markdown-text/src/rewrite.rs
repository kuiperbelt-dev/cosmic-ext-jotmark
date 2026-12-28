//! Markdown for the letters of a line in the formatted view. What is written is read again before it counts: first the
//! smallest change of the text, then with a backslash, then with the marks around it written anew.

use std::ops::Range;

use crate::document::Document;
use crate::formatted::Sort;
use crate::history::Run;
use crate::inline::{Escaping, Kind, Letter, Letters, Looks, as_text};
use crate::limit::Limit;
use crate::lines::Pos;
use crate::read::{Facts, Item, LineKind};
use crate::seen::Seen;

/// Letters that go into a line.
#[derive(Clone, Copy)]
pub(crate) struct New<'a> {
    pub text: &'a str,
    pub looks: Looks,
    /// The web link of the line that they are in.
    pub link: Option<usize>,
}

/// What a line has to be read as.
struct Wanted<'a> {
    kind: LineKind,
    prefix: usize,
    seen: &'a Seen,
    /// How many marks may have a space at an inner side, as in the text before.
    loose: usize,
    /// How many links may be pictures for other programs, as in the text before.
    pictures: usize,
}

/// What letters may lose where no Markdown says all of it. An address, for one, takes in a link right behind it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Less {
    Nothing,
    /// Bare addresses and tags become letters like others.
    Addresses,
    Looks,
    Links,
    Everything,
}

impl Less {
    fn take_from(self, letters: &mut Letters) {
        if matches!(self, Less::Links | Less::Everything) {
            letters.all.iter_mut().for_each(|l| l.link = None);
        }
        if matches!(self, Less::Addresses | Less::Everything) {
            let plain = self == Less::Everything;
            let words = |l: &Letter| {
                let (looks, link) = if plain { (0, None) } else { (l.looks, l.link) };
                let is_word = plain || l.kind == Kind::Whole && !l.text.starts_with("[[");
                if !is_word {
                    return vec![l.clone()];
                }
                let new = |c| Letter::new(c, looks, link);
                l.shown().chars().map(new).collect()
            };
            let all: Vec<Vec<Letter>> = letters.all.iter().map(words).collect();
            letters.all = all.concat();
        }
    }
}

/// Whether two kinds are the same but for what the lines around say: how deep an item is.
fn is_same_kind(a: LineKind, b: LineKind) -> bool {
    match (a, b) {
        (LineKind::Item(a), LineKind::Item(b)) => {
            (a.number.is_some(), a.check) == (b.number.is_some(), b.check)
        }
        (a, b) => a == b,
    }
}

impl Document {
    fn reads_as(&self, line: &str, want: &Wanted) -> bool {
        let facts = Facts::of(line, self.syntax());
        let kind = match facts.kind {
            // It is for the app to say what it is, and text until then.
            LineKind::Embed { .. } if want.kind != LineKind::Text => return false,
            LineKind::Embed { .. } => LineKind::Text,
            kind => kind,
        };
        // Spaces before the first letter of a heading are part of its start.
        let heading = matches!(kind, LineKind::Heading(_)) && facts.prefix > want.prefix;
        if !is_same_kind(kind, want.kind)
            || facts.opens_code()
            || (facts.prefix != want.prefix && !heading)
        {
            return false;
        }
        let seen = Seen::of(line, facts.prefix..line.len(), self.syntax());
        if seen.loose > want.loose || seen.pictures > want.pictures {
            return false;
        }
        if heading {
            let mut all = want.seen.clone();
            let spaces = all.text.len() - all.text.trim_start().len();
            all.splice(0..spaces, &Seen::default());
            return seen.is_same(&all);
        }
        seen.is_same(want.seen)
    }

    /// A line with a backslash at its start where the letters there would make another kind of line of it.
    fn kept_as(&self, line: String, kind: LineKind, prefix: usize) -> String {
        let facts = Facts::of(&line, self.syntax());
        let same = is_same_kind(facts.kind, kind) && facts.prefix == prefix;
        if same && !facts.opens_code() {
            return line;
        }
        match kind {
            LineKind::Text => as_text(&line, false, self.syntax()),
            LineKind::Item(Item { check: None, .. }) if line[prefix..].starts_with('[') => {
                format!("{}\\{}", &line[..prefix], &line[prefix..])
            }
            _ => line,
        }
    }

    /// The letters of a line, with tags and addresses as single ones.
    pub(crate) fn single_letters(&self, line: usize) -> Letters {
        let l = &self.lines()[line];
        let mut out = Letters::read(l.text(), l.prefix()..l.text().len(), self.syntax());
        out.all = apart(std::mem::take(&mut out.all));
        out
    }

    /// Markdown of letters behind the start of a line. `raw` is taken if it is read so.
    pub(crate) fn write_line(&self, prefix: &str, mut letters: Letters, raw: &str) -> String {
        if letters.all.is_empty() && raw.is_empty() {
            // The `#` of a heading without a text has no space behind it, and would be a sign before a letter.
            return prefix.to_string();
        }
        let facts = Facts::of(&format!("{prefix}x"), self.syntax());
        let kind = match prefix {
            "" => LineKind::Text,
            _ => facts.kind,
        };
        let seen = Seen::of_letters(letters.all.iter());
        let raw = format!("{prefix}{raw}");
        let loose = Seen::of(&raw, prefix.len()..raw.len(), self.syntax()).loose;
        let pictures = letters.pictures();
        let reads = |line: &str, seen: &Seen| {
            let want = Wanted {
                kind,
                prefix: prefix.len(),
                seen,
                loose,
                pictures,
            };
            self.reads_as(line, &want)
        };
        let fixed = self.kept_as(raw.clone(), kind, prefix.len());
        for line in [raw, fixed] {
            if reads(&line, &seen) {
                return line;
            }
        }
        let ways = [Escaping::Kept, Escaping::Needed, Escaping::All];
        let whole = |new: &str| self.kept_as(format!("{prefix}{new}"), kind, prefix.len());
        let all = [Less::Addresses, Less::Looks, Less::Links, Less::Everything];
        for less in all {
            less.take_from(&mut letters);
            let new = letters.write(&ways, true, self.syntax(), &Limit::none(), |new, all| {
                let seen = Seen::of_letters(all.all.iter());
                reads(&whole(new), &seen)
            });
            if let Some(new) = new {
                return whole(&new);
            }
        }
        whole(&letters.all.iter().map(Letter::shown).collect::<String>())
    }

    /// A line with some of its letters, a range of what is seen, in place of others. `spaces` before them take the looks
    /// of the new ones. `strict`: no other letter may look otherwise than before.
    pub(crate) fn with_letters(
        &self,
        line: usize,
        gone: &Range<usize>,
        new: New,
        spaces: usize,
        strict: bool,
    ) -> Option<(Range<usize>, String)> {
        let l = &self.lines()[line];
        let (text, prefix) = (l.text(), l.prefix());
        let v = self.letters_of(line);
        let before = Seen::of(text, prefix..text.len(), self.syntax());
        let mut seen = before.clone();
        if spaces > 0 {
            let r = gone.start - spaces..gone.start;
            let same = Seen::letters(&before.text[r.clone()], new.looks, new.link);
            seen.splice(r, &same);
        }
        seen.splice(gone.clone(), &Seen::letters(new.text, new.looks, new.link));
        let want = Wanted {
            kind: l.facts.kind,
            prefix,
            seen: &seen,
            loose: before.loose,
            pictures: before.pictures,
        };
        let is_space = new.text.trim().is_empty();
        let sides = |at: usize| self.sides(line, &v, at);
        let places: Vec<Range<usize>> = if gone.is_empty() {
            let found = self.pieces(line);
            let mut all = sides(gone.start);
            let of = |c: &usize| crate::command::looks_at(&found, *c);
            if is_space {
                // Marks do not end at a space, so it goes to where the fewest are.
                all.sort_by_key(|c| of(c).count_ones());
            } else {
                let link = if new.link.is_some() {
                    crate::inline::LINK
                } else {
                    0
                };
                all.sort_by_key(|c| of(c) != new.looks | link);
            }
            all.into_iter().map(|c| c..c).collect()
        } else {
            let start = *sides(gone.start).last()?;
            let r = start..sides(gone.end)[0];
            let (a, b) = (Pos::new(line, r.start), Pos::new(line, r.end));
            let r = if new.text.is_empty() {
                self.emptied(a, b).0
            } else {
                r
            };
            std::iter::once(r).collect()
        };
        let sign = new.text.len() == 1 && new.text.starts_with(|c: char| c.is_ascii_punctuation());
        let escaped = sign.then(|| format!("\\{}", new.text));
        for r in &places {
            for new in [Some(new.text), escaped.as_deref()].into_iter().flatten() {
                let whole = format!("{}{new}{}", &text[..r.start], &text[r.end..]);
                if self.reads_as(&whole, &want) {
                    return Some((r.clone(), new.to_string()));
                }
                let kept = self.kept_as(whole.clone(), l.facts.kind, prefix);
                if kept != whole && self.reads_as(&kept, &want) {
                    return Some((0..text.len(), kept));
                }
            }
        }
        // The marks around are written anew, and if that does not do all of the line.
        let old = self.single_letters(line);
        let mut end = 0;
        let ends: Vec<usize> = old
            .all
            .iter()
            .map(|l| {
                end += Seen::of_letters(std::iter::once(l)).text.len();
                end
            })
            .collect();
        let n = ends.partition_point(|e| *e <= gone.start - spaces);
        let m = ends.partition_point(|e| *e <= gone.end).max(n);
        let mut middle: Vec<Letter> =
            old.all[n..ends.partition_point(|e| *e <= gone.start)].to_vec();
        for l in &mut middle {
            (l.looks, l.link) = (new.looks, new.link);
        }
        middle.extend(
            new.text
                .chars()
                .map(|c| Letter::new(c, new.looks, new.link)),
        );
        let found = self.pieces(line);
        let (first, last) = (sides(gone.start - spaces)[0], *sides(gone.end).last()?);
        let touched = found
            .iter()
            .filter(|p| p.all().start <= last && first <= p.all().end);
        let near = touched.fold(first..last, |r, p| {
            r.start.min(p.all().start)..r.end.max(p.all().end)
        });
        let ways = [Escaping::Kept, Escaping::Needed, Escaping::All];
        let all = prefix..text.len();
        // With every sign written behind a backslash an address is none any more, so that comes after the rest.
        let fewer = if text.contains("://") { 2 } else { 3 };
        for (r, less, ways) in [
            (near.clone(), Less::Nothing, &ways[..fewer]),
            (all.clone(), Less::Nothing, &ways[..fewer]),
            (near.clone(), Less::Nothing, &ways[..]),
            (all.clone(), Less::Nothing, &ways[..]),
            (near.clone(), Less::Addresses, &ways[..]),
            (all.clone(), Less::Looks, &ways[..]),
            (near, Less::Everything, &ways[..]),
            (all.clone(), Less::Links, &ways[..]),
            (all, Less::Everything, &ways[..]),
        ] {
            if less != Less::Nothing && strict {
                break;
            }
            let from = old.all.partition_point(|l| l.source.start < r.start).min(n);
            let to = old.all.partition_point(|l| l.source.start < r.end).max(m);
            let mut part = Letters {
                all: [&old.all[from..n], &middle, &old.all[m..to]].concat(),
                links: old.links.clone(),
                low: old.low,
            };
            less.take_from(&mut part);
            let give_up = !matches!(less, Less::Nothing | Less::Addresses);
            let whole = |new: &str| {
                let all = format!("{}{new}{}", &text[..r.start], &text[r.end..]);
                self.kept_as(all, l.facts.kind, prefix)
            };
            let new = part.write(ways, give_up, self.syntax(), &Limit::none(), |new, now| {
                let letters = old.all[..from].iter().chain(&now.all).chain(&old.all[to..]);
                let seen = Seen::of_letters(letters);
                let same = Wanted {
                    seen: if strict { want.seen } else { &seen },
                    ..want
                };
                self.reads_as(&whole(new), &same)
            });
            if let Some(new) = new {
                return Some((0..text.len(), whole(&new)));
            }
        }
        None
    }

    /// Puts text in place of a range of a line. What both have at their ends stays.
    pub(crate) fn swap_part(&mut self, line: usize, r: Range<usize>, new: &str, run: Run) {
        let start = self.offset(Pos::new(line, 0));
        self.swap_least(start + r.start..start + r.end, new, run);
    }

    fn swap_least(&mut self, r: Range<usize>, new: &str, run: Run) {
        let old = self.lines.slice(r.clone());
        let same = |a: &mut dyn Iterator<Item = (char, char)>| -> usize {
            a.take_while(|(x, y)| x == y)
                .map(|(x, _)| x.len_utf8())
                .sum()
        };
        let front = same(&mut old.chars().zip(new.chars()));
        let (old, new) = (&old[front..], &new[front..]);
        let back = same(&mut old.chars().rev().zip(new.chars().rev()));
        // Not between the two bytes of a line ending.
        let back = if new[new.len() - back..].starts_with('\n') {
            back - 1
        } else {
            back
        };
        let new = &new[..new.len() - back];
        self.change(r.start + front..r.end - back, new, run, None);
    }

    /// Puts lines in place of others, and the caret between two letters of one of them.
    pub(crate) fn swap_lines(
        &mut self,
        lines: Range<usize>,
        new: &[String],
        (line, at): (usize, usize),
        looks: Looks,
    ) {
        let last = lines.end - 1;
        let start = self.offset(Pos::new(lines.start, 0));
        let end = self.offset(Pos::new(last, self.lines()[last].text().len()));
        let text = new.join(self.newline());
        self.also_after(
            |d| d.swap_least(start..end, &text, Run::Alone),
            line,
            at,
            looks,
        );
    }

    /// Makes a change and puts the caret between two letters, which belongs to the same step.
    fn also_after(&mut self, change: impl FnOnce(&mut Self), line: usize, at: usize, looks: Looks) {
        let revision = self.revision();
        change(self);
        let put = |d: &mut Self| match d.sort(line) {
            Sort::Text => d.put_at_letter(line, at, looks, false),
            // Below a table a line with bars becomes one more row of it.
            Sort::AsItIs => {
                let col = d.letters_in_row(line).source(at, true);
                d.put_caret(Pos::new(line, col));
            }
            _ => {
                let len = d.lines()[line].text().len();
                d.put_caret(Pos::new(line, at.min(len)));
            }
        };
        if self.revision() == revision {
            put(self);
        } else {
            self.also(put);
        }
    }

    /// Puts the caret before the last letters of a line, so many bytes of them. The first ones may be part of its start
    /// by now: spaces before the text of a heading are.
    pub(crate) fn put_before_rest(&mut self, line: usize, rest: usize, looks: Looks, link: bool) {
        let len = self.letters_of(line).text.len();
        self.put_at_letter(line, len.saturating_sub(rest), looks, link);
    }
}

/// Tags and addresses as their letters. They come about again from those.
pub(crate) fn apart(all: Vec<Letter>) -> Vec<Letter> {
    let mut out = Vec::with_capacity(all.len());
    for l in all {
        if l.kind != Kind::Whole || l.text.starts_with("[[") {
            out.push(l);
            continue;
        }
        out.extend(l.text.char_indices().map(|(i, c)| Letter {
            source: l.source.start + i..l.source.start + i + c.len_utf8(),
            ..Letter::new(c, l.looks, l.link)
        }));
    }
    out
}

/// Letters behind others, with their links.
pub(crate) fn append(to: &mut Letters, mut more: Letters) {
    let count = to.links.len();
    for l in &mut more.all {
        l.link = l.link.map(|k| k + count);
    }
    to.links.append(&mut more.links);
    to.all.append(&mut more.all);
    to.low |= more.low;
}
