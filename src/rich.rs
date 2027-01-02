//! The rich view: a note body drawn as headings, checkboxes, tables and styled text. It never changes the file;
//! clicks become messages (flip a box, open a link, edit that line).

use cosmic::iced::font::{Style, Weight};
use cosmic::iced::widget::{rich_text, span, text::Rich};
use cosmic::iced::{Alignment, Font, Length};
use cosmic::widget::{self, column, container, divider, row, text};
use cosmic::{Element, theme};
use std::collections::HashMap;

use cosmic::widget::image::Handle;
use notes_core::Inline;
use notes_core::blocks::{Align, Block, blocks, inline, scrap_line};

use crate::app::Message;
use crate::sizable::Sizable;

/// What a click on a link in the rich view opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Note(String),
    Web(String),
    Tag(String),
}

impl From<notes_core::Link> for Link {
    fn from(link: notes_core::Link) -> Self {
        match link {
            notes_core::Link::Note(name) => Link::Note(name),
            notes_core::Link::Web(address) => Link::Web(address),
            notes_core::Link::Tag(tag) => Link::Tag(tag),
        }
    }
}

// libcosmic's own typography presets (size, line height) for the heading levels; it has no link-capable text
// widget, so the rich text sets them by hand.
const H1: (f32, f32) = (29.0, 43.0);
const H2: (f32, f32) = (24.0, 36.0);
const H3: (f32, f32) = (20.0, 30.0);
const H4: (f32, f32) = (14.0, 21.0);
const BODY: (f32, f32) = (14.0, 21.0);

fn font(weight: Weight, style: Style) -> Font {
    Font {
        weight,
        style,
        ..cosmic::font::default()
    }
}

/// Styled spans for inline text. `done` strikes the text through and dims it.
fn spans(
    src: &str,
    base: Font,
    done: bool,
) -> Vec<cosmic::iced::advanced::text::Span<'static, Link, Font>> {
    let t = theme::active();
    let c = t.cosmic();
    let accent: cosmic::iced::Color = c.accent_text_color().into();
    let dim: cosmic::iced::Color = c.palette.neutral_8.into();
    let marker = cosmic::iced::Color {
        a: if c.is_dark { 0.3 } else { 0.7 },
        ..c.palette.ext_yellow.into()
    };
    let one = |piece: Inline| {
        let look = piece.style;
        let mut font = if look.code {
            cosmic::font::mono()
        } else {
            base
        };
        if look.bold {
            font.weight = Weight::Bold;
        }
        if look.italic {
            font.style = Style::Italic;
        }
        let color = if done {
            Some(dim)
        } else {
            (look.link || look.tag).then_some(accent)
        };
        span(piece.text)
            .font(font)
            .color_maybe(color)
            .underline(look.link)
            .strikethrough(done || look.struck)
            .background_maybe(look.highlight.then_some(marker))
            .link_maybe(piece.link.map(Link::from))
    };
    inline(src).into_iter().map(one).collect()
}

fn rich<'a>(
    src: &str,
    size: (f32, f32),
    base: Font,
    done: bool,
) -> Rich<'a, Link, Message, cosmic::Theme> {
    rich_text(spans(src, base, done))
        .size(size.0)
        .line_height(cosmic::iced::widget::text::LineHeight::Absolute(
            size.1.into(),
        ))
        .on_link_click(Message::Link)
}

/// A check box looks small; what takes its click is this high, and a box without words this wide.
pub(crate) const CHECK_HIT: f32 = 24.0;

/// `check` with room around it that takes a click too. `press` is what its own click sends.
pub(crate) fn check_area<'a>(
    check: impl Into<Element<'a, Message>>,
    width: Length,
    press: Option<Message>,
) -> Element<'a, Message> {
    let area = container(check)
        .center_x(width)
        .center_y(Length::Fixed(CHECK_HIT));
    let area = widget::mouse_area(area);
    match press {
        Some(press) => area.on_press(press),
        None => area,
    }
    .into()
}

/// A block you can click to edit its source line.
pub(crate) fn editable<'a>(
    e: impl Into<Element<'a, Message>>,
    line: usize,
) -> Element<'a, Message> {
    widget::mouse_area(e)
        .on_release(Message::EditAt(line))
        .into()
}

