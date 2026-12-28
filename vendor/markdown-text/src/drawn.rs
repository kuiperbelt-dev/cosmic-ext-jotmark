//! Moving and editing where links stay drawn. Their brackets and addresses are hidden even with the caret in them, so
//! the caret steps over those, and no edit takes a part of them.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use crate::document::Document;
use crate::enter::around;
use crate::history::{Places, Run};
use crate::inline::Letters;
use crate::lines::Pos;
use crate::notes::parted;
use crate::pieces::{Piece, PieceKind, pieces};
use crate::shown::{LinkMarks, Reveal};

/// A line without the hidden parts of its drawn links. Each place in it is one byte of it but may be two in the source,
/// before and behind a hidden part.
pub(crate) struct Visible {
    pub text: String,
    /// The hidden parts, in the source, and whether each is a backslash, which belongs to the sign behind it.
    pub hidden: Vec<(Range<usize>, bool)>,
}

impl Visible {
    /// `line` without its hidden parts.
    pub fn new(line: &str, hidden: Vec<(Range<usize>, bool)>) -> Self {
        let mut text = String::with_capacity(line.len());
        let mut at = 0;
        for (h, _) in &hidden {
            text.push_str(&line[at..h.start]);
            at = h.end;
        }
        text.push_str(&line[at..]);
        Visible { text, hidden }
    }

    pub fn of(&self, col: usize) -> usize {
        let hidden = self.hidden.iter().take_while(|(h, _)| h.start < col);
        col - hidden.map(|(h, _)| h.end.min(col) - h.start).sum::<usize>()
    }

    /// The source byte right behind what comes before a place, or right before what comes after it.
    pub fn source(&self, at: usize, behind: bool) -> usize {
        let mut col = at;
        for (h, backslash) in &self.hidden {
            if h.start < col || (h.start == col && !behind && !backslash) {
                col += h.len();
            } else {
                break;
            }
        }
        col
    }
}

/// What to do with a link whose text goes completely.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Emptied {
    /// Its marks go too.
    Goes,
    /// Another text takes the place of its own.
    Refilled,
}

impl Document {
    /// The links of a line that are drawn and not open as text.
    pub(crate) fn drawn_links(&self, line: usize) -> Vec<Piece> {
        fn gather(all: Vec<Piece>, open: Option<usize>, out: &mut Vec<Piece>) {
            for p in all {
                match p.kind {
                    PieceKind::Web | PieceKind::Note if Some(p.open.start) == open => {}
                    PieceKind::Web | PieceKind::Note => out.push(p),
                    _ => gather(p.inside, open, out),
                }
            }
        }
        let mut out = Vec::new();
        let text = self.line(line).map_or("", |l| l.text());
        if !self.as_text && !self.links_are_text() && (text.contains("](") || text.contains("[[")) {
            let open = self.open_link.filter(|p| p.line == line).map(|p| p.col);
            gather(self.pieces(line), open, &mut out);
        }
        out
    }

    fn visible(&self, line: usize) -> Option<Visible> {
        let links = self.drawn_links(line);
        if links.is_empty() {
            return None;
        }
        let source = self.lines()[line].text();
        let marks = links.into_iter().flat_map(|p| [p.open, p.close]);
        Some(Visible::new(source, marks.map(|r| (r, false)).collect()))
    }

    /// The next visible character on or back within the line. The start and the end of a line are places of their own
    /// where a link begins or ends there.
    pub(crate) fn next_drawn(&self, p: Pos, on: bool) -> Option<Pos> {
        let v = self.visible(p.line)?;
        let (at, len) = (v.of(p.col), self.lines()[p.line].text().len());
        let start = self.start_of(p);
        let col = if on {
            match v.text[at..].graphemes(true).next() {
                Some(g) => v.source(at + g.len(), true),
                None if p.col < len => len,
                None => return None,
            }
        } else if p.col > start && at == v.of(start) {
            start
        } else {
            let g = v.text[..at].graphemes(true).next_back()?;
            v.source(at - g.len(), false)
        };
        Some(Pos::new(p.line, col))
    }

    /// Where the text of a line begins for a place in it: behind the bullet or `#`, but for a place in that.
    fn start_of(&self, p: Pos) -> usize {
        let prefix = self.lines()[p.line].prefix();
        if p.col >= prefix { prefix } else { 0 }
    }

