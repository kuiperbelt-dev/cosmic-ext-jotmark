//! Sync in the window, driven by messages against an in-memory remote, with the engine run inline.

use notes_sync::MemoryRemote;

use super::tests::{app, put, read, type_text};
use super::*;
use crate::sync_view;
use crate::syncing::Status;

/// Sets up an account for the app's folder on `remote` and runs the first sync. Each test gets its
/// own server address, so its own database.
pub(super) fn with_account(app: &mut App, dir: &tempfile::TempDir, remote: &MemoryRemote) {
    app.s.inline = true;
    let unique = dir
        .path()
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    app.config.sync_url = format!("https://files.example.test/dav/{unique}");
    app.config.sync_user = "kit".into();
    app.config.sync_vault = dir.path().to_string_lossy().into_owned();
    let _ = app.sync_with(Box::new(remote.clone()));
}

pub(super) fn sync(app: &mut App) {
    let _ = app.update(Message::Sync(SyncMsg::Now));
}

/// What the watcher would report after the engine wrote `rel`.
fn watched(app: &mut App, dir: &tempfile::TempDir, rel: &str) {
    let _ = app.update(Message::Fs(vec![dir.path().join(rel)]));
}

const KITCHEN_CHECKED: &str = "---\npinned: true\n---\n# Kitchen\n\n- [x] Measure\n- [x] Pick a sample\n\n| A | B |\n| - | - |\n| 1 | 2 |\n";

#[test]
fn an_account_syncs_the_folder_and_queues_changes_while_offline() {
    let (dir, mut app) = app();
    let remote = MemoryRemote::new();
    with_account(&mut app, &dir, &remote);
    assert_eq!(
        remote.paths(),
        vec!["Garden/Plan.md", "Home/Kitchen.md", "Home/Paint colors.md"]
    );
    assert!(matches!(app.s.status, Some(Status::Synced(_))));
    assert!(app.s.pending.is_empty());

    remote.set_offline(true);
    type_text(&mut app, "Big ");
    app.save_now();
    sync(&mut app);
    assert_eq!(app.s.status, Some(Status::Offline));
    assert_eq!(
        app.s.pending.iter().collect::<Vec<_>>(),
        vec!["Home/Kitchen.md"]
    );
    let (icon_name, words) = sync_view::status(&app).expect("status");
    assert_eq!(icon_name, "network-disconnected-symbolic");
    assert!(words.contains('1'), "{words}");

    remote.set_offline(false);
    sync(&mut app);
    assert!(matches!(app.s.status, Some(Status::Synced(_))));
    assert!(app.s.pending.is_empty());
    assert!(
        remote
            .read("Home/Kitchen.md")
            .expect("kitchen")
            .contains("Big # Kitchen")
    );
}

#[test]
fn a_merge_shows_its_line_and_undo_keeps_both_versions_for_a_decision() {
    let (dir, mut app) = app();
    let remote = MemoryRemote::new();
    with_account(&mut app, &dir, &remote);
    remote.write("Home/Kitchen.md", KITCHEN_CHECKED.as_bytes());
    type_text(&mut app, "Big ");
    app.save_now();
    sync(&mut app);
    watched(&mut app, &dir, "Home/Kitchen.md");
    let both = "---\npinned: true\n---\nBig # Kitchen\n\n- [x] Measure\n- [x] Pick a sample\n\n| A | B |\n| - | - |\n| 1 | 2 |\n";
    assert_eq!(read(&dir, "Home/Kitchen.md"), both);
    let m = app.open_merge().expect("the merged line");
    assert_eq!(m.changes, vec!["Pick a sample checked"]);

    let _ = app.update(Message::Sync(SyncMsg::MergeUndo));
    assert_eq!(app.nav, Nav::Conflicts);
    let mine = both.replace("- [x] Pick a sample", "- [ ] Pick a sample");
    assert_eq!(read(&dir, "Home/Kitchen.md"), mine);
    let copy = app.s.conflicts[0].copy.clone().expect("copy");
    assert_eq!(read(&dir, &copy), KITCHEN_CHECKED);
    assert_eq!(remote.read(&copy).as_deref(), Some(KITCHEN_CHECKED));
    let view = app.s.conflict.as_ref().expect("conflict view");
    assert_eq!(view.picks.len(), 0, "the versions merge without a clash");

    // "Merge them" puts the merge back and removes the copy everywhere.
    let _ = app.update(Message::Sync(SyncMsg::ConflictBoth));
    assert_eq!(read(&dir, "Home/Kitchen.md"), both);
    assert!(app.s.conflicts.is_empty());
    assert!(!dir.path().join(&copy).exists());
    assert_eq!(remote.read(&copy), None);
    assert_eq!(app.nav, Nav::All);
}

