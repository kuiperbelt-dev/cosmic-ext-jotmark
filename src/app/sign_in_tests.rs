//! A refused sign-in and the new password, against the stand-in WebDAV server on this computer.

use std::fs;
use std::time::SystemTime;

use cosmic::Application;

use super::tests::{app, put};
use super::*;
use crate::syncing::Status;

#[path = "../../crates/notes-sync/tests/davserver/mod.rs"]
mod davserver;
use davserver::DavServer;

const NOTES: [&str; 3] = ["Garden/Plan.md", "Home/Kitchen.md", "Home/Paint colors.md"];

struct Rig {
    dir: tempfile::TempDir,
    served: tempfile::TempDir,
    server: DavServer,
    app: App,
}

/// An account that has synced, whose app password was then changed on the server.
fn refused() -> Rig {
    let (dir, mut app) = app();
    let served = tempfile::tempdir().expect("tempdir");
    let server = DavServer::start(served.path(), "kit", "old-pass");
    app.s.inline = true;
    app.config.sync_url = server.url();
    app.config.sync_user = "kit".into();
    app.config.sync_vault = dir.path().to_string_lossy().into_owned();
    let provider = app.account().expect("account").provider("old-pass");
    let _ = app.sync_with(Box::new(provider));
    assert!(matches!(app.s.status, Some(Status::Synced(_))));
    server.set_password("kit", "new-pass");
    send(&mut app, SyncMsg::Now);
    assert_eq!(app.s.status, Some(Status::SignIn));
    Rig {
        dir,
        served,
        server,
        app,
    }
}

fn send(app: &mut App, m: SyncMsg) {
    let _ = app.update(Message::Sync(m));
}

fn enter(app: &mut App, password: &str) {
    send(app, SyncMsg::SignInShow);
    send(app, SyncMsg::SignInPassword(password.into()));
    send(app, SyncMsg::SignInSubmit);
}

fn written(root: &std::path::Path) -> Vec<SystemTime> {
    NOTES
        .iter()
        .map(|n| {
            fs::metadata(root.join(n))
                .and_then(|m| m.modified())
                .expect(n)
        })
        .collect()
}

#[test]
fn the_new_password_is_saved_and_nothing_is_copied_again_or_deleted() {
    let mut r = refused();
    let db = r.app.account().expect("account").db_path();
    let (here, there) = (written(r.dir.path()), written(r.served.path()));
    // Written while signed out: this one, and only this one, goes up.
    put(r.dir.path(), "New.md", "# New\n", 0);

    enter(&mut r.app, "new-pass");

    assert!(r.app.s.sign_in.is_none(), "the dialog is gone");
    assert!(matches!(r.app.s.status, Some(Status::Synced(_))));
    let id = r.app.account().expect("account").id();
    assert_eq!(r.app.x.stored, vec![(id, "new-pass".to_string())]);
    assert_eq!(r.app.account().expect("account").db_path(), db);
    assert_eq!(written(r.dir.path()), here);
    assert_eq!(written(r.served.path()), there);
    assert_eq!(
        fs::read_to_string(r.served.path().join("New.md")).expect("sent"),
        "# New\n"
    );
    assert!(r.app.s.conflicts.is_empty() && r.app.s.ask.is_none());
    assert!(!r.dir.path().join(".trash").exists());
    assert!(!r.served.path().join(".notes-trash").exists());
}

#[test]
fn a_wrong_password_says_so_and_changes_nothing() {
    let mut r = refused();
    let url = r.app.config.sync_url.clone();

    enter(&mut r.app, "guess");

    let s = r.app.s.sign_in.as_ref().expect("the dialog stays");
    assert_eq!(s.error, Some(crate::fl!("webdav-auth-failed")));
    assert!(!s.busy);
    assert!(r.app.x.stored.is_empty());
    assert_eq!(r.app.config.sync_url, url);
    assert_eq!(r.app.s.status, Some(Status::SignIn));

    // The right one, typed into the same dialog, still works.
    send(&mut r.app, SyncMsg::SignInPassword("new-pass".into()));
    send(&mut r.app, SyncMsg::SignInSubmit);
    assert!(matches!(r.app.s.status, Some(Status::Synced(_))));
}

#[test]
fn an_unreachable_server_is_not_called_a_wrong_password() {
    let mut r = refused();
    r.server.set_offline(true);
    enter(&mut r.app, "new-pass");
    let s = r.app.s.sign_in.as_ref().expect("the dialog stays");
    assert_eq!(s.error, Some(crate::fl!("webdav-unreachable")));
    assert!(r.app.x.stored.is_empty());
}

#[test]
fn an_empty_password_is_not_tried() {
    let mut r = refused();
    let before = r.server.requests.load(std::sync::atomic::Ordering::SeqCst);
    enter(&mut r.app, "");
    assert_eq!(
        r.server.requests.load(std::sync::atomic::Ordering::SeqCst),
        before
    );
    assert!(r.app.s.sign_in.is_some());
}

#[test]
fn escape_closes_the_dialog_and_the_typed_password_goes_with_it() {
    let mut r = refused();
    send(&mut r.app, SyncMsg::SignInShow);
    send(&mut r.app, SyncMsg::SignInPassword("new-pass".into()));
    assert!(crate::sync_view::sign_in_dialog(&r.app).is_some());
    let _ = r.app.escape();
    assert!(crate::sync_view::sign_in_dialog(&r.app).is_none());
    send(&mut r.app, SyncMsg::SignInShow);
    assert_eq!(r.app.s.sign_in.as_ref().expect("dialog").password, "");
}

#[test]
fn a_password_the_keyring_no_longer_holds_is_entered_the_same_way() {
    let (dir, mut app) = app();
    let served = tempfile::tempdir().expect("tempdir");
    let server = DavServer::start(served.path(), "kit", "new-pass");
    app.s.inline = true;
    app.config.sync_url = server.url();
    app.config.sync_user = "kit".into();
    app.config.sync_vault = dir.path().to_string_lossy().into_owned();
    send(&mut app, SyncMsg::PasswordLoaded(None));
    assert_eq!(app.s.status, Some(Status::SignIn));
    enter(&mut app, "new-pass");
    assert!(matches!(app.s.status, Some(Status::Synced(_))));
    assert!(served.path().join("Home/Kitchen.md").exists());
}
