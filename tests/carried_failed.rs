//! When the folders cannot be taken along, the run goes on with the earlier ones and a later start tries again.

use std::fs;
use std::os::unix::fs::PermissionsExt;

use cosmic_ext_jotmark::{carried, settings::Config, syncing::data_dir};

const OLD: &str = "io.github.prestonbrown.cosmic_ext_jotmark";
const NEW: &str = "dev.kuiperbelt.Jotmark";

// The only test in this file: it points the environment at its temp home.
#[test]
fn a_failed_copy_leaves_this_run_on_the_earlier_settings_and_data() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (config, data) = (dir.path().join("config"), dir.path().join("data"));
    // SAFETY: nothing else runs yet.
    unsafe {
        std::env::set_var("HOME", dir.path());
        std::env::set_var("XDG_CONFIG_HOME", &config);
        std::env::set_var("XDG_DATA_HOME", &data);
        std::env::set_var("XDG_STATE_HOME", dir.path().join("state"));
    }
    let settings = config.join("cosmic").join(OLD).join("v1");
    fs::create_dir_all(&settings).expect("mkdir");
    fs::write(settings.join("vault"), "\"/srv/made-up\"").expect("write");
    fs::create_dir_all(data.join(OLD).join("sync")).expect("mkdir");
    let mode = |m| fs::set_permissions(&data, fs::Permissions::from_mode(m)).expect("mode");

    // Nothing can be made beside the data folder.
    mode(0o500);
    carried::take_over();
    mode(0o700);

    assert_eq!(Config::load().vault, "/srv/made-up");
    assert_eq!(data_dir(), data.join(OLD));
    assert!(!config.join("cosmic").join(NEW).exists());
    assert!(!data.join(NEW).exists());
}
