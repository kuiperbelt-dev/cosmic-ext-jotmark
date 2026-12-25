//! The user's settings, kept with cosmic-config.

use cosmic::cosmic_config::{self, CosmicConfigEntry, cosmic_config_derive::CosmicConfigEntry};

#[derive(Clone, Debug, Default, PartialEq, Eq, CosmicConfigEntry)]
#[version = 1]
pub struct Config {
    /// The notes folder; empty means `~/Notes`.
    pub vault: String,
    /// The WebDAV folder synced with `sync_vault`; empty when there is no account. The password is
    /// in the Secret Service.
    pub sync_url: String,
    pub sync_user: String,
    pub sync_vault: String,
    /// The offer to bind the Quick Note key has been answered.
    pub quick_note_key_answered: bool,
    /// Where Quick Note saves in a notes folder whose "Quick Notes" was renamed or moved, by notes folder.
    pub quick_folders: std::collections::BTreeMap<String, String>,
}

impl Config {
    /// The saved settings, or the defaults when none are saved or the store cannot be opened.
    pub fn load() -> Config {
        match cosmic_config::Config::new(crate::APP_ID, Config::VERSION) {
            Ok(c) => Config::get_entry(&c).unwrap_or_else(|(_, partial)| partial),
            Err(_) => Config::default(),
        }
    }

    /// The folder Quick Note saves into, below the notes folder `root`.
    pub fn quick_folder(&self, root: &std::path::Path) -> &str {
        self.quick_folders
            .get(root.to_string_lossy().as_ref())
            .map_or(notes_core::quick::FOLDER, String::as_str)
    }

    /// The folder to open when the command line names none.
    pub fn vault_path(&self) -> std::path::PathBuf {
        if self.vault.is_empty() {
            crate::default_vault()
        } else {
            std::path::PathBuf::from(&self.vault)
        }
    }
}

impl Config {
    /// The sync account, when one is set up.
    pub fn account(&self) -> Option<crate::syncing::Account> {
        (!self.sync_url.is_empty()).then(|| crate::syncing::Account {
            url: self.sync_url.clone(),
            user: self.sync_user.clone(),
            vault: std::path::PathBuf::from(&self.sync_vault),
        })
    }
}

pub fn handle() -> Option<cosmic_config::Config> {
    cosmic_config::Config::new(crate::APP_ID, Config::VERSION).ok()
}
