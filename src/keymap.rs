//! Every key the app answers to, in one table. The menus, the editor, the note list, the Quick Note window and the
//! keyboard shortcuts view all read it, so what the view lists is what the keys do.

use std::collections::HashMap;

use cosmic::iced::core::keyboard::{Key, Modifiers, key::Named};
use cosmic::iced::keyboard::key::Physical;
use cosmic::widget::menu::key_bind::{KeyBind, Modifier};

use crate::app::MenuAction;
use crate::fl;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    /// A menu action, from anywhere in the main window.
    Menu(MenuAction),
    /// While the Markdown editor or the Quick Note has the keyboard.
    Editor(EditorKey),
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
    Open,
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Notes,
    Editing,
    List,
    Linking,
    QuickNote,
    Window,
}

impl Group {
    pub const ALL: [Group; 6] = [
        Group::Notes,
        Group::Editing,
        Group::List,
        Group::Linking,
        Group::QuickNote,
        Group::Window,
    ];

    pub fn title(self) -> String {
        match self {
            Group::Notes => fl!("keys-notes"),
            Group::Editing => fl!("keys-editing"),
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
const CTRL: &[Modifier] = &[Modifier::Ctrl];
const CTRL_SHIFT: &[Modifier] = &[Modifier::Ctrl, Modifier::Shift];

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

fn bind(c: &Chord) -> KeyBind {
    KeyBind {
        modifiers: c.mods.to_vec(),
        key: c.key.clone(),
    }
}

/// The key each menu entry shows: the first of its chords.
pub fn keybinds() -> HashMap<KeyBind, MenuAction> {
    shortcuts()
        .into_iter()
        .filter_map(|s| match s.does {
            Does::Menu(action) => s.chords.first().map(|c| (bind(c), action)),
            _ => None,
        })
        .collect()
}

/// The menu action a key press asks for, by any of its chords. `physical` finds the key on layouts whose letters
/// are not Latin.
pub fn menu_action(key: &Key, physical: &Physical, mods: Modifiers) -> Option<MenuAction> {
    shortcuts().into_iter().find_map(|s| match s.does {
        Does::Menu(action) => s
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
        && !mods.alt()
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
        Key::Named(Named::Delete) => "Del".to_string(),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(c: &str, mods: Modifiers) -> Option<Does> {
        find(&Key::Character(c.into()), mods, |_| true)
    }

    #[test]
    fn keys_are_found_by_their_exact_modifiers() {
        let cs = Modifiers::CTRL | Modifiers::SHIFT;
        assert_eq!(chord("Z", cs), Some(Does::Menu(MenuAction::Redo)));
        assert_eq!(
            chord("z", Modifiers::CTRL),
            Some(Does::Menu(MenuAction::Undo))
        );
        assert_eq!(chord("/", cs), Some(Does::Menu(MenuAction::Shortcuts)));
        assert_eq!(chord("z", Modifiers::empty()), None);
        assert_eq!(chord("z", Modifiers::CTRL | Modifiers::ALT), None);
    }

    #[test]
    fn no_two_keys_of_one_place_do_different_things() {
        let kinds: [fn(Does) -> bool; 4] = [
            |d| matches!(d, Does::Menu(_)),
            |d| matches!(d, Does::Editor(_)),
            |d| matches!(d, Does::Popup(_)),
            |d| matches!(d, Does::List(_)),
        ];
        for wanted in kinds {
            let mut seen: Vec<(Vec<Modifier>, Key)> = Vec::new();
            for s in shortcuts().into_iter().filter(|s| wanted(s.does)) {
                for c in s.chords {
                    let k = (c.mods.to_vec(), c.key);
                    assert!(!seen.contains(&k), "{k:?} twice");
                    seen.push(k);
                }
            }
        }
    }

    #[test]
    fn labels_read_as_written_on_keys() {
        crate::fl::init();
        let all = shortcuts();
        let of = |d| label(all.iter().find(|s| s.does == d).expect("listed"));
        assert_eq!(of(Does::Menu(MenuAction::Redo)), "Ctrl+Shift+Z, Ctrl+Y");
        assert_eq!(of(Does::Menu(MenuAction::Shortcuts)), "Ctrl+?");
        assert_eq!(of(Does::List(ListKey::Up)), "↑");
    }
}
