//! The card layout: what a card shows of its note, the page of cards, and the large card over it.

use cosmic::iced::core::text::LineHeight;
use cosmic::iced::widget::{opaque, stack};
use cosmic::iced::{Alignment, Background, Color, ContentFit, Length};
use cosmic::widget::button::Style;
use cosmic::widget::{self, button, column, container, icon, row, text};
use cosmic::{Element, theme};
use notes_core::{Block, Note};

use crate::app::{App, FolderMsg, MenuTarget, Message};
use crate::cut_text::{CutText, LINE};
use crate::fl;
use crate::frame::{Cut, Frame};
use crate::grid::Grid;
use crate::view::{muted, one_line};

/// The most check boxes a card shows.
const BOXES: usize = 8;
/// About what one line of a card holds. A longer line among boxes gets room for two.
const ONE_LINE: usize = 30;
/// The most lines of text and headings above and between the boxes.
const TEXT_AMONG_BOXES: usize = 5;
/// The boxes that keep their place beside a long text.
const LEAST_BOXES: usize = 3;
/// How much of a note is read for its card.
const READ_LINES: usize = 60;
const READ_BYTES: usize = 4000;
/// The width and height of the button for a card's menu.
const MORE: f32 = 28.0;
/// The widest the large card gets.
pub const LARGE_W: f32 = 720.0;
/// The writing room of a large card with little in it.
pub const LARGE_LEAST: f32 = 140.0;

#[derive(Debug, PartialEq)]
pub enum Line {
    Text(String),
    Heading(String),
    Check { done: bool, text: String },
}

/// What a card shows below the title of its note.
#[derive(Debug, Default, PartialEq)]
pub struct Preview {
    /// The first picture of the note, as it is named there.
    pub picture: Option<String>,
    pub lines: Vec<Line>,
}

/// The words of a line of Markdown.
fn plain(src: &str) -> String {
    notes_core::blocks::inline(src)
        .into_iter()
        .map(|piece| piece.text)
        .collect()
}

/// The start of `body`, cut at the end of a line.
fn start_of(body: &str) -> &str {
    let mut end = 0;
    for line in body.split_inclusive('\n').take(READ_LINES) {
        if end + line.len() > READ_BYTES && end > 0 {
            break;
        }
        end += line.len();
    }
    &body[..end]
}

/// What the card of a note with this body shows. `title` is left out where it is also the first line.
pub fn preview(body: &str, title: &str) -> Preview {
    let mut out = Preview::default();
    let mut first = true;
    let text = |out: &mut Preview, t: String| {
        if !t.trim().is_empty() {
            out.lines.push(Line::Text(t));
        }
    };
    for block in notes_core::blocks::blocks(start_of(body)) {
        // A picture above the title does not make the title a line of the text.
        let is_first = !matches!(block, Block::Image { .. }) && std::mem::take(&mut first);
        match block {
            Block::Heading { text: t, .. } => {
                let t = plain(&t);
                let t = t.trim();
                let is_title = is_first && t == title;
                if !is_title && !t.is_empty() {
                    out.lines.push(Line::Heading(t.to_string()));
                }
            }
            Block::Paragraph { text: t, .. } => {
                let t = plain(&t);
                if !(is_first && t.trim() == title) {
                    text(&mut out, t);
                }
            }
            Block::Quote { text: t, .. } => text(&mut out, plain(&t)),
            Block::Item {
                number,
                check,
                text: t,
                ..
            } => match check {
                Some(done) => out.lines.push(Line::Check {
                    done,
                    text: plain(&t),
                }),
                None => {
                    let lead = number.unwrap_or_else(|| "\u{2022}".to_string());
                    text(&mut out, format!("{lead} {}", plain(&t)));
                }
            },
            Block::Table { header, rows, .. } => {
                for cells in std::iter::once(header).chain(rows) {
                    let cells: Vec<String> = cells.iter().map(|c| plain(c)).collect();
                    text(&mut out, cells.join("  \u{b7}  "));
                }
            }
            Block::Code { text: t, .. } => {
                for line in t.lines() {
                    text(&mut out, line.to_string());
                }
            }
            Block::Image { target, .. } => {
                out.picture.get_or_insert(target);
            }
            Block::Scrap { title, .. } => text(&mut out, title),
            Block::Rule { .. } => {}
        }
    }
    out
}

/// The height of a picture on a card.
fn picture_height() -> f32 {
    4.0 * f32::from(theme::spacing().space_l)
}

