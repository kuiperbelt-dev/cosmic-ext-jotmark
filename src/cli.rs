//! What the command line asks for.

use std::path::PathBuf;

pub const USAGE: &str = "usage: cosmic-ext-jotmark [--vault FOLDER]
       cosmic-ext-jotmark [--vault FOLDER] quick-note
       cosmic-ext-jotmark [--vault FOLDER] add [TEXT...]
       cosmic-ext-jotmark open-note ID | search WORD...
       cosmic-ext-jotmark keys install [--replace] | remove | status
       cosmic-ext-jotmark --version | --help";

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    /// The main window, on the named folder or the saved one.
    Window(Option<PathBuf>),
    /// The Quick Note window.
    QuickNote(Option<PathBuf>),
    /// Save the words, or else standard input, as a new note, with no window.
    Add(Option<PathBuf>, Vec<String>),
    /// The main window, asked to show a note or a search.
    Show(Ask),
    /// Answer searches on the bus, with no window.
    SearchProvider,
    /// `keys` and the words after it.
    Keys(Vec<String>),
    Version,
    Help,
}

/// What a second start hands to the window that is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Open the note with this id, see [`crate::searching::note_id`].
    Note(String),
    /// Show the search with these words.
    Search(Vec<String>),
}

impl Ask {
    const NOTE: &str = "open-note";
    const SEARCH: &str = "search";

    /// The action's name and arguments on the bus.
    pub fn args(&self) -> &[String] {
        match self {
            Ask::Note(id) => std::slice::from_ref(id),
            Ask::Search(words) => words,
        }
    }

    pub fn read(action: &str, args: &[String]) -> Option<Ask> {
        match (action, args) {
            (Ask::NOTE, [id]) => Some(Ask::Note(id.clone())),
            (Ask::SEARCH, words) => Some(Ask::Search(words.to_vec())),
            _ => None,
        }
    }
}

impl std::fmt::Display for Ask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Ask::Note(_) => Ask::NOTE,
            Ask::Search(_) => Ask::SEARCH,
        })
    }
}

/// `None` for a command line that is not understood.
pub fn parse(args: &[String]) -> Option<Command> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let (vault, rest) = match words.as_slice() {
        ["--vault", folder, rest @ ..] => (Some(PathBuf::from(folder)), rest),
        rest => (None, rest),
    };
    match rest {
        [] => Some(Command::Window(vault)),
        ["quick-note"] => Some(Command::QuickNote(vault)),
        ["add", words @ ..] => Some(Command::Add(
            vault,
            words.iter().map(|s| s.to_string()).collect(),
        )),
        ["search-provider"] if vault.is_none() => Some(Command::SearchProvider),
        [action @ ("open-note" | "search"), rest @ ..] if vault.is_none() => {
            let args: Vec<String> = rest.iter().map(|s| s.to_string()).collect();
            Ask::read(action, &args).map(Command::Show)
        }
        ["keys", rest @ ..] if vault.is_none() => {
            Some(Command::Keys(rest.iter().map(|s| s.to_string()).collect()))
        }
        ["--version" | "-V"] if vault.is_none() => Some(Command::Version),
        ["--help" | "-h"] if vault.is_none() => Some(Command::Help),
        _ => None,
    }
}
