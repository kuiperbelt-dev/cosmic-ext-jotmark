//! The widgets that the component draws in the text itself.

use cosmic::Element;
use cosmic::iced::{Alignment, Length, mouse::Interaction};
use cosmic::widget::{checkbox, container, mouse_area};

/// The least room to click a check box in. The drawn box is smaller and sits at its left.
pub(crate) const CLICK: f32 = 24.0;

pub(crate) fn check<'a, Message: Clone + 'static>(
    done: bool,
    toggle: Option<Message>,
) -> Element<'a, Message> {
    let Some(toggle) = toggle else {
        return checkbox(done).into();
    };
    let again = toggle.clone();
    let room = container(checkbox(done).on_toggle(move |_| again.clone()))
        .width(Length::Fixed(CLICK))
        .height(Length::Fixed(CLICK))
        .align_y(Alignment::Center);
    // A press on the box itself is taken by the box; this one is for the room around it.
    mouse_area(room)
        .on_press(toggle)
        .interaction(Interaction::Pointer)
        .into()
}
