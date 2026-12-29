//! In-app updates from the latest GitHub release (`plugins.updater` in
//! tauri.conf.json). Development builds never check.
use super::link::Link;
use ht2_client::{model::AppState, protocol::Call};
use serde::Serialize;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};

/// The update found by the last check, kept until it is installed.
#[derive(Default)]
pub struct Pending(Mutex<Option<Update>>);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Available {
    version: String,
    current_version: String,
}

#[tauri::command]
pub async fn check_for_update(
    app: AppHandle,
    pending: State<'_, Pending>,
) -> Result<Option<Available>, String> {
    if cfg!(debug_assertions) {
        return Ok(None);
    }
    let update = app
        .updater()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| e.to_string())?;
    let available = update.as_ref().map(|update| Available {
        version: update.version.clone(),
        current_version: update.current_version.clone(),
    });
    *pending.0.lock().unwrap() = update;
    Ok(available)
}

/// Downloads and verifies the pending update, asks before stopping any active
/// turn, then installs it and restarts. Returns false when the user declines.
#[tauri::command]
pub async fn install_update(app: AppHandle, pending: State<'_, Pending>) -> Result<bool, String> {
    let update = pending
        .0
        .lock()
        .unwrap()
        .clone()
        .ok_or("No update is waiting. Check for updates again.")?;
    // `download` checks the signature before returning the bytes.
    let bytes = update
        .download(|_, _| {}, || {})
        .await
        .map_err(|e| e.to_string())?;
    let link = app.state::<Arc<Link>>().inner().clone();
    let active = link.call::<AppState>(Call::State).await.is_ok_and(|state| {
        state
            .tasks
            .iter()
            .any(|task| ["running", "needsApproval"].contains(&task.status.as_str()))
    });
    if active
        && rfd::AsyncMessageDialog::new()
            .set_title("Stop active tasks and update?")
            .set_description("Updating restarts heffatron2000 and stops the agent CLI processes. Local changes and conversations are kept, but active turns are not automatically replayed.")
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            .await
            != rfd::MessageDialogResult::Yes
    {
        return Ok(false);
    }
    // Stop the daemon first, so the new version starts its own, and because on Windows
    // `install` starts the installer and exits.
    stop_daemon(&link).await;
    let installed = update.install(bytes);
    // This window starts a daemon as soon as it loses its own, which ran the old version
    // until it was replaced; stopping it again lets the new version start its own.
    stop_daemon(&link).await;
    if let Err(error) = installed {
        // The agents are already stopped, so restart the current version cleanly.
        rfd::AsyncMessageDialog::new()
            .set_title("Could not install the update")
            .set_description(format!(
                "{error}\n\nheffatron2000 will restart on its current version."
            ))
            .show()
            .await;
    }
    app.restart();
}

/// Stops this computer's daemon and waits until it has closed.
async fn stop_daemon(link: &Link) {
    if let Ok(client) = link.client().await {
        if client.call(Call::Shutdown).await.is_ok() {
            client.closed().await;
        }
    }
}