    /// As `next_word` finds it, without what is hidden.
    pub(crate) fn next_drawn_word(&self, p: Pos, on: bool) -> Option<Pos> {
        let v = self.visible(p.line)?;
        let at = v.of(p.col);
        let mut words = v.text.unicode_word_indices();
        let col = if on {
            let end = words.map(|(i, w)| i + w.len()).find(|e| *e > at);
            match end {
                Some(e) => v.source(e, true),
                None => self.lines()[p.line].text().len(),
            }
        } else {
            words
                .rfind(|(i, _)| *i < at)
                .map_or(0, |(i, _)| v.source(i, false))
        };
        (col != p.col).then_some(Pos::new(p.line, col))
    }

    /// The word or sign at a place, for a double click.
    pub(crate) fn drawn_word_at(&self, p: Pos) -> Option<Range<usize>> {
        let v = self.visible(p.line)?;
        let at = v.of(p.col);
        let mut words = v.text.split_word_bound_indices();
        let (i, w) = words.find(|(i, w)| at < i + w.len())?;
        Some(v.source(i, false)..v.source(i + w.len(), true))
    }

    /// A place at the start or end of a line's visible text, moved out of a drawn link that begins or ends there.
    pub fn outside_link(&self, p: Pos, end: bool) -> Pos {
        if self.is_formatted() {
            return self.outside_box(p, end);
        }
        let Some(v) = self.visible(p.line) else {
            return p;
        };
        let edge = if end {
            self.lines()[p.line].text().len()
        } else {
            self.start_of(p)
        };
        if v.of(edge) == v.of(p.col) {
            Pos::new(p.line, edge)
        } else {
            p
        }
    }

    // What is open

    /// Shows all marks of a link that begins at a place until the caret leaves it.
    pub(crate) fn open_link_at(&mut self, at: Pos) {
        self.open_link = Some(at);
        self.reopen();
    }

    pub(crate) fn show_address(&mut self) {
        if let Some((r, _)) = self.link_around(self.caret) {
            self.open_link_at(Pos::new(self.caret.line, r.start));
        }
    }

    /// Whether links open where the caret touches them, as other Markdown does, and are not drawn all the time.
    pub fn set_links_as_text(&mut self, on: bool) {
        if self.links_as_text != on {
            self.links_as_text = on;
            self.reopen();
        }
    }

    /// Only where the signs at the caret are on show.
    pub fn links_are_text(&self) -> bool {
        self.links_as_text && !self.is_formatted()
    }

    /// Which links show their marks with the caret in them.
    pub(crate) fn link_marks(&self, line: usize) -> LinkMarks {
        match self.open_link {
            _ if self.links_are_text() => LinkMarks::Touched,
            Some(p) if p.line == line => LinkMarks::Of(p.col),
            _ => LinkMarks::Hidden,
        }
    }

    pub(crate) fn reveal_at(&self, line: usize, col: usize) -> Reveal {
        if self.is_formatted() {
            return self.reveal_formatted(line);
        }
        Reveal::At(col, self.link_marks(line))
    }

    /// Closes the open link when the caret has left it. A caret that was put into an address opens that,
    /// but not in the formatted view, where it cannot be there.
    pub(crate) fn settle_open_link(&mut self) {
        let c = self.caret;
        if let Some(p) = self.written_link {
            let link = self.link_starting(p).filter(|_| p.line == c.line);
            self.written_link = link
                .is_some_and(|r| (r.start..=r.end).contains(&c.col))
                .then_some(p);
        }
        if let Some(p) = self.open_link {
            let text = self.lines().get(p.line).map_or("", |l| l.text());
            let begins = text.get(p.col..).is_some_and(|t| t.starts_with('['));
            let here = p.line == c.line && p.col <= c.col && begins;
            // One that is only half written is no link yet.
            let left = || {
                self.link_starting(p)
                    .is_some_and(|r| !(r.start..=r.end).contains(&c.col))
            };
            if !here || left() {
                self.open_link = None;
            }
        }
        // What is half written may stand before a link that is whole.
        let is_whole = |p: Pos| self.link_starting(p).is_some();
        if !self.is_formatted() && !self.open_link.is_some_and(is_whole) {
            let holds = |r: &Range<usize>| r.start < c.col && c.col < r.end;
            let links = self.drawn_links(c.line);
            let inside = links.iter().find(|p| holds(&p.open) || holds(&p.close));
            let inside = inside.map(|p| Pos::new(c.line, p.open.start));
            self.open_link = inside.or(self.open_link);
        }
    }

