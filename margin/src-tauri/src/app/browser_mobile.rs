//! Browser tabs on iOS. Tauri has no child webviews there, so pages open in a Safari
//! sheet rather than in a pane, and the phone never offers to drive pages for
//! `ht2 browser`. These commands keep the desktop's names so the frontend calls the same
//! ones; those that need a placed page fail.
use margin_core::{cli::ipc::BrowserRequest, config::Binding};
use serde_json::Value;
use tauri::AppHandle;

const NO_PAGES: &str = "Browser tabs open in Safari on this device.";

pub fn set_keymap(_keymap: &[Binding]) {}

pub async fn handle(_app: AppHandle, _request: BrowserRequest) -> Result<Value, String> {
    Err(NO_PAGES.into())
}

#[tauri::command]
pub fn browser_open() -> Result<(), String> {
    Err(NO_PAGES.into())
}
#[tauri::command]
pub fn browser_place() {}
#[tauri::command]
pub fn browser_navigate() -> Result<(), String> {
    Err(NO_PAGES.into())
}
#[tauri::command]
pub fn browser_history() -> Result<(), String> {
    Err(NO_PAGES.into())
}
#[tauri::command]
pub fn browser_focus() {}
#[tauri::command]
pub fn browser_script() -> Result<String, String> {
    Err(NO_PAGES.into())
}
#[tauri::command]
pub fn browser_zoom() {}
#[tauri::command]
pub fn browser_close() {}
#[tauri::command]
pub fn browser_snapshot() -> Result<String, String> {
    Err(NO_PAGES.into())
}
#[tauri::command]
pub fn open_external() -> Result<(), String> {
    Err(NO_PAGES.into())
}
