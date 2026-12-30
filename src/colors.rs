//! The colors of notes: their shades, the swatches to pick one from, and the picker for a color of one's own.

use cosmic::iced::{Alignment, Background, Border, Color, Length};
use cosmic::widget::color_picker::ColorPickerUpdate;
use cosmic::widget::{self, button, column, container, icon, text};
use cosmic::{Element, theme};
use notes_core::NoteColor;

use crate::app::{App, Message, starts_on};
use crate::fl;

/// The places for colors of one's own.
pub const OWN: usize = 6;
const DOT: f32 = 20.0;

#[derive(Clone, Debug)]
pub enum ColorMsg {
    /// The colors under the toolbar, on or off.
    Strip,
    /// Color the open note, or take its color.
    Set(Option<NoteColor>),
    /// Choose a color that is not among the swatches.
    New,
    Picker(ColorPickerUpdate),
    /// Keep the chosen one and color the note with it.
    Add,
    Cancel,
}

/// The shade of `color` in this theme. The theme's own accents are not used: red and pink are close to each other in
/// the dark one, and yellow and orange are brown in the light one.
pub fn shade(color: NoteColor, t: &cosmic::Theme) -> Color {
    let (dark, light) = match color {
        NoteColor::Red => ([0xff, 0x6b, 0x64], [0xd9, 0x36, 0x36]),
        NoteColor::Orange => ([0xff, 0xa2, 0x4a], [0xe8, 0x72, 0x0c]),
        NoteColor::Yellow => ([0xf5, 0xd8, 0x4a], [0xd9, 0xa8, 0x00]),
        NoteColor::Green => ([0x7e, 0xcb, 0x7e], [0x2f, 0x9e, 0x44]),
        NoteColor::Teal => ([0x4f, 0xd1, 0xc5], [0x0f, 0x9c, 0x9c]),
        NoteColor::Blue => ([0x6e, 0xa8, 0xfe], [0x2f, 0x6f, 0xe0]),
        NoteColor::Purple => ([0xb5, 0x8c, 0xf5], [0x84, 0x47, 0xd8]),
        NoteColor::Pink => ([0xf5, 0x8a, 0xc4], [0xd9, 0x40, 0x9c]),
        NoteColor::Own(own) => (own, own),
    };
    let [r, g, b] = if t.cosmic().is_dark { dark } else { light };
    Color::from_rgb8(r, g, b)
}

fn name(color: Option<NoteColor>) -> String {
    match color {
        None => fl!("color-none"),
        Some(NoteColor::Red) => fl!("color-red"),
        Some(NoteColor::Orange) => fl!("color-orange"),
        Some(NoteColor::Yellow) => fl!("color-yellow"),
        Some(NoteColor::Green) => fl!("color-green"),
        Some(NoteColor::Teal) => fl!("color-teal"),
        Some(NoteColor::Blue) => fl!("color-blue"),
        Some(NoteColor::Purple) => fl!("color-purple"),
        Some(NoteColor::Pink) => fl!("color-pink"),
        Some(own) => own.to_string(),
    }
}

/// A round spot of the color, or an empty ring.
fn dot<'a>(
    color: Option<NoteColor>,
    size: f32,
    inside: Element<'a, Message>,
) -> Element<'a, Message> {
    container(inside)
        .center(Length::Fixed(size))
        .class(theme::Container::custom(move |t| {
            let c = t.cosmic();
            let fill = color.map(|color| shade(color, t));
            // Dark signs on a light shade, light ones on a dark shade.
            let sign = fill.map(|f| {
                if 0.299 * f.r + 0.587 * f.g + 0.114 * f.b > 0.5 {
                    Color::BLACK
                } else {
                    Color::WHITE
                }
            });
            cosmic::iced::widget::container::Style {
                icon_color: Some(sign.unwrap_or_else(|| c.on_bg_color().into())),
                background: fill.map(Background::Color),
                border: Border {
                    radius: (size / 2.0).into(),
                    width: if fill.is_some() { 0.0 } else { 1.5 },
                    color: c.on_bg_color().into(),
                },
                ..Default::default()
            }
        }))
        .into()
}

