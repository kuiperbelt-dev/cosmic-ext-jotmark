//! Three-way line merge of a note against its base: the last text both sides agreed on.
//!
//! A line is a block (one paragraph, list item or table row per line), so the merge works line by
//! line, as git's diff3 does:
//! - a run of lines changed on one side only takes that side;
//! - the same change on both sides is taken once;
//! - changes on both sides to the same lines, or to lines next to each other, clash;
//! - checklist lines are the exception: the box and the text merge separately, line by line;
//! - frontmatter merges key by key, and `tags` merges as a set.
//!
//! A merge never drops a side: every clash keeps the base, local and remote lines, so the caller can
//! write the other version to a conflict file and show the clash.

use notes_core::Document;
use notes_core::markdown::{checklist_parts, plain};
use similar::{Algorithm, DiffOp, capture_diff_slices};

/// Where an output line came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Unchanged, or changed the same way on both sides.
    Base,
    Local,
    Remote,
}

/// Lines the merge could not settle: what each side made of the same base lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clash {
    pub base: Vec<String>,
    pub local: Vec<String>,
    pub remote: Vec<String>,
    /// The lines are frontmatter (a key with two values).
    pub front: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    Line(String, Origin),
    Clash(Clash),
}

/// How a clash is settled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Local,
    Remote,
    /// Local lines, then remote lines.
    Both,
    Lines(Vec<String>),
}

/// The result of a merge: lines in order, with the clashes left in place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Merge {
    pub pieces: Vec<Piece>,
    crlf: bool,
}

impl Merge {
    pub fn is_clean(&self) -> bool {
        self.clashes().next().is_none()
    }

    pub fn clashes(&self) -> impl Iterator<Item = &Clash> {
        self.pieces.iter().filter_map(|p| match p {
            Piece::Clash(c) => Some(c),
            Piece::Line(..) => None,
        })
    }

    /// The merged text, when nothing clashed.
    pub fn text(&self) -> Option<String> {
        self.is_clean().then(|| self.resolve(&[]))
    }

    /// The text with each clash settled by the pick at its index; a missing pick keeps local.
    pub fn resolve(&self, picks: &[Pick]) -> String {
        let mut lines: Vec<&str> = Vec::new();
        let mut n = 0;
        for p in &self.pieces {
            match p {
                Piece::Line(l, _) => lines.push(l),
                Piece::Clash(c) => {
                    match picks.get(n).unwrap_or(&Pick::Local) {
                        Pick::Local => lines.extend(c.local.iter().map(String::as_str)),
                        Pick::Remote => lines.extend(c.remote.iter().map(String::as_str)),
                        Pick::Both => {
                            lines.extend(c.local.iter().map(String::as_str));
                            lines.extend(c.remote.iter().map(String::as_str));
                        }
                        Pick::Lines(own) => lines.extend(own.iter().map(String::as_str)),
                    }
                    n += 1;
                }
            }
        }
        let text = lines.join("\n");
        if self.crlf {
            text.replace('\n', "\r\n")
        } else {
            text
        }
    }

    /// Indexes (in the clean text) of the lines the remote side wrote, for highlighting.
    pub fn remote_lines(&self) -> Vec<usize> {
        self.pieces
            .iter()
            .filter(|p| !matches!(p, Piece::Clash(_)))
            .enumerate()
            .filter_map(|(i, p)| matches!(p, Piece::Line(_, Origin::Remote)).then_some(i))
            .collect()
    }

    /// Short plain descriptions of what the remote side changed, for a "Merged: ..." line.
    pub fn remote_summary(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut prev_remote = false;
        for p in &self.pieces {
            let remote = matches!(p, Piece::Line(_, Origin::Remote));
            if let Piece::Line(l, Origin::Remote) = p
                && !prev_remote
            {
                let s = describe(l);
                if !s.is_empty() && !out.contains(&s) {
                    out.push(s);
                }
            }
            prev_remote = remote;
        }
        out
    }
}

/// The room for one line of the summary, in characters.
const SUMMARY_CHARS: usize = 40;