/// The most a card is high: 320 at the standard density, less where it is compact.
fn most_height() -> f32 {
    192.0 + 4.0 * f32::from(theme::spacing().space_l)
}

fn line_of<'a>(t: impl Into<std::borrow::Cow<'a, str>> + 'a) -> widget::Text<'a, cosmic::Theme> {
    text::body(t.into()).line_height(LineHeight::Absolute(LINE.into()))
}

/// A box as on a check list, filled when it is checked.
fn check_box(done: bool) -> Element<'static, Message> {
    let mark: Element<'static, Message> = if done {
        icon::from_name("object-select-symbolic").size(12).into()
    } else {
        widget::space::horizontal().into()
    };
    container(mark)
        .center_x(Length::Fixed(14.0))
        .center_y(Length::Fixed(14.0))
        .class(theme::Container::custom(move |t| {
            let c = t.cosmic();
            cosmic::iced::widget::container::Style {
                icon_color: Some(c.accent.on.into()),
                background: done.then(|| Background::Color(c.accent.base.into())),
                border: cosmic::iced::Border {
                    radius: c.corner_radii.radius_xs.into(),
                    width: 1.0,
                    color: if done {
                        c.accent.base.into()
                    } else {
                        c.palette.neutral_7.into()
                    },
                },
                ..Default::default()
            }
        }))
        .into()
}

fn check_line(done: bool, words: String) -> Element<'static, Message> {
    let sp = theme::spacing();
    let words = one_line(line_of(words)).width(Length::Fill);
    let words = if done {
        words.class(theme::Text::Custom(muted))
    } else {
        words
    };
    row::with_capacity(2)
        .spacing(sp.space_xxs)
        .align_y(Alignment::Center)
        .height(Length::Fixed(LINE))
        .push(check_box(done))
        .push(words)
        .into()
}

/// The font of a line of text on a card.
fn font_of(line: &Line) -> cosmic::iced::Font {
    match line {
        Line::Heading(_) => cosmic::font::semibold(),
        _ => cosmic::font::default(),
    }
}

/// The text and boxes of a card, in at most `room` whole lines. `boxes` counts all boxes of the note.
fn body(lines: Vec<Line>, boxes: usize, room: usize) -> Option<Element<'static, Message>> {
    if lines.is_empty() || room == 0 {
        return None;
    }
    let has_boxes = lines.iter().any(|l| matches!(l, Line::Check { .. }));
    if !has_boxes {
        let parts = lines.into_iter().map(|l| {
            let font = font_of(&l);
            let (Line::Text(t) | Line::Heading(t) | Line::Check { text: t, .. }) = l;
            (t, font)
        });
        return Some(CutText::new(parts, room).into());
    }
    // The last line says how many boxes are not shown.
    let room = if boxes > BOXES.min(room) {
        room - 1
    } else {
        room
    };
    let for_text = TEXT_AMONG_BOXES.min(room.saturating_sub(boxes.min(LEAST_BOXES)));
    let mut col = column::with_capacity(room + 1);
    let (mut used, mut texts, mut shown): (usize, usize, usize) = (0, 0, 0);
    for line in lines {
        if used == room {
            break;
        }
        match line {
            Line::Text(ref t) | Line::Heading(ref t) if texts < for_text => {
                // A long line may take a second one. It counts as two, so the card stays within its height.
                let two = t.chars().count() > ONE_LINE && for_text - texts > 1 && room - used > 1;
                let lines = if two { 2 } else { 1 };
                col = col.push(CutText::new([(t.clone(), font_of(&line))], lines));
                texts += lines;
                used += lines;
            }
            Line::Check { done, text } if shown < BOXES => {
                col = col.push(check_line(done, text));
                shown += 1;
                used += 1;
            }
            _ => {}
        }
    }
    if boxes > shown {
        let count = boxes - shown;
        let words: String = fl!("card-more", count = count);
        let more = line_of(words);
        col = col.push(more.class(theme::Text::Custom(muted)));
    }
    Some(col.into())
}

fn card_style(selected: bool) -> theme::Button {
    let style = move |t: &cosmic::Theme, hovered: bool| {
        let c = t.cosmic();
        let surface = c.primary(false);
        let fill: Color = if hovered {
            surface.component.hover.into()
        } else {
            surface.base.into()
        };
        let mut s = Style::new();
        s.background = Some(Background::Color(fill));
        if selected {
            s.overlay = Some(Background::Color(crate::view::selected_tint(t)));
        }
        s.border_radius = c.corner_radii.radius_m.into();
        s.text_color = Some(surface.on.into());
        s.icon_color = Some(surface.on.into());
        s
    };
    theme::Button::Custom {
        active: Box::new(move |focused, t| {
            let mut s = style(t, false);
            if focused {
                s.outline_width = 1.0;
                s.outline_color = t.cosmic().accent.base.into();
            }
            s
        }),
        disabled: Box::new(move |t| style(t, false)),
        hovered: Box::new(move |_, t| style(t, true)),
        pressed: Box::new(move |_, t| style(t, true)),
    }
}

