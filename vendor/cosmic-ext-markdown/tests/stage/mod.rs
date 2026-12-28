//! A window without a desktop: events, view, layout and drawing as in the real one, with a clipboard of its own.
//! For the tests and the measurements.
#![allow(dead_code)]

use std::cell::Cell;
use std::time::{Duration, Instant};

use cosmic::Element;
use cosmic::iced::advanced::input_method::InputMethod;
use cosmic::iced::advanced::{Clipboard, clipboard::Kind, mouse, renderer, widget};
use cosmic::iced::clipboard::mime::{AsMimeTypes, ClipboardStoreData};
use cosmic::iced::keyboard::{self, Key, Location, Modifiers, key};
use cosmic::iced::runtime::user_interface::{Cache, State, UserInterface};
use cosmic::iced::{Color, Event, Point, Rectangle, Size, event, touch, window};
use iced_graphics::{Viewport, damage};
use iced_tiny_skia::{Layer, Renderer};

thread_local! {
    static SIGNS: Cell<bool> = Cell::new(std::env::var_os("SIGNS").is_some());
}

/// Whether the editors of this test show the signs at the caret: where `show_signs` was called, and with `SIGNS=1` in all.
pub fn signs() -> bool {
    SIGNS.get()
}

pub fn show_signs(on: bool) {
    SIGNS.set(on);
}

pub trait App {
    type Message: Clone + 'static;
    fn view(&self) -> Element<'_, Self::Message>;
    fn update(&mut self, message: Self::Message);
}

/// What is on the clipboard: each type with its data.
#[derive(Default)]
pub struct Clip(pub Vec<(String, Vec<u8>)>);

impl Clip {
    pub fn of(all: &[(&str, &str)]) -> Self {
        let one = |(t, d): &(&str, &str)| (t.to_string(), d.as_bytes().to_vec());
        Clip(all.iter().map(one).collect())
    }

    pub fn plain(text: &str) -> Self {
        Self::of(&[("text/plain", text)])
    }

    pub fn get(&self, mime: &str) -> Option<&str> {
        let (_, data) = self.0.iter().find(|(m, _)| m == mime)?;
        std::str::from_utf8(data).ok()
    }

    pub fn markdown(&self) -> Option<&str> {
        self.get("text/markdown")
    }
}

impl Clipboard for Clip {
    fn read(&self, _: Kind) -> Option<String> {
        self.get("text/plain").map(String::from)
    }
    fn write(&mut self, _: Kind, text: String) {
        *self = Clip::plain(&text);
    }
    fn read_data(&self, _: Kind, mimes: Vec<String>) -> Option<(Vec<u8>, String)> {
        let found = |m: &String| self.0.iter().find(|(t, _)| t == m).cloned();
        mimes.iter().find_map(found).map(|(t, d)| (d, t))
    }
    fn write_data(
        &mut self,
        _: Kind,
        data: ClipboardStoreData<Box<dyn Send + Sync + 'static + AsMimeTypes>>,
    ) {
        let one = |t: &String| Some((t.clone(), data.0.as_bytes(t)?.into_owned()));
        self.0 = data.0.available().iter().filter_map(one).collect();
    }
}

pub struct Stage<A: App> {
    pub app: A,
    pub clip: Clip,
    /// In logical pixels, as the layout has it.
    pub size: Size,
    /// The size and scale of the picture.
    viewport: Viewport,
    pub now: Instant,
    pointer: mouse::Cursor,
    renderer: Renderer,
    cache: Option<Cache>,
    last: Vec<Layer>,
    /// For each event of the last turn, whether a widget took it. An app sees only the others.
    pub taken: Vec<bool>,
    /// When the last frame wants the next one.
    pub redraw: window::RedrawRequest,
    /// What the last frame told the input method: where the caret is and what is being composed.
    pub input_method: InputMethod,
    /// All messages that frames without an event brought.
    pub messages: usize,
    pub pixels: Vec<u8>,
    mask: tiny_skia::Mask,
}

/// The time to handle events and lay out, to draw, and to paint what changed.
pub type Times = [Duration; 3];

impl<A: App> Stage<A> {
    pub fn new(app: A, width: u32, height: u32) -> Self {
        Self::scaled(app, width, height, 1.0)
    }

