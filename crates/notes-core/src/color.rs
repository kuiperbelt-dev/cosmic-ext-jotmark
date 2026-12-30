//! A note's color: one of eight by name, which each app shows in a shade that suits its theme, or a shade of the
//! person's own.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NoteColor {
    Red,
    Orange,
    Yellow,
    Green,
    Teal,
    Blue,
    Purple,
    Pink,
    Own([u8; 3]),
}

impl NoteColor {
    pub const NAMED: [(NoteColor, &'static str); 8] = [
        (NoteColor::Red, "red"),
        (NoteColor::Orange, "orange"),
        (NoteColor::Yellow, "yellow"),
        (NoteColor::Green, "green"),
        (NoteColor::Teal, "teal"),
        (NoteColor::Blue, "blue"),
        (NoteColor::Purple, "purple"),
        (NoteColor::Pink, "pink"),
    ];

    /// The line of the frontmatter. YAML wants a shade in quotes.
    pub fn front_line(self) -> String {
        match self {
            NoteColor::Own(_) => format!("color: \"{self}\""),
            named => format!("color: {named}"),
        }
    }

    /// A name or `#rrggbb`. Anything else is no color of a note.
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim().to_ascii_lowercase();
        if let Some(hex) = text.strip_prefix('#') {
            if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            let n = u32::from_str_radix(hex, 16).ok()?;
            let [_, r, g, b] = n.to_be_bytes();
            return Some(NoteColor::Own([r, g, b]));
        }
        Self::NAMED
            .into_iter()
            .find_map(|(color, name)| (name == text).then_some(color))
    }
}

impl fmt::Display for NoteColor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let NoteColor::Own([r, g, b]) = self {
            return write!(f, "#{r:02x}{g:02x}{b:02x}");
        }
        let named = Self::NAMED.iter().find(|(color, _)| color == self);
        f.write_str(named.map_or("", |(_, name)| name))
    }
}