    pub(crate) fn link_starting(&self, at: Pos) -> Option<Range<usize>> {
        fn find(all: &[Piece], col: usize) -> Option<Range<usize>> {
            all.iter().find_map(|p| match p.kind {
                PieceKind::Web | PieceKind::Note if p.open.start == col => Some(p.all()),
                _ => find(&p.inside, col),
            })
        }
        find(&self.pieces(at.line), at.col)
    }

    // Changing

    /// The bytes of the whole text between two places, without the marks of drawn links of which only a part is there.
    pub(crate) fn without_marks(&self, a: Pos, b: Pos) -> Vec<Range<usize>> {
        self.taken(a, b, None)
    }

    /// The bytes that go for a range. The first one begins where a new text would go.
    fn taken(&self, mut a: Pos, mut b: Pos, emptied: Option<Emptied>) -> Vec<Range<usize>> {
        let mut kept: Vec<Range<usize>> = Vec::new();
        let ends = if a.line == b.line {
            vec![a.line]
        } else {
            vec![a.line, b.line]
        };
        let (from, to) = (a, b);
        for line in ends {
            let first = if line == from.line { from.col } else { 0 };
            let last = if line == to.line { to.col } else { usize::MAX };
            for p in self.drawn_links(line) {
                let all = p.all();
                let whole = first <= all.start && all.end <= last;
                if whole || last <= all.start || all.end <= first {
                    continue;
                }
                let shown = first <= p.text.start && p.text.end <= last;
                let within = p.text.start <= first && last <= all.end;
                let goes = match emptied {
                    Some(Emptied::Goes) => shown,
                    Some(Emptied::Refilled) => shown && !within,
                    None => false,
                };
                if goes {
                    if line == a.line {
                        a.col = a.col.min(all.start);
                    }
                    if line == b.line {
                        b.col = b.col.max(all.end);
                    }
                } else {
                    let start = self.offset(Pos::new(line, 0));
                    kept.extend([p.open, p.close].map(|r| start + r.start..start + r.end));
                }
            }
        }
        let (mut at, end) = (self.offset(a), self.offset(b));
        let mut out = Vec::new();
        for k in kept {
            if k.end <= at || end <= k.start {
                continue;
            }
            out.push(at..k.start.max(at));
            at = k.end.min(end);
        }
        out.push(at..end);
        let first = out[0].clone();
        out.retain(|r| !r.is_empty());
        if out.first().is_none_or(|r| r.start != first.start) {
            out.insert(0, first);
        }
        out
    }

    /// Whether a change between two places has to mind a drawn link.
    fn minds_links(&self, a: Pos, b: Pos) -> bool {
        !self.drawn_links(a.line).is_empty()
            || (a.line != b.line && !self.drawn_links(b.line).is_empty())
    }

    /// Of two backslashes before a sign one is on show. When a letter comes to stand behind them both would be, so one
    /// of each two goes with the change, which then begins at the place that is given back.
    fn before_loose_backslashes(&self, a: Pos, b: Pos, text: &str) -> Pos {
        let is_sign = |t: &str| t.starts_with(|c: char| c.is_ascii_punctuation());
        let line = self.lines()[a.line].text();
        let run = line[..a.col].bytes().rev().take_while(|b| *b == b'\\');
        let after = &self.lines()[b.line].text()[b.col..];
        let stays = is_sign(if text.is_empty() { after } else { text });
        let run = run.count();
        if self.as_text || run < 2 || stays || !is_sign(&line[a.col..]) {
            return a;
        }
        let found = self.pieces(a.line);
        let pair = around(&found, a.col - run + 1);
        if pair.last().is_none_or(|p| p.kind != PieceKind::Escape) {
            return a;
        }
        Pos::new(a.line, a.col - run / 2)
    }