fn table<'a>(
    header: &[String],
    align: &[Align],
    rows: &[Vec<String>],
    line: usize,
) -> Element<'a, Message> {
    let sp = theme::spacing();
    let cell = |s: &str, bold: bool, a: Align| -> Element<'a, Message> {
        let f = if bold {
            font(Weight::Bold, Style::Normal)
        } else {
            cosmic::font::default()
        };
        let x = match a {
            Align::Left => Alignment::Start,
            Align::Center => Alignment::Center,
            Align::Right => Alignment::End,
        };
        container(rich(s, BODY, f, false))
            .width(Length::FillPortion(1))
            .align_x(x)
            .padding([sp.space_xs, sp.space_s])
            .into()
    };
    let line_of = |cells: &[String], bold: bool| {
        let mut r = row::with_capacity(cells.len());
        for (i, c) in cells.iter().enumerate() {
            r = r.push(cell(c, bold, align.get(i).copied().unwrap_or(Align::Left)));
        }
        r
    };
    let mut col = column::with_capacity(rows.len() * 2 + 2).push(line_of(header, true));
    for r in rows {
        col = col
            .push(divider::horizontal::default())
            .push(line_of(r, false));
    }
    let boxed = container(col)
        .width(Length::Fill)
        .class(theme::Container::custom(|t| {
            let c = t.cosmic();
            cosmic::iced::widget::container::Style {
                background: Some(cosmic::iced::Background::Color(
                    c.primary_component_color().into(),
                )),
                border: cosmic::iced::Border {
                    radius: c.corner_radii.radius_s.into(),
                    width: 1.0,
                    color: c.small_widget_divider().into(),
                },
                ..Default::default()
            }
        }));
    editable(boxed, line)
}

fn kind_gap(prev: Option<&Block>, cur: &Block) -> f32 {
    let sp = theme::spacing();
    let tight = |b: &Block| matches!(b, Block::Item { .. });
    match (prev, cur) {
        (None, _) => 0.0,
        (Some(p), c) if tight(p) && tight(c) => sp.space_xxxs.into(),
        (_, Block::Heading { .. }) => sp.space_m.into(),
        _ => sp.space_xs.into(),
    }
}

/// What a picture needs to be dragged out of the window: where it is, and the note it is in.
#[derive(Clone, Copy)]
pub struct Out<'a> {
    pub window: Option<cosmic::iced::window::Id>,
    pub vault: &'a notes_core::Vault,
    pub rel: &'a str,
}

/// A picture of a note, or the name of one that is not there. With `on_size` it can be dragged to another width.
pub(crate) fn picture<'a>(
    image: Option<&Handle>,
    alt: &str,
    width: Option<u32>,
    on_size: Option<impl Fn(Option<u32>) -> Message + 'a>,
    target: &str,
    out: Out<'a>,
    unselect: Option<Message>,
) -> Element<'a, Message> {
    let open = |h| {
        let (name, shown) = (target.to_string(), Handle::clone(h));
        let load = move || {
            let path = out.vault.find_attachment(out.rel, &name)?;
            Some(crate::app::picture_out(&path).looks(shown.clone()))
        };
        Sizable::new(h, width)
            .on_open(Message::OpenPicture(target.to_string()))
            .on_drag(out.window, unselect.clone(), load)
    };
    match (image, on_size) {
        (Some(h), Some(f)) => open(h).on_size(f).into(),
        (Some(h), None) => open(h).into(),
        (None, _) => text::caption(crate::fl!("image-missing", name = alt))
            .class(theme::Text::Custom(crate::view::muted))
            .into(),
    }
}

/// What the cards of a note are drawn from.
#[derive(Clone, Copy)]
pub struct Things<'a> {
    pub cards: &'a crate::cards::Cards,
    pub h24: bool,
    /// The controls work. Off for a deleted note.
    pub live: bool,
    /// The day a calendar's week begins with.
    pub week_start: jiff1::civil::Weekday,
    pub out: Out<'a>,
}