/// A changed line as a person reads it, cut between words.
fn describe(line: &str) -> String {
    let mut text = plain(line);
    if let Some((cut, c)) = text.char_indices().nth(SUMMARY_CHARS) {
        // A space right after the room means the last word fits whole.
        let kept = &text[..cut];
        let end = if c == ' ' {
            cut
        } else {
            kept.rfind(' ').unwrap_or(cut)
        };
        text.truncate(end);
        text.truncate(text.trim_end_matches([' ', ',', ':', ';']).len());
        text.push('…');
    }
    match checklist_parts(line) {
        Some((_, true, _)) => format!("{text} checked"),
        _ => text,
    }
}

/// Merges `local` and `remote`, both edited from `base`.
pub fn merge3(base: &str, local: &str, remote: &str) -> Merge {
    let crlf = local.contains("\r\n");
    let [b, l, r] = [base, local, remote].map(|t| Document::parse(&t.replace("\r\n", "\n")));
    let mut pieces = Vec::new();
    if [&b, &l, &r].iter().any(|d| has_front(d)) {
        let front = merge_front(&b, &l, &r);
        if !front.is_empty() {
            pieces.push(Piece::Line("---".into(), Origin::Base));
            pieces.extend(front);
            pieces.push(Piece::Line("---".into(), Origin::Base));
        }
    }
    let lines = |d: &Document| d.body().split('\n').map(str::to_string).collect::<Vec<_>>();
    pieces.extend(merge_lines(&lines(&b), &lines(&l), &lines(&r)));
    Merge { pieces, crlf }
}

fn has_front(d: &Document) -> bool {
    d.render().len() != d.body().len()
}

/// A change one side made: base lines `start..end` became `lines`.
#[derive(Debug)]
struct Hunk {
    start: usize,
    end: usize,
    lines: Vec<String>,
}

fn hunks(base: &[String], side: &[String]) -> Vec<Hunk> {
    // The position in `base` is tracked here: `similar` can report an insertion's `old_index` short
    // of where the preceding ops ended.
    let mut out: Vec<Hunk> = Vec::new();
    let mut open: Option<Hunk> = None;
    let mut at = 0;
    for op in capture_diff_slices(Algorithm::Myers, base, side) {
        let (old_len, new) = match op {
            DiffOp::Equal { len, .. } => {
                out.extend(open.take());
                at += len;
                continue;
            }
            DiffOp::Delete { old_len, .. } => (old_len, 0..0),
            DiffOp::Insert {
                new_index, new_len, ..
            } => (0, new_index..new_index + new_len),
            DiffOp::Replace {
                old_len,
                new_index,
                new_len,
                ..
            } => (old_len, new_index..new_index + new_len),
        };
        let h = open.get_or_insert(Hunk {
            start: at,
            end: at,
            lines: Vec::new(),
        });
        at += old_len;
        h.end = at;
        h.lines.extend_from_slice(&side[new]);
    }
    out.extend(open);
    out
}

/// One side's version of base lines `lo..hi`, given its hunks that lie inside that range.
fn apply(base: &[String], lo: usize, hi: usize, hs: &[&Hunk]) -> Vec<String> {
    let mut out = Vec::new();
    let mut at = lo;
    for h in hs {
        out.extend_from_slice(&base[at..h.start]);
        out.extend(h.lines.iter().cloned());
        at = h.end;
    }
    out.extend_from_slice(&base[at..hi]);
    out
}

fn merge_lines(base: &[String], local: &[String], remote: &[String]) -> Vec<Piece> {
    let lh = hunks(base, local);
    let rh = hunks(base, remote);
    let (mut i, mut j) = (0, 0);
    let mut at = 0;
    let mut out = Vec::new();
    while i < lh.len() || j < rh.len() {
        let start = match (lh.get(i), rh.get(j)) {
            (Some(a), Some(b)) => a.start.min(b.start),
            (Some(a), None) => a.start,
            (None, Some(b)) => b.start,
            (None, None) => unreachable!(),
        };
        out.extend(
            base[at..start]
                .iter()
                .map(|l| Piece::Line(l.clone(), Origin::Base)),
        );
        // Gather every hunk that overlaps or touches the run so far, from either side.
        let (mut ls, mut rs): (Vec<&Hunk>, Vec<&Hunk>) = (Vec::new(), Vec::new());
        let mut end = start;
        loop {
            if let Some(h) = lh.get(i).filter(|h| h.start <= end) {
                end = end.max(h.end);
                ls.push(h);
                i += 1;
            } else if let Some(h) = rh.get(j).filter(|h| h.start <= end) {
                end = end.max(h.end);
                rs.push(h);
                j += 1;
            } else {
                break;
            }
        }
        let lv = apply(base, start, end, &ls);
        let rv = apply(base, start, end, &rs);
        let tag = |v: Vec<String>, o: Origin| v.into_iter().map(move |l| Piece::Line(l, o));
        if rs.is_empty() {
            out.extend(tag(lv, Origin::Local));
        } else if ls.is_empty() {
            out.extend(tag(rv, Origin::Remote));
        } else if lv == rv {
            out.extend(tag(lv, Origin::Base));
        } else if let Some(merged) = merge_checklist(&base[start..end], &lv, &rv) {
            out.extend(merged);
        } else {
            out.push(Piece::Clash(Clash {
                base: base[start..end].to_vec(),
                local: lv,
                remote: rv,
                front: false,
            }));
        }
        at = end;
    }
    out.extend(
        base[at..]
            .iter()
            .map(|l| Piece::Line(l.clone(), Origin::Base)),
    );
    out
}

