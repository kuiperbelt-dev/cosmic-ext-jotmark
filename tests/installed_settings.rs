//! The first start with the new editor on by default, over the settings that the installed version saves.

use std::collections::BTreeMap;

use cosmic::cosmic_config::{self, CosmicConfigEntry, cosmic_config_derive::CosmicConfigEntry};
use cosmic_ext_jotmark::settings::Config;
use cosmic_ext_jotmark::{OLD_APP_ID, carried};

/// The settings as the installed version knows them (71954f7): nothing says which editor.
#[derive(Clone, Debug, Default, PartialEq, Eq, CosmicConfigEntry)]
#[version = 1]
struct Installed {
    vault: String,
    sync_url: String,
    sync_user: String,
    sync_vault: String,
    default_made: bool,
    quick_note_key_answered: bool,
    quick_folders: BTreeMap<String, String>,
}

#[test]
fn an_update_from_the_installed_version_opens_notes_in_the_new_editor() {
    let home = tempfile::tempdir().expect("tempdir");
    // SAFETY: the only test of this program, before anything reads the environment.
    unsafe {
        std::env::set_var("HOME", home.path());
        for (name, folder) in [
            ("XDG_CONFIG_HOME", "config"),
            ("XDG_DATA_HOME", "data"),
            ("XDG_STATE_HOME", "state"),
        ] {
            std::env::set_var(name, home.path().join(folder));
        }
    }
    let installed = Installed {
        vault: "/srv/made-up".into(),
        default_made: true,
        quick_note_key_answered: true,
        ..Installed::default()
    };
    let store = cosmic_config::Config::new(OLD_APP_ID, Installed::VERSION).expect("settings");
    installed.write_entry(&store).expect("saved");

    carried::take_over();
    let now = Config::load();
    assert!(now.new_editor);
    assert_eq!(now.vault, "/srv/made-up");
    assert!(now.default_made && now.quick_note_key_answered);

    // The choice to go back is kept.
    let store =
        cosmic_config::Config::new(carried::folder_id(), Config::VERSION).expect("settings");
    let old = Config {
        new_editor: false,
        ..now
    };
    old.write_entry(&store).expect("saved");
    assert!(!Config::load().new_editor);
}
