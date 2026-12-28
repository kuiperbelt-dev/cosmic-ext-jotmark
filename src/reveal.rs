//! Scrolls a list so that one of its rows is in view, and leaves it alone when the row already is.

use cosmic::iced::advanced::widget::operation::{Outcome, Scrollable};
use cosmic::iced::advanced::widget::{Id, Operation, operate};
use cosmic::iced::widget::operation::{AbsoluteOffset, scroll_to};
use cosmic::iced::{Rectangle, Task, Vector};

/// How far a list `view` high and scrolled to `offset` has to be for the row at `top`, `height` high, to be in view.
fn offset_for(top: f32, height: f32, view: f32, offset: f32) -> Option<f32> {
    if top < offset {
        Some(top)
    } else if top + height > offset + view {
        Some((top + height - view).min(top))
    } else {
        None
    }
}

struct Find {
    list: Id,
    row: Id,
    /// The list's height, the top of what it holds, and how far it is scrolled.
    view: Option<(f32, f32, f32)>,
    found: Option<Rectangle>,
}

impl Operation<f32> for Find {
    fn traverse(&mut self, on: &mut dyn FnMut(&mut dyn Operation<f32>)) {
        on(self);
    }

    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        if id == Some(&self.row) {
            self.found = Some(bounds);
        }
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        translation: Vector,
        _: &mut dyn Scrollable,
    ) {
        if id == Some(&self.list) {
            self.view = Some((bounds.height, content.y, translation.y));
        }
    }

    fn finish(&self) -> Outcome<f32> {
        let (Some((view, top, offset)), Some(row)) = (self.view, self.found) else {
            return Outcome::None;
        };
        match offset_for(row.y - top, row.height, view, offset) {
            Some(to) => Outcome::Some(to),
            None => Outcome::None,
        }
    }
}

/// Looks up how far the list `list` has to scroll to show the row `row`, when it has to.
pub fn find<M: Send + 'static>(
    list: Id,
    row: Id,
    to: impl Fn(f32) -> M + Send + 'static,
) -> Task<M> {
    operate(Find {
        list,
        row,
        view: None,
        found: None,
    })
    .map(to)
}

pub fn scroll<M: Send + 'static>(list: Id, y: f32) -> Task<M> {
    scroll_to(
        list,
        AbsoluteOffset {
            x: None,
            y: Some(y),
        },
    )
}
