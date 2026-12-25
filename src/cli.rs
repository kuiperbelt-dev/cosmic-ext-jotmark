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

#[cfg(test)]
mod tests {
    use super::*;

    fn p(words: &[&str]) -> Option<Command> {
        parse(&words.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn a_folder_can_be_named_for_either_window() {
        assert_eq!(p(&[]), Some(Command::Window(None)));
        assert_eq!(
            p(&["--vault", "/n"]),
            Some(Command::Window(Some("/n".into())))
        );
        assert_eq!(p(&["quick-note"]), Some(Command::QuickNote(None)));
        assert_eq!(
            p(&["--vault", "/n", "quick-note"]),
            Some(Command::QuickNote(Some("/n".into())))
        );
        assert_eq!(
            p(&["keys", "install", "--replace"]),
            Some(Command::Keys(vec!["install".into(), "--replace".into()]))
        );
        assert_eq!(p(&["--vault"]), None);
        assert_eq!(p(&["quick-note", "extra"]), None);
        assert_eq!(p(&["notes.md"]), None);
    }
}
