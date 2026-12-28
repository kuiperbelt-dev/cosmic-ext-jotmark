//! The least an app does: one note, saved whenever it changes, with links that open and lines that are pictures.
//! Run in a virtual desktop: `cargo run --example small FILE`

use std::path::PathBuf;

use cosmic::app::{Core, Settings, Task};
use cosmic::widget::text;
use cosmic::{Application, Element, executor};
use cosmic_ext_markdown::{Action, Content, Editor, Link, Syntax};

struct App {
    core: Core,
    content: Content,
    file: PathBuf,
}

#[derive(Clone, Debug)]
enum Message {
    Edit(Action),
    Open(Link),
}

/// Claims the lines that the app draws itself, with about how tall they are.
fn embed(line: &str) -> Option<f32> {
    line.starts_with("![").then_some(40.0)
}

impl Application for App {
    type Executor = executor::Default;
    type Flags = PathBuf;
    type Message = Message;
    const APP_ID: &'static str = "dev.example.markdown_small";

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, file: PathBuf) -> (Self, Task<Message>) {
        let source = std::fs::read_to_string(&file).unwrap_or_default();
        let syntax = Syntax {
            note_links: true,
            tags: true,
            embed: Some(embed),
        };
        let app = App {
            core,
            content: Content::with_syntax(&source, syntax),
            file,
        };
        (app, Task::none())
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Edit(action) => {
                let before = self.content.document().edits();
                self.content.perform(action);
                if self.content.document().edits() != before
                    && let Err(e) = std::fs::write(&self.file, self.content.text())
                {
                    eprintln!("not saved: {e}");
                }
            }
            Message::Open(Link::Web(address)) => println!("open {address}"),
            Message::Open(Link::Note(name) | Link::Tag(name)) => println!("show {name}"),
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        Editor::new(&self.content)
            .autofocus()
            .on_action(Message::Edit)
            .on_link(Message::Open)
            .link_bubble("Open link", "Edit")
            .embed(|e| text::body(format!("A picture: {}", e.text)).into())
            .placeholder("Write something")
            .padding(16)
            .into()
    }
}

fn main() -> cosmic::iced::Result {
    let file = std::env::args_os()
        .nth(1)
        .unwrap_or_else(|| "note.md".into());
    cosmic::app::run::<App>(Settings::default(), file.into())
}