fn clash(dir: &tempfile::TempDir, app: &mut App, remote: &MemoryRemote) {
    with_account(app, dir, remote);
    let theirs = super::tests::KITCHEN.replace("Pick a sample", "Pick a blue sample");
    remote.write("Home/Kitchen.md", theirs.as_bytes());
    put(
        dir.path(),
        "Home/Kitchen.md",
        &super::tests::KITCHEN.replace("Pick a sample", "Pick a green sample"),
        0,
    );
    watched(app, dir, "Home/Kitchen.md");
    sync(app);
    assert_eq!(app.s.conflicts.len(), 1);
    let _ = app.update(Message::Nav(Nav::Conflicts));
    let v = app.s.conflict.as_ref().expect("view");
    assert_eq!(v.picks.len(), 1);
}

#[test]
fn picking_the_other_devices_line_settles_the_clash() {
    let (dir, mut app) = app();
    let remote = MemoryRemote::new();
    clash(&dir, &mut app, &remote);
    let copy = app.s.conflicts[0].copy.clone().expect("copy");
    let _ = app.update(Message::Sync(SyncMsg::ConflictPick(0, true)));
    let want = super::tests::KITCHEN.replace("Pick a sample", "Pick a blue sample");
    assert_eq!(read(&dir, "Home/Kitchen.md"), want);
    assert!(app.s.conflicts.is_empty());
    assert_eq!(
        remote.read("Home/Kitchen.md").as_deref(),
        Some(want.as_str())
    );
    assert_eq!(remote.read(&copy), None);
    // The copy is in Recently deleted, not gone.
    assert!(
        app.vault()
            .trashed()
            .iter()
            .any(|t| t.body.contains("blue"))
    );
}

#[test]
fn editing_by_hand_keeps_both_lines_and_opens_the_markdown_view() {
    let (dir, mut app) = app();
    let remote = MemoryRemote::new();
    clash(&dir, &mut app, &remote);
    let _ = app.update(Message::Sync(SyncMsg::ConflictByHand));
    let text = read(&dir, "Home/Kitchen.md");
    assert!(
        text.contains("- [ ] Pick a green sample\n- [ ] Pick a blue sample\n"),
        "{text}"
    );
    assert_eq!(app.open_rel(), Some("Home/Kitchen.md"));
    assert!(app.source_mode());
    assert_eq!(app.nav, Nav::All);
}

#[test]
fn keeping_two_notes_leaves_the_copy_as_a_note() {
    let (dir, mut app) = app();
    let remote = MemoryRemote::new();
    clash(&dir, &mut app, &remote);
    let copy = app.s.conflicts[0].copy.clone().expect("copy");
    let _ = app.update(Message::Sync(SyncMsg::ConflictTwoNotes));
    assert!(app.s.conflicts.is_empty());
    assert!(read(&dir, &copy).contains("blue"));
    assert!(read(&dir, "Home/Kitchen.md").contains("green"));
    assert!(remote.read(&copy).is_some_and(|t| t.contains("blue")));
}

#[test]
fn a_note_deleted_elsewhere_and_edited_here_can_still_be_deleted() {
    let (dir, mut app) = app();
    let remote = MemoryRemote::new();
    with_account(&mut app, &dir, &remote);
    remote.remove("Garden/Plan.md");
    put(dir.path(), "Garden/Plan.md", "# Plan\n\nMore beds\n", 0);
    watched(&mut app, &dir, "Garden/Plan.md");
    sync(&mut app);
    assert_eq!(
        remote.read("Garden/Plan.md").as_deref(),
        Some("# Plan\n\nMore beds\n")
    );
    let _ = app.update(Message::Nav(Nav::Conflicts));
    assert!(app.s.conflict.as_ref().is_some_and(|v| v.is_deletion()));
    let _ = app.update(Message::Sync(SyncMsg::ConflictDelete));
    assert!(!dir.path().join("Garden/Plan.md").exists());
    assert_eq!(remote.read("Garden/Plan.md"), None);
    assert!(app.s.conflicts.is_empty());
}

