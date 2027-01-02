#![cfg_attr(not(test), warn(clippy::print_stderr, clippy::print_stdout))]

#[macro_use]
mod say;

use cosmic::iced::Size;
use cosmic_ext_jotmark::app::{App, Cli, DEFAULT_SIZE, Flags};
use cosmic_ext_jotmark::carried::{self, OldWindow};
use cosmic_ext_jotmark::cli::{self, Command, USAGE};

fn usage() -> ! {
    say!("{USAGE}");
    std::process::exit(2);
}

/// The folder a window opens: the one named, else `NOTES_VAULT`, else the saved one.
fn vault_for(named: Option<std::path::PathBuf>) -> std::path::PathBuf {
    named
        .or_else(|| std::env::var_os("NOTES_VAULT").map(std::path::PathBuf::from))
        .unwrap_or_else(|| cosmic_ext_jotmark::settings::Config::load().vault_path())
}

/// The app's own folders, for a run that saves beside whatever window is open.
fn ready_folders() {
    if OldWindow::find().is_some() {
        carried::use_old_folders();
    } else {
        carried::take_over();
    }
}

fn stopped(e: cosmic::iced::Error) -> ! {
    cosmic_ext_log::error!("window-failed", "The window could not run");
    cosmic_ext_log::debug!("window-failed", "{e}");
    std::process::exit(1);
}

fn main() {
    // A quick note comes from a key or a program, and the other words only ask for something: no start line for those.
    let brief = std::env::args_os().skip(1).any(|a| {
        [
            "quick-note",
            "add",
            "search-provider",
            "keys",
            "--version",
            "-V",
            "--help",
            "-h",
        ]
        .iter()
        .any(|b| a == *b)
    });
    let start = if brief {
        cosmic_ext_log::start_quietly
    } else {
        cosmic_ext_log::start
    };
    start("cosmic-ext-jotmark", env!("CARGO_PKG_VERSION"));
    let args: Vec<String> = match std::env::args_os()
        .skip(1)
        .map(|a| a.into_string())
        .collect()
    {
        Ok(a) => a,
        Err(_) => usage(),
    };
    let (named, ask) = match cli::parse(&args) {
        Some(command @ (Command::Window(_) | Command::Show(_))) => {
            if let Some(old) = OldWindow::find() {
                old.show();
                return;
            }
            carried::take_over();
            match command {
                Command::Show(ask) => (None, Some(ask)),
                Command::Window(named) => (named, None),
                _ => (None, None),
            }
        }
        Some(Command::SearchProvider) => std::process::exit(cosmic_ext_jotmark::searching::run()),
        Some(Command::QuickNote(named)) => {
            ready_folders();
            if let Err(e) = cosmic_ext_jotmark::quick::run(vault_for(named)) {
                stopped(e);
            }
            return;
        }
        Some(Command::Add(named, words)) => {
            ready_folders();
            match cosmic_ext_jotmark::quick::add(&vault_for(named), &words) {
                Ok(note) => answer!("{}", note.display()),
                Err(why) => {
                    say!("{why}");
                    std::process::exit(1);
                }
            }
            return;
        }
        Some(Command::Keys(words)) => std::process::exit(cosmic_ext_jotmark::keys::run(&words)),
        Some(Command::Version) => {
            answer!("cosmic-ext-jotmark {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Some(Command::Help) => {
            answer!("{USAGE}");
            return;
        }
        None => usage(),
    };
    let vault = vault_for(named);
    let settings = cosmic::app::Settings::default()
        .exit_on_close(false)
        .size(Size::new(DEFAULT_SIZE.0, DEFAULT_SIZE.1))
        .size_limits(
            cosmic::iced::Limits::NONE
                .min_width(360.0)
                .min_height(480.0),
        );
    let cli = Cli {
        flags: Flags { vault, ask },
    };
    cosmic_ext_parts::motion::follow_preference();
    if let Err(e) = cosmic::app::run_single_instance::<App>(settings, cli) {
        stopped(e);
    }
}
