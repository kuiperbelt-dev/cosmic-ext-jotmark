//! A card in the rich view: another app's thing, drawn in this app's own style from what that app said.

use cosmic::iced::{Alignment, Length, Point};
use cosmic::widget::{self, button, calendar, column, container, icon, popover, row, text};
use cosmic::{Element, theme};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use scrap_core::card::{State, progress_text};
use scrap_core::{Card, Input, Link, Part, When};

use crate::app::{Message, ScrapMsg};
use crate::cards::{Status, picture_key};
use crate::listing;
use crate::rich::{CHECK_HIT, Things, check_area, editable};

/// The tallest a card's picture is drawn.
const PICTURE_HEIGHT: f32 = 160.0;

/// A card's time as the app writes dates. A time on the clock of a place keeps that clock, with the zone's short
/// name when the clock here would show something else at that moment.
pub fn when_text(when: &When, local: &TimeZone, h24: bool) -> String {
    written(when, local, listing::day, |at| {
        listing::date_and_time(at, h24)
    })
}

/// The same for a card's one line: `Dec 21, 09:00`, with the year when it is not `year`.
pub fn short_when(when: &When, local: &TimeZone, h24: bool, year: i32) -> String {
    let day = |d| listing::short_day(d, year);
    written(when, local, day, |at| {
        format!(
            "{}, {}",
            day(at.date()),
            listing::time_of_day(at.time(), h24)
        )
    })
}

fn written(
    when: &When,
    local: &TimeZone,
    day: impl Fn(chrono::NaiveDate) -> String,
    time: impl Fn(chrono::NaiveDateTime) -> String,
) -> String {
    match when {
        When::Day(d) => {
            chrono::NaiveDate::from_ymd_opt(i32::from(d.year()), d.month() as u32, d.day() as u32)
                .map(day)
                .unwrap_or_else(|| d.to_string())
        }
        When::Local(z) => {
            let Some(shown) = civil(z.datetime()) else {
                return when.to_string();
            };
            let text = time(shown);
            if local.to_offset(z.timestamp()) == z.offset() {
                text
            } else {
                format!("{text} {}", z.strftime("%Z"))
            }
        }
        When::Moment(t) => civil(local.to_datetime(*t))
            .map(time)
            .unwrap_or_else(|| t.to_string()),
    }
}

/// Since when a card has been true: the time alone on the day itself, else the day too.
pub fn as_of_text(at: Timestamp, now: Timestamp, local: &TimeZone, h24: bool) -> String {
    let (at, now) = (local.to_datetime(at), local.to_datetime(now));
    let text = match civil(at) {
        Some(c) if at.date() == now.date() => listing::time_of_day(c.time(), h24),
        _ => {
            short_when(&When::Day(at.date()), local, h24, i32::from(now.year()))
                + &civil(at)
                    .map(|c| format!(", {}", listing::time_of_day(c.time(), h24)))
                    .unwrap_or_default()
        }
    };
    crate::fl!("scrap-as-of", time = text)
}

/// `when` moved to another day, with the same time of day on the same clock.
pub fn on_day(when: &When, day: jiff::civil::Date, local: &TimeZone) -> Option<When> {
    Some(match when {
        When::Day(_) => When::Day(day),
        When::Local(z) => When::Local(
            z.datetime()
                .with()
                .date(day)
                .build()
                .ok()?
                .to_zoned(z.time_zone().clone())
                .ok()?,
        ),
        When::Moment(t) => When::Moment(
            local
                .to_datetime(*t)
                .with()
                .date(day)
                .build()
                .ok()?
                .to_zoned(local.clone())
                .ok()?
                .timestamp(),
        ),
    })
}

/// The day `when` falls on, on its own clock.
fn day_of(when: &When, local: &TimeZone) -> jiff::civil::Date {
    match when {
        When::Day(d) => *d,
        When::Local(z) => z.date(),
        When::Moment(t) => local.to_datetime(*t).date(),
    }
}

