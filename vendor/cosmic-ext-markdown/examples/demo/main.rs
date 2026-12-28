//! Everything the editor does, in one window: a menu and a row of buttons for its commands, a note with every kind of
//! line and two kinds of elements of the app's own, a field that grows with its text, and a text that is only read. Run it in a virtual desktop.
//!
//!   demo [FILE] [--save] [--find WORD] [--gaps] [--title] [--signs] [--report FILE]
//!
//! With --save the note is written to FILE after every change. With --gaps there is room between its paragraphs, and
//! with --title a plain first line is drawn as its title, with --signs the Markdown at the caret shows its signs.

mod probe;
mod tools;

use std::collections::HashSet;
use std::ops::Deref;
use std::path::PathBuf;

use cosmic::app::{Core, Settings, Task};
use cosmic::iced::widget::operation::focus;
use cosmic::iced::widget::{pin, stack};
use cosmic::iced::{ContentFit, Length, Padding, Point, Size};
use cosmic::widget::{
    Id, button, checkbox, column, container, dialog, row, space, svg, text, text_input, toggler,
};
use cosmic::{Application, Element, executor, theme};
use cosmic_ext_markdown::{
    Action, CaretPlace, Command, Content, Edit, EditKind, EditLink, Editor, Embedded, Line,
    LineKind, Link, Pos, RightClick, Syntax, clipboard,
};
use probe::{Mark, Report, Writer};
use tools::Do;

const NOTE: &str = include_str!("note.md");
const LAKE: &[u8] = include_bytes!("lake.svg");
const HELP: &str = "**Ctrl+click** opens a link in the note. Here a [plain click](https://example.org/plain) does.";
const PLACES: [&str; 3] = ["Boat ramp", "Farm stand", "Ranger station"];

struct App {
    core: Core,
    note: Content,
    field: Content,
    help: Content,
    file: Option<PathBuf>,
    find: Option<String>,
    gaps: bool,
    title: bool,
    signs: bool,
    /// The tasks that are done, by name.
    done: HashSet<String>,
    caret: Option<CaretPlace>,
    menu: Option<RightClick>,
    said: String,
    report: Report,
    keys: tools::Keys,
    /// The link that is being edited, with what its two fields have by now.
    link: Option<(EditLink, String, String)>,
    label_id: Id,
}

#[derive(Clone, Debug)]
pub enum Message {
    Note(Action),
    Field(Action),
    Help(Action),
    Caret(Option<CaretPlace>),
    Menu(RightClick),
    Open(Link),
    Task(String),
    AsText(bool),
    Do(Do),
    Pasted(Option<Edit>),
    EditLink(EditLink),
    LinkLabel(String),
    LinkAddress(String),
    LinkDone(bool),
}

struct Flags {
    source: String,
    file: Option<PathBuf>,
    find: Option<String>,
    gaps: bool,
    title: bool,
    signs: bool,
    report: Option<PathBuf>,
}

/// `![name](file)` is a picture, `[name](task:id)` a task with its box.
fn embed(line: &str) -> Option<f32> {
    if line.starts_with("![") && line.ends_with(')') {
        Some(180.0)
    } else if task(line).is_some() {
        Some(44.0)
    } else {
        None
    }
}

fn task(line: &str) -> Option<(&str, &str)> {
    let (name, id) = line
        .strip_prefix('[')?
        .strip_suffix(')')?
        .split_once("](task:")?;
    Some((name, id))
}

