//! Writes what a check needs to know into a file at each frame, without taking part in anything.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;

use cosmic::iced::advanced::widget::{Tree, Widget};
use cosmic::iced::advanced::{Clipboard, Layout, Shell, layout, mouse, renderer};
use cosmic::iced::{Event, Length, Rectangle, Size, window};
use cosmic::{Element, Renderer, Theme};
use cosmic_ext_markdown::{Command, Content};
use serde_json::{Value, json};

#[derive(Default)]
pub struct Report {
    file: Option<PathBuf>,
    places: RefCell<BTreeMap<&'static str, (f32, f32)>>,
    written: RefCell<String>,
}

impl Report {
    pub fn new(file: Option<PathBuf>) -> Self {
        Report {
            file,
            ..Report::default()
        }
    }
}

/// Notes the place of its top left corner under a name.
pub struct Mark<'a>(pub &'static str, pub &'a Report);

/// Writes the report. It comes after all marks in the view.
pub struct Writer<'a> {
    pub report: &'a Report,
    pub editors: Vec<(&'static str, &'a Content)>,
    pub more: Value,
}

fn about(content: &Content, at: Option<&(f32, f32)>) -> Value {
    let d = content.document();
    let mut lines = BTreeMap::new();
    for i in 0..d.lines().len() {
        if let Some((top, bottom)) = content.line_place(i)
            && bottom > 0.0
            && top < 3000.0
        {
            lines.insert(i, [top, bottom]);
        }
    }
    let selected = d
        .selection()
        .map(|(a, b)| [[a.line, a.col], [b.line, b.col]]);
    let formats = d.formats();
    let lit: Vec<&str> = Command::ALL
        .iter()
        .filter(|c| formats.is_on(**c))
        .map(|c| c.name())
        .collect();
    json!({
        "at": at,
        "formats": lit,
        "caret": [d.caret().line, d.caret().col],
        "selection": selected,
        "open": [d.open_lines().start, d.open_lines().end],
        "scroll": content.scrolled(),
        "y": lines,
        "can_undo": d.can_undo(),
        "as_text": d.is_as_text(),
        "active": d.is_active(),
    })
}

impl Writer<'_> {
    fn write(&self) {
        let Some(file) = &self.report.file else {
            return;
        };
        let places = self.report.places.borrow();
        let mut all = self.more.clone();
        for (name, content) in &self.editors {
            all[*name] = about(content, places.get(name));
        }
        let text = all.to_string();
        if *self.report.written.borrow() == text {
            return;
        }
        let part = file.with_extension("part");
        std::fs::write(&part, &text).expect("write the report");
        std::fs::rename(&part, file).expect("put the report in place");
        *self.report.written.borrow_mut() = text;
    }
}

macro_rules! nothing_to_see {
    ($type:ident, $on_frame:expr) => {
        impl<Message> Widget<Message, Theme, Renderer> for $type<'_> {
            fn size(&self) -> Size<Length> {
                // A column leaves out what is fixed at nothing.
                Size::new(Length::Shrink, Length::Shrink)
            }
            fn layout(&mut self, _: &mut Tree, _: &Renderer, _: &layout::Limits) -> layout::Node {
                layout::Node::new(Size::ZERO)
            }
            fn update(
                &mut self,
                _: &mut Tree,
                event: &Event,
                layout: Layout<'_>,
                _: mouse::Cursor,
                _: &Renderer,
                _: &mut dyn Clipboard,
                _: &mut Shell<'_, Message>,
                _: &Rectangle,
            ) {
                if matches!(event, Event::Window(window::Event::RedrawRequested(_))) {
                    let on_frame: fn(&Self, Rectangle) = $on_frame;
                    on_frame(self, layout.bounds());
                }
            }
            fn draw(
                &self,
                _: &Tree,
                _: &mut Renderer,
                _: &Theme,
                _: &renderer::Style,
                _: Layout<'_>,
                _: mouse::Cursor,
                _: &Rectangle,
            ) {
            }
        }

        impl<'a, Message: 'a> From<$type<'a>> for Element<'a, Message> {
            fn from(w: $type<'a>) -> Self {
                Element::new(w)
            }
        }
    };
}

nothing_to_see!(Mark, |m, bounds| {
    m.1.places.borrow_mut().insert(m.0, (bounds.x, bounds.y));
});
nothing_to_see!(Writer, |w, _| w.write());
