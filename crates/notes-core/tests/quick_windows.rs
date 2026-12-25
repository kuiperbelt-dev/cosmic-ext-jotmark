//! Several Quick Note windows at once, each a process of its own. These tests have a program to
//! themselves: a process being started holds every file lock of the one starting it until it is
//! up, which a test of those locks must not meet.

use std::fs;
use std::path::Path;

use chrono::{Local, TimeZone};
use notes_core::quick::{FOLDER, save};

/// Not a test of its own: the process `windows_closing_together_each_keep_their_note` starts.
#[test]
#[ignore = "run by another test"]
fn saves_many() {
    let dir = std::env::var_os("NOTES_TEST_SAVES").expect("the folder to save into");
    let who = std::process::id();
    let now = Local.with_ymd_and_hms(2026, 3, 4, 17, 5, 0).unwrap();
    for i in 0..300 {
        save(Path::new(&dir), FOLDER, &format!("note {who} {i}\n"), now).unwrap();
    }
}

#[test]
fn windows_closing_together_each_keep_their_note() {
    let d = tempfile::tempdir().unwrap();
    let start = || {
        std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "saves_many"])
            .env("NOTES_TEST_SAVES", d.path())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap()
    };
    let mut both = [start(), start()];
    assert!(both.iter_mut().all(|c| c.wait().unwrap().success()));
    let texts: std::collections::BTreeSet<String> = fs::read_dir(d.path().join(FOLDER))
        .unwrap()
        .map(|e| fs::read_to_string(e.unwrap().path()).unwrap())
        .collect();
    assert_eq!(texts.len(), 600);
}