fn card(t: &cosmic::Theme) -> container::Style {
    let c = t.cosmic();
    container::Style {
        background: Some(cosmic::iced::Background::Color(
            c.primary_component_color().into(),
        )),
        border: cosmic::iced::Border {
            radius: c.corner_radii.radius_s.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Room between two lines: little in a list, more before a heading.
fn gaps(above: &Line, below: &Line) -> f32 {
    let space = theme::spacing();
    let room = match (above.kind(), below.kind()) {
        (LineKind::Item(_), LineKind::Item(_)) => space.space_xxxs,
        (_, LineKind::Heading(_)) => space.space_m,
        _ => space.space_xs,
    };
    room.into()
}

fn no_gaps(_: &Line, _: &Line) -> f32 {
    0.0
}

impl App {
    /// Changes the note, and saves it if that made a difference.
    fn change<T>(&mut self, f: impl FnOnce(&mut Content) -> T) -> T {
        let before = self.note.document().edits();
        let out = f(&mut self.note);
        if self.note.document().edits() != before
            && let Some(file) = &self.file
        {
            std::fs::write(file, self.note.text()).expect("save the note");
        }
        // While names are offered, what is typed belongs to the name and gives the link no words.
        let completing = !self.names().is_empty();
        let document = self.note.document_mut();
        if document.is_completing_note() != completing {
            document.set_completing_note(completing);
        }
        out
    }

    fn do_it(&mut self, what: Do) -> Task<Message> {
        let action = match what {
            // It needs an address, or shows the one that is there.
            Do::Command(Command::Link) => {
                let link = self.note.document().link_to_edit();
                return link.map_or(Task::none(), |l| self.update(Message::EditLink(l)));
            }
            Do::Command(c) => Action::Format(c),
            Do::Undo => Action::Undo,
            Do::Redo => Action::Redo,
            Do::SelectAll => Action::SelectAll,
            Do::Paste => return clipboard::read().map(|e| Message::Pasted(e).into()),
            Do::PastePlain => return clipboard::read_plain().map(|e| Message::Pasted(e).into()),
            Do::Copy | Do::CopySource | Do::Cut => {
                let clip = self.note.document().clip();
                let Some(clip) = clip else {
                    return Task::none();
                };
                if what == Do::Cut {
                    self.change(|note| note.perform(Action::Edit(Edit::Delete)));
                }
                self.note.focus();
                let clip = if what == Do::CopySource {
                    clip.as_source()
                } else {
                    clip
                };
                return clipboard::Offer::from(clip).write();
            }
        };
        self.change(|note| note.perform(action));
        self.note.focus();
        Task::none()
    }

    fn element(&self, e: &Embedded) -> Element<'_, Message> {
        let Some((name, id)) = task(&e.text) else {
            return svg(svg::Handle::from_memory(LAKE))
                .width(Length::Fill)
                .height(Length::Fixed(180.0))
                .content_fit(ContentFit::Cover)
                .into();
        };
        let id = id.to_string();
        let space = theme::spacing();
        let line = row::with_capacity(2)
            .push(checkbox(self.done.contains(&id)).on_toggle(move |_| Message::Task(id.clone())))
            .push(text::body(name.to_string()))
            .spacing(space.space_xs)
            .align_y(cosmic::iced::Alignment::Center);
        container(line)
            .padding([space.space_xs, space.space_s])
            .width(Length::Fill)
            .class(theme::Container::custom(card))
            .into()
    }

    /// What was typed after `[[`, while the caret is in it and the link is not closed yet.
    fn asked(&self) -> Option<String> {
        let d = self.note.document();
        let at = d.caret();
        if d.link_around(at).is_some() {
            return None;
        }
        let before = &d.lines()[at.line].text()[..at.col];
        let (_, name) = before.rsplit_once("[[")?;
        (!name.contains(']')).then(|| name.to_lowercase())
    }

    /// The names that are offered for it.
    fn names(&self) -> Vec<String> {
        let Some(name) = self.asked() else {
            return Vec::new();
        };
        let found = PLACES.iter().filter(|p| p.to_lowercase().contains(&name));
        found.map(|p| p.to_string()).collect()
    }

    fn popup(&self) -> Option<Element<'_, Message>> {
        let show = |lines: Vec<String>, at: Point| {
            let mut all = column::with_capacity(lines.len());
            for l in lines {
                all = all.push(text::body(l));
            }
            let popup = container(all)
                .padding(theme::spacing().space_xs)
                .class(theme::Container::Dropdown);
            pin(popup).x(at.x).y(at.y).into()
        };
        let found = self.names();
        if let Some(c) = self.caret.filter(|_| !found.is_empty()) {
            let height = found.len() as f32 * 21.0 + 2.0 * f32::from(theme::spacing().space_xs);
            // Above the caret where there is no room below it.
            let below = c.bottom + 4.0;
            let y = if below + height > c.area.height {
                c.top - 4.0 - height
            } else {
                below
            };
            return Some(show(found, Point::new(c.x, y)));
        }
        let menu = self.menu.as_ref()?;
        let mut lines = vec!["Copy".to_string(), "Paste".to_string()];
        if menu.link.is_some() {
            lines.insert(0, "Open Link".to_string());
        }
        Some(show(lines, menu.at))
    }

    fn found(&self) -> Vec<std::ops::Range<Pos>> {
        let Some(word) = &self.find else {
            return Vec::new();
        };
        let d = self.note.document();
        let lines = d.lines().iter().enumerate();
        lines
            .flat_map(|(i, l)| {
                let found = l.text().match_indices(word.as_str());
                found.map(move |(at, w)| Pos::new(i, at)..Pos::new(i, at + w.len()))
            })
            .collect()
    }
}

fn say(link: &Link) -> String {
    match link {
        Link::Web(a) => format!("web {a}"),
        Link::Note(n) => format!("note {n}"),
        Link::Tag(t) => format!("tag {t}"),
    }
}

impl Application for App {
    type Executor = executor::Default;
    type Flags = Flags;
    type Message = Message;
    const APP_ID: &'static str = "dev.example.markdown_demo";

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, flags: Flags) -> (Self, Task<Message>) {
        let syntax = Syntax {
            note_links: true,
            tags: true,
            embed: Some(embed),
        };
        let app = App {
            core,
            note: Content::with_syntax(&flags.source, syntax),
            field: Content::new(),
            help: Content::with_text(HELP),
            file: flags.file,
            find: flags.find,
            gaps: flags.gaps,
            title: flags.title,
            signs: flags.signs,
            done: HashSet::new(),
            caret: None,
            menu: None,
            said: String::new(),
            report: Report::new(flags.report),
            keys: tools::keys(),
            link: None,
            label_id: Id::unique(),
        };
        (app, Task::none())
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Note(action) => {
                if !matches!(action, Action::Scroll(_) | Action::Release) {
                    self.menu = None;
                }
                self.change(|note| note.perform(action));
            }
            Message::Do(what) => return self.do_it(what),
            Message::Pasted(edit) => {
                if let Some(edit) = edit {
                    self.change(|note| note.perform(Action::Edit(edit)));
                }
                self.note.focus();
            }
            Message::EditLink(link) => {
                self.link = Some((link.clone(), link.label, link.address));
                self.note.unfocus();
                return focus(self.label_id.clone());
            }
            Message::LinkLabel(new) => {
                if let Some((_, label, _)) = &mut self.link {
                    *label = new;
                }
            }
            Message::LinkAddress(new) => {
                if let Some((_, _, address)) = &mut self.link {
                    *address = new;
                }
            }
            Message::LinkDone(save) => {
                if let Some((link, label, address)) = self.link.take()
                    && save
                {
                    let done =
                        self.change(|note| note.document_mut().set_link(&link, &label, &address));
                    // The line was changed by something else meanwhile, or no link can be there.
                    self.said = if done {
                        String::new()
                    } else {
                        "The link could not be saved".to_string()
                    };
                }
                self.note.focus();
            }
            Message::Field(action) => self.field.perform(action),
            Message::Help(action) => self.help.perform(action),
            Message::Caret(place) => self.caret = place,
            Message::Menu(click) => {
                self.said = click.link.as_ref().map(say).unwrap_or_default();
                self.menu = Some(click);
            }
            Message::Open(link) => self.said = format!("open {}", say(&link)),
            Message::Task(id) => {
                if !self.done.remove(&id) {
                    self.done.insert(id);
                }
            }
            Message::AsText(on) => self.note.document_mut().set_as_text(on),
        }
        Task::none()
    }

    /// Escape, when nothing in the window took it.
    fn on_escape(&mut self) -> Task<Message> {
        if self.link.is_some() {
            return self.update(Message::LinkDone(false));
        }
        self.said = "escape".to_string();
        Task::none()
    }

    fn header_start(&self) -> Vec<Element<'_, Message>> {
        vec![tools::menus(&self.keys, self.note.document().deref())]
    }

    fn dialog(&self) -> Option<Element<'_, Message>> {
        let (link, label, address) = self.link.as_ref()?;
        let (title, leads_to) = match link.kind {
            EditKind::Note => ("Edit link", "Note"),
            EditKind::Web => ("Edit link", "Address"),
            EditKind::New => ("Add link", "Address"),
        };
        let fields = column::with_capacity(2)
            .push(
                text_input("", label)
                    .label("Text")
                    .id(self.label_id.clone())
                    .on_input(Message::LinkLabel)
                    .on_submit(|_| Message::LinkDone(true)),
            )
            .push(
                text_input("https://example.org", address)
                    .label(leads_to)
                    .on_input(Message::LinkAddress)
                    .on_submit(|_| Message::LinkDone(true)),
            )
            .spacing(theme::spacing().space_xs);
        let dialog = dialog()
            .title(title)
            .control(fields)
            .primary_action(button::suggested("Save").on_press(Message::LinkDone(true)))
            .secondary_action(button::standard("Cancel").on_press(Message::LinkDone(false)));
        Some(dialog.into())
    }

    fn view(&self) -> Element<'_, Message> {
        let space = theme::spacing();
        let popup = self.popup();
        let alone = popup.is_none() && self.link.is_none();
        let note = Editor::new(&self.note)
            .autofocus()
            .on_action(Message::Note)
            .on_caret(Message::Caret)
            .on_right_click(Message::Menu)
            .on_link(Message::Open)
            .on_edit_link(Message::EditLink)
            .key_binding(|press| tools::on_key(&self.keys, press))
            // A popup or dialog of the demo's own takes its place.
            .link_bubble(if alone { "Open link" } else { "" }, "Edit")
            .marks(self.found())
            .gaps(if self.gaps { gaps } else { no_gaps })
            .first_line_is_title(self.title)
            .signs_at_caret(self.signs)
            // Room for the scroll bar.
            .padding(Padding::ZERO.right(12))
            .embed(|e| self.element(&e));
        let over = popup.unwrap_or_else(|| space::horizontal().height(0.0).into());
        let field = Editor::new(&self.field)
            .on_action(Message::Field)
            .on_link(Message::Open)
            .link_bubble("Open link", "Edit")
            .as_field()
            .max_height(120.0)
            .placeholder("A comment");
        let help = Editor::new(&self.help)
            .on_action(Message::Help)
            .on_link(Message::Open)
            .read_only(true)
            .height(Length::Shrink);
        let as_text = self.note.document().is_as_text();
        let foot = row::with_capacity(2)
            .push(text::caption(self.said.clone()).width(Length::Fill))
            .push(
                toggler(as_text)
                    .label("All as text".to_string())
                    .on_toggle(Message::AsText),
            );
        let all = column::with_capacity(10)
            .push(tools::bar(self.note.document().deref()))
            .push(space::vertical().height(space.space_xxs))
            .push(Mark("note", &self.report))
            .push(stack![note, over].height(Length::Fill))
            .push(space::vertical().height(space.space_xs))
            .push(Mark("field", &self.report))
            .push(field)
            .push(space::vertical().height(space.space_xs))
            .push(Mark("help", &self.report))
            .push(help)
            .push(foot)
            .push(Writer {
                report: &self.report,
                editors: vec![
                    ("note", &self.note),
                    ("field", &self.field),
                    ("help", &self.help),
                ],
                more: serde_json::json!({
                    "said": self.said,
                    "done": self.done,
                    "field_text": self.field.text(),
                    "menu": self.menu.as_ref().map(|m| [m.at.x, m.at.y]),
                    "xy": self.caret.map(|c| [c.x, c.top, c.bottom]),
                    "area": self.caret.map(|c| [c.area.width, c.area.height]),
                }),
            });
        container(container(all).max_width(680.0))
            .center_x(Length::Fill)
            .padding([space.space_xxs, space.space_m])
            .into()
    }
}

fn main() -> cosmic::iced::Result {
    let mut args = std::env::args().skip(1);
    let mut flags = Flags {
        source: NOTE.to_string(),
        file: None,
        find: None,
        gaps: false,
        title: false,
        signs: false,
        report: None,
    };
    let (mut file, mut save) = (None, false);
    while let Some(a) = args.next() {
        let mut value = || args.next().expect("a value after the option");
        match a.as_str() {
            "--save" => save = true,
            "--gaps" => flags.gaps = true,
            "--title" => flags.title = true,
            "--signs" => flags.signs = true,
            "--find" => flags.find = Some(value()),
            "--report" => flags.report = Some(value().into()),
            _ => file = Some(PathBuf::from(a)),
        }
    }
    if let Some(f) = &file {
        flags.source = std::fs::read_to_string(f).expect("read the note");
    }
    flags.file = file.filter(|_| save);
    cosmic::app::run::<App>(Settings::default().size(Size::new(760.0, 760.0)), flags)
}