#[test]
fn an_outside_change_while_typing_merges_into_the_editor() {
    let (dir, mut app) = app();
    type_text(&mut app, "Big ");
    put(dir.path(), "Home/Kitchen.md", KITCHEN_CHECKED, 0);
    app.save_now();
    let both = "---\npinned: true\n---\nBig # Kitchen\n\n- [x] Measure\n- [x] Pick a sample\n\n| A | B |\n| - | - |\n| 1 | 2 |\n";
    assert_eq!(read(&dir, "Home/Kitchen.md"), both);
    assert_eq!(app.open_body().as_deref(), Some(&both[21..]));
    assert_eq!(app.vault().len(), 3, "no conflict copy");
}

#[test]
fn the_account_form_reports_a_refused_sign_in() {
    let (_dir, mut app) = app();
    let _ = app.update(Message::Sync(SyncMsg::AccountConnect));
    assert!(
        !app.s.form_busy,
        "nothing to check without an address and user"
    );
    let _ = app.update(Message::Sync(SyncMsg::AccountUrl(
        "https://files.example.test/dav".into(),
    )));
    let _ = app.update(Message::Sync(SyncMsg::AccountUser("kit".into())));
    let _ = app.update(Message::Sync(SyncMsg::AccountConnect));
    assert!(app.s.form_busy);
    let _ = app.update(Message::Sync(SyncMsg::AccountChecked(Err(
        crate::syncing::Fail::SignIn,
    ))));
    assert!(!app.s.form_busy);
    assert_eq!(app.s.form_error, Some(crate::fl!("webdav-auth-failed")));
    assert!(app.account().is_none());

    // A certificate this computer does not trust is not an unreachable server.
    let refused =
        notes_sync::provider::Error::Offline("io: invalid peer certificate: UnknownIssuer".into());
    let _ = app.update(Message::Sync(SyncMsg::AccountConnect));
    let _ = app.update(Message::Sync(SyncMsg::AccountChecked(Err(
        crate::syncing::Fail::connecting(&refused),
    ))));
    assert_eq!(
        app.s.form_error.as_deref(),
        Some("This computer does not trust the server's certificate")
    );
}

#[test]
fn an_address_that_would_expose_the_password_is_refused_before_connecting() {
    let (_dir, mut app) = app();
    let _ = app.update(Message::Sync(SyncMsg::AccountUser("kit".into())));
    for (url, why) in [
        (
            "HTTP://files.example.test/dav",
            crate::fl!("webdav-insecure"),
        ),
        (
            "https://kit:hunter2@files.example.test/dav",
            crate::fl!("webdav-userinfo"),
        ),
    ] {
        let _ = app.update(Message::Sync(SyncMsg::AccountUrl(url.into())));
        let _ = app.update(Message::Sync(SyncMsg::AccountConnect));
        assert!(!app.s.form_busy, "{url}");
        assert_eq!(app.s.form_error, Some(why), "{url}");
    }
}

const SYNCED: [&str; 3] = ["Garden/Plan.md", "Home/Kitchen.md", "Home/Paint colors.md"];

pub(super) fn remove_all_notes(dir: &tempfile::TempDir) {
    for p in SYNCED {
        std::fs::remove_file(dir.path().join(p)).expect("remove");
    }
}

#[test]
fn removing_the_account_removes_its_sync_state() {
    let (dir, mut app) = app();
    let remote = MemoryRemote::new();
    with_account(&mut app, &dir, &remote);
    let db = app.account().expect("account").db_path();
    assert!(db.exists());
    let _ = app.update(Message::Sync(SyncMsg::AccountRemove));
    let seq = app.x.removing.as_ref().expect("pending").seq;
    let _ = app.update(Message::Sync(SyncMsg::AccountRemoveDue(seq)));
    assert!(!db.exists());
    // The folder is emptied, then the same account is connected again: it fills from the server
    // and deletes nothing there.
    remove_all_notes(&dir);
    with_account(&mut app, &dir, &remote);
    assert_eq!(remote.paths(), SYNCED);
    assert!(dir.path().join("Home/Kitchen.md").exists());
}

#[test]
fn each_folder_has_its_own_database() {
    let a = crate::syncing::Account {
        url: "https://files.example.test/dav/notes".into(),
        user: "kit".into(),
        vault: std::path::PathBuf::from("/vaults/one"),
    };
    let b = crate::syncing::Account {
        vault: std::path::PathBuf::from("/vaults/two"),
        ..a.clone()
    };
    assert_ne!(a.db_path(), b.db_path());
    assert_eq!(a.id(), b.id(), "one keyring entry for the account");
}

