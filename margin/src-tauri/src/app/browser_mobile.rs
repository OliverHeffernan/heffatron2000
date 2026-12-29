//! Browser tabs on iOS. Tauri has no child webviews there, so pages open in a Safari
//! sheet rather than in a pane, and the phone never offers to drive pages for
//! `ht2 browser`. These commands keep the desktop's names so the frontend calls the same
//! ones; those that need a placed page fail.
use super::link::Link;
use margin_core::{cli::ipc::BrowserRequest, config::Binding};
use objc2::{msg_send, rc::Retained, runtime::AnyClass};
use objc2_foundation::{NSString, NSURL};
use objc2_ui_kit::UIViewController;
use serde_json::Value;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State, Url};

/// Safari's sheet, from SafariServices. Xcode links the app from a static library, which
/// cannot name frameworks of its own, so the framework is loaded when first needed.
fn safari_class() -> Option<&'static AnyClass> {
    static LOADED: std::sync::Once = std::sync::Once::new();
    LOADED.call_once(|| unsafe {
        libc::dlopen(
            c"/System/Library/Frameworks/SafariServices.framework/SafariServices".as_ptr(),
            libc::RTLD_NOW,
        );
    });
    AnyClass::get(c"SFSafariViewController")
}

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
/// Shows `url` in a Safari sheet over the app. A page on `device`'s localhost, such as a
/// dev server on that computer, loads through a portal to it; with no device, the primary
/// computer's.
#[tauri::command]
pub fn open_external(
    app: AppHandle,
    link: State<'_, Arc<Link>>,
    url: String,
    device: Option<String>,
) -> Result<(), String> {
    let url = Url::parse(url.trim()).map_err(|_| format!("{url} is not a web address."))?;
    // Safari's sheet stops the app on any other kind of address.
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Only web pages open in Safari.".into());
    }
    let url = link.through_portal(device.as_deref(), url)?.to_string();
    let class = safari_class().ok_or("Safari is not available on this device.")?;
    let window = app
        .get_webview_window("main")
        .ok_or("The main window is gone.")?;
    window
        .with_webview(move |webview| {
            // SAFETY: with_webview runs this on the main thread, where Tauri's view
            // controller lives for as long as the window.
            let host = unsafe { &*webview.view_controller().cast::<UIViewController>() };
            let Some(address) = NSURL::URLWithString(&NSString::from_str(&url)) else {
                return;
            };
            let safari: Option<Retained<UIViewController>> = unsafe {
                let allocated: objc2::rc::Allocated<UIViewController> = msg_send![class, alloc];
                msg_send![allocated, initWithURL: &*address]
            };
            if let Some(safari) = safari {
                host.presentViewController_animated_completion(&safari, true, None);
            }
        })
        .map_err(|e| e.to_string())
}