    /// Of a sign that is written with a backslash nothing is taken when only the backslash is, which is not seen.
    pub(crate) fn before_escape(&self, a: Pos, b: Pos) -> Pos {
        let found = self.pieces(b.line);
        let start = around(&found, b.col).last().and_then(|p| {
            let start = Pos::new(b.line, p.all().start);
            (p.kind == PieceKind::Escape && a < start).then_some(start)
        });
        start.filter(|_| !self.as_text).unwrap_or(b)
    }

    /// Takes out what is between two places. A link whose text is all gone goes too.
    pub(crate) fn remove(&mut self, a: Pos, b: Pos, run: Run) {
        if self.remove_across_marks(a, b, run) {
            return;
        }
        let mut a = self.before_loose_backslashes(a, b, "");
        let left = &self.lines()[a.line].text()[..a.col];
        let odd = left.bytes().rev().take_while(|b| *b == b'\\').count() % 2 == 1;
        if odd
            && self
                .drawn_links(b.line)
                .iter()
                .any(|p| p.open.start == b.col)
        {
            // It would make text of the link that it comes to stand before.
            a.col -= 1;
        }
        if !self.minds_links(a, b) {
            return self.change_between(a, b, "", run);
        }
        let ranges = self.taken(a, b, Some(Emptied::Goes));
        let mut caret = ranges[0].start;
        let mut swaps = ranges.into_iter().map(|r| (r, String::new())).collect();
        self.keep_names([a.line, b.line], &mut swaps, &mut caret);
        let anchor = None;
        self.change_all(swaps, run, |_| Places { caret, anchor });
    }

    /// Puts text in place of what is between two places. A new line within the text of a link makes two of it.
    pub(crate) fn put(&mut self, a: Pos, b: Pos, text: &str, run: Run) {
        let b = self.before_escape(a, b);
        let revision = self.revision();
        if self.parts_marks(a, b)
            && self.remove_across_marks(a, b, run)
            && self.revision() != revision
        {
            return self.also(|d| d.put(d.caret, d.caret, text, run));
        }
        let a = self.before_loose_backslashes(a, b, text);
        if !self.minds_links(a, b) {
            return self.change_between(a, b, text, run);
        }
        let at_edge = |p: Piece| a.col == p.text.start || a.col == p.text.end;
        let links = text.contains('[') && self.has_link(text);
        if text.contains('\n') || (links && (a != b || self.label_around(a).is_some_and(at_edge))) {
            // A link does not go into the words of another one where it can stand beside it.
            return self.step(|d| {
                if a != b {
                    d.remove(a, b, Run::Alone);
                }
                d.put_lines(text);
            });
        }
        let ranges = self.taken(a, b, Some(Emptied::Refilled));
        let at = self.pos(ranges[0].start);
        let new = self.for_label(at, b, text);
        let new = if run == Run::Typing {
            self.before_link(b, new)
        } else {
            new
        };
        if new.is_empty() && !text.is_empty() {
            // Nothing of it can stand there, which is no reason to delete what is selected.
            return;
        }
        let text = new;
        let mut caret = ranges[0].start + text.len();
        let mut new = Some(text);
        let mut swaps = ranges
            .into_iter()
            .map(|r| (r, new.take().unwrap_or_default()))
            .collect();
        self.keep_names([a.line, b.line], &mut swaps, &mut caret);
        let anchor = None;
        self.change_all(swaps, run, |_| Places { caret, anchor });
    }

    /// The drawn link in whose text a place is.
    pub(crate) fn label_around(&self, at: Pos) -> Option<Piece> {
        let holds = |p: &Piece| p.text.start <= at.col && at.col <= p.text.end;
        self.drawn_links(at.line).into_iter().find(holds)
    }

    /// Whether a text has a link with brackets in it.
    pub(crate) fn has_link(&self, text: &str) -> bool {
        fn find(all: &[Piece]) -> bool {
            let is_link = |p: &Piece| matches!(p.kind, PieceKind::Web | PieceKind::Note);
            all.iter().any(|p| is_link(p) || find(&p.inside))
        }
        find(&pieces(text, 0..text.len(), self.syntax()))
    }

