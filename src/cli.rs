//! What the command line asks for.

use std::path::PathBuf;

pub const USAGE: &str = "usage: cosmic-ext-jotmark [--vault FOLDER]
       cosmic-ext-jotmark [--vault FOLDER] quick-note
       cosmic-ext-jotmark keys install [--replace] | remove | status
       cosmic-ext-jotmark --version | --help";

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    /// The main window, on the named folder or the saved one.
    Window(Option<PathBuf>),
    /// The Quick Note window.
    QuickNote(Option<PathBuf>),
    /// `keys` and the words after it.
    Keys(Vec<String>),
    Version,
    Help,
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
        ["keys", rest @ ..] if vault.is_none() => {
            Some(Command::Keys(rest.iter().map(|s| s.to_string()).collect()))
        }
        ["--version" | "-V"] if vault.is_none() => Some(Command::Version),
        ["--help" | "-h"] if vault.is_none() => Some(Command::Help),
        _ => None,
    }
}
