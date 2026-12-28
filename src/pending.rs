//! Pastes whose clipboard has not answered yet, and where what arrives goes. Places are byte offsets in the note's text.

/// A selection as byte offsets, start before end. A caret is one with nothing in it.
pub type Span = (usize, usize);

/// A paste that is waited for, with the text and the selection when it was asked for.
#[derive(Clone, Debug)]
pub struct Waiting {
    pub id: u64,
    pub was: String,
    /// `None` in a note that no one was writing in.
    pub at: Option<Span>,
}

impl Waiting {
    /// What the paste replaces in `now`, where the person has `user` selected, and whether the person's own place is
    /// kept. It goes where it was asked for when nothing was changed since, or only typed right there; else to the
    /// caret, where it replaces nothing.
    pub fn place(&self, now: &str, user: Span) -> (Span, bool) {
        match self.at {
            Some(at) if now == self.was => (at, user != at),
            Some(at) if self.typed_at(at, now, user) => ((at.0, at.0), true),
            _ => ((user.1, user.1), false),
        }
    }

    /// Whether `now` is the text from then with something typed in place of the selection, and the caret behind it.
    fn typed_at(&self, (from, to): Span, now: &str, user: Span) -> bool {
        let tail = self.was.len() - to;
        user.0 == user.1
            && user.0 > from
            && user.0 + tail == now.len()
            && now.as_bytes()[..from] == self.was.as_bytes()[..from]
            && now.as_bytes()[user.0..] == self.was.as_bytes()[to..]
    }
}

/// Where the person's selection is after `place` was replaced and the text went from `before` to `after` bytes.
pub fn kept(user: Span, place: Span, before: usize, after: usize) -> Span {
    let at = |p: usize| {
        if p >= place.1 {
            (p + after).saturating_sub(before)
        } else {
            p.min(place.0)
        }
    };
    (at(user.0), at(user.1))
}

/// The pastes that one note waits for, the oldest first.
#[derive(Default, Debug)]
pub struct Pastes(Vec<Waiting>);

impl Pastes {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn add(&mut self, id: u64, was: String, at: Option<Span>) {
        self.0.push(Waiting { id, was, at });
    }

    pub fn take(&mut self, id: u64) -> Option<Waiting> {
        let i = self.0.iter().position(|w| w.id == id)?;
        Some(self.0.remove(i))
    }

    /// Takes back the newest paste when the text is as it was then. Returns its number.
    pub fn cancel(&mut self, now: &str) -> Option<u64> {
        self.0.pop_if(|w| w.was == now).map(|w| w.id)
    }

    /// Something was pasted: the others go behind it.
    pub fn go_on(&mut self, now: &str, caret: Span) {
        for w in &mut self.0 {
            now.clone_into(&mut w.was);
            w.at = Some((caret.1, caret.1));
        }
    }
}

/// The byte offset of `column` in `line`.
pub fn offset(text: &str, line: usize, column: usize) -> usize {
    let start: usize = text.split_inclusive('\n').take(line).map(str::len).sum();
    let mut at = (start + column).min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// The line of a byte offset, and the column in it.
pub fn position(text: &str, at: usize) -> (usize, usize) {
    let before = &text.as_bytes()[..at.min(text.len())];
    let line = before.iter().filter(|b| **b == b'\n').count();
    let start = before
        .iter()
        .rposition(|b| *b == b'\n')
        .map_or(0, |i| i + 1);
    (line, before.len() - start)
}