/// Draws the body. `body` is the note text without frontmatter; `images` holds the decoded pictures by the name
/// the note uses for them.
pub fn view<'a>(
    body: &str,
    images: &HashMap<String, Handle>,
    things: Things<'a>,
) -> Element<'a, Message> {
    let sp = theme::spacing();
    let mut col = column::with_capacity(32);
    let mut prev: Option<Block> = None;
    for b in blocks(body) {
        let gap = kind_gap(prev.as_ref(), &b);
        let el: Element<'a, Message> = match &b {
            Block::Heading {
                line,
                level,
                text: t,
            } => {
                let size = match level {
                    1 => H1,
                    2 => H2,
                    3 => H3,
                    _ => H4,
                };
                editable(
                    rich(t, size, font(Weight::Bold, Style::Normal), false),
                    *line,
                )
            }
            Block::Paragraph { line, text: t } => {
                editable(rich(t, BODY, cosmic::font::default(), false), *line)
            }
            Block::Quote { line, text: t } => {
                let bar = container(widget::space::horizontal())
                    .width(Length::Fixed(3.0))
                    .height(Length::Fill)
                    .class(theme::Container::custom(|t| {
                        cosmic::iced::widget::container::Style {
                            background: Some(cosmic::iced::Background::Color(
                                t.cosmic().accent.base.into(),
                            )),
                            ..Default::default()
                        }
                    }));
                let r = row::with_capacity(2)
                    .spacing(sp.space_s)
                    .height(Length::Shrink)
                    .push(bar)
                    .push(rich(t, BODY, font(Weight::Normal, Style::Italic), false));
                editable(container(r), *line)
            }
            Block::Rule { line } => editable(divider::horizontal::default(), *line),
            Block::Code { line, text: t } => editable(
                container(text::monotext(t.clone()))
                    .padding(sp.space_s)
                    .width(Length::Fill)
                    .class(theme::Container::custom(|t| {
                        cosmic::iced::widget::container::Style {
                            background: Some(cosmic::iced::Background::Color(
                                t.cosmic().primary_component_color().into(),
                            )),
                            border: cosmic::iced::Border {
                                radius: t.cosmic().corner_radii.radius_s.into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        }
                    })),
                *line,
            ),
            Block::Table {
                line,
                header,
                align,
                rows,
            } => table(header, align, rows, *line),
            Block::Image {
                line,
                target,
                alt,
                width,
            } => {
                let fixed = None::<fn(Option<u32>) -> Message>;
                // Not `editable`: the edit waits, so that a double click can open the picture instead.
                let out = things.out;
                let shown = picture(images.get(target), alt, *width, fixed, target, out, None);
                widget::mouse_area(shown)
                    .on_release(Message::PictureClicked(*line))
                    .into()
            }
            Block::Scrap { line, url, title } => match url.parse() {
                Ok(link) => crate::card_view::view(&link, title, Some(*line), things),
                // Not an address of a thing after all: the line reads as the link it is.
                Err(_) => editable(
                    rich(
                        &scrap_line(title, url),
                        BODY,
                        cosmic::font::default(),
                        false,
                    ),
                    *line,
                ),
            },
            Block::Item {
                line,
                depth,
                number,
                check,
                text: t,
            } => {
                let lead: Element<'a, Message> = match (check, number) {
                    (Some(done), _) => {
                        let l = *line;
                        check_area(
                            widget::checkbox(*done).on_toggle(move |_| Message::ToggleItem(l)),
                            Length::Fixed(CHECK_HIT),
                            Some(Message::ToggleItem(l)),
                        )
                    }
                    (None, Some(n)) => text::body(n.clone()).into(),
                    (None, None) => text::body("\u{2022}").into(),
                };
                let line_el = row::with_capacity(3)
                    .spacing(sp.space_xs)
                    .align_y(Alignment::Center)
                    .push(widget::space::horizontal().width(Length::Fixed(*depth as f32 * 24.0)))
                    .push(lead)
                    .push(editable(
                        rich(t, BODY, cosmic::font::default(), *check == Some(true)),
                        *line,
                    ));
                line_el.into()
            }
        };
        col = col.push(container(el).padding([gap, 0.0, 0.0, 0.0]));
        prev = Some(b);
    }
    col.width(Length::Fill).into()
}