    fn put_lines(&mut self, text: &str) {
        let c = self.caret;
        let Some(p) = self.label_around(c) else {
            return self.change_between(c, c, text, Run::Alone);
        };
        let start = self.offset(Pos::new(c.line, 0));
        if c.col == p.text.start || c.col == p.text.end {
            let col = if c.col == p.text.start {
                p.open.start
            } else {
                p.close.end
            };
            return self.change(start + col..start + col, text, Run::Alone, None);
        }
        let line = self.lines()[c.line].text();
        if !text.contains('\n') {
            return self.put(c, c, text, Run::Alone);
        }
        if p.kind == PieceKind::Note {
            let [first, second] = parted(line, &p, c.col);
            let new = format!("{first}{text}{second}");
            let after = Places {
                caret: start + p.open.start + first.len() + text.len(),
                anchor: None,
            };
            let all = start + p.open.start..start + p.close.end;
            return self.change(all, &new, Run::Alone, Some(after));
        }
        let (open, close) = (&line[p.open.clone()], &line[p.close.clone()]);
        let new = format!("{close}{text}{open}");
        let at = start + c.col;
        let after = Places {
            caret: at + close.len() + text.len(),
            anchor: None,
        };
        self.change(at..at, &new, Run::Alone, Some(after));
    }

    /// Text that goes right in front of a link. A sign at its end that would make another thing of the link gets a
    /// backslash.
    fn before_link(&self, to: Pos, mut text: String) -> String {
        let links = self.drawn_links(to.line);
        let Some(p) = links.iter().find(|p| p.open.start == to.col) else {
            return text;
        };
        let odd = text.bytes().rev().take_while(|b| *b == b'\\').count() % 2 == 1;
        let picture = p.kind == PieceKind::Web && text.ends_with('!') && !text.ends_with("\\!");
        if odd || picture {
            text.insert(text.len() - 1, '\\');
        }
        text
    }

    /// Whether a text typed at the caret gets a backslash for the sake of a link that is on show, as in a path. Then the
    /// path has to be written so that it is none. Not for a `!`: nothing here needs its backslash, only other programs do,
    /// which would make a picture of the link.
    pub(crate) fn shows_a_backslash(&self, text: &str) -> bool {
        let c = self.caret;
        if self.as_text || self.selection().is_some() || self.drawn_links(c.line).is_empty() {
            return false;
        }
        let new = self.before_link(c, self.for_label(c, c, text));
        if new == text || text.ends_with('!') {
            return false;
        }
        let line = self.lines()[c.line].text();
        let start = self.lines()[c.line].prefix();
        let with = format!("{}{new}{}", &line[..c.col], &line[c.col..]);
        let count = |line: &str| {
            let read = Letters::read(line, start..line.len(), self.syntax());
            read.all.iter().map(|l| l.shown().len()).sum::<usize>()
        };
        count(&with) > count(line) + text.len()
    }

    /// Text for a place, with backslashes where it would end the link that it goes into.
    fn for_label(&self, at: Pos, to: Pos, text: &str) -> String {
        let signs = ['[', ']', '\\', '`', '|', '<'];
        let link = self.label_around(at).filter(|_| text.contains(signs));
        let p = match link {
            Some(p) if p.kind == PieceKind::Note && !self.completing_note => {
                return self.for_note(at, to, &p, text);
            }
            Some(p) if p.kind == PieceKind::Web && at.line == to.line => p,
            _ => return text.to_string(),
        };
        let line = self.lines()[at.line].text();
        let end = to.col.min(p.text.end).max(at.col);
        let holds = |new: &str| {
            let all = format!("{}{new}{}", &line[..at.col], &line[end..]);
            let label = p.text.end - (end - at.col) + new.len();
            let found = pieces(&all, p.open.start..all.len(), self.syntax());
            matches!(found.first(), Some(f) if f.kind == PieceKind::Web
                && f.open == p.open && f.text.end == label)
        };
        if holds(text) {
            return text.to_string();
        }
        let mut escaped = String::with_capacity(text.len() + 1);
        for c in text.chars() {
            if signs.contains(&c) {
                escaped.push('\\');
            }
            escaped.push(c);
        }
        if holds(&escaped) {
            escaped
        } else {
            text.to_string()
        }
    }
}
