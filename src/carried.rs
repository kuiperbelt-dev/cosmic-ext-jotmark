//! What goes by the app id, under [`crate::APP_ID`] and under [`crate::OLD_APP_ID`]: the settings and the data folder
//! (with the sync records), a saved password, and a window of the earlier version that is still open.
//!
//! Folders with the package's name (drafts, unsaved text, the card cache) are the same for both.

use cosmic_ext_log::warning;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use cosmic_ext_new_id::{Carried, carry, home_folders};
use google_drive::secret;
use zbus::zvariant::Value;

static OLD_IN_USE: AtomicBool = AtomicBool::new(false);

/// The id the settings and the data folder go by in this run.
pub fn folder_id() -> &'static str {
    if OLD_IN_USE.load(Ordering::Relaxed) {
        crate::OLD_APP_ID
    } else {
        crate::APP_ID
    }
}

/// Uses the folders of the earlier version where they are.
pub fn use_old_folders() {
    OLD_IN_USE.store(true, Ordering::Relaxed);
}

/// Chooses the folders to read without copying anything: the earlier version's, while its settings have not been taken
/// over.
pub fn read_from_where_they_are() {
    let folders = home_folders(crate::OLD_APP_ID, crate::APP_ID);
    // The last one is the settings.
    if folders
        .last()
        .is_some_and(|f| f.old.is_dir() && !f.new.exists())
    {
        use_old_folders();
    }
}

/// Copies the folders of the earlier version. Call before anything reads or makes them. When that fails, this run uses
/// the old ones, so that no new folder stops a later start from trying again.
pub fn take_over() {
    if let Carried::Failed(e) = carry(&home_folders(crate::OLD_APP_ID, crate::APP_ID)) {
        warning!(
            "folders-not-carried",
            "The folders of the earlier version were not taken over: {:?}",
            e.kind()
        );
        use_old_folders();
    }
}

/// A window of the earlier version that is open. It writes the sync records and the notes, so nothing is copied from
/// under it and no second window syncs beside it.
pub struct OldWindow {
    bus: zbus::Connection,
    runtime: tokio::runtime::Runtime,
}

impl OldWindow {
    pub fn find() -> Option<OldWindow> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .ok()?;
        let bus = runtime.block_on(async {
            let bus = zbus::Connection::session().await.ok()?;
            let dbus = zbus::fdo::DBusProxy::new(&bus).await.ok()?;
            let name = crate::OLD_APP_ID.try_into().ok()?;
            dbus.name_has_owner(name).await.ok()?.then_some(bus)
        })?;
        Some(OldWindow { bus, runtime })
    }

    /// Brings it to the front, as a second start of the earlier version did.
    pub fn show(&self) {
        let token = std::env::var("XDG_ACTIVATION_TOKEN").ok();
        let data: HashMap<&str, Value<'_>> = token
            .iter()
            .map(|t| ("activation-token", Value::from(t.as_str())))
            .collect();
        let path = format!("/{}", crate::OLD_APP_ID.replace('.', "/"));
        let shown = self.runtime.block_on(self.bus.call_method(
            Some(crate::OLD_APP_ID),
            path.as_str(),
            Some("org.freedesktop.DbusActivation"),
            "Activate",
            &(data,),
        ));
        if shown.is_err() {
            warning!("window-silent", "The open window did not answer");
        }
    }
}

/// The password of `account`: saved by this version, else by the earlier one.
pub async fn load_password(account: &str) -> Result<Option<String>, String> {
    match secret::load(crate::APP_ID, account).await? {
        Some(password) => Ok(Some(password)),
        None => secret::load(crate::OLD_APP_ID, account).await,
    }
}

/// Forgets the password of `account`, under both ids.
pub async fn remove_password(account: &str) -> Result<(), String> {
    let new = secret::remove(crate::APP_ID, account).await;
    let old = secret::remove(crate::OLD_APP_ID, account).await;
    new.and(old)
}