/// One value changed on at most one side, or the same way on both.
fn pick3<T: PartialEq + Clone>(b: &T, l: &T, r: &T) -> Option<(T, Origin)> {
    if l == r {
        Some((l.clone(), Origin::Base))
    } else if l == b {
        Some((r.clone(), Origin::Remote))
    } else if r == b {
        Some((l.clone(), Origin::Local))
    } else {
        None
    }
}

/// Lines that clash as a run but are all checklist items, line for line: each item merges its
/// marker, box and text separately. `None` when any part changed on both sides, or the lines do
/// not line up.
fn merge_checklist(base: &[String], local: &[String], remote: &[String]) -> Option<Vec<Piece>> {
    if base.len() != local.len() || base.len() != remote.len() {
        return None;
    }
    let mut out = Vec::new();
    for ((b, l), r) in base.iter().zip(local).zip(remote) {
        if l == r {
            out.push(Piece::Line(l.clone(), Origin::Base));
            continue;
        }
        let (bp, lp, rp) = (
            checklist_parts(b)?,
            checklist_parts(l)?,
            checklist_parts(r)?,
        );
        let (marker, mo) = pick3(&bp.0, &lp.0, &rp.0)?;
        let (checked, co) = pick3(&bp.1, &lp.1, &rp.1)?;
        let (text, to) = pick3(&bp.2, &lp.2, &rp.2)?;
        let boxed = if checked { "[x]" } else { "[ ]" };
        let line = if text.is_empty() {
            format!("{marker}{boxed}")
        } else {
            format!("{marker}{boxed} {text}")
        };
        let origin = if [mo, co, to].contains(&Origin::Remote) {
            Origin::Remote
        } else {
            Origin::Local
        };
        out.push(Piece::Line(line, origin));
    }
    Some(out)
}

/// A frontmatter key and its lines: the `key:` line and any indented or `- ` lines under it.
/// Lines before the first key (comments) are kept under the empty key.
fn entries(d: &Document) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for line in d.front_lines() {
        let key = (!line.starts_with([' ', '\t', '-', '#']))
            .then(|| line.split_once(':'))
            .flatten()
            .map(|(k, _)| k.trim().to_string());
        match key {
            Some(k) => {
                let mut name = k.clone();
                let mut n = 2;
                while out.iter().any(|(e, _)| *e == name) {
                    name = format!("{k}#{n}");
                    n += 1;
                }
                out.push((name, vec![line.clone()]));
            }
            None => match out.last_mut() {
                Some((_, lines)) => lines.push(line.clone()),
                None => out.push((String::new(), vec![line.clone()])),
            },
        }
    }
    out
}

fn tags_of(lines: Option<&Vec<String>>) -> Vec<String> {
    lines.map_or(Vec::new(), |l| {
        Document::parse(&format!("---\n{}\n---\n", l.join("\n"))).tags()
    })
}

/// `tags` as a set: what either side added, minus what either side removed, in local order.
fn merge_tags(
    b: Option<&Vec<String>>,
    l: Option<&Vec<String>>,
    r: Option<&Vec<String>>,
) -> Option<Vec<String>> {
    let (bt, lt, rt) = (tags_of(b), tags_of(l), tags_of(r));
    let mut out: Vec<String> = lt
        .iter()
        .filter(|t| rt.contains(t) || !bt.contains(t))
        .cloned()
        .collect();
    for t in &rt {
        if !lt.contains(t) && !bt.contains(t) && !out.contains(t) {
            out.push(t.clone());
        }
    }
    (!out.is_empty()).then(|| vec![format!("tags: [{}]", out.join(", "))])
}

