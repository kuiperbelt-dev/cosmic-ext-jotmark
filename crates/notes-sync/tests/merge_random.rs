//! Random edits on both sides of a base: a merge never loses a line either side wrote, and never
//! keeps a line either side removed unless the other side still needs it in a clash.

use std::collections::BTreeSet;

use notes_sync::merge::{Pick, merge3};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// Edits `lines`: deletes, replaces and inserts. Returns the new lines, the base lines it removed and
/// the lines it wrote.
fn edit(
    rng: &mut Rng,
    lines: &[String],
    side: &str,
    seq: &mut u32,
) -> (Vec<String>, BTreeSet<String>, BTreeSet<String>) {
    let mut out = lines.to_vec();
    let (mut removed, mut added) = (BTreeSet::new(), BTreeSet::new());
    for _ in 0..rng.below(4) {
        let mut new = || {
            *seq += 1;
            format!("{side}-{seq}")
        };
        match rng.below(3) {
            0 if !out.is_empty() => {
                let i = rng.below(out.len());
                let gone = out.remove(i);
                if !added.remove(&gone) {
                    removed.insert(gone);
                }
            }
            1 if !out.is_empty() => {
                let i = rng.below(out.len());
                let n = new();
                let gone = std::mem::replace(&mut out[i], n.clone());
                if !added.remove(&gone) {
                    removed.insert(gone);
                }
                added.insert(n);
            }
            _ => {
                let i = rng.below(out.len() + 1);
                let n = new();
                out.insert(i, n.clone());
                added.insert(n);
            }
        }
    }
    (out, removed, added)
}

#[test]
fn random_edits_on_both_sides_lose_nothing() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let (mut merged, mut clashed) = (0, 0);
    for round in 0..5000 {
        let n = 1 + rng.below(12);
        // Blank lines repeat, as they do in notes.
        let base: Vec<String> = (0..n)
            .map(|i| {
                if rng.below(3) == 0 {
                    String::new()
                } else {
                    format!("base-{i}")
                }
            })
            .collect();
        let mut seq = 0;
        let (l, l_removed, l_added) = edit(&mut rng, &base, "local", &mut seq);
        let (r, r_removed, r_added) = edit(&mut rng, &base, "remote", &mut seq);
        let join = |v: &[String]| v.join("\n");
        let m = merge3(&join(&base), &join(&l), &join(&r));
        let text = m.resolve(&vec![Pick::Both; m.clashes().count()]);
        let out: BTreeSet<&str> = text.split('\n').collect();
        for a in l_added.iter().chain(&r_added) {
            assert!(out.contains(a.as_str()), "round {round}: lost {a}");
        }
        for b in base.iter().filter(|b| !b.is_empty()) {
            if !l_removed.contains(b) && !r_removed.contains(b) {
                assert!(
                    out.contains(b.as_str()),
                    "round {round}: lost untouched {b}"
                );
            }
        }
        if m.is_clean() {
            merged += 1;
            for gone in l_removed.iter().chain(&r_removed).filter(|g| !g.is_empty()) {
                assert!(
                    !out.contains(gone.as_str()),
                    "round {round}: kept removed {gone}"
                );
            }
        } else {
            clashed += 1;
        }
    }
    // Both kinds of outcome were exercised.
    assert!(
        merged > 1000 && clashed > 500,
        "merged {merged}, clashed {clashed}"
    );
}