/// The sign of the toolbar's button: the color of the open note.
pub fn sign<'a>(color: Option<NoteColor>) -> Element<'a, Message> {
    dot(color, 14.0, widget::space::horizontal().into())
}

/// The bar at the left edge of a row in the list.
pub fn bar(color: NoteColor) -> Element<'static, Message> {
    let sp = theme::spacing();
    let line = container(widget::space::vertical())
        .width(Length::Fixed(4.0))
        .height(Length::Fill)
        .class(theme::Container::custom(move |t| {
            cosmic::iced::widget::container::Style {
                background: Some(Background::Color(shade(color, t))),
                border: Border {
                    radius: 2.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        }));
    container(line).padding([sp.space_xxs, 4]).into()
}

/// None, the eight, the person's own ones and the way to a new one. The color of the open note is checked.
/// `then` is what a press sends.
pub fn swatches<'a>(app: &App, then: impl Fn(ColorMsg) -> Message) -> Element<'a, Message> {
    let sp = theme::spacing();
    let now = app.open_color();
    let named = NoteColor::NAMED.map(|(color, _)| color);
    let mut own = app.own_colors();
    // The note may have a color that was made elsewhere, or that has left the places.
    if let Some(color @ NoteColor::Own(_)) = now
        && !own.contains(&color)
    {
        own.push(color);
    }
    let press = |inside: Element<'a, Message>, tip: String, msg: ColorMsg| {
        widget::tooltip(
            button::custom(inside)
                .padding(sp.space_xxxs)
                .class(theme::Button::Icon)
                .on_press(then(msg)),
            text::caption(tip),
            widget::tooltip::Position::Bottom,
        )
        .into()
    };
    let mut all: Vec<Element<'a, Message>> = std::iter::once(None)
        .chain(named.into_iter().chain(own).map(Some))
        .map(|color| {
            let mark = if color == now {
                icon::from_name("object-select-symbolic").size(12).into()
            } else {
                widget::space::horizontal().into()
            };
            press(dot(color, DOT, mark), name(color), ColorMsg::Set(color))
        })
        .collect();
    let plus = container(icon::from_name("list-add-symbolic").size(16)).center(Length::Fixed(DOT));
    all.push(press(plus.into(), fl!("color-new"), ColorMsg::New));
    widget::flex_row(all)
        .row_spacing(sp.space_xxxs)
        .column_spacing(sp.space_xxxs)
        .align_items(Alignment::Center)
        .into()
}

/// The colors under the toolbar.
pub fn strip(app: &App) -> Element<'_, Message> {
    let sp = theme::spacing();
    container(swatches(app, Message::Color))
        .padding([0, sp.space_s, sp.space_xs, sp.space_s])
        .width(Length::Fill)
        .into()
}

pub fn dialog(app: &App) -> Option<Element<'_, Message>> {
    let picker = app.x.picker.as_ref()?;
    let wheel = picker
        .builder(|u| Message::Color(ColorMsg::Picker(u)))
        .width(Length::Fill)
        .height(Length::Fixed(160.0))
        .build(fl!("color-recent"), fl!("copy"), fl!("color-copied"));
    let body = column::with_capacity(1)
        .width(Length::Fill)
        .align_x(Alignment::Center)
        .push(wheel);
    Some(
        widget::dialog()
            .title(fl!("color-new"))
            .control(body)
            .primary_action(starts_on(
                button::suggested(fl!("color-use")).on_press(Message::Color(ColorMsg::Add)),
            ))
            .secondary_action(
                button::standard(fl!("cancel")).on_press(Message::Color(ColorMsg::Cancel)),
            )
            .into(),
    )
}
