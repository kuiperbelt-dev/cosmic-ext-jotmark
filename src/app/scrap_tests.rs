//! A card from paste to check box, against a real owner on a private bus. Needs `dbus-daemon`.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cosmic::Application;
use futures::StreamExt;
use scrap_core::{Card, Client, Fault, Input, Link, MIME, Owner, Part, Server};

use super::scrap::{follow, perform};
use super::tests::{app, old_app, put, read, type_text};
use super::{App, Message, ScrapMsg};
use crate::cards::{Heard, Status};
use cosmic_ext_parts::transfer::Given;

struct Bus {
    daemon: Child,
    address: String,
    _dir: tempfile::TempDir,
}

impl Bus {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("bus.conf");
        // No service folders: nothing of the real session can be started.
        std::fs::write(
            &config,
            r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN" "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig><type>session</type><listen>unix:tmpdir=/tmp</listen><auth>EXTERNAL</auth>
<policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy></busconfig>"#,
        )
        .unwrap();
        let mut daemon = Command::new("dbus-daemon")
            .arg(format!("--config-file={}", config.display()))
            .args(["--nofork", "--print-address"])
            .stdout(Stdio::piped())
            .spawn()
            .expect("dbus-daemon is needed");
        let mut address = String::new();
        BufReader::new(daemon.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();
        Bus {
            daemon,
            address: address.trim().into(),
            _dir: dir,
        }
    }