/// Whether libcosmic's calendar can show the month of `day`. It stops the program in the first and the last month
/// there are: its grid and its arrows reach into the month beside.
pub fn month_shows(day: jiff1::civil::Date) -> bool {
    let month = day.first_of_month();
    month > jiff1::civil::Date::MIN.first_of_month()
        && month < jiff1::civil::Date::MAX.first_of_month()
}

/// libcosmic's calendar has dates of a later `jiff` than the cards.
fn to_calendar(d: jiff::civil::Date) -> jiff1::civil::Date {
    jiff1::civil::date(d.year(), d.month(), d.day())
}

fn from_calendar(d: jiff1::civil::Date) -> Option<jiff::civil::Date> {
    jiff::civil::Date::new(d.year(), d.month(), d.day()).ok()
}

fn civil(at: jiff::civil::DateTime) -> Option<chrono::NaiveDateTime> {
    chrono::NaiveDate::from_ymd_opt(i32::from(at.year()), at.month() as u32, at.day() as u32)?
        .and_hms_opt(at.hour() as u32, at.minute() as u32, at.second() as u32)
}

/// `3:42`, or `1:02:07`.
fn clock(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    match h {
        0 => format!("{m}:{s:02}"),
        _ => format!("{h}:{m:02}:{s:02}"),
    }
}

/// The card's time, for its one line: the first one, whether or not it can be changed.
fn card_time(card: &Card) -> Option<&When> {
    card.parts.iter().find_map(|p| match p {
        Part::Time { value, .. } | Part::DateTimeInput { value, .. } => Some(value),
        _ => None,
    })
}

/// The check box that goes before the title: the card's first control, when that is a check box.
pub fn leading_check(card: &Card) -> Option<(&str, bool)> {
    match card.parts.iter().find(|p| p.id().is_some())? {
        Part::CheckBox { id, value, .. } => Some((id, *value)),
        _ => None,
    }
}

/// The buttons a card's one line has room for: all of them when they are few and small, else none.
fn line_buttons(card: &Card) -> Vec<&Part> {
    let all: Vec<_> = card
        .parts
        .iter()
        .filter(|p| matches!(p, Part::Button { .. }))
        .collect();
    let small = |p: &&Part| matches!(p, Part::Button { label, icon, .. } if icon.is_some() || label.chars().count() <= 16);
    if all.len() <= 2 && all.iter().all(small) {
        all
    } else {
        Vec::new()
    }
}

/// A card's button: its icon with the label as the tooltip, or the label.
fn card_button<'a>(
    label: &str,
    icon: Option<&str>,
    press: Option<Message>,
) -> Element<'a, Message> {
    match icon {
        Some(name) => button::icon(icon::from_name(name).size(16))
            .tooltip(label.to_string())
            .on_press_maybe(press)
            .into(),
        None => button::standard(label.to_string())
            .on_press_maybe(press)
            .into(),
    }
}

fn quiet<'a>(t: String) -> widget::Text<'a, cosmic::Theme> {
    text::body(t).class(theme::Text::Custom(crate::view::muted))
}

fn frame<'a>(inner: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let sp = theme::spacing();
    container(inner)
        .padding([sp.space_xxs, sp.space_s])
        .width(Length::Fill)
        .class(theme::Container::custom(|t| {
            let c = t.cosmic();
            cosmic::iced::widget::container::Style {
                background: Some(cosmic::iced::Background::Color(
                    c.primary_component_color().into(),
                )),
                border: cosmic::iced::Border {
                    radius: c.corner_radii.radius_m.into(),
                    width: 1.0,
                    color: c.small_widget_divider().into(),
                },
                ..Default::default()
            }
        }))
        .into()
}

