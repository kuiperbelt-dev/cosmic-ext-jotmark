//! "Make it a card", offered after a paste of something an installed app makes a card of, such as copied spreadsheet
//! cells. The paste itself is what it is without the app. Pressing the button puts the card in place of what was
//! pasted.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use cosmic::app::Task;
use cosmic::widget::toaster::{Toast, ToastId};

use super::paste_card::{Added, Offer, add, read_cells_offer};
use super::scrap::{ScrapMsg, client, msg};
use super::{App, Message};
use crate::fl;
use crate::pending::{Span, position};

/// How long the offer stays: longer than a notice, since it asks for a decision.
const OFFER_FOR: Duration = Duration::from_secs(10);

/// What one paste put into a note.
#[derive(Clone, Debug)]
pub struct CardPaste {
    rel: String,
    /// The note's text before the paste, and after it.
    was: String,
    body: String,
    /// The pasted lines in `body`.
    span: Span,
}

/// The offer whose toast is up.
pub struct CardOffer {
    pasted: CardPaste,
    /// Set by the toast when it is drawn, which is where its number is first told.
    toast: Rc<Cell<Option<ToastId>>>,
}

/// What a paste added to `was` to make `now`, without the line ends around it. `at` is what it replaced, where known.
fn pasted_span(was: &str, now: &str, at: Option<Span>) -> Option<Span> {
    let (w, n) = (was.as_bytes(), now.as_bytes());
    let at = at.and_then(|(from, to)| {
        let end = now.len().checked_sub(was.len() - to)?;
        (from <= end && n.get(..from) == w.get(..from) && n.get(end..) == w.get(to..))
            .then_some((from, end))
    });
    let (mut from, mut to) = at.unwrap_or_else(|| {
        let head = w.iter().zip(n).take_while(|(a, b)| a == b).count();
        let most = w.len().min(n.len()) - head;
        let ends = w.iter().rev().zip(n.iter().rev());
        let tail = ends.take(most).take_while(|(a, b)| a == b).count();
        (head, n.len() - tail)
    });
    while from < to && matches!(n[from], b'\n' | b'\r') {
        from += 1;
    }
    while from < to && matches!(n[to - 1], b'\n' | b'\r') {
        to -= 1;
    }
    (from < to && now.is_char_boundary(from) && now.is_char_boundary(to)).then_some((from, to))
}

/// Whether a card can stand in place of `span`: nothing else is on its lines, and a card's line there is read as a
/// card, which it is not in a block of code.
fn takes_card(body: &str, (from, to): Span) -> bool {
    let (Some(before), Some(after)) = (body.get(..from), body.get(to..)) else {
        return false;
    };
    let lead = before.rsplit('\n').next().unwrap_or_default();
    let rest = after.split('\n').next().unwrap_or_default();
    if !lead.trim().is_empty() || !rest.trim().is_empty() {
        return false;
    }
    let line = notes_core::blocks::scrap_line("x", "scrap://org.example.App/x");
    let with = format!("{before}{line}{after}");
    let at = position(&with, from).0;
    notes_core::blocks::blocks(&with)
        .iter()
        .any(|b| matches!(b, notes_core::Block::Scrap { line, .. } if *line == at))
}

/// The paste that changed the open note from `was`, as the offer is told of it.
#[cfg(test)]
pub(super) fn paste_of(app: &App, was: &str) -> CardPaste {
    let o = app.desk.get().expect("an open note");
    let body = o.text.body();
    CardPaste {
        rel: o.rel.clone(),
        span: pasted_span(was, &body, None).expect("something was pasted"),
        was: was.to_string(),
        body,
    }
}

impl App {
    /// After a paste changed the open note from `was`, asks whether the clipboard also has something to make a card
    /// of. The text is already there, so nothing waits for the answer.
    pub(super) fn look_for_card(&mut self, was: String, at: Option<Span>) -> Task<Message> {
        let Some(o) = self.desk.get() else {
            return Task::none();
        };
        let body = o.text.body();
        let Some(span) = pasted_span(&was, &body, at).filter(|s| takes_card(&body, *s)) else {
            return Task::none();
        };
        let pasted = CardPaste {
            rel: o.rel.clone(),
            was,
            body,
            span,
        };
        read_cells_offer().then(move |offer| match offer {
            Ok(Some(offer)) => {
                cosmic::iced::Task::done(msg(ScrapMsg::Offer(Box::new(pasted.clone()), offer)))
            }
            _ => cosmic::iced::Task::none(),
        })
    }