/// The picture of a card, or its place while it is read.
fn picture(app: &App, rel: &str, target: &str) -> Element<'static, Message> {
    let high = Length::Fixed(picture_height());
    match app.x.card_pictures.get(rel, target) {
        Some(Some(handle)) => Cut::new(
            widget::image(handle.clone())
                .content_fit(ContentFit::Cover)
                .width(Length::Fill)
                .height(high)
                .into(),
        )
        .into(),
        read => {
            let mark: Element<'static, Message> = if read.is_some() {
                icon::from_name("image-missing-symbolic").size(24).into()
            } else {
                widget::space::horizontal().into()
            };
            container(mark).center_x(Length::Fill).center_y(high).into()
        }
    }
}

/// The folder and tags of a note, on one line.
fn footer(app: &App, note: &Note) -> Option<Element<'static, Message>> {
    let sp = theme::spacing();
    let folder = crate::view::row_folder(&app.nav, !app.query.trim().is_empty(), &note.folder);
    let tags: Vec<String> = note.tags.iter().map(|t| format!("#{t}")).collect();
    if folder.is_empty() && tags.is_empty() {
        return None;
    }
    let mut line = row::with_capacity(3)
        .spacing(sp.space_xxs)
        .align_y(Alignment::Center);
    if !folder.is_empty() {
        line = line
            .push(icon::from_name("folder-symbolic").size(12))
            .push(one_line(
                text::caption(folder.to_string()).class(theme::Text::Custom(muted)),
            ));
    }
    if !tags.is_empty() {
        line = line.push(
            one_line(text::caption(tags.join(" ")).class(theme::Text::Custom(muted)))
                .width(Length::Fill),
        );
    }
    Some(line.into())
}

/// The button for a card's menu, the same one a right click opens.
fn more(rel: &str) -> Element<'static, Message> {
    let menu = FolderMsg::Menu(MenuTarget::Note(rel.to_string()));
    button::icon(icon::from_name("view-more-symbolic").size(16))
        .padding((MORE - 16.0) / 2.0)
        .tooltip(fl!("note-more"))
        .on_press(Message::Folder(menu))
        .into()
}

/// The card of the note `rel`, with the menu and the drag of a list row.
pub fn card(app: &App, rel: &str) -> Element<'static, Message> {
    let sp = theme::spacing();
    let note = app.vault().note(rel);
    let title = match note {
        Some(n) => n.title.clone(),
        // A note that waits to be saved and whose file is gone.
        None => rel
            .rsplit('/')
            .next()
            .unwrap_or(rel)
            .trim_end_matches(".md")
            .to_string(),
    };
    let mut shown = note
        .map(|n| preview(n.body(), &n.title))
        .unwrap_or_default();
    // A search says where it found the words, also when that is further down than a card shows.
    let words = app.query.trim().to_lowercase();
    if !words.is_empty()
        && let Some(hit) = app.hits.iter().find(|h| h.rel == rel)
        && !hit.snippet.is_empty()
        && !shown.lines.iter().any(|l| match l {
            Line::Text(t) | Line::Heading(t) | Line::Check { text: t, .. } => {
                t.to_lowercase().contains(&words)
            }
        })
    {
        shown.lines.insert(0, Line::Text(hit.snippet.clone()));
    }

    let mut head = row::with_capacity(4)
        .spacing(sp.space_xxs)
        .align_y(Alignment::Center);
    let (before, after) = crate::view::row_marks(app, rel);
    for mark in before {
        head = head.push(mark);
    }
    head = head.push(CutText::new([(title.clone(), cosmic::font::bold())], 2));
    head = head.push_maybe(after);
    head = head.push(widget::space::horizontal().width(Length::Fixed(MORE)));

    let foot = note.and_then(|n| footer(app, n));
    let has_picture = shown.picture.is_some();
    // What the rest leaves of the height, with room for a title of two lines.
    let mut used = 2.0 * f32::from(sp.space_s) + 2.0 * LINE + f32::from(sp.space_xxs) + 4.0;
    if has_picture {
        used += picture_height();
    }
    if foot.is_some() {
        used += LINE + f32::from(sp.space_xxs);
    }
    let room = ((most_height() - used) / LINE).floor().max(0.0) as usize;
    let boxes = note.map_or(0, |n| n.checklist.total);

    let inner = column::with_capacity(3)
        .spacing(sp.space_xxs)
        .push(head)
        .push_maybe(body(shown.lines, boxes, room))
        .push_maybe(foot);
    let col = column::with_capacity(2)
        .push_maybe(shown.picture.map(|target| picture(app, rel, &target)))
        .push(container(inner).padding(sp.space_s).width(Length::Fill));
    let selected = app.open_rel() == Some(rel);
    let card = button::custom(col)
        .padding(0)
        .width(Length::Fill)
        .class(card_style(selected))
        .on_press(Message::Select(rel.to_string()))
        .into();
    let top = f32::from(sp.space_s) + (LINE - MORE) / 2.0;
    let top = if has_picture {
        top + picture_height()
    } else {
        top
    };
    let card = Frame::new(card, selected, note.and_then(|n| n.color))
        .more(more(rel), top, sp.space_xxs.into())
        .into();
    crate::view::as_row(app, rel, title, card)
}

