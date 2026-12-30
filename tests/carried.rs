//! The first start under the present app id, with what the earlier one left. The program runs with a temp home, no
//! display and no bus but the test's own, so it ends where it would open its window.

mod common;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const OLD: &str = "io.github.prestonbrown.cosmic_ext_jotmark";
const NEW: &str = "dev.kuiperbelt.Jotmark";

/// What the earlier version left, below the home folder.
fn old_files() -> [(String, &'static str); 6] {
    [
        (format!(".config/cosmic/{OLD}/v1/vault"), "\"/srv/made-up\""),
        (
            format!(".config/cosmic/{OLD}/v1/sync_url"),
            "\"https://files.example.test/n\"",
        ),
        (format!(".local/share/{OLD}/sync/webdav-0.db"), "records"),
        (format!(".local/state/cosmic/{OLD}/v1/window"), "size"),
        (
            ".local/state/cosmic-ext-jotmark/drafts/a.json".into(),
            "draft",
        ),
        (".cache/cosmic-ext-jotmark/cards.json".into(), "cards"),
    ]
}

fn old_home() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    for (path, text) in old_files() {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, text).expect("write");
    }
    fs::create_dir_all(dir.path().join("run")).expect("run");
    dir
}

fn start(home: &Path, args: &[&str], bus: Option<&str>) -> ExitStatus {
    let mut command = Command::new(env!("CARGO_BIN_EXE_cosmic-ext-jotmark"));
    command
        .args(args)
        .env_clear()
        .env("HOME", home)
        .env("XDG_RUNTIME_DIR", home.join("run"))
        .env("XDG_ACTIVATION_TOKEN", "token-1")
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(bus) = bus {
        command.env("DBUS_SESSION_BUS_ADDRESS", bus);
    }
    let mut child = common::Started(command.spawn().expect("start"));
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(status) = child.0.try_wait().expect("wait") {
            return status;
        }
        assert!(Instant::now() < deadline, "the program did not end");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn new_folders(home: &Path) -> Vec<PathBuf> {
    [".config/cosmic", ".local/share", ".local/state/cosmic"]
        .iter()
        .map(|p| home.join(p).join(NEW))
        .filter(|p| p.exists())
        .collect()
}

fn untouched(home: &Path) {
    for (path, text) in old_files() {
        assert_eq!(fs::read_to_string(home.join(&path)).expect(&path), text);
    }
    assert!(!home.join("Documents/Notes").exists());
    assert!(!home.join("Notes").exists());
}

#[test]
fn either_program_started_first_takes_the_folders_along() {
    for args in [&[][..], &["quick-note"][..]] {
        let dir = old_home();
        let home = dir.path();
        start(home, args, None);
        for (path, text) in old_files() {
            let path = path.replace(OLD, NEW);
            assert_eq!(
                fs::read_to_string(home.join(&path)).expect(&path),
                text,
                "{args:?}"
            );
        }
        // Folders with the package's name are used where they are.
        assert!(!home.join(".local/state").join(NEW).exists());
        assert!(!home.join(".cache").join(NEW).exists());
        untouched(home);
    }
}

struct OldWindow(mpsc::Sender<Option<String>>);

#[zbus::interface(name = "org.freedesktop.DbusActivation")]
impl OldWindow {
    fn activate(&mut self, platform_data: HashMap<String, zbus::zvariant::OwnedValue>) {
        let token = platform_data
            .get("activation-token")
            .and_then(|v| v.downcast_ref::<String>().ok());
        let _ = self.0.send(token);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_window_from_before_the_update_is_shown_and_its_folders_are_left_alone() {
    let dir = old_home();
    let home = dir.path().to_path_buf();
    let (_bus, address) = common::bus(&home.join("run"));
    let (sent, activated) = mpsc::channel();
    let old = zbus::connection::Builder::address(address.as_str())
        .expect("address")
        .serve_at(
            "/io/github/prestonbrown/cosmic_ext_jotmark",
            OldWindow(sent),
        )
        .expect("serve")
        .name(OLD)
        .expect("name")
        .build()
        .await
        .expect("the old window");

    let status = start(&home, &[], Some(&address));
    assert!(status.success(), "{status}");
    assert_eq!(
        activated.recv_timeout(Duration::from_secs(5)),
        Ok(Some("token-1".into()))
    );
    start(&home, &["quick-note"], Some(&address));
    assert_eq!(new_folders(&home), Vec::<PathBuf>::new());
    untouched(&home);

    drop(old);
    start(&home, &["quick-note"], Some(&address));
    assert_eq!(new_folders(&home).len(), 3);
}