    async fn connect(&self) -> zbus::Connection {
        zbus::connection::Builder::address(self.address.as_str())
            .unwrap()
            .build()
            .await
            .unwrap()
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

/// One reminder, `milk`, which can be told to refuse changes or to ask before one. It takes a
/// `application/x-thing` by saying it is the milk.
#[derive(Clone, Default)]
struct Todo(Arc<Mutex<(bool, bool, bool)>>);

impl Todo {
    fn done(&self) -> bool {
        self.0.lock().unwrap().0
    }
}

impl Owner for Todo {
    async fn info(&self, id: &str) -> Result<Card, Fault> {
        if id != "milk" {
            return Err(Fault::NotFound(id.into()));
        }
        Ok(card(self.done()))
    }

    async fn add(&self, formats: scrap_core::Formats) -> Result<Link, Fault> {
        match scrap_core::format_of(&formats, "application/x-thing") {
            Some(b"milk") => Ok(milk()),
            _ => Err(Fault::Refused("Save it first".into())),
        }
    }

    async fn show(&self, _id: &str, _token: Option<String>) -> Result<(), Fault> {
        Ok(())
    }

    async fn run(&self, _id: &str, _action: &str, input: Input) -> Result<(), Fault> {
        let mut state = self.0.lock().unwrap();
        if state.2 {
            return Err(Fault::Waiting("asking".into()));
        }
        if state.1 {
            return Err(Fault::Refused("not now".into()));
        }
        state.0 = input == Input::Check(true);
        Ok(())
    }
}

fn milk() -> Link {
    Link::new("org.example.Todo", "milk").unwrap()
}

fn card(done: bool) -> Card {
    Card::new(Some(milk()), "Buy milk").with(Part::CheckBox {
        id: "done".into(),
        label: "Done".into(),
        value: done,
    })
}

async fn next(heard: &mut (impl futures::Stream<Item = Heard> + Unpin)) -> Heard {
    tokio::time::timeout(Duration::from_secs(5), heard.next())
        .await
        .expect("no update came")
        .expect("the watch ended")
}

fn hear(app: &mut App, heard: Heard) {
    let _ = app.update(Message::Scrap(ScrapMsg::Heard(milk(), heard)));
}

fn shown(app: &App) -> (Status, Option<bool>) {
    let s = app.x.cards.shown(&milk());
    let done = s.card.and_then(|c| match c.parts.first() {
        Some(Part::CheckBox { value, .. }) => Some(*value),
        _ => None,
    });
    (s.status, done)
}

/// Clicks the box in the note and gives back the answer's arrival, so the caller can look in between.
async fn click(app: &mut App, client: &Client, done: bool) -> Message {
    let input = Input::Check(done);
    let seq = app
        .x
        .cards
        .change(&milk(), "done", &input)
        .expect("the box can be used");
    let told = app.x.cards.told(&milk());
    Message::Scrap(perform(client.clone(), milk(), "done".into(), input, seq, told).await)
}

#[tokio::test]
async fn a_pasted_thing_is_followed_checked_and_left_as_a_link_in_the_file() {
    let bus = Bus::new();
    let todo = Todo::default();
    let owner = bus.connect().await;
    let server = Server::start(
        &owner,
        &bus.connect().await,
        &["org.example.Todo"],
        todo.clone(),
    )
    .await
    .unwrap();
    let client = Client::new(bus.connect().await);

    let (dir, mut app) = app();
    put(dir.path(), "Home/List.md", "# List\n", 0);
    let _ = app.update(Message::Fs(vec![dir.path().join("Home/List.md")]));
    let _ = app.update(Message::Select("Home/List.md".into()));
    let pasted = card(false).write().unwrap();
    assert_eq!(MIME, "application/vnd.kuiperbelt.scrap+json");
    let _ = app.update(Message::PastedCard(pasted.into_bytes()));
    app.save_now();
    let file = "# List\n[Buy milk](scrap://org.example.Todo/milk)\n";
    assert_eq!(read(&dir, "Home/List.md"), file);
    assert_eq!(app.x.wanted, [milk()]);
    assert_eq!(shown(&app), (Status::Waiting, None));

    let mut watch = Box::pin(follow(client.clone(), milk()));
    let first = next(&mut watch).await;
    hear(&mut app, first);
    assert_eq!(shown(&app), (Status::Live, Some(false)));

    let answer = click(&mut app, &client, true).await;
    assert_eq!(shown(&app), (Status::Live, Some(true)));
    assert!(todo.done());
    let _ = app.update(answer);
    let changed = next(&mut watch).await;
    hear(&mut app, changed);
    assert_eq!(shown(&app), (Status::Live, Some(true)));

    // Unchecked in its own app.
    todo.0.lock().unwrap().0 = false;
    server.changed("milk").await;
    let changed = next(&mut watch).await;
    hear(&mut app, changed);
    assert_eq!(shown(&app), (Status::Live, Some(false)));

    // Refused: the box shows the click, then the card as it was.
    todo.0.lock().unwrap().1 = true;
    let answer = click(&mut app, &client, true).await;
    assert_eq!(shown(&app), (Status::Live, Some(true)));
    let _ = app.update(answer);
    assert_eq!(shown(&app), (Status::Live, Some(false)));

    drop(server);
    owner.close().await.unwrap();
    let away = next(&mut watch).await;
    hear(&mut app, away);
    assert_eq!(shown(&app), (Status::Away, Some(false)));

    // Nothing but the paste was ever written to the note.
    app.save_now();
    assert_eq!(read(&dir, "Home/List.md"), file);

    // The next start has the card at once, from the cache.
    app.save_cards();
    let kept = crate::cards::load();
    assert_eq!(kept.shown(&milk()).card, Some(card(false)));
}

#[test]
fn a_pasted_card_gets_its_own_line_at_the_caret_as_one_step() {
    let (_dir, mut app) = old_app();
    // Markdown is the view the person chose, so it stays.
    app.markdown = true;
    let paste = |app: &mut App, line: usize, column: usize| {
        use cosmic::iced::widget::text_editor::{Content, Cursor, Position};
        let o = app.desk.get_mut().unwrap().text.two_mut().unwrap();
        o.source = true;
        o.content = Content::with_text("ab\ncd");
        o.content.move_to(Cursor {
            position: Position { line, column },
            selection: None,
        });
        let json = card(false).write().unwrap();
        let _ = app.update(Message::PastedCard(json.into_bytes()));
        app.open_body().unwrap()
    };
    let line = "[Buy milk](scrap://org.example.Todo/milk)";
    assert_eq!(paste(&mut app, 0, 0), format!("{line}\nab\ncd"));
    assert_eq!(paste(&mut app, 0, 1), format!("a\n{line}\nb\ncd"));
    assert_eq!(paste(&mut app, 1, 2), format!("ab\ncd\n{line}"));
    let _ = app.update(Message::Undo);
    assert_eq!(app.open_body().unwrap(), "ab\ncd");

    // In the rich view there is no caret: the card goes to the end.
    app.desk.get_mut().unwrap().text.two_mut().unwrap().source = false;
    let json = card(false).write().unwrap().into_bytes();
    let _ = app.update(Message::Dropped(Given::Own {
        format: scrap_core::MIME.into(),
        bytes: json,
    }));
    assert_eq!(app.open_body().unwrap(), format!("ab\ncd\n{line}"));
}

#[test]
fn a_card_pasted_while_typing_is_drawn_and_typing_goes_on_below_it() {
    let (_dir, mut app) = old_app();
    let _ = app.update(Message::Menu(crate::app::MenuAction::NewNote));
    type_text(&mut app, "Trip");
    let json = card(false).write().unwrap();
    let _ = app.update(Message::PastedCard(json.clone().into_bytes()));
    let line = "[Buy milk](scrap://org.example.Todo/milk)";
    assert_eq!(app.open_body().unwrap(), format!("Trip\n{line}\n"));
    assert!(!app.source_mode(), "the card is drawn, not its link");

    // Two quick keys: the second comes before the editor has the keyboard.
    let _ = app.update(Message::Typed("o".into()));
    assert!(app.source_mode());
    let _ = app.update(Message::Typed("k".into()));
    assert_eq!(app.open_body().unwrap(), format!("Trip\n{line}\nok"));

    // With the keyboard back in the editor, a stray key elsewhere is not typed into the note.
    type_text(&mut app, "!");
    let _ = app.update(Message::Typed("x".into()));
    assert_eq!(app.open_body().unwrap(), format!("Trip\n{line}\nok!"));
}

fn budget() -> Card {
    let link = Link::new("org.example.Sheet", "total").unwrap();
    let mut card = Card::new(Some(link), "Total");
    card.value = Some("$4,310.00".into());
    card
}

fn added(app: &mut App, added: super::Added) {
    let id = app.begin_paste().unwrap();
    let message = ScrapMsg::Added(added, "$4,310.00\n".into());
    let _ = app.update(Message::Arrived(id, Box::new(Message::Scrap(message))));
}

#[test]
fn without_a_card_the_plain_text_is_pasted() {
    let (_dir, mut app) = old_app();
    let _ = app.update(Message::Menu(crate::app::MenuAction::NewNote));
    type_text(&mut app, "Trip\n");
    added(&mut app, Err(Some("Save the spreadsheet first".into())));
    assert_eq!(app.open_body().unwrap(), "Trip\n$4,310.00");
}

#[test]
fn a_card_that_comes_after_the_note_was_left_is_not_put_into_another() {
    let (_dir, mut app) = old_app();
    let _ = app.update(Message::Menu(crate::app::MenuAction::NewNote));
    let id = app.begin_paste().unwrap();
    let _ = app.update(Message::Menu(crate::app::MenuAction::NewNote));
    let before = app.open_body().unwrap();
    let card = budget();
    let message = ScrapMsg::Added(Ok((card.link.clone().unwrap(), card)), "$4,310.00".into());
    let _ = app.update(Message::Arrived(id, Box::new(Message::Scrap(message))));
    assert_eq!(app.open_body().unwrap(), before);
}

fn gray_png(side: u32) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::GrayImage::new(side, side)
        .write_to(&mut out, image::ImageFormat::Png)
        .expect("png");
    out.into_inner()
}

/// A card's picture is from outside: a small file can claim a huge size.
#[test]
fn a_picture_that_unpacks_to_more_than_sixteen_million_bytes_is_not_decoded() {
    assert!(super::scrap::decode_picture(&gray_png(3900)).is_some());
    assert!(super::scrap::decode_picture(&gray_png(4200)).is_none());
}
