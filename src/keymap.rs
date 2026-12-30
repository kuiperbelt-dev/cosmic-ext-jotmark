//! Every key the app answers to, in one table. The menus, the editor, the note list, the Quick Note window and the
//! keyboard shortcuts view all read it, so what the view lists is what the keys do.

use std::collections::HashMap;

use cosmic::iced::core::keyboard::{Key, Modifiers, key::Named};
use cosmic::iced::keyboard::key::Physical;
use cosmic::iced::widget::text_editor::{Binding, KeyPress};
use cosmic::widget::menu::key_bind::{KeyBind, Modifier};

use cosmic_ext_markdown::Command;

use crate::app::MenuAction;
use crate::fl;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    /// A menu action, from anywhere in the main window.
    Menu(MenuAction),
    /// While the Markdown editor or the Quick Note has the keyboard.
    Editor(EditorKey),
    /// While the new editor has the keyboard.
    Write(MenuAction),
    /// While the `[[` popup is open.
    Popup(PopupKey),
    /// When no text field has the keyboard.
    List(ListKey),
    /// Dialogs, the drawer, search and the narrow window's panes. libcosmic delivers it.
    Escape,
    /// The Quick Note window.
    QuickClose,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorKey {
    Continue,
    ToggleCheck,
    Indent,
    Outdent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopupKey {
    Up,
    Down,
    Accept,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKey {
    Up,
    Down,
    First,
    Last,
    PageUp,
    PageDown,
    Open,
    Delete,
    /// The selected note one place up or down, in My order.
    MoveUp,
    MoveDown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Notes,
    Editing,
    Format,
    List,
    Linking,
    QuickNote,
    Window,
}

impl Group {
    pub const ALL: [Group; 7] = [
        Group::Notes,
        Group::Editing,
        Group::Format,
        Group::List,
        Group::Linking,
        Group::QuickNote,
        Group::Window,
    ];

    pub fn title(self) -> String {
        match self {
            Group::Notes => fl!("keys-notes"),
            Group::Editing => fl!("keys-editing"),
            Group::Format => fl!("menu-format"),
            Group::List => fl!("keys-list"),
            Group::Linking => fl!("keys-linking"),
            Group::QuickNote => fl!("quick-note"),
            Group::Window => fl!("keys-window"),
        }
    }
}

pub struct Chord {
    pub mods: &'static [Modifier],
    pub key: Key,
}

pub struct Shortcut {
    pub group: Group,
    pub label: String,
    pub does: Does,
    /// The keys that do it. The first `shown` are listed; the rest are other spellings of those.
    pub chords: Vec<Chord>,
    pub shown: usize,
}

const NONE: &[Modifier] = &[];
const SHIFT: &[Modifier] = &[Modifier::Shift];
const CTRL: &[Modifier] = &[Modifier::Ctrl];
const ALT: &[Modifier] = &[Modifier::Alt];
const CTRL_SHIFT: &[Modifier] = &[Modifier::Ctrl, Modifier::Shift];
const CTRL_ALT: &[Modifier] = &[Modifier::Ctrl, Modifier::Alt];

fn ch(mods: &'static [Modifier], c: &str) -> Chord {
    Chord {
        mods,
        key: Key::Character(c.into()),
    }
}

fn named(mods: &'static [Modifier], n: Named) -> Chord {
    Chord {
        mods,
        key: Key::Named(n),
    }
}

pub fn shortcuts() -> Vec<Shortcut> {
    use Does::{Editor, List, Menu, Popup};
    let one = |group, label: String, does, chord: Chord| Shortcut {
        group,
        label,
        does,
        chords: vec![chord],
        shown: 1,
    };
    let many = |group, label: String, does, chords: Vec<Chord>, shown| Shortcut {
        group,
        label,
        does,
        chords,
        shown,
    };
    use Group as G;
    vec![
        one(
            G::Notes,
            fl!("new-note"),
            Menu(MenuAction::NewNote),
            ch(CTRL, "n"),
        ),
        one(G::Notes, fl!("find"), Menu(MenuAction::Find), ch(CTRL, "f")),
        one(G::Notes, fl!("pin"), Menu(MenuAction::Pin), ch(CTRL, "d")),
        one(
            G::Notes,
            fl!("rename"),
            Menu(MenuAction::Rename),
            named(NONE, Named::F2),
        ),
        one(G::Notes, fl!("tags"), Menu(MenuAction::Tags), ch(CTRL, "t")),
        one(
            G::Editing,
            fl!("undo"),
            Menu(MenuAction::Undo),
            ch(CTRL, "z"),
        ),
        many(
            G::Editing,
            fl!("redo"),
            Menu(MenuAction::Redo),
            vec![ch(CTRL_SHIFT, "z"), ch(CTRL, "y")],
            2,
        ),
        one(
            G::Editing,
            fl!("paste"),
            Menu(MenuAction::Paste),
            ch(CTRL, "v"),
        ),
        one(
            G::Editing,
            fl!("insert-link"),
            Menu(MenuAction::InsertLink),
            ch(CTRL, "k"),
        ),
        one(
            G::Editing,
            fl!("checklist"),
            Menu(MenuAction::Checklist),
            ch(CTRL_SHIFT, "l"),
        ),
        one(
            G::Editing,
            fl!("key-check"),
            Editor(EditorKey::ToggleCheck),
            named(CTRL, Named::Enter),
        ),
        one(
            G::Editing,
            fl!("key-continue"),
            Editor(EditorKey::Continue),
            named(NONE, Named::Enter),
        ),
        one(
            G::Editing,
            fl!("key-indent"),
            Editor(EditorKey::Indent),
            named(NONE, Named::Tab),
        ),
        one(
            G::Editing,
            fl!("key-outdent"),
            Editor(EditorKey::Outdent),
            named(SHIFT, Named::Tab),
        ),
        one(
            G::Editing,
            fl!("markdown"),
            Menu(MenuAction::ToggleMarkdown),
            ch(CTRL_SHIFT, "m"),
        ),
        one(
            G::List,
            fl!("key-previous"),
            List(ListKey::Up),
            named(NONE, Named::ArrowUp),
        ),
        one(
            G::List,
            fl!("key-next"),
            List(ListKey::Down),
            named(NONE, Named::ArrowDown),
        ),
        one(
            G::List,
            fl!("key-first"),
            List(ListKey::First),
            named(NONE, Named::Home),
        ),
        one(
            G::List,
            fl!("key-last"),
            List(ListKey::Last),
            named(NONE, Named::End),
        ),
        one(
            G::List,
            fl!("key-page-up"),
            List(ListKey::PageUp),
            named(NONE, Named::PageUp),
        ),
        one(
            G::List,
            fl!("key-page-down"),
            List(ListKey::PageDown),
            named(NONE, Named::PageDown),
        ),
        one(
            G::List,
            fl!("key-open"),
            List(ListKey::Open),
            named(NONE, Named::Enter),
        ),
        one(
            G::List,
            fl!("delete-note"),
            List(ListKey::Delete),
            named(NONE, Named::Delete),
        ),
        many(
            G::List,
            fl!("key-move-up"),
            List(ListKey::MoveUp),
            vec![named(ALT, Named::ArrowUp), named(CTRL, Named::ArrowUp)],
            2,
        ),
        many(
            G::List,
            fl!("key-move-down"),
            List(ListKey::MoveDown),
            vec![named(ALT, Named::ArrowDown), named(CTRL, Named::ArrowDown)],
            2,
        ),
        one(
            G::Linking,
            fl!("key-previous"),
            Popup(PopupKey::Up),
            named(NONE, Named::ArrowUp),
        ),
        one(
            G::Linking,
            fl!("key-next"),
            Popup(PopupKey::Down),
            named(NONE, Named::ArrowDown),
        ),
        many(
            G::Linking,
            fl!("key-accept"),
            Popup(PopupKey::Accept),
            vec![named(NONE, Named::Enter), named(NONE, Named::Tab)],
            2,
        ),
        one(
            G::Linking,
            fl!("key-dismiss"),
            Popup(PopupKey::Close),
            named(NONE, Named::Escape),
        ),
        many(
            G::QuickNote,
            fl!("key-save-close"),
            Does::QuickClose,
            vec![named(NONE, Named::Escape), ch(CTRL, "w"), ch(CTRL, "q")],
            2,
        ),
        one(
            G::Window,
            fl!("toggle-sidebar"),
            Menu(MenuAction::ToggleSidebar),
            named(NONE, Named::F9),
        ),
        one(
            G::Window,
            fl!("settings"),
            Menu(MenuAction::Settings),
            ch(CTRL, ","),
        ),
        many(
            G::Window,
            fl!("keyboard-shortcuts"),
            Menu(MenuAction::Shortcuts),
            vec![ch(CTRL, "?"), ch(CTRL_SHIFT, "/"), ch(CTRL_SHIFT, "?")],
            1,
        ),
        one(
            G::Window,
            fl!("key-back"),
            Does::Escape,
            named(NONE, Named::Escape),
        ),
        one(
            G::Window,
            fl!("quit"),
            Menu(MenuAction::Quit),
            ch(CTRL, "q"),
        ),
    ]
}

/// The keys of the new editor. The digits have their signs on a US keyboard beside them, for a keyboard that sends
/// those with Shift.
pub fn writing() -> Vec<Shortcut> {
    let key = |group, action: MenuAction, chords| Shortcut {
        group,
        label: action.label(),
        does: Does::Write(action),
        chords,
        shown: 1,
    };
    let format = |c, chords| key(Group::Format, MenuAction::Format(c), chords);
    let edit = |action, chord| key(Group::Editing, action, vec![chord]);
    vec![
        edit(MenuAction::Cut, ch(CTRL, "x")),
        edit(MenuAction::Copy, ch(CTRL, "c")),
        edit(MenuAction::CopyMarkdown, ch(CTRL_SHIFT, "c")),
        edit(MenuAction::SelectAll, ch(CTRL, "a")),
        format(Command::Bold, vec![ch(CTRL, "b")]),
        format(Command::Italic, vec![ch(CTRL, "i")]),
        format(Command::Strikethrough, vec![ch(CTRL_SHIFT, "x")]),
        format(Command::Code, vec![ch(CTRL, "e")]),
        format(Command::Link, vec![ch(CTRL_SHIFT, "k")]),
        format(Command::Heading1, vec![ch(CTRL_ALT, "1")]),
        format(Command::Heading2, vec![ch(CTRL_ALT, "2")]),
        format(Command::Heading3, vec![ch(CTRL_ALT, "3")]),
        format(
            Command::NumberedList,
            vec![ch(CTRL_SHIFT, "7"), ch(CTRL_SHIFT, "&")],
        ),
        format(
            Command::BulletList,
            vec![ch(CTRL_SHIFT, "8"), ch(CTRL_SHIFT, "*")],
        ),
        format(
            Command::Quote,
            vec![ch(CTRL_SHIFT, "9"), ch(CTRL_SHIFT, "(")],
        ),
    ]
}

/// The menu action that a key asks for while the new editor has the keyboard.
pub fn writing_action(key: &Key, physical: &Physical, mods: Modifiers) -> Option<MenuAction> {
    action_of(writing(), key, physical, mods)
}

fn bind(c: &Chord) -> KeyBind {
    KeyBind {
        modifiers: c.mods.to_vec(),
        key: c.key.clone(),
    }
}

/// The keys that there are with the one or the other editor.
pub fn listed(new_editor: bool) -> Vec<Shortcut> {
    let mut all = shortcuts();
    if new_editor {
        all.extend(writing());
    }
    all
}

/// The key each menu entry shows: the first of its chords.
pub fn keybinds(new_editor: bool) -> HashMap<KeyBind, MenuAction> {
    listed(new_editor)
        .into_iter()
        .filter_map(|s| match s.does {
            Does::Menu(action) | Does::Write(action) => s.chords.first().map(|c| (bind(c), action)),
            _ => None,
        })
        .collect()
}

/// The menu action a key press asks for, by any of its chords. `physical` finds the key on layouts whose letters
/// are not Latin.
pub fn menu_action(key: &Key, physical: &Physical, mods: Modifiers) -> Option<MenuAction> {
    action_of(shortcuts(), key, physical, mods)
}

fn action_of(
    all: Vec<Shortcut>,
    key: &Key,
    physical: &Physical,
    mods: Modifiers,
) -> Option<MenuAction> {
    all.into_iter().find_map(|s| match s.does {
        Does::Menu(action) | Does::Write(action) => s
            .chords
            .iter()
            .any(|c| bind(c).matches(mods, key, Some(physical)))
            .then_some(action),
        _ => None,
    })
}

fn held(mods: Modifiers, want: &[Modifier]) -> bool {
    mods.control() == want.contains(&Modifier::Ctrl)
        && mods.shift() == want.contains(&Modifier::Shift)
        && mods.alt() == want.contains(&Modifier::Alt)
        && !mods.logo()
}

/// What the key does among the entries `wanted` accepts.
pub fn find(key: &Key, mods: Modifiers, wanted: impl Fn(Does) -> bool) -> Option<Does> {
    shortcuts()
        .into_iter()
        .filter(|s| wanted(s.does))
        .find(|s| {
            s.chords.iter().any(|c| {
                held(mods, c.mods)
                    && match (&c.key, key) {
                        (Key::Character(a), Key::Character(b)) => a.eq_ignore_ascii_case(b),
                        (a, b) => a == b,
                    }
            })
        })
        .map(|s| s.does)
}

fn key_name(key: &Key) -> String {
    match key {
        Key::Character(c) => c.to_uppercase(),
        Key::Named(Named::ArrowUp) => "↑".to_string(),
        Key::Named(Named::ArrowDown) => "↓".to_string(),
        Key::Named(Named::Escape) => "Esc".to_string(),
        Key::Named(Named::Delete) => "Delete".to_string(),
        Key::Named(Named::PageUp) => "Page Up".to_string(),
        Key::Named(Named::PageDown) => "Page Down".to_string(),
        Key::Named(n) => format!("{n:?}"),
        Key::Unidentified => String::new(),
    }
}

/// `Ctrl+Shift+Z`, or several separated by commas.
pub fn label(s: &Shortcut) -> String {
    s.chords
        .iter()
        .take(s.shown)
        .map(|c| {
            let mut words: Vec<String> = c.mods.iter().map(|m| format!("{m:?}")).collect();
            words.push(key_name(&c.key));
            words.join("+")
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Whether a binding types a character although Ctrl or Super is held, as Ctrl+, would.
fn types_a_shortcut<M>(binding: &Binding<M>, mods: Modifiers) -> bool {
    matches!(binding, Binding::Insert(_)) && (mods.control() || mods.logo())
}

/// The text editor's own binding of a key. Ctrl+Shift+V puts in the clipboard's text as it is, so it comes as a
/// message of the editor; every other way to paste is [`Binding::Paste`], for the app to do.
pub fn editing<M>(kp: KeyPress) -> Option<Binding<M>> {
    let as_text = kp.modifiers.command() && kp.modifiers.shift();
    let mods = kp.modifiers;
    match Binding::from_key_press(kp)? {
        b if types_a_shortcut(&b, mods) => None,
        Binding::Paste if as_text => Some(Binding::Sequence(vec![Binding::Paste])),
        other => Some(other),
    }
}
