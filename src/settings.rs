//! The user's settings, kept with cosmic-config.

use cosmic::cosmic_config::{self, CosmicConfigEntry, cosmic_config_derive::CosmicConfigEntry};

#[derive(Clone, Debug, PartialEq, Eq, CosmicConfigEntry)]
#[version = 1]
pub struct Config {
    /// The notes folder. Empty means `~/Notes` when it is or was there, and otherwise that none was made yet.
    pub vault: String,
    /// The WebDAV folder synced with `sync_vault`; empty when there is no account. The password is
    /// in the Secret Service.
    pub sync_url: String,
    pub sync_user: String,
    pub sync_vault: String,
    /// The account of `sync_vault` is Google Drive, and there is no address or user name.
    pub sync_drive: bool,
    /// `~/Notes` has been there once, so it is not made again when it is gone.
    pub default_made: bool,
    /// The offer to bind the Quick Note key has been answered.
    pub quick_note_key_answered: bool,
    /// Where Quick Note saves in a notes folder whose "Quick Notes" was renamed or moved, by notes folder.
    pub quick_folders: std::collections::BTreeMap<String, String>,
    /// Notes open in the editor that is written in where it is read.
    pub new_editor: bool,
    /// Notes are on show as cards, not as a list.
    pub cards: bool,
    /// Notes are in the person's own order, not newest first.
    pub my_order: bool,
    /// The colors that the person made, as `#rrggbb`, the oldest first.
    pub own_colors: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            vault: String::new(),
            sync_url: String::new(),
            sync_user: String::new(),
            sync_vault: String::new(),
            sync_drive: false,
            default_made: false,
            quick_note_key_answered: false,
            quick_folders: Default::default(),
            new_editor: true,
            cards: false,
            my_order: false,
            own_colors: Vec::new(),
        }
    }
}

impl Config {
    /// The saved settings, or the defaults when none are saved or the store cannot be opened.
    pub fn load() -> Config {
        match cosmic_config::Config::new(crate::carried::folder_id(), Config::VERSION) {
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

    /// Makes the notes folder of a new user, and saves which one it is. A folder that was made or chosen before is never
    /// made again. Returns whether the settings changed.
    pub fn make_first_folder(&mut self, root: &std::path::Path) -> bool {
        if self.default_made || !self.vault.is_empty() || root != self.vault_path() {
            return false;
        }
        if std::fs::create_dir_all(root).is_err() {
            return false;
        }
        if root == crate::home_vault() {
            self.default_made = true;
        } else {
            self.vault = root.to_string_lossy().into_owned();
        }
        true
    }

    /// The folder to open when the command line names none.
    pub fn vault_path(&self) -> std::path::PathBuf {
        if !self.vault.is_empty() {
            return std::path::PathBuf::from(&self.vault);
        }
        let home = crate::home_vault();
        if self.default_made || home.is_dir() {
            home
        } else {
            crate::default_vault()
        }
    }
}

impl Config {
    /// The sync account, when one is set up.
    pub fn account(&self) -> Option<crate::syncing::Account> {
        // An address wins over `sync_drive`, so that an earlier version that set up a server
        // beside it is taken at its word.
        let drive = self.sync_url.is_empty();
        (!drive || self.sync_drive).then(|| crate::syncing::Account {
            drive,
            url: self.sync_url.clone(),
            user: if drive {
                String::new()
            } else {
                self.sync_user.clone()
            },
            vault: std::path::PathBuf::from(&self.sync_vault),
        })
    }
}

pub fn handle() -> Option<cosmic_config::Config> {
    cosmic_config::Config::new(crate::carried::folder_id(), Config::VERSION).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tests that make `~/Notes` and the one that needs it absent take turns.
    static HOME: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// The tests' home, with a Documents folder of another name, as on a German system.
    fn home_with_documents() -> std::path::PathBuf {
        crate::app::tests::isolate();
        let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap());
        let conf = std::path::PathBuf::from(std::env::var_os("XDG_CONFIG_HOME").unwrap());
        std::fs::create_dir_all(&conf).unwrap();
        std::fs::write(
            conf.join("user-dirs.dirs"),
            "XDG_DOCUMENTS_DIR=\"$HOME/Dokumente\"\n",
        )
        .unwrap();
        home
    }

    #[test]
    fn a_new_user_gets_notes_in_the_documents_folder_and_it_is_made_once() {
        let _turn = HOME.lock();
        let home = home_with_documents();
        let notes = home.join("Dokumente/Notes");
        let mut c = Config::default();
        assert_eq!(c.vault_path(), notes);
        assert!(!c.make_first_folder(&home.join("elsewhere")));
        assert!(c.make_first_folder(&notes));
        assert!(notes.is_dir());
        assert_eq!(c.vault_path(), notes);
        // Gone later, it is missing and not made again.
        std::fs::remove_dir(&notes).unwrap();
        assert!(!c.make_first_folder(&notes));
        assert_eq!(c.vault_path(), notes);
        assert!(!notes.exists());
    }

    #[test]
    fn notes_in_the_home_folder_stay_there() {
        let _turn = HOME.lock();
        let home = home_with_documents();
        let old = home.join("Notes");
        // It was used once and is not there now, such as a folder on a drive.
        let mut gone = Config {
            default_made: true,
            ..Config::default()
        };
        assert_eq!(gone.vault_path(), old);
        assert!(!gone.make_first_folder(&old));
        assert!(!old.exists());
        std::fs::create_dir(&old).unwrap();
        let mut there = Config::default();
        assert_eq!(there.vault_path(), old);
        assert!(there.make_first_folder(&old));
        std::fs::remove_dir(&old).unwrap();
        assert_eq!(there.vault_path(), old);
    }
}
