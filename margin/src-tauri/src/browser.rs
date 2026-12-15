//! Browser tabs: each is a native webview inside the main window, placed over its pane.
//! The frontend owns where it is and whether it shows; this module only follows orders
//! and reports the page's address, title and loading back as `margin://browser` events.
//! Pages are remote origins, so no capability grants them the app's IPC.

use serde::Serialize;
#[cfg(not(target_os = "macos"))]
use tauri::Rect;
use tauri::{
    webview::{PageLoadEvent, WebviewBuilder},
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Url, WebviewUrl,
};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct BrowserEvent {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    loading: Option<bool>,
}

fn label(id: &str) -> Result<String, String> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("A browser tab's ID must be letters, digits and dashes.".into());
    }
    Ok(format!("browser-{id}"))
}

/// Only web pages: no file:, javascript: or app-internal schemes.
fn page(url: &str) -> Result<Url, String> {
    let parsed = Url::parse(url).map_err(|e| format!("{url} is not an address: {e}"))?;
    match parsed.scheme() {
        "http" | "https" => Ok(parsed),
        other => Err(format!(
            "Browser tabs open http and https pages, not {other}:"
        )),
    }
}

/// On macOS each page sits in a container view the size of its pane, and the container is
/// what moves. WebKit docks a page's Web Inspector inside the page's parent view, so with
/// the window as the parent, Inspect Element took over the whole window; in a container,
/// it stays in the pane.
#[cfg(target_os = "macos")]
mod native {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSAutoresizingMaskOptions, NSView};
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    use std::ffi::c_void;

    /// The page's view, from Tauri's pointer to its WKWebView.
    unsafe fn page<'a>(pointer: *mut c_void) -> &'a NSView {
        &*(pointer as *const NSView)
    }

    /// Moves the page into a new container in the window's content view, filling it.
    pub unsafe fn contain(pointer: *mut c_void) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let page = page(pointer);
        let Some(parent) = page.superview() else {
            return;
        };
        let frame = page.frame();
        let container = NSView::initWithFrame(mtm.alloc(), frame);
        container.setAutoresizesSubviews(true);
        parent.addSubview(&container);
        page.removeFromSuperview();
        container.addSubview(page);
        page.setFrame(container.bounds());
        page.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
    }

    /// Places the page's container at `x`, `y` (from the window's top left), or hides it.
    pub unsafe fn place(
        pointer: *mut c_void,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        visible: bool,
    ) {
        let Some(container) = page(pointer).superview() else {
            return;
        };
        let Some(parent) = container.superview() else {
            return;
        };
        container.setHidden(!visible);
        if !visible {
            return;
        }
        // AppKit measures from the bottom left unless the view is flipped.
        let top = if parent.isFlipped() {
            y
        } else {
            parent.frame().size.height - y - height
        };
        container.setFrame(NSRect::new(
            NSPoint::new(x, top),
            NSSize::new(width, height),
        ));
    }

    /// Takes the page's container out of the window, with the page in it.
    pub unsafe fn remove(pointer: *mut c_void) {
        if let Some(container) = page(pointer).superview() {
            container.removeFromSuperview();
        }
    }
}

/// Places tab `id`'s page, through its container on macOS.
fn arrange(
    view: &tauri::Webview,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    visible: bool,
) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let (width, height) = (width.max(1.0), height.max(1.0));
        view.with_webview(move |platform| unsafe {
            native::place(platform.inner(), x, y, width, height, visible)
        })
        .map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        if !visible {
            return view.hide().map_err(|e| e.to_string());
        }
        view.set_bounds(bounds(x, y, width, height))
            .map_err(|e| e.to_string())?;
        view.show().map_err(|e| e.to_string())
    }
}

fn webview(app: &AppHandle, id: &str) -> Result<tauri::Webview, String> {
    app.get_webview(&label(id)?)
        .ok_or_else(|| "That browser tab is not open.".to_string())
}

#[cfg(not(target_os = "macos"))]
fn bounds(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        position: LogicalPosition::new(x, y).into(),
        size: LogicalSize::new(width.max(1.0), height.max(1.0)).into(),
    }
}

/// Opens tab `id` on `url` at the given place in the window, or moves it there if open.
/// Async so it runs off the window's thread: on Windows, creating a webview from a
/// synchronous command deadlocks, as WebView2 waits on the message loop it is blocking.
#[tauri::command(async)]
pub fn browser_open(
    app: AppHandle,
    id: String,
    url: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Result<(), String> {
    if let Ok(existing) = webview(&app, &id) {
        return arrange(&existing, x, y, width, height, true);
    }
    let window = app
        .get_window("main")
        .ok_or_else(|| "The main window is gone.".to_string())?;
    let (loads, titles) = (app.clone(), app.clone());
    let (load_id, title_id) = (id.clone(), id.clone());
    let builder = WebviewBuilder::new(label(&id)?, WebviewUrl::External(page(&url)?))
        .on_page_load(move |_, payload| {
            let _ = loads.emit(
                "margin://browser",
                BrowserEvent {
                    id: load_id.clone(),
                    url: Some(payload.url().to_string()),
                    title: None,
                    loading: Some(matches!(payload.event(), PageLoadEvent::Started)),
                },
            );
        })
        .on_document_title_changed(move |_, title| {
            let _ = titles.emit(
                "margin://browser",
                BrowserEvent {
                    id: title_id.clone(),
                    url: None,
                    title: Some(title),
                    loading: None,
                },
            );
        });
    let view = window
        .add_child(
            builder,
            LogicalPosition::new(x, y),
            LogicalSize::new(width.max(1.0), height.max(1.0)),
        )
        .map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    view.with_webview(|platform| unsafe { native::contain(platform.inner()) })
        .map_err(|e| e.to_string())?;
    arrange(&view, x, y, width, height, true)
}

/// Moves tab `id` to the given place, or hides it.
#[tauri::command]
pub fn browser_place(
    app: AppHandle,
    id: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    visible: bool,
) -> Result<(), String> {
    arrange(&webview(&app, &id)?, x, y, width, height, visible)
}

#[tauri::command]
pub fn browser_navigate(app: AppHandle, id: String, url: String) -> Result<(), String> {
    webview(&app, &id)?
        .navigate(page(&url)?)
        .map_err(|e| e.to_string())
}

/// Back, forward or reload, run in the page itself.
#[tauri::command]
pub fn browser_history(app: AppHandle, id: String, action: String) -> Result<(), String> {
    let script = match action.as_str() {
        "back" => "history.back()",
        "forward" => "history.forward()",
        "reload" => "location.reload()",
        _ => return Err(format!("Unknown browser action {action}.")),
    };
    webview(&app, &id)?.eval(script).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn browser_focus(app: AppHandle, id: String) -> Result<(), String> {
    webview(&app, &id)?.set_focus().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn browser_close(app: AppHandle, id: String) -> Result<(), String> {
    match webview(&app, &id) {
        Ok(view) => {
            #[cfg(target_os = "macos")]
            let _ = view.with_webview(|platform| unsafe { native::remove(platform.inner()) });
            view.close().map_err(|e| e.to_string())
        }
        Err(_) => Ok(()),
    }
}

/// Opens an http or https page in the user's own browser.
#[tauri::command]
pub fn open_external(url: String) -> Result<(), String> {
    let url = page(&url)?;
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(target_os = "linux")]
    let mut command = std::process::Command::new("xdg-open");
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", ""]);
        c
    };
    command
        .arg(url.as_str())
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}