#[test]
fn a_run_that_would_delete_every_note_asks_and_keep_brings_them_back() {
    let (dir, mut app) = app();
    let remote = MemoryRemote::new();
    with_account(&mut app, &dir, &remote);
    remove_all_notes(&dir);
    sync(&mut app);
    assert_eq!(app.s.status, Some(Status::Paused));
    let asked = app.s.ask.clone().expect("a question");
    assert_eq!(asked.remote, SYNCED);
    assert!(sync_view::ask_dialog(&app).is_some());
    assert_eq!(remote.paths(), SYNCED);

    // "Not now" hides the question; the next run with the same deletions keeps it hidden.
    let _ = app.update(Message::Sync(SyncMsg::AskLater));
    let _ = app.update(Message::Sync(SyncMsg::Tick));
    assert!(sync_view::ask_dialog(&app).is_none());
    assert_eq!(app.s.status, Some(Status::Paused));

    let _ = app.update(Message::Sync(SyncMsg::DeletionsKeep));
    assert!(matches!(app.s.status, Some(Status::Synced(_))));
    assert_eq!(remote.paths(), SYNCED);
    assert!(dir.path().join("Garden/Plan.md").exists());
    assert!(sync_view::ask_dialog(&app).is_none());
}

#[test]
fn deletions_the_user_allows_go_through() {
    let (dir, mut app) = app();
    let remote = MemoryRemote::new();
    with_account(&mut app, &dir, &remote);
    remove_all_notes(&dir);
    sync(&mut app);
    assert!(app.s.ask.is_some());
    let _ = app.update(Message::Sync(SyncMsg::DeletionsAllow));
    assert!(matches!(app.s.status, Some(Status::Synced(_))));
    assert!(remote.paths().is_empty());
}

#[test]
fn a_plain_http_server_elsewhere_is_refused() {
    let (_dir, mut app) = app();
    app.s.form_url = "http://files.example.test/dav/notes".into();
    app.s.form_user = "kit".into();
    let _ = app.update(Message::Sync(SyncMsg::AccountConnect));
    assert_eq!(
        app.s.form_error.as_deref(),
        Some("Use an https:// address. Plain http:// sends the password unencrypted.")
    );
    assert!(!app.s.form_busy);
}

#[test]
fn a_server_that_went_back_asks_and_keep_both_loses_nothing() {
    let (dir, mut app) = app();
    let remote = MemoryRemote::new();
    with_account(&mut app, &dir, &remote);
    let backup = remote.snapshot();
    put(
        dir.path(),
        "Garden/Plan.md",
        "# Plan\n\nNorth bed, then the herbs\n",
        0,
    );
    sync(&mut app);
    remote.restore(&backup);
    sync(&mut app);
    assert_eq!(app.s.status, Some(Status::Paused));
    assert_eq!(app.s.stop, Some(crate::app::Stop::ServerChanged));
    assert!(sync_view::ask_dialog(&app).is_some());

    let _ = app.update(Message::Sync(SyncMsg::MergeOnly));
    assert!(matches!(app.s.status, Some(Status::Synced(_))));
    assert!(sync_view::ask_dialog(&app).is_none());
    assert_eq!(
        read(&dir, "Garden/Plan.md"),
        "# Plan\n\nNorth bed, then the herbs\n"
    );
    assert_eq!(
        remote.read("Garden/Plan.md").as_deref(),
        Some("# Plan\n\nNorth bed, then the herbs\n")
    );
    assert_eq!(app.s.conflicts.len(), 1);
    assert_eq!(app.s.conflicts[0].path, "Garden/Plan.md");
}

#[test]
fn a_folder_restored_here_asks_before_writing_over_the_server() {
    let (dir, mut app) = app();
    let remote = MemoryRemote::new();
    with_account(&mut app, &dir, &remote);
    let marker = std::fs::read(dir.path().join(".notes-sync")).expect("marker");
    let plan = read(&dir, "Garden/Plan.md");
    remote.write("Garden/Plan.md", b"# Plan\n\nFrom the phone\n");
    sync(&mut app);
    // The folder's backup comes back: the older note and the older marker.
    put(dir.path(), "Garden/Plan.md", &plan, 0);
    std::fs::write(dir.path().join(".notes-sync"), marker).expect("write");
    sync(&mut app);
    assert_eq!(app.s.stop, Some(crate::app::Stop::VaultRestored));
    assert_eq!(
        remote.read("Garden/Plan.md").as_deref(),
        Some("# Plan\n\nFrom the phone\n")
    );
    let _ = app.update(Message::Sync(SyncMsg::MergeOnly));
    assert!(matches!(app.s.status, Some(Status::Synced(_))));
    assert_eq!(read(&dir, "Garden/Plan.md"), "# Plan\n\nFrom the phone\n");
    assert_eq!(app.s.conflicts.len(), 1);
}