    pub(super) fn offer_card(&mut self, pasted: CardPaste, offer: Offer) -> Task<Message> {
        self.withdraw_card_offer();
        // The paste may be gone again, or the note left.
        let there = self
            .desk
            .get()
            .is_some_and(|o| o.rel == pasted.rel && o.text.body() != pasted.was);
        if !there {
            return Task::none();
        }
        let toast = Rc::new(Cell::new(None));
        let drawn = toast.clone();
        self.x.card_offer = Some(CardOffer {
            pasted: pasted.clone(),
            toast,
        });
        self.timed_toast(
            Toast::new(fl!("pasted"))
                .action(fl!("paste-make-card"), move |id| {
                    drawn.set(Some(id));
                    let make =
                        Message::Scrap(ScrapMsg::MakeCard(Box::new(pasted.clone()), offer.clone()));
                    Message::ToastUndo(id, Box::new(make))
                })
                .duration(OFFER_FOR),
        )
    }

    pub(super) fn withdraw_card_offer(&mut self) {
        if let Some(id) = self.x.card_offer.take().and_then(|o| o.toast.get()) {
            self.toasts.remove(id);
        }
    }

    /// Takes the offer back once the paste it is about has been undone.
    pub(super) fn follow_card_offer(&mut self) {
        let gone = self.x.card_offer.as_ref().is_some_and(|c| {
            let open = self.desk.get().filter(|o| o.rel == c.pasted.rel);
            open.is_some_and(|o| o.text.body() == c.pasted.was)
        });
        if gone {
            self.withdraw_card_offer();
        }
    }

    /// The button was pressed: asks the app for the card.
    pub(super) fn make_card(&mut self, pasted: CardPaste, offer: Offer) -> Task<Message> {
        self.x.card_offer = None;
        Task::future(async move {
            let added = match client().await {
                Ok(c) => add(c, offer.app, offer.formats).await,
                Err(()) => Err(None),
            };
            msg(ScrapMsg::Made(Box::new(pasted), added))
        })
    }

    /// Puts the card in place of the pasted lines. Where those or anything above them have changed since, the card
    /// goes below the caret's line and no text is taken out.
    pub(super) fn card_made(&mut self, pasted: CardPaste, added: Added) -> Task<Message> {
        let open = self.desk.get().filter(|o| o.rel == pasted.rel);
        let now = open.map(|o| o.text.body());
        let (now, (link, card)) = match (now, added) {
            (Some(now), Ok(made)) => (now, made),
            (_, added) => {
                let said = added.err().flatten();
                let said = said.unwrap_or_else(|| fl!("scrap-add-failed"));
                let toast = Toast::new(said).duration(Duration::from_secs(5));
                return self.timed_toast(toast);
            }
        };
        if now == pasted.was {
            return Task::none();
        }
        let (from, to) = pasted.span;
        let untouched = now.get(..to) == pasted.body.get(..to) && takes_card(&now, (from, to));
        let line = notes_core::blocks::scrap_line(&card.headline(), &link.to_string());
        if let Some(o) = self.desk.get_mut() {
            o.text.end_undo_run();
            if !untouched {
                let end = o.text.caret_span().1;
                let end = now[end..].find('\n').map_or(now.len(), |i| end + i);
                // A selection would be replaced by the card.
                o.text.select_span((end, end));
            }
        }
        let task = if untouched {
            let markdown = self.markdown;
            let save = self.change(|t| {
                t.replace_with_card((from, to), &line, markdown);
                true
            });
            self.popup = None;
            self.load_images();
            save
        } else {
            self.insert_own_line(&line)
        };
        if let Some(o) = self.desk.get_mut() {
            o.text.end_undo_run();
        }
        task
    }
}
