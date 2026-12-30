//! Finding notes for `[[links]]`: fuzzy matching of titles while typing, and what a caret in a link means.

use std::ops::Range;

use markdown_text::{Piece, PieceKind};

use crate::{blocks, reading};

/// How well `query` matches `title` as a subsequence, higher is better; `None` when it does not match.
/// Case is ignored. A match at the start, in one run, or at word starts scores more.
pub fn fuzzy_score(query: &str, title: &str) -> Option<i64> {
    let q: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    if q.is_empty() {
        return Some(0);
    }
    let t: Vec<char> = title.chars().collect();
    let lower: Vec<Option<char>> = t.iter().map(|c| c.to_lowercase().next()).collect();
    // The greedy match from each place the first letter occurs; the best one counts.
    let best = (0..t.len())
        .filter(|s| lower[*s] == Some(q[0]))
        .filter_map(|start| {
            let mut qi = 0;
            let mut score = 0i64;
            let mut last: Option<usize> = None;
            for ti in start..t.len() {
                if qi == q.len() {
                    break;
                }
                if lower[ti] == Some(q[qi]) {
                    score += 10;
                    if last.is_some_and(|l| l + 1 == ti) {
                        score += 15;
                    }
                    if ti == 0 || !t[ti - 1].is_alphanumeric() {
                        score += 12;
                    }
                    if ti == 0 {
                        score += 20;
                    }
                    last = Some(ti);
                    qi += 1;
                }
            }
            (qi == q.len()).then_some(score)
        })
        .max()?;
    // A shorter title is a closer match for the same letters.
    Some(best - (t.len() as i64 - q.len() as i64).min(40))
}

/// The best matches first; equal scores keep their input order. `limit` caps the result.
pub fn rank<T>(query: &str, items: Vec<(String, T)>, limit: usize) -> Vec<T> {
    let mut scored: Vec<(i64, usize, T)> = items
        .into_iter()
        .enumerate()
        .filter_map(|(i, (title, v))| fuzzy_score(query, &title).map(|s| (s, i, v)))
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().take(limit).map(|x| x.2).collect()
}

/// The innermost link or picture around a byte, beside which it is not, among those that `counts` says.
fn link_around(line: &str, at: usize, counts: &impl Fn(&Piece) -> bool) -> Option<Range<usize>> {
    fn find(
        line: &str,
        all: &[Piece],
        at: usize,
        counts: &impl Fn(&Piece) -> bool,
    ) -> Option<Range<usize>> {
        let whole = |p: &Piece| {
            let bang = usize::from(reading::is_picture(line, p));
            p.all().start - bang..p.all().end
        };
        let p = all
            .iter()
            .find(|p| whole(p).start < at && at < whole(p).end)?;
        let link = matches!(p.kind, PieceKind::Note | PieceKind::Web);
        if link && counts(p) {
            return Some(whole(p));
        }
        find(line, &p.inside, at, counts)
    }
    let pieces = reading::pieces_and_pictures(line, 0..line.len());
    find(line, &pieces, at, counts)
}

/// Where Enter ends a line that is not one of code, with the caret at byte `at`. A picture, a card and a link that is
/// on show as text are not parted: the line ends behind them. `as_text` says so of a link by the byte of its `[`.
pub fn place_for_enter(line: &str, at: usize, as_text: impl Fn(usize) -> bool) -> usize {
    let start = line.len() - line.trim_start().len();
    if at > start && blocks::drawn_line(line, 0).is_some() {
        return line.len();
    }
    let counts = |p: &Piece| reading::is_picture(line, p) || as_text(p.open.start);
    link_around(line, at, &counts).map_or(at, |r| r.end)
}

/// The text typed after an open `[[` just before the cursor on this line, if the cursor is inside an unfinished link. A link
/// that is closed has its note, and the name of a picture is none.
pub fn open_link_query(line: &str, column: usize) -> Option<(usize, &str)> {
    let before = line.get(..column)?;
    let open = before.rfind("[[")?;
    let typed = &before[open + 2..];
    if !crate::reading::begins_note_link(line, open)
        || typed.contains("]]")
        || typed.contains(['[', '|', '#'])
        || link_around(line, column, &|_| true).is_some()
    {
        return None;
    }
    Some((open, typed))
}