#[test]
fn undo_after_use_this_line_puts_the_conflict_back_as_it_was() {
    let (dir, mut app) = app();
    let remote = MemoryRemote::new();
    clash(&dir, &mut app, &remote);
    let copy = app.s.conflicts[0].copy.clone().expect("copy");
    let (mine, theirs) = (read(&dir, "Home/Kitchen.md"), read(&dir, &copy));
    let conflict = app.s.conflicts[0].clone();

    let _ = app.update(Message::Sync(SyncMsg::ConflictPick(0, true)));
    let n = app.x.picks.last().expect("an undo is offered").0;
    let _ = app.update(Message::Sync(SyncMsg::PickUndo(n)));

    assert_eq!(read(&dir, "Home/Kitchen.md"), mine);
    assert_eq!(read(&dir, &copy), theirs);
    assert_eq!(app.s.conflicts, vec![conflict]);
    assert_eq!(app.nav, Nav::Conflicts);
    assert_eq!(app.s.conflict.as_ref().expect("view").picks, vec![None]);
    assert!(app.vault().trashed().is_empty());
    assert_eq!(remote.read(&copy).as_deref(), Some(theirs.as_str()));
    assert_eq!(
        remote.read("Home/Kitchen.md").as_deref(),
        Some(mine.as_str())
    );
}

#[test]
fn undo_after_use_this_line_leaves_a_note_edited_since_alone() {
    let (dir, mut app) = app();
    let remote = MemoryRemote::new();
    clash(&dir, &mut app, &remote);
    let _ = app.update(Message::Sync(SyncMsg::ConflictPick(0, true)));
    let n = app.x.picks.last().expect("an undo is offered").0;
    put(dir.path(), "Home/Kitchen.md", "# Kitchen\n\nRewritten\n", 0);
    let _ = app.update(Message::Sync(SyncMsg::PickUndo(n)));
    assert_eq!(read(&dir, "Home/Kitchen.md"), "# Kitchen\n\nRewritten\n");
    assert!(app.s.conflicts.is_empty());
}

#[test]
fn a_refused_sign_in_is_tried_again_only_after_a_pause() {
    let (dir, mut app) = app();
    let remote = MemoryRemote::new();
    with_account(&mut app, &dir, &remote);
    remote.set_signed_out(true);
    sync(&mut app);
    assert_eq!(app.s.status, Some(Status::SignIn));

    // Every try with a wrong password counts against this computer on the server, so the
    // timer leaves it alone for a while.
    remote.set_signed_out(false);
    let _ = app.update(Message::Sync(SyncMsg::Tick));
    assert_eq!(app.s.status, Some(Status::SignIn));

    // The pause over, a stray refusal heals by itself.
    app.s.retry_at = Some(std::time::Instant::now());
    let _ = app.update(Message::Sync(SyncMsg::Tick));
    assert!(matches!(app.s.status, Some(Status::Synced(_))));
    assert_eq!(app.s.refused, 0);
}

#[test]
fn a_password_that_stays_refused_is_tried_a_few_times_then_left() {
    let (dir, mut app) = app();
    let remote = MemoryRemote::new();
    with_account(&mut app, &dir, &remote);
    remote.set_signed_out(true);
    sync(&mut app);
    let mut pauses = Vec::new();
    while let Some(at) = app.s.retry_at {
        let left = at.saturating_duration_since(std::time::Instant::now());
        pauses.push(left.as_secs().div_ceil(60));
        assert!(pauses.len() < 10, "more tries than a server allows");
        app.s.retry_at = Some(std::time::Instant::now());
        let _ = app.update(Message::Sync(SyncMsg::Tick));
        assert_eq!(app.s.status, Some(Status::SignIn));
    }
    assert_eq!(pauses, [1, 5, 30, 120]);
    remote.set_signed_out(false);
    let _ = app.update(Message::Sync(SyncMsg::Tick));
    assert_eq!(app.s.status, Some(Status::SignIn));
    sync(&mut app);
    assert!(matches!(app.s.status, Some(Status::Synced(_))));
}
