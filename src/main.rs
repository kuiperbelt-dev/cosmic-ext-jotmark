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

fn stopped(e: cosmic::iced::Error) -> ! {
    cosmic_ext_log::error!("window-failed", "The window could not run");
    cosmic_ext_log::debug!("window-failed", "{e}");
    std::process::exit(1);
}

fn main() {
    // A quick note comes from a key, and the other words only ask for something: no start line for those.
    let brief = std::env::args_os().skip(1).any(|a| {
        ["quick-note", "keys", "--version", "-V", "--help", "-h"]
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
    let named = match cli::parse(&args) {
        Some(Command::Window(named)) => {
            if let Some(old) = OldWindow::find() {
                old.show();
                return;
            }
            carried::take_over();
            named
        }
        Some(Command::QuickNote(named)) => {
            if OldWindow::find().is_some() {
                carried::use_old_folders();
            } else {
                carried::take_over();
            }
            if let Err(e) = cosmic_ext_jotmark::quick::run(vault_for(named)) {
                stopped(e);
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
        flags: Flags { vault },
    };
    if let Err(e) = cosmic::app::run_single_instance::<App>(settings, cli) {
        stopped(e);
    }
}