    /// A window of about this many logical pixels on a screen with a scale.
    pub fn scaled(app: A, width: u32, height: u32, scale: f64) -> Self {
        let viewport = viewport(width, height, scale);
        let (pixels, mask) = blank(&viewport);
        let mut stage = Stage {
            app,
            clip: Clip::default(),
            size: viewport.logical_size(),
            viewport,
            now: Instant::now(),
            pointer: mouse::Cursor::Unavailable,
            renderer: Renderer::new(cosmic::font::default(), 14.0.into()),
            cache: None,
            last: Vec::new(),
            taken: Vec::new(),
            redraw: window::RedrawRequest::Wait,
            input_method: InputMethod::Disabled,
            messages: 0,
            pixels,
            mask,
        };
        stage.turn(&[]);
        stage
    }

    /// One turn of the event loop: all of `events` before any message is dealt with, then a frame, as iced does.
    pub fn turn(&mut self, events: &[Event]) -> Times {
        for e in events {
            if let Event::Mouse(mouse::Event::CursorMoved { position })
            | Event::Touch(
                touch::Event::FingerPressed { position, .. }
                | touch::Event::FingerMoved { position, .. },
            ) = e
            {
                self.pointer = mouse::Cursor::Available(*position);
            }
        }
        let mut messages = Vec::new();
        let opening = Instant::now();
        let cache = self.cache.take().unwrap_or_default();
        let mut ui = UserInterface::build(self.app.view(), self.size, cache, &mut self.renderer);
        // The app keeps its interface between events; this build only stands in for that.
        let start = if events.is_empty() {
            opening
        } else {
            Instant::now()
        };
        let (_, statuses) = ui.update(
            events,
            self.pointer,
            &mut self.renderer,
            &mut self.clip,
            &mut messages,
        );
        let captured = |s: &event::Status| *s == event::Status::Captured;
        self.taken = statuses.iter().map(captured).collect();
        // A frame may bring messages of its own, and those another frame.
        for _ in 0..4 {
            if !messages.is_empty() {
                let cache = ui.into_cache();
                for m in messages.drain(..) {
                    self.app.update(m);
                }
                ui = UserInterface::build(self.app.view(), self.size, cache, &mut self.renderer);
            }
            let frame = Event::Window(window::Event::RedrawRequested(self.now));
            let (state, _) = ui.update(
                &[frame],
                self.pointer,
                &mut self.renderer,
                &mut self.clip,
                &mut messages,
            );
            (self.redraw, self.input_method) = match state {
                State::Outdated => (window::RedrawRequest::NextFrame, InputMethod::Disabled),
                State::Updated {
                    redraw_request,
                    input_method,
                    ..
                } => (redraw_request, input_method),
            };
            self.messages += messages.len();
            if messages.is_empty() {
                break;
            }
        }
        let laid_out = Instant::now();
        let theme = cosmic::theme::active();
        let style = renderer::Style {
            text_color: theme.cosmic().on_bg_color().into(),
            scale_factor: self.viewport.scale_factor(),
            ..Default::default()
        };
        ui.draw(&mut self.renderer, &theme, &style, self.pointer);
        let drawn = Instant::now();
        let layers = self.renderer.layers().to_vec();
        let changed = damage::diff(&self.last, &layers, |l| vec![l.bounds], Layer::damage);
        let window = Rectangle::with_size(self.viewport.logical_size());
        let changed = damage::group(changed, window);
        if !changed.is_empty() {
            let (renderer, mask) = (&mut self.renderer, &mut self.mask);
            paint(renderer, mask, &mut self.pixels, &self.viewport, &changed);
        }
        self.last = layers;
        self.cache = Some(ui.into_cache());
        [laid_out - start, drawn - laid_out, drawn.elapsed()]
    }

    /// Gives the window another width.
    pub fn resize(&mut self, width: u32) {
        let height = self.size.height.round() as u32;
        self.viewport = viewport(width, height, self.viewport.scale_factor());
        self.size = self.viewport.logical_size();
        (self.pixels, self.mask) = blank(&self.viewport);
        self.last.clear();
        self.turn(&[]);
    }

