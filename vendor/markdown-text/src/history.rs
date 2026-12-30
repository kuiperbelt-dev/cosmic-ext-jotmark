//! Undo and redo. A step holds only the text that changed. When the text changes from outside, the steps are moved to
//! fit the new text, so that undo takes back what was typed here and nothing else.

use std::ops::Range;
use std::time::{Duration, Instant};

/// Edits of one kind closer together than this are one step.
const RUN_GAP: Duration = Duration::from_millis(800);
const MOST_STEPS: usize = 1000;

/// One piece of text put in place of another at a byte of the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Swap {
    pub at: usize,
    pub removed: String,
    pub inserted: String,
}

impl Swap {
    pub fn back(&self) -> Swap {
        Swap {
            at: self.at,
            removed: self.inserted.clone(),
            inserted: self.removed.clone(),
        }
    }

    /// The bytes and what goes there, to make the swap and to take it back.
    pub fn to_do(&self) -> (Range<usize>, &str) {
        (self.at..self.end(), &self.inserted)
    }

    pub fn to_undo(&self) -> (Range<usize>, &str) {
        (self.at..self.at + self.inserted.len(), &self.removed)
    }

    fn end(&self) -> usize {
        self.at + self.removed.len()
    }

    /// Where a place in the text before the swap is after it. A place in the swapped text goes to its start.
    pub fn moved(&self, place: usize) -> usize {
        if place <= self.at {
            place
        } else if place >= self.end() {
            place - self.removed.len() + self.inserted.len()
        } else {
            self.at
        }
    }

    fn shifted(&self, by: &Swap) -> Swap {
        Swap {
            at: self.at - by.removed.len() + by.inserted.len(),
            ..self.clone()
        }
    }
}

/// Two swaps of the same text, each as it is after the other. `None` when both change the same characters.
fn pass(a: &Swap, b: &Swap) -> Option<(Swap, Swap)> {
    if a.end() <= b.at {
        Some((a.clone(), b.shifted(a)))
    } else if b.end() <= a.at {
        Some((a.shifted(b), b.clone()))
    } else {
        None
    }
}

/// `swap` as it is after `outside`, which becomes what it is after `swap`.
fn pass_all(swap: Swap, outside: &mut [Swap]) -> Option<Swap> {
    let mut swap = swap;
    for o in outside {
        let (s, moved) = pass(&swap, o)?;
        swap = s;
        *o = moved;
    }
    Some(swap)
}

/// Caret and other end of the selection, as bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Places {
    pub caret: usize,
    pub anchor: Option<usize>,
}

