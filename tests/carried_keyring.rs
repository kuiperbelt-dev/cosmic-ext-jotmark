//! A password saved under the earlier app id, against gnome-keyring-daemon on a bus of the test's own.

mod common;

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use cosmic_ext_jotmark::carried::{load_password, remove_password};
use google_drive::secret;

const OLD: &str = "io.github.prestonbrown.cosmic_ext_jotmark";
const NEW: &str = "dev.kuiperbelt.Jotmark";

// The only test in this file: it points the environment at its temp home.
#[test]
fn a_password_saved_under_the_earlier_id_is_found_replaced_and_removed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let home = dir.path();
    let run = home.join("run");
    std::fs::create_dir_all(&run).expect("run");
    std::fs::set_permissions(&run, std::os::unix::fs::PermissionsExt::from_mode(0o700))
        .expect("mode");
    let (_bus, address) = common::bus(&run);
    // SAFETY: nothing else runs yet.
    unsafe {
        std::env::set_var("HOME", home);
        std::env::set_var("XDG_DATA_HOME", home.join("data"));
        std::env::set_var("XDG_CONFIG_HOME", home.join("config"));
        std::env::set_var("XDG_CACHE_HOME", home.join("cache"));
        std::env::set_var("XDG_RUNTIME_DIR", &run);
        std::env::set_var("DBUS_SESSION_BUS_ADDRESS", &address);
        std::env::remove_var("WAYLAND_DISPLAY");
        std::env::remove_var("DISPLAY");
    }
    let mut keyring = common::Started(
        Command::new("gnome-keyring-daemon")
            .args(["--foreground", "--components=secrets", "--unlock"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("gnome-keyring-daemon is needed for this test"),
    );
    keyring
        .0
        .stdin
        .take()
        .expect("stdin")
        .write_all(b"test-keyring-pass")
        .expect("unlock");

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    rt.block_on(async {
        let start = Instant::now();
        while let Err(e) = secret::store(OLD, "webdav-1", "Jotmark", "app-pass-1").await {
            assert!(start.elapsed() < Duration::from_secs(10), "{e}");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let load = || async { load_password("webdav-1").await.expect("load") };
        assert_eq!(load().await.as_deref(), Some("app-pass-1"));
        secret::store(NEW, "webdav-1", "Jotmark", "app-pass-2")
            .await
            .expect("store");
        assert_eq!(load().await.as_deref(), Some("app-pass-2"));
        remove_password("webdav-1").await.expect("remove");
        assert_eq!(load().await, None);
        assert_eq!(secret::load(OLD, "webdav-1").await.expect("load"), None);
    });
}
