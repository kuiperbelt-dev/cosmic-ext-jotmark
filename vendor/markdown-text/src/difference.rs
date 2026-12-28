//! What changed between two texts, in small swaps: whole lines first, then words within changed lines.

use std::collections::HashSet;

use similar::{Algorithm, DiffOp, capture_diff_slices};
use unicode_segmentation::UnicodeSegmentation;

use crate::history::Swap;

/// Changed stretches with more words than this are compared line by line if they have the same number of lines, and
/// swapped as a whole if not.
const MOST_WORDS: usize = 20_000;

/// The swaps that turn `old` into `new`, each at its place after the ones before it.
pub(crate) fn difference(old: &str, new: &str) -> Vec<Swap> {
    let mut out = Vec::new();
    tokens(&lines(old), &lines(new), 0, &mut |removed, inserted, at| {
        if !words(&removed, &inserted, at, &mut out) {
            let (a, b) = (lines(&removed), lines(&inserted));
            if a.len() != b.len() {
                out.push(Swap {
                    at,
                    removed: a.concat(),
                    inserted: b.concat(),
                });
                return;
            }
            let mut at = at;
            for (a, b) in a.into_iter().zip(b) {
                if a != b && !words(a, b, at, &mut out) {
                    out.push(Swap {
                        at,
                        removed: a.to_string(),
                        inserted: b.to_string(),
                    });
                }
                at += b.len();
            }
        }
    });
    if !leads_to(old, new, &out) {
        return vec![Swap {
            at: 0,
            removed: old.to_string(),
            inserted: new.to_string(),
        }];
    }
    out
}

/// Whether the swaps, in order from the start, turn `old` into `new`.
fn leads_to(old: &str, new: &str, swaps: &[Swap]) -> bool {
    let (mut old, mut new, mut at) = (old, new, 0);
    for s in swaps {
        let Some((same, rest)) = s.at.checked_sub(at).and_then(|n| new.split_at_checked(n)) else {
            return false;
        };
        let after = old.strip_prefix(same);
        let (Some(o), Some(n)) = (
            after.and_then(|o| o.strip_prefix(s.removed.as_str())),
            rest.strip_prefix(s.inserted.as_str()),
        ) else {
            return false;
        };
        (old, new, at) = (o, n, s.at + s.inserted.len());
    }
    old == new
}

fn lines(s: &str) -> Vec<&str> {
    s.split_inclusive('\n').collect()
}

/// Adds the swaps of words that turn `old` into `new`. False when there are too many to compare.
fn words(old: &str, new: &str, at: usize, out: &mut Vec<Swap>) -> bool {
    let a: Vec<&str> = old.split_word_bounds().collect();
    let b: Vec<&str> = new.split_word_bounds().collect();
    if a.len() + b.len() > MOST_WORDS {
        return false;
    }
    tokens(&a, &b, at, &mut |removed, inserted, at| {
        out.push(Swap {
            at,
            removed,
            inserted,
        });
    });
    true
}

/// Calls `found` with each changed stretch and its place in the new text, counted from `from`.
fn tokens(a: &[&str], b: &[&str], from: usize, found: &mut dyn FnMut(String, String, usize)) {
    // What only one of them has is changed in any case. Left out of the comparison, whose time grows with the square of
    // the changes, it costs nothing.
    let shared = |of: &[&str], other: &[&str]| -> Vec<usize> {
        let other: HashSet<&str> = other.iter().copied().collect();
        (0..of.len()).filter(|i| other.contains(of[*i])).collect()
    };
    let (in_a, in_b) = (shared(a, b), shared(b, a));
    let shared_a: Vec<&str> = in_a.iter().map(|i| a[*i]).collect();
    let shared_b: Vec<&str> = in_b.iter().map(|i| b[*i]).collect();
    let ops = capture_diff_slices(Algorithm::Myers, &shared_a, &shared_b);
    let mut same: Vec<(usize, usize)> = Vec::new();
    for op in &ops {
        if let DiffOp::Equal { .. } = op {
            let pairs = op.old_range().zip(op.new_range());
            same.extend(pairs.map(|(i, j)| (in_a[i], in_b[j])));
        }
    }
    same.push((a.len(), b.len()));
    let (mut i, mut j, mut at) = (0, 0, from);
    for (next_i, next_j) in same {
        let (removed, inserted) = (a[i..next_i].concat(), b[j..next_j].concat());
        let len = inserted.len();
        if !(removed.is_empty() && inserted.is_empty()) {
            found(removed, inserted, at);
        }
        at += len + b.get(next_j).map_or(0, |s| s.len());
        (i, j) = (next_i + 1, next_j + 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn swap(at: usize, removed: &str, inserted: &str) -> Swap {
        Swap {
            at,
            removed: removed.into(),
            inserted: inserted.into(),
        }
    }

    #[test]
    fn only_the_changed_words_are_swapped() {
        assert_eq!(difference("a\nb\n", "a\nb\n"), []);
        assert_eq!(
            difference("one\ntwo three\nfour\n", "zero\none\ntwo 3\nfour\n"),
            [swap(0, "", "zero\n"), swap(13, "three", "3")]
        );
        assert_eq!(difference("", "x"), [swap(0, "", "x")]);
        assert_eq!(difference("a\r\nb", "a\nb"), [swap(1, "\r\n", "\n")]);
        // The same line twice: the first `a` goes, the second stays.
        assert_eq!(
            difference("b\na\n", "a\na\n"),
            [swap(0, "b\n", ""), swap(2, "", "a\n")]
        );
    }

    #[test]
    fn a_word_changed_in_each_of_many_lines_is_found_in_each() {
        let text: String = (0..3000)
            .map(|i| format!("line {i} has one word\n"))
            .collect();
        let swaps = difference(&text, &text.replace("one", "two"));
        assert_eq!(swaps.len(), 3000);
        assert_eq!(swaps[0], swap(11, "one", "two"));
        // One line more and only words of its own in each: no line has its partner.
        let other: String = (0..3001)
            .map(|i| format!("a{i} b{i} c{i} d{i}\n"))
            .collect();
        assert_eq!(difference(&text, &other), [swap(0, &text, &other)]);
    }

    #[test]
    fn swaps_that_lead_elsewhere_are_noticed() {
        let ok = |swaps: &[Swap]| leads_to("one two", "one 2 é", swaps);
        assert!(ok(&[swap(4, "two", "2 é")]));
        assert!(ok(&[swap(4, "two", "2"), swap(5, "", " é")]));
        assert!(!ok(&[swap(4, "two", "2")]));
        assert!(!ok(&[swap(3, "two", "2 é")]));
        assert!(!ok(&[swap(5, "", " é"), swap(4, "two", "2")]));
        assert!(!ok(&[swap(7, "", "é")])); // inside a character
        assert!(!ok(&[swap(90, "", "é")]));
        assert!(!ok(&[]));
    }
}