    /// Paints all of the window anew, and tells how many pixels were not as they should have been.
    pub fn stale_pixels(&mut self) -> usize {
        self.turn(&[]);
        let before = self.pixels.clone();
        self.last.clear();
        self.turn(&[]);
        let pairs = before.chunks(4).zip(self.pixels.chunks(4));
        // Painting over the same place can round a color to the next one.
        let differ = |(a, b): &(&[u8], &[u8])| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 2);
        pairs.filter(differ).count()
    }

    /// All of the last frame painted at once, where the window shows what was painted bit by bit.
    pub fn painted_whole(&mut self) -> Vec<u8> {
        let mut pixels = vec![0; self.pixels.len()];
        let all = [Rectangle::with_size(self.size)];
        let (renderer, mask) = (&mut self.renderer, &mut self.mask);
        paint(renderer, mask, &mut pixels, &self.viewport, &all);
        pixels
    }

    pub fn scale(&self) -> f64 {
        self.viewport.scale_factor()
    }

    /// The width of the picture, in its own pixels.
    pub fn columns(&self) -> usize {
        self.viewport.physical_width() as usize
    }

    /// The rectangle around the pixels that are not as in an earlier picture, and how many those are.
    pub fn changed(&self, before: &[u8]) -> (Rectangle<u32>, usize) {
        let width = self.columns();
        let pairs = before.chunks(4).zip(self.pixels.chunks(4)).enumerate();
        let places = pairs
            .filter(|(_, (a, b))| a != b)
            .map(|(i, _)| ((i % width) as u32, (i / width) as u32));
        let (mut x, mut y, mut count) = ((u32::MAX, 0), (u32::MAX, 0), 0);
        for p in places {
            x = (x.0.min(p.0), x.1.max(p.0 + 1));
            y = (y.0.min(p.1), y.1.max(p.1 + 1));
            count += 1;
        }
        let around = Rectangle {
            x: x.0,
            y: y.0,
            width: x.1.saturating_sub(x.0),
            height: y.1.saturating_sub(y.0),
        };
        (around, count)
    }

    pub fn focus(&mut self, id: cosmic::widget::Id) {
        let cache = self.cache.take().unwrap_or_default();
        let mut ui = UserInterface::build(self.app.view(), self.size, cache, &mut self.renderer);
        ui.operate(
            &self.renderer,
            &mut widget::operation::focusable::focus::<()>(id),
        );
        self.cache = Some(ui.into_cache());
        self.turn(&[]);
    }

    /// Lets time go by and draws a frame.
    pub fn wait(&mut self, time: Duration) {
        self.now += time;
        self.turn(&[]);
    }

    pub fn save(&self, file: &str) {
        // Blue and red are swapped in the renderer's picture.
        let rgba = self
            .pixels
            .chunks(4)
            .flat_map(|p| [p[2], p[1], p[0], 255])
            .collect();
        let Size {
            width: w,
            height: h,
        } = self.viewport.physical_size();
        image::RgbaImage::from_raw(w, h, rgba)
            .expect("a picture")
            .save(file)
            .expect("save the picture");
    }
}

/// As iced makes it for a window on Wayland: whole logical pixels times the scale, rounded, and from those the logical size
/// again.
fn viewport(width: u32, height: u32, scale: f64) -> Viewport {
    let physical = |length: u32| (f64::from(length) * scale).round() as u32;
    Viewport::with_physical_size(Size::new(physical(width), physical(height)), scale)
}

fn blank(view: &Viewport) -> (Vec<u8>, tiny_skia::Mask) {
    let Size { width, height } = view.physical_size();
    let mask = tiny_skia::Mask::new(width, height).expect("a mask");
    (vec![0; (width * height * 4) as usize], mask)
}

/// Places are in logical pixels.
fn paint(
    renderer: &mut Renderer,
    mask: &mut tiny_skia::Mask,
    pixels: &mut [u8],
    view: &Viewport,
    places: &[Rectangle],
) {
    let Size { width, height } = view.physical_size();
    let mut map = tiny_skia::PixmapMut::from_bytes(pixels, width, height).expect("a picture");
    let back: Color = cosmic::theme::active().cosmic().bg_color().into();
    renderer.draw(&mut map, mask, view, places, back);
}

pub fn press(k: Key, text: Option<&str>, modifiers: Modifiers) -> Event {
    Event::Keyboard(keyboard::Event::KeyPressed {
        key: k.clone(),
        modified_key: k,
        physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
        location: Location::Standard,
        modifiers,
        text: text.map(Into::into),
        repeat: false,
    })
}

pub fn named(k: key::Named) -> Event {
    press(Key::Named(k), None, Modifiers::empty())
}

pub fn shift(k: key::Named) -> Event {
    press(Key::Named(k), None, Modifiers::SHIFT)
}

pub fn ctrl(c: &str) -> Event {
    press(Key::Character(c.into()), None, Modifiers::CTRL)
}

pub fn letter(c: &str) -> Event {
    press(Key::Character(c.into()), Some(c), Modifiers::empty())
}

pub fn to(x: f32, y: f32) -> Event {
    Event::Mouse(mouse::Event::CursorMoved {
        position: Point::new(x, y),
    })
}

pub fn down(button: mouse::Button) -> Event {
    Event::Mouse(mouse::Event::ButtonPressed(button))
}

pub fn up() -> Event {
    Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
}
