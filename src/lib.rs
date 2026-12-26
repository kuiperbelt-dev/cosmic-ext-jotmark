//! Jotmark, a notes app for the COSMIC desktop: the window over a vault of Markdown files.

#![cfg_attr(not(test), warn(clippy::print_stderr, clippy::print_stdout))]

#[macro_use]
mod say;
pub mod app;
pub mod caret;
pub mod cli;
pub mod clock;
pub mod editing;
pub mod fl;
pub mod folder_view;
pub mod highlight;
pub mod history;
pub mod import_view;
pub mod keymap;
pub mod keys;
mod leave;
pub mod listing;
mod menus;
mod named;
pub mod panels;
mod pointer;
pub mod popup;
pub mod quick;
pub mod rich;
pub mod settings;
pub mod sync_view;
pub mod syncing;
pub mod view;

/// The application id, also the D-Bus name of the single running window. libcosmic turns the id into an object path
/// by replacing dots with slashes and does not replace hyphens, which a path may not hold, so the id uses underscores.
pub const APP_ID: &str = "io.github.prestonbrown.cosmic_ext_jotmark";

/// The name shown in the window, the launcher entry and the About text. The .desktop and metainfo files carry it too.
pub const DISPLAY_NAME: &str = "Jotmark";

/// UTC time of day with milliseconds, for log lines.
pub fn clock() -> String {
    chrono::Utc::now().format("%H:%M:%S%.3f").to_string()
}

/// Where the app keeps what is not a note or a setting: `~/.local/state/cosmic-ext-jotmark`.
pub fn state_dir() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/state"))
        })?;
    Some(base.join(env!("CARGO_PKG_NAME")))
}

/// Whether the app runs inside a Flatpak sandbox.
pub fn in_flatpak() -> bool {
    std::env::var_os("FLATPAK_ID").is_some()
}

/// The folder opened when none is named: `~/Notes`.
pub fn default_vault() -> std::path::PathBuf {
    std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_default()
        .join("Notes")
}