impl Places {
    pub fn moved(self, by: &[Swap]) -> Places {
        let go = |p| by.iter().fold(p, |p, s| s.moved(p));
        Places {
            caret: go(self.caret),
            anchor: self.anchor.map(go),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Step {
    pub swaps: Vec<Swap>,
    pub before: Places,
    pub after: Places,
}

/// Which edits join the step before them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Run {
    Typing,
    Deleting,
    /// Always a step of its own.
    Alone,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
    last: Option<(Run, Instant)>,
}

impl History {
    pub fn record(&mut self, step: Step, run: Run, now: Instant) {
        self.redo.clear();
        let joins = run != Run::Alone
            && step.before.anchor.is_none()
            && self
                .last
                .is_some_and(|(r, t)| r == run && now.saturating_duration_since(t) < RUN_GAP)
            && self.undo.last().is_some_and(|s| s.after == step.before);
        self.last = Some((run, now));
        if let Some(to) = self.undo.last_mut().filter(|_| joins) {
            to.after = step.after;
            for s in step.swaps {
                match to.swaps.last_mut() {
                    Some(l) if s.removed.is_empty() && l.at + l.inserted.len() == s.at => {
                        l.inserted.push_str(&s.inserted);
                    }
                    _ => to.swaps.push(s),
                }
            }
            return;
        }
        self.undo.push(step);
        if self.undo.len() > MOST_STEPS {
            self.undo.remove(0);
        }
    }

    /// The swaps of the step that was made last.
    pub fn last_swaps(&self) -> &[Swap] {
        self.undo.last().map_or(&[], |s| &s.swaps)
    }

    /// Takes the last step out to add to it, with what `put_back` needs besides.
    pub fn take_last(&mut self) -> Option<(Step, Option<(Run, Instant)>)> {
        Some((self.undo.pop()?, self.last))
    }

    /// The step from `take_last` with more in it.
    pub fn put_back(&mut self, step: Step, last: Option<(Run, Instant)>) {
        self.undo.push(step);
        self.last = last;
    }

    /// Hands out all steps that can be undone, and forgets them.
    pub fn take_steps(&mut self) -> Vec<Step> {
        std::mem::take(self).undo
    }

    /// Forgets the last step, which has left the text as it was.
    pub fn drop_last(&mut self) {
        self.undo.pop();
        self.end_run();
    }

    /// The next edit of a kind joins the last step.
    pub fn go_on(&mut self, run: Run, now: Instant) {
        self.last = Some((run, now));
    }

    /// The next edit starts a step of its own.
    pub fn end_run(&mut self) {
        self.last = None;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// The step to take back.
    pub fn undo(&mut self) -> Option<&Step> {
        self.end_run();
        self.redo.push(self.undo.pop()?);
        self.redo.last()
    }

    /// The step to do again.
    pub fn redo(&mut self) -> Option<&Step> {
        self.end_run();
        self.undo.push(self.redo.pop()?);
        self.undo.last()
    }

    /// Moves every step to fit a text that `outside` has changed. A step that changed the same characters is dropped:
    /// what came from outside stays.
    pub fn fit(&mut self, outside: &[Swap]) {
        self.end_run();
        let mut o = outside.to_vec();
        let mut kept = Vec::with_capacity(self.undo.len());
        while let Some(step) = self.undo.pop() {
            let mut after = o.clone();
            let mut swaps = Vec::with_capacity(step.swaps.len());
            for s in step.swaps.iter().rev() {
                match pass_all(s.back(), &mut after) {
                    Some(s) => swaps.push(s.back()),
                    None => break,
                }
            }
            if swaps.len() == step.swaps.len() {
                swaps.reverse();
                kept.push(Step {
                    swaps,
                    before: step.before.moved(&after),
                    after: step.after.moved(&o),
                });
                o = after;
            } else {
                // For the older steps this one is now part of what came from outside.
                o = step.swaps.into_iter().chain(o).collect();
            }
        }
        kept.reverse();
        self.undo = kept;

        let mut o = outside.to_vec();
        let mut kept = Vec::with_capacity(self.redo.len());
        while let Some(step) = self.redo.pop() {
            let before = step.before.moved(&o);
            let swaps: Option<Vec<Swap>> = step
                .swaps
                .into_iter()
                .map(|s| pass_all(s, &mut o))
                .collect();
            // The steps after one that does not fit build on its text, so they go too.
            let Some(swaps) = swaps else { break };
            kept.push(Step {
                swaps,
                before,
                after: step.after.moved(&o),
            });
        }
        kept.reverse();
        self.redo = kept;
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

    fn step(at: usize, removed: &str, inserted: &str) -> Step {
        let place = |p| Places {
            caret: p,
            anchor: None,
        };
        Step {
            swaps: vec![swap(at, removed, inserted)],
            before: place(at + removed.len()),
            after: place(at + inserted.len()),
        }
    }

    fn take_back(h: &mut History, text: &mut String) {
        for s in h.undo().expect("a step").swaps.iter().rev() {
            assert_eq!(&text[s.at..s.at + s.inserted.len()], s.inserted);
            text.replace_range(s.at..s.at + s.inserted.len(), &s.removed);
        }
    }

    #[test]
    fn typing_in_a_run_is_one_step_until_a_pause() {
        let mut h = History::default();
        let t = Instant::now();
        let after = |ms| t + Duration::from_millis(ms);
        h.record(step(0, "", "a"), Run::Typing, t);
        h.record(step(1, "", "b"), Run::Typing, after(100));
        h.record(step(2, "", "c"), Run::Typing, after(1000));
        h.record(step(2, "c", ""), Run::Deleting, after(1100));
        let mut text = String::from("ab");
        take_back(&mut h, &mut text);
        assert_eq!(text, "abc");
        take_back(&mut h, &mut text);
        assert_eq!(text, "ab");
        take_back(&mut h, &mut text);
        assert_eq!(text, "");
        assert!(h.undo().is_none());
    }

    #[test]
    fn typing_elsewhere_starts_a_step() {
        let mut h = History::default();
        let t = Instant::now();
        h.record(step(0, "", "a"), Run::Typing, t);
        h.record(step(5, "", "b"), Run::Typing, t);
        assert_eq!(h.undo().unwrap().swaps, [swap(5, "", "b")]);
    }

    #[test]
    fn steps_move_with_a_change_from_outside() {
        let mut h = History::default();
        let t = Instant::now();
        // "one two" -> "one two!" -> "ONE two!"
        h.record(step(7, "", "!"), Run::Alone, t);
        h.record(step(0, "one", "ONE"), Run::Alone, t);
        // Outside puts "new " in front and "x" between.
        h.fit(&[swap(0, "", "new "), swap(8, "", "x")]);
        let mut text = String::from("new ONE xtwo!");
        take_back(&mut h, &mut text);
        assert_eq!(text, "new one xtwo!");
        take_back(&mut h, &mut text);
        assert_eq!(text, "new one xtwo");
    }

    #[test]
    fn a_step_whose_text_was_changed_outside_is_dropped_and_older_ones_stay() {
        let mut h = History::default();
        let t = Instant::now();
        // "ab" -> "ab1" -> "Xab1" -> "Xab1 word"
        h.record(step(2, "", "1"), Run::Alone, t);
        h.record(step(0, "", "X"), Run::Alone, t);
        h.record(step(4, "", " word"), Run::Alone, t);
        h.fit(&[swap(6, "or", "OR")]);
        let mut text = String::from("Xab1 wORd");
        take_back(&mut h, &mut text);
        assert_eq!(text, "ab1 wORd");
        take_back(&mut h, &mut text);
        assert_eq!(text, "ab wORd");
        assert!(!h.can_undo());
    }

    #[test]
    fn redo_steps_move_too() {
        let mut h = History::default();
        let t = Instant::now();
        h.record(step(1, "", "b"), Run::Alone, t);
        h.record(step(2, "", "c"), Run::Alone, t);
        h.undo();
        h.undo();
        // The text is "a"; outside makes it "__a".
        h.fit(&[swap(0, "", "__")]);
        assert_eq!(h.redo().unwrap().swaps, [swap(3, "", "b")]);
        assert_eq!(h.redo().unwrap().swaps, [swap(4, "", "c")]);
        assert!(h.redo().is_none());
    }
}