/// The card for `link` on `line` of the note. `title` is the link's text, shown until the owner has spoken.
/// Controls stand outside the area whose click edits the line. Without a line, clicks are for what the card is in.
pub fn view<'a>(
    link: &Link,
    title: &str,
    line: Option<usize>,
    things: Things<'a>,
) -> Element<'a, Message> {
    let editable = |e: Element<'a, Message>| match line {
        Some(line) => editable(e, line),
        None => e,
    };
    let sp = theme::spacing();
    let shown = things.cards.shown(link);
    let Some(card) = shown.card else {
        let mut line_row = row::with_capacity(2)
            .spacing(sp.space_xs)
            .align_y(Alignment::Center)
            .push(container(quiet(title.to_string())).width(Length::Fill));
        if shown.status == Status::Gone {
            line_row = line_row.push(
                text::caption(crate::fl!("scrap-gone"))
                    .class(theme::Text::Custom(crate::view::muted)),
            );
        }
        return frame(editable(line_row.into()));
    };
    let live = things.live && shown.status == Status::Live;
    let used =
        |id: &str, input: Input| Message::Scrap(ScrapMsg::Use(link.clone(), id.to_string(), input));
    let lead = leading_check(&card).map(|(id, value)| (id.to_string(), value));

    let all = things.cards.unfolded(link);
    let local = TimeZone::system();

    let mut head = row::with_capacity(6)
        .spacing(sp.space_xs)
        .align_y(Alignment::Center);
    if let Some((id, value)) = &lead {
        let mut check = widget::checkbox(*value);
        let press = live.then(|| used(id, Input::Check(!*value)));
        if let Some(message) = press.clone() {
            check = check.on_toggle(move |_| message.clone());
        }
        head = head.push(check_area(check, Length::Fixed(CHECK_HIT), press));
    }
    if let Some(name) = card.icon.as_ref().filter(|_| all || lead.is_none()) {
        head = head.push(icon::from_name(name.as_str()).size(16));
    }
    let open = Message::Scrap(ScrapMsg::Open(link.clone()));
    // On the card's line the name is as high as the buttons beside it.
    let mut name = widget::mouse_area(if all {
        container(text::title4(card.headline()))
    } else {
        container(crate::view::one_line(text::body(card.headline())))
            .center_y(Length::Fixed(sp.space_l.into()))
    });
    if things.live {
        name = name
            .on_release(open.clone())
            .interaction(cosmic::iced::mouse::Interaction::Pointer);
    }
    head = head.push(container(name).width(Length::Fill));
    let owner = things.cards.app_name(link, &card).to_string();
    let first_time = card_time(&card);
    if let Some(when) = first_time.filter(|_| !all) {
        let year = chrono::Datelike::year(&chrono::Local::now());
        head = head.push(quiet(short_when(when, &local, things.h24, year)));
    }
    let buttons = line_buttons(&card);
    let pressed = |part: &Part| match part {
        Part::Button { id, label, icon } => {
            let press = live.then(|| used(id, Input::Press));
            Some(card_button(label, icon.as_deref(), press))
        }
        _ => None,
    };
    if !all {
        // The first one at the outer edge: Pause is then where Play was when Stop joins them.
        for part in buttons.iter().rev() {
            head = head.push_maybe(pressed(part));
        }
    }
    if all {
        head = head.push(
            button::icon(icon::from_name("window-new-symbolic").size(16))
                .tooltip(crate::fl!("scrap-open", app = owner.clone()))
                .on_press_maybe(things.live.then(|| open.clone())),
        );
    }
    // The line has the first check box, the first time and a few buttons; the arrow is there when that is not
    // everything.
    // A time that can be changed is not all there on the line: its field is among the parts.
    let fixed_time = card.parts.iter().any(|p| matches!(p, Part::Time { .. }));
    let on_line = usize::from(lead.is_some()) + usize::from(fixed_time) + buttons.len();
    if card.parts.len() > on_line {
        let (arrow, tip) = if all {
            ("go-down-symbolic", crate::fl!("scrap-less"))
        } else {
            ("go-next-symbolic", crate::fl!("scrap-more"))
        };
        head = head.push(
            button::icon(icon::from_name(arrow).size(16))
                .tooltip(tip)
                .on_press(Message::Scrap(ScrapMsg::Fold(link.clone()))),
        );
    }
    let now = Timestamp::now();
    // How old the card is, while its app cannot say, and that its app has a question open.
    let note = if shown.asking {
        Some(crate::fl!("scrap-asking"))
    } else {
        card.as_of
            .filter(|_| shown.status == Status::Away)
            .map(|at| as_of_text(at, now, &local, things.h24))
    };
    let note = match note {
        Some(note) if all => Some(format!("{owner} · {note}")),
        None if all => Some(owner),
        note => note,
    };
    let note = note.map(|n| text::caption(n).class(theme::Text::Custom(crate::view::muted)));
    if !all {
        return match note {
            Some(note) => frame(column::with_capacity(2).push(head).push(note)),
            None => frame(head),
        };
    }

    let mut col = column::with_capacity(card.parts.len() + 2)
        .spacing(sp.space_xxs)
        .push(head)
        .push_maybe(note);
    let labeled = |label: &str, value: String| -> Element<'a, Message> {
        let r = row::with_capacity(2)
            .spacing(sp.space_xxs)
            .push(quiet(label.to_string()))
            .push(text::body(value));
        editable(r.width(Length::Fill).into())
    };
    for (i, part) in card.parts.iter().enumerate() {
        let el: Element<'a, Message> = match part {
            Part::Text { text: t } => {
                editable(container(text::body(t.clone())).width(Length::Fill).into())
            }
            Part::Fact { label, value } => labeled(label, value.clone()),
            Part::Time { label, value } => labeled(label, when_text(value, &local, things.h24)),
            Part::CheckBox { id, label, value } => {
                if lead.as_ref().is_some_and(|(first, _)| first == id) {
                    continue;
                }
                let mut check = widget::checkbox(*value).label(label.clone());
                let press = live.then(|| used(id, Input::Check(!*value)));
                if let Some(message) = press.clone() {
                    check = check.on_toggle(move |_| message.clone());
                }
                check_area(check, Length::Shrink, press)
            }
            Part::ChoicePicker {
                id,
                label,
                options,
                value,
            } => {
                let selected = options.iter().position(|o| o.value == *value);
                if !live {
                    let now = selected.map_or_else(|| value.clone(), |i| options[i].label.clone());
                    labeled(label, now)
                } else {
                    let labels: Vec<String> = options.iter().map(|o| o.label.clone()).collect();
                    let values: Vec<String> = options.iter().map(|o| o.value.clone()).collect();
                    let (link, id) = (link.clone(), id.clone());
                    row::with_capacity(2)
                        .spacing(sp.space_xs)
                        .align_y(Alignment::Center)
                        .push(quiet(label.clone()))
                        .push(widget::dropdown(labels, selected, move |i| {
                            Message::Scrap(ScrapMsg::Use(
                                link.clone(),
                                id.clone(),
                                Input::Choose(values[i].clone()),
                            ))
                        }))
                        .into()
                }
            }
            Part::DateTimeInput { id, label, value } => {
                let written = when_text(value, &local, things.h24);
                if !live || !month_shows(to_calendar(day_of(value, &local))) {
                    labeled(label, written)
                } else {
                    let open = things
                        .cards
                        .picking
                        .as_ref()
                        .filter(|p| p.link == *link && p.action == *id);
                    let tall = sp.space_l;
                    let field = button::standard(written).on_press(Message::Scrap(ScrapMsg::Pick(
                        link.clone(),
                        id.clone(),
                        to_calendar(day_of(value, &local)),
                    )));
                    let field: Element<'a, Message> = match open {
                        Some(p) => {
                            let (link, id, value) = (link.clone(), id.clone(), value.clone());
                            let local = local.clone();
                            let month = calendar(
                                &p.model,
                                move |day| {
                                    Message::Scrap(ScrapMsg::Picked(
                                        link.clone(),
                                        id.clone(),
                                        from_calendar(day).and_then(|d| on_day(&value, d, &local)),
                                    ))
                                },
                                || Message::Scrap(ScrapMsg::Month(false)),
                                || Message::Scrap(ScrapMsg::Month(true)),
                                things.week_start,
                            );
                            // Below the field, or above it where the window has no room: a popup at a point
                            // ends there when it does not fit, and the empty strip then lies over the field.
                            let popup = container(month).class(theme::Container::Dropdown);
                            popover(field)
                                .popup(container(popup).padding([0, 0, tall, 0]))
                                .position(popover::Position::Point(Point::new(0.0, tall.into())))
                                .on_close(Message::Scrap(ScrapMsg::PickClose))
                                .into()
                        }
                        None => field.into(),
                    };
                    row::with_capacity(2)
                        .spacing(sp.space_xs)
                        .align_y(Alignment::Center)
                        .push(quiet(label.clone()))
                        .push(field)
                        .into()
                }
            }
            Part::Image { data, alt } => {
                let decoded = things.cards.pictures.get(&picture_key(data));
                let picture: Element<'a, Message> = match decoded.and_then(Option::as_ref) {
                    Some(handle) => widget::tooltip(
                        container(
                            widget::image(handle.clone())
                                .content_fit(cosmic::iced::ContentFit::ScaleDown),
                        )
                        .max_height(PICTURE_HEIGHT),
                        text::caption(alt.clone()),
                        widget::tooltip::Position::Bottom,
                    )
                    .into(),
                    None => quiet(alt.clone()).into(),
                };
                editable(container(picture).width(Length::Fill).into())
            }
            Part::Progress {
                label,
                value,
                ends,
                state,
                id,
                length,
            } => {
                let done = (*state == State::Done).then_some(1.0);
                let movable = id.as_ref().filter(|_| live);
                let dragged = movable.and_then(|id| things.cards.dragged(link, id));
                let at = dragged.or(*value);
                let flat =
                    |v: f64| widget::progress_bar::determinate_linear(v as f32).width(Length::Fill);
                let bar: Option<Element<'a, Message>> = match (movable, at) {
                    (Some(id), Some(at)) => {
                        let (link, id) = (link.clone(), id.clone());
                        // A second in a long thing, and never a coarser step than a thousandth.
                        let step = length.map_or(0.001, |l| (1.0 / l.max(1) as f64).min(0.001));
                        Some(
                            widget::slider(0.0..=1.0, at, move |to| {
                                Message::Scrap(ScrapMsg::Seeking(link.clone(), id.clone(), to))
                            })
                            .step(step)
                            .on_release(Message::Scrap(ScrapMsg::Seek))
                            .height(sp.space_l)
                            .into(),
                        )
                    }
                    // As high as the one that can be moved, so nothing shifts while the app is away.
                    _ if id.is_some() => at.map(|v| {
                        container(flat(v))
                            .center_y(Length::Fixed(sp.space_l.into()))
                            .into()
                    }),
                    _ => at.or(done).map(|v| flat(v).into()),
                };
                // While dragging: the time under the pointer, when the length says it.
                let words = match (dragged, length) {
                    (Some(to), Some(length)) => clock((to * *length as f64) as u64),
                    _ => progress_text(at, *ends, *state, now),
                };
                column::with_capacity(2)
                    .spacing(sp.space_xxxs)
                    .push(labeled(label, words))
                    .push_maybe(bar)
                    .width(Length::Fill)
                    .into()
            }
            // Buttons that follow each other stand side by side.
            Part::Button { .. } => {
                let before = i.checked_sub(1).and_then(|b| card.parts.get(b));
                if matches!(before, Some(Part::Button { .. })) {
                    continue;
                }
                let group = card.parts[i..].iter().map_while(pressed).collect();
                widget::flex_row(group).spacing(sp.space_xxs).into()
            }
        };
        col = col.push(el);
    }
    frame(col)
}