/// List or cards, and the order: each one button, whose sign says how it is now and whose tip says what a press does.
pub fn switches(cards: bool, mine: bool) -> Element<'static, Message> {
    let layout = if cards {
        ("view-grid-symbolic", fl!("switch-to-list"))
    } else {
        ("view-list-symbolic", fl!("switch-to-cards"))
    };
    let order_sign = if mine {
        icon::from_svg_bytes(include_bytes!("../res/icons/my-order-symbolic.svg").as_slice())
            .symbolic(true)
    } else {
        icon::from_name("view-sort-descending-symbolic")
            .size(16)
            .into()
    };
    let order_tip = if mine {
        fl!("switch-to-newest")
    } else {
        fl!("switch-to-mine")
    };
    row::with_capacity(2)
        .align_y(Alignment::Center)
        .push(
            button::icon(icon::from_name(layout.0).size(16))
                .tooltip(layout.1)
                .on_press(Message::Layout(!cards)),
        )
        .push(
            button::icon(order_sign)
                .tooltip(order_tip)
                .on_press(Message::Order(!mine)),
        )
        .into()
}

/// The cards with their title row, in the room of the list and the editor.
pub fn page(app: &App) -> Element<'_, Message> {
    let sp = theme::spacing();
    let head = crate::view::list_head(app);
    let mut top = column::with_capacity(4)
        .spacing(sp.space_xxxs)
        .push_maybe(
            (!app.narrow)
                .then(|| app.not_saved_line())
                .flatten()
                .map(crate::view::not_saved),
        )
        .push(head);
    if app.offers_quick_key() {
        top = top.push(crate::panels::quick_key_offer());
    }
    if app.listed_nothing() {
        let page = top
            .push(crate::view::empty_list(app))
            .width(Length::Fill)
            .height(Length::Fill);
        return crate::view::takes_drops(app, page.into());
    }
    let grid = container(Grid::new(app)).padding([0, sp.space_s, sp.space_s, sp.space_s]);
    let cards = widget::scrollable(grid)
        .id(app.list_id.clone())
        .width(Length::Fill)
        .height(Length::Fill);
    let page = top
        .push(crate::sorting::area(cards))
        .width(Length::Fill)
        .height(Length::Fill);
    crate::view::takes_drops(app, page.into())
}

/// `under` dimmed, with the open note large over it.
pub fn large<'a>(under: Element<'a, Message>, note: Element<'a, Message>) -> Element<'a, Message> {
    let sp = theme::spacing();
    let dim = container(widget::space::horizontal())
        .width(Length::Fill)
        .height(Length::Fill)
        .class(theme::Container::custom(|_| {
            cosmic::iced::widget::container::Style {
                background: Some(Background::Color(Color {
                    a: 0.5,
                    ..Color::BLACK
                })),
                ..Default::default()
            }
        }));
    let beside = widget::mouse_area(dim).on_press(Message::CloseCard);
    // `opaque` around the note would hide its drop target: it does not pass drag destinations on.
    let shield = opaque(
        widget::space::Space::new()
            .width(Length::Fill)
            .height(Length::Fill),
    );
    let sheet = container(stack![note].push_under(shield)).max_width(LARGE_W);
    let boxed = container(sheet)
        .center(Length::Fill)
        .padding([sp.space_l, sp.space_xl]);
    stack![under, opaque(beside), boxed].into()
}
