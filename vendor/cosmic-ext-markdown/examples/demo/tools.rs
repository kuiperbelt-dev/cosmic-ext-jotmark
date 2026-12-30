//! The commands as an app has them: a menu with their keys, a row of buttons, and the keys themselves.

use std::collections::HashMap;

use cosmic::iced::Alignment;
use cosmic::iced::keyboard::Key;
use cosmic::iced::widget::text_editor::KeyPress;
use cosmic::widget::menu::key_bind::{KeyBind, Modifier};
use cosmic::widget::menu::{self, Entry, Item, ItemHeight, ItemWidth};
use cosmic::widget::{button, icon, row};
use cosmic::{Element, theme};
use cosmic_ext_markdown::{Action, Binding, Command, Document};

use crate::Message;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    Command(Command),
    Undo,
    Redo,
    Cut,
    Copy,
    CopySource,
    Paste,
    PastePlain,
    SelectAll,
}

impl menu::action::MenuAction for Do {
    type Message = Message;
    fn message(&self) -> Message {
        Message::Do(*self)
    }
}

fn label(c: Command) -> &'static str {
    match c {
        Command::Bold => "Bold",
        Command::Italic => "Italic",
        Command::Strikethrough => "Strikethrough",
        Command::Code => "Code",
        Command::Link => "Link",
        Command::Heading1 => "Heading 1",
        Command::Heading2 => "Heading 2",
        Command::Heading3 => "Heading 3",
        Command::BulletList => "Bulleted list",
        Command::NumberedList => "Numbered list",
        Command::CheckList => "Checklist",
        Command::Quote => "Quote",
        Command::Indent => "Indent",
        Command::Outdent => "Outdent",
        Command::AddRow => "Add row below",
        Command::AddColumn => "Add column to the right",
        Command::DeleteRow => "Delete row",
        Command::DeleteColumn => "Delete column",
        Command::InsertTable => "Insert table",
    }
}

fn starts_group(c: Command) -> bool {
    use Command::{AddRow, BulletList, Heading1, Indent};
    matches!(c, Heading1 | BulletList | Indent | AddRow)
}

pub type Keys = HashMap<KeyBind, Do>;

pub fn keys() -> Keys {
    use Modifier::{Ctrl, Shift};
    let command = [
        ("b", false, Command::Bold),
        ("i", false, Command::Italic),
        ("x", true, Command::Strikethrough),
        ("e", false, Command::Code),
        ("k", false, Command::Link),
        ("1", false, Command::Heading1),
        ("2", false, Command::Heading2),
        ("3", false, Command::Heading3),
        ("8", true, Command::BulletList),
        ("7", true, Command::NumberedList),
        ("9", true, Command::CheckList),
        ("q", true, Command::Quote),
    ];
    let command = command.map(|(key, shift, c)| (key, shift, Do::Command(c)));
    let other = [
        ("z", false, Do::Undo),
        ("z", true, Do::Redo),
        ("x", false, Do::Cut),
        ("c", false, Do::Copy),
        ("c", true, Do::CopySource),
        ("v", false, Do::Paste),
        ("v", true, Do::PastePlain),
        ("a", false, Do::SelectAll),
    ];
    let all = command.into_iter().chain(other);
    all.map(|(key, shift, what)| {
        let modifiers = if shift { vec![Ctrl, Shift] } else { vec![Ctrl] };
        let key = Key::Character(key.into());
        (KeyBind { modifiers, key }, what)
    })
    .collect()
}

/// The keys of the commands are the demo's own. All others do what they do in the editor by itself.
pub fn on_key(keys: &Keys, press: KeyPress) -> Option<Binding<Message>> {
    let of = |(k, what): (&KeyBind, &Do)| {
        let binding = match what {
            Do::Command(c) => Binding::Action(Action::Format(*c)),
            Do::CopySource => Binding::CopySource,
            _ => return None,
        };
        k.matches(press.modifiers, &press.key, Some(&press.physical_key))
            .then_some(binding)
    };
    let found = keys.iter().find_map(of);
    found.or_else(|| Binding::from_key_press(press))
}

pub fn menus<'a>(keys: &Keys, d: &Document) -> Element<'a, Message> {
    let formats = d.formats();
    let entry = |name: &str, what: Do, can: bool| {
        Item::Entry(Entry::new(name.to_string(), what).enabled(can))
    };
    let selected = d.selection().is_some();
    let edit = vec![
        entry("Undo", Do::Undo, d.can_undo()),
        entry("Redo", Do::Redo, d.can_redo()),
        Item::Divider,
        entry("Cut", Do::Cut, selected),
        entry("Copy", Do::Copy, selected),
        entry("Copy as Markdown", Do::CopySource, selected),
        entry("Paste", Do::Paste, true),
        entry("Paste as plain text", Do::PastePlain, true),
        Item::Divider,
        entry("Select all", Do::SelectAll, true),
    ];
    let mut format = Vec::new();
    for c in Command::ALL {
        if starts_group(c) {
            format.push(Item::Divider);
        }
        let item = Entry::new(label(c).to_string(), Do::Command(c)).enabled(formats.can(c));
        let once = !Command::TEXT[..12].contains(&c);
        format.push(Item::Entry(if once {
            item
        } else {
            item.checked(formats.is_on(c))
        }));
    }
    let tree = |name: &'static str, items| {
        menu::Tree::with_children(Element::from(menu::root(name)), menu::items(keys, items))
    };
    menu::bar(vec![tree("Edit", edit), tree("Format", format)])
        .item_height(ItemHeight::Dynamic(40))
        .item_width(ItemWidth::Uniform(260))
        .into()
}

/// The commands that are used most. The menu has the others.
pub fn bar<'a>(d: &Document) -> Element<'a, Message> {
    let formats = d.formats();
    let shown = [
        (Command::Bold, "format-text-bold-symbolic"),
        (Command::Italic, "format-text-italic-symbolic"),
        (Command::Strikethrough, "format-text-strikethrough-symbolic"),
        (Command::Link, "insert-link-symbolic"),
        (Command::Heading2, "format-text-larger-symbolic"),
        (Command::BulletList, "format-unordered-list-symbolic"),
        (Command::NumberedList, "format-ordered-list-symbolic"),
        (Command::CheckList, "checkbox-checked-symbolic"),
        (Command::Outdent, "format-indent-less-symbolic"),
        (Command::Indent, "format-indent-more-symbolic"),
    ];
    let mut all = row::with_capacity(shown.len())
        .spacing(theme::spacing().space_xxxs)
        .align_y(Alignment::Center);
    for (c, name) in shown {
        let press = formats.can(c).then_some(Message::Do(Do::Command(c)));
        all = all.push(
            button::icon(icon::from_name(name))
                .class(if formats.is_on(c) {
                    theme::Button::Standard
                } else {
                    theme::Button::Icon
                })
                .on_press_maybe(press)
                .tooltip(label(c)),
        );
    }
    all.into()
}
