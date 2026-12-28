//! How long a paste may take and how much may come of it. One limit goes along from the bytes on the clipboard to the
//! document; once it is over, everything stops and the plain text is pasted.

// Only pasted HTML counts its pieces and bytes.
#![cfg_attr(not(feature = "html"), allow(dead_code))]

use std::cell::Cell;
use std::time::{Duration, Instant};

/// Someone waits for a paste, and the window stands still meanwhile.
const LONGEST: Duration = Duration::from_millis(500);
/// Bytes of Markdown. A long novel has about as many letters.
const MOST: usize = 1_000_000;
/// The clock is looked at once for this many pieces of work.
const OFTEN: u32 = 256;

/// What tells the time.
pub(crate) type Clock = fn() -> Instant;

#[derive(Debug)]
pub(crate) struct Limit {
    clock: Clock,
    until: Option<Instant>,
    most: usize,
    /// Bytes that may still come.
    left: Cell<usize>,
    done: Cell<u32>,
    over: Cell<bool>,
}

impl Limit {
    /// For a paste that begins now.
    pub fn of_paste(clock: Clock) -> Self {
        Self::by(clock, LONGEST, MOST)
    }

    #[cfg(all(test, feature = "html"))]
    pub fn new(longest: Duration, most: usize) -> Self {
        Self::by(Instant::now, longest, most)
    }

    fn by(clock: Clock, longest: Duration, most: usize) -> Self {
        Limit {
            clock,
            until: Some(clock() + longest),
            most,
            left: Cell::new(most),
            done: Cell::new(0),
            over: Cell::new(false),
        }
    }

    pub fn none() -> Self {
        Limit {
            clock: Instant::now,
            until: None,
            most: usize::MAX,
            left: Cell::new(usize::MAX),
            done: Cell::new(0),
            over: Cell::new(false),
        }
    }

    /// Whether there is no time left. For large pieces of work; the small ones `count`.
    pub fn is_over(&self) -> bool {
        let late = self.until.is_some_and(|u| (self.clock)() > u);
        self.over.set(self.over.get() || late);
        self.over.get()
    }

    /// Notes a small piece of work. True when the limit is over.
    pub fn count(&self) -> bool {
        self.done.set(self.done.get().wrapping_add(1));
        if self.done.get().is_multiple_of(OFTEN) {
            return self.is_over();
        }
        self.over.get()
    }

    /// Notes that some bytes will be in the text. True when they are too many.
    pub fn takes(&self, bytes: usize) -> bool {
        match self.left.get().checked_sub(bytes) {
            Some(left) => self.left.set(left),
            None => self.over.set(true),
        }
        self.over.get()
    }

    /// Whether a text of this many bytes is short enough.
    pub fn fits(&self, bytes: usize) -> bool {
        self.over.set(self.over.get() || bytes > self.most);
        !self.over.get()
    }
}