fn merge_front(b: &Document, l: &Document, r: &Document) -> Vec<Piece> {
    let (be, le, re) = (entries(b), entries(l), entries(r));
    let find = |es: &[(String, Vec<String>)], k: &str| {
        es.iter().find(|(e, _)| e == k).map(|(_, v)| v.clone())
    };
    // Local order, with keys only the remote has placed after the key before them on the remote side.
    let mut keys: Vec<String> = le.iter().map(|(k, _)| k.clone()).collect();
    for (n, (k, _)) in re.iter().enumerate() {
        if !keys.contains(k) {
            let at = re[..n]
                .iter()
                .rev()
                .find_map(|(p, _)| keys.iter().position(|x| x == p))
                .map_or(0, |p| p + 1);
            keys.insert(at, k.clone());
        }
    }
    for (k, _) in &be {
        if !keys.contains(k) {
            keys.push(k.clone());
        }
    }
    let mut out = Vec::new();
    for k in keys {
        let (bv, lv, rv) = (find(&be, &k), find(&le, &k), find(&re, &k));
        let (value, origin) = match pick3(&bv, &lv, &rv) {
            Some(v) => v,
            None if k == "tags" && lv.is_some() && rv.is_some() => (
                merge_tags(bv.as_ref(), lv.as_ref(), rv.as_ref()),
                Origin::Remote,
            ),
            None => {
                out.push(Piece::Clash(Clash {
                    base: bv.unwrap_or_default(),
                    local: lv.unwrap_or_default(),
                    remote: rv.unwrap_or_default(),
                    front: true,
                }));
                continue;
            }
        };
        out.extend(value.into_iter().flatten().map(|l| Piece::Line(l, origin)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(b: &str, l: &str, r: &str) -> String {
        let m = merge3(b, l, r);
        m.text()
            .unwrap_or_else(|| panic!("clashed: {:?}", m.pieces))
    }

    fn clash(b: &str, l: &str, r: &str) -> Merge {
        let m = merge3(b, l, r);
        assert!(!m.is_clean(), "merged: {:?}", m.text());
        m
    }

    const BASE: &str =
        "# Garden\n\nNorth bed: tomatoes\nSouth bed: squash\nEast bed: herbs\nWest bed: empty\n";

    #[test]
    fn a_change_on_one_side_is_taken() {
        let l = "# Garden\n\nNorth bed: tomatoes, basil\nSouth bed: squash\nEast bed: herbs\nWest bed: empty\n";
        assert_eq!(clean(BASE, l, BASE), l);
        assert_eq!(clean(BASE, BASE, l), l);
    }

    #[test]
    fn changes_to_lines_apart_both_land() {
        let l = "# Garden\n\nNorth bed: tomatoes, basil\nSouth bed: squash\nEast bed: herbs\nWest bed: empty\n";
        let r = "# Garden\n\nNorth bed: tomatoes\nSouth bed: squash\nEast bed: herbs\nWest bed: roses\n";
        assert_eq!(
            clean(BASE, l, r),
            "# Garden\n\nNorth bed: tomatoes, basil\nSouth bed: squash\nEast bed: herbs\nWest bed: roses\n"
        );
    }

    #[test]
    fn the_same_change_on_both_sides_is_taken_once() {
        let both = "# Garden\n\nNorth bed: tomatoes\nSouth bed: squash\nNew bed: beans\nEast bed: herbs\nWest bed: empty\n";
        assert_eq!(clean(BASE, both, both), both);
    }

    #[test]
    fn the_same_line_changed_two_ways_clashes_and_keeps_both() {
        let l = "# Garden\n\nNorth bed: tomatoes\nSouth bed: squash and beans\nEast bed: herbs\nWest bed: roses\n";
        let r = "# Garden\n\nNorth bed: tomatoes\nSouth bed: zucchini only\nEast bed: herbs\nWest bed: empty\n";
        let m = clash(BASE, l, r);
        let c: Vec<&Clash> = m.clashes().collect();
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].base, vec!["South bed: squash"]);
        assert_eq!(c[0].local, vec!["South bed: squash and beans"]);
        assert_eq!(c[0].remote, vec!["South bed: zucchini only"]);
        // What could merge did: the local West bed change sits outside the clash.
        assert_eq!(
            m.resolve(&[Pick::Remote]),
            "# Garden\n\nNorth bed: tomatoes\nSouth bed: zucchini only\nEast bed: herbs\nWest bed: roses\n"
        );
        assert_eq!(
            m.resolve(&[Pick::Both]),
            "# Garden\n\nNorth bed: tomatoes\nSouth bed: squash and beans\nSouth bed: zucchini only\nEast bed: herbs\nWest bed: roses\n"
        );
    }

    #[test]
    fn changes_to_lines_next_to_each_other_clash() {
        let l = "# Garden\n\nNorth bed: tomatoes\nSouth bed: squash and beans\nEast bed: herbs\nWest bed: empty\n";
        let r =
            "# Garden\n\nNorth bed: tomatoes\nSouth bed: squash\nEast bed: mint\nWest bed: empty\n";
        let m = clash(BASE, l, r);
        let c = m.clashes().next().unwrap();
        assert_eq!(
            c.local,
            vec!["South bed: squash and beans", "East bed: herbs"]
        );
        assert_eq!(c.remote, vec!["South bed: squash", "East bed: mint"]);
    }

    #[test]
    fn two_different_lines_added_at_the_same_place_clash() {
        let l = "a\nb\nlocal\n";
        let r = "a\nb\nremote\n";
        let m = clash("a\nb\n", l, r);
        assert_eq!(m.resolve(&[Pick::Both]), "a\nb\nlocal\nremote\n");
    }

    #[test]
    fn a_deleted_line_and_an_edit_far_away_both_land() {
        let l = "# Garden\n\nSouth bed: squash\nEast bed: herbs\nWest bed: empty\n";
        let r = "# Garden\n\nNorth bed: tomatoes\nSouth bed: squash\nEast bed: herbs\nWest bed: roses\n";
        assert_eq!(
            clean(BASE, l, r),
            "# Garden\n\nSouth bed: squash\nEast bed: herbs\nWest bed: roses\n"
        );
    }

    #[test]
    fn a_line_deleted_on_one_side_and_edited_on_the_other_clashes() {
        let l = "# Garden\n\nSouth bed: squash\nEast bed: herbs\nWest bed: empty\n";
        let r =
            "# Garden\n\nNorth bed: peppers\nSouth bed: squash\nEast bed: herbs\nWest bed: empty\n";
        let m = clash(BASE, l, r);
        let c = m.clashes().next().unwrap();
        assert!(c.local.is_empty());
        assert_eq!(c.remote, vec!["North bed: peppers"]);
    }

    #[test]
    fn a_checked_box_and_reworded_text_on_one_item_merge() {
        let b = "## To buy\n- [ ] Compost, 4 bags\n- [ ] Trellis\n";
        let l = "## To buy\n- [ ] Compost, 6 bags\n- [ ] Trellis\n";
        let r = "## To buy\n- [x] Compost, 4 bags\n- [ ] Trellis\n";
        assert_eq!(
            clean(b, l, r),
            "## To buy\n- [x] Compost, 6 bags\n- [ ] Trellis\n"
        );
    }

    #[test]
    fn items_next_to_each_other_checked_on_both_sides_merge() {
        let b = "- [ ] Tent\n- [ ] Tarps\n- [ ] Stove\n";
        let l = "- [x] Tent\n- [ ] Tarps\n- [ ] Stove\n";
        let r = "- [ ] Tent\n- [x] Tarps\n- [ ] Stove\n";
        assert_eq!(clean(b, l, r), "- [x] Tent\n- [x] Tarps\n- [ ] Stove\n");
    }

    #[test]
    fn one_item_reworded_two_ways_clashes() {
        let b = "- [ ] Tent\n";
        let m = clash(b, "- [ ] Big tent\n", "- [x] Small tent\n");
        assert_eq!(m.clashes().next().unwrap().local, vec!["- [ ] Big tent"]);
    }

    #[test]
    fn frontmatter_keys_merge_one_by_one() {
        let b = "---\naliases: [g]\npinned: true\n---\nText\n";
        let l = "---\naliases: [garden]\npinned: true\n---\nText\n";
        let r = "---\naliases: [g]\n---\nText\nMore\n";
        assert_eq!(clean(b, l, r), "---\naliases: [garden]\n---\nText\nMore\n");
    }

    #[test]
    fn a_key_given_two_values_clashes() {
        let b = "---\nstatus: draft\n---\nText\n";
        let m = clash(
            b,
            "---\nstatus: done\n---\nText\n",
            "---\nstatus: review\n---\nText\n",
        );
        let c = m.clashes().next().unwrap();
        assert!(c.front);
        assert_eq!(c.local, vec!["status: done"]);
        assert_eq!(c.remote, vec!["status: review"]);
        assert_eq!(
            m.resolve(&[Pick::Remote]),
            "---\nstatus: review\n---\nText\n"
        );
    }

    #[test]
    fn tags_merge_as_a_set() {
        let b = "---\ntags: [home, trip]\n---\nText\n";
        let l = "---\ntags: [home, trip, ideas]\n---\nText\n";
        let r = "---\ntags:\n  - home\n---\nText\n";
        assert_eq!(clean(b, l, r), "---\ntags: [home, ideas]\n---\nText\n");
    }

    #[test]
    fn a_key_added_on_the_other_side_keeps_its_place() {
        let b = "---\na: 1\nc: 3\n---\n";
        let r = "---\na: 1\nb: 2\nc: 3\n---\n";
        let l = "---\na: 1\nc: 3\nd: 4\n---\n";
        assert_eq!(clean(b, l, r), "---\na: 1\nb: 2\nc: 3\nd: 4\n---\n");
    }

    #[test]
    fn frontmatter_added_on_one_side_is_kept() {
        assert_eq!(
            clean("Text\n", "---\npinned: true\n---\nText\n", "Text\nMore\n"),
            "---\npinned: true\n---\nText\nMore\n"
        );
    }

    #[test]
    fn windows_line_endings_of_this_computer_are_kept() {
        let b = "a\r\nb\r\nc\r\n";
        let l = "a\r\nB\r\nc\r\n";
        let r = "a\nb\nc\nd\n";
        assert_eq!(clean(b, l, r), "a\r\nB\r\nc\r\nd\r\n");
    }

    #[test]
    fn a_missing_last_newline_stays_missing() {
        assert_eq!(clean("a\nb", "a\nb\nc", "A\nb"), "A\nb\nc");
    }

    #[test]
    fn a_side_that_kept_only_blank_lines_clashes_with_edits_to_what_it_dropped() {
        // An insertion after a run of deletions lands after them, not inside.
        let m = clash("a\nb\nc\n", "a\nX\nb\nC\nD\n", "\n");
        assert_eq!(m.resolve(&[Pick::Remote]), "\n");
        assert_eq!(merge3("a\nb\nc\n", "a\nb\nc\n", "\n").text().unwrap(), "\n");
    }

    #[test]
    fn the_summary_names_what_came_from_the_other_side() {
        let b = "- [ ] Compost\n\nNorth bed\n";
        let l = "- [ ] Compost\n\nNorth bed\n";
        let r = "- [x] Compost\n\nNorth bed: **marigolds**\n";
        let m = merge3(b, l, r);
        assert_eq!(
            m.remote_summary(),
            vec!["Compost checked", "North bed: marigolds"]
        );
        assert_eq!(m.remote_lines(), vec![0, 2]);
    }

    fn summary(line: &str) -> Vec<String> {
        merge3("a\n", "a\n", &format!("a\n\n{line}\n")).remote_summary()
    }

    #[test]
    fn the_summary_reads_links_and_marks_as_the_text_on_the_screen() {
        assert_eq!(summary("see [[Paint colors]]"), ["see Paint colors"]);
        assert_eq!(
            summary("- [x] see [[Paint colors|the paints]]"),
            ["see the paints checked"]
        );
        assert_eq!(
            summary("> [the shop](https://example.test/a/long/address) has ~~red~~ `blue`"),
            ["the shop has red blue"]
        );
        assert_eq!(
            summary("![[chip.png]] and ![a chip](x/chip.png)"),
            ["chip.png and a chip"]
        );
    }

    #[test]
    fn a_long_line_is_cut_between_words() {
        assert_eq!(
            summary("Ask the painter about the ceiling, see [[Paint colors]]"),
            ["Ask the painter about the ceiling, see…"]
        );
        // One word longer than the room is cut where the room ends.
        assert_eq!(summary(&"x".repeat(50)), [format!("{}…", "x".repeat(40))]);
    }
}
