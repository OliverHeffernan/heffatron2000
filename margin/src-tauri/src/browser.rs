//! Browser tabs: each is a native webview inside the main window, placed over its pane.
//! The frontend owns where it is and whether it shows; this module only follows orders
//! and reports the page's address, title and loading back as `margin://browser` events.
//! Pages are remote origins, so no capability grants them the app's IPC. `ht2 browser`
//! reads and drives them from here, through scripts whose results come back natively.

use crate::{link::Link, page};
use base64::Engine;
use margin_core::{app_actions::browser_tabs, cli::ipc::BrowserRequest};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
use tauri::Rect;
use tauri::{
    webview::{NewWindowResponse, PageLoadEvent, WebviewBuilder},
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Url, WebviewUrl,
};

/// Where a page goes in the window, in logical pixels.
#[derive(serde::Deserialize)]
pub struct Place {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

/// An open tab's page as its events last described it.
struct Page {
    id: String,
    url: String,
    title: String,
    /// Loads started and finished, so a command can wait for the one it caused.
    started: u64,
    finished: u64,
}

/// Open pages in the order they opened, and the tab `ht2 browser` last opened or used.
struct Pages {
    open: Vec<Page>,
    last: Option<String>,
}

static PAGES: Mutex<Pages> = Mutex::new(Pages {
    open: Vec::new(),
    last: None,
});

fn with_page(id: &str, change: impl FnOnce(&mut Page)) {
    if let Some(page) = PAGES.lock().unwrap().open.iter_mut().find(|p| p.id == id) {
        change(page);
    }
}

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
    /// A page the tab asked to open in a new tab.
    #[serde(skip_serializing_if = "Option::is_none")]
    opened: Option<String>,
    /// The page's icon as a data URL, which the app's own pages may show; empty when the
    /// page has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
}

/// Finds the page's icon and reads it as a data URL: the icons it links, smallest that
/// is at least 32 pixels first, then /favicon.ico. The page reads them, so they come with
/// its own cookies and origin.
const FAVICON: &str = r#"
const size = (link) => {
  if (/svg/i.test(link.type) || /\.svg([?#]|$)/i.test(link.href) || /any/i.test(link.sizes.value)) return 1000;
  const sides = [...link.sizes.value.matchAll(/(\d+)x(\d+)/gi)].map((m) => Number(m[1]));
  return sides.length ? Math.max(...sides) : 16;
};
const links = [...document.querySelectorAll("link[rel][href]")]
  .filter((link) => /(^|\s)icon(\s|$)/i.test(link.rel))
  .sort((a, b) => {
    const [x, y] = [size(a), size(b)];
    return (x < 32) - (y < 32) || (x < 32 ? y - x : x - y);
  })
  .map((link) => link.href);
if (/^https?:$/.test(location.protocol)) links.push(new URL("/favicon.ico", location.origin).href);
for (const href of links) {
  try {
    const response = await fetch(href, { credentials: "include" });
    if (!response.ok) continue;
    let blob = await response.blob();
    if (!blob.size || blob.size > 512 * 1024) continue;
    if (!blob.type.startsWith("image/")) {
      if (!/\.ico([?#]|$)/i.test(href)) continue;
      blob = new Blob([blob], { type: "image/x-icon" });
    }
    return await new Promise((done, fail) => {
      const reader = new FileReader();
      reader.onload = () => done(reader.result);
      reader.onerror = () => fail(reader.error);
      reader.readAsDataURL(blob);
    });
  } catch {}
}
return "";
"#;

/// Reads the icon of tab `id`'s page once it has loaded, and reports it.
fn report_icon(app: AppHandle, id: String) {
    tauri::async_runtime::spawn(async move {
        let Ok(view) = webview(&app, &id) else { return };
        let Ok(Value::String(icon)) = run(&view, FAVICON, false).await else {
            return;
        };
        let _ = app.emit(
            "margin://browser",
            BrowserEvent {
                id,
                url: None,
                title: None,
                loading: None,
                opened: None,
                icon: Some(icon),
            },
        );
    });
}

/// Run in every frame of every page: Cmd+click (Ctrl+click elsewhere) and middle-click on
/// a link ask for a new window, as a browser's own pages would, which the tab's new-window
/// handler turns into a new tab.
const NEW_TAB_CLICKS: &str = r#"(() => {
  const modifier = navigator.platform.startsWith("Mac") ? "metaKey" : "ctrlKey";
  const linkOf = (event) => {
    for (const node of event.composedPath()) {
      if (!(node instanceof Element) || !node.matches("a[href], area[href]")) continue;
      const href = typeof node.href === "string" ? node.href : node.href.baseVal;
      try {
        const url = new URL(href, document.baseURI);
        return /^(https?|file):$/.test(url.protocol) ? url.href : null;
      } catch {
        return null;
      }
    }
    return null;
  };
  const open = (event) => {
    const url = linkOf(event);
    if (!url) return;
    event.preventDefault();
    window.open(url, "_blank", "noopener");
  };
  window.addEventListener("click", (event) => {
    if (event.button === 0 && event[modifier]) open(event);
  }, true);
  window.addEventListener("auxclick", (event) => {
    if (event.button === 1) open(event);
  }, true);
  // No autoscroll from a middle press on a link.
  window.addEventListener("mousedown", (event) => {
    if (event.button === 1 && linkOf(event)) event.preventDefault();
  }, true);
})();"#;

/// The keymap from the last config that loaded, for keys a focused page takes before the
/// window's own key listener can see them.
static KEYMAP: Mutex<Vec<margin_core::config::Binding>> = Mutex::new(Vec::new());

pub fn set_keymap(keymap: &[margin_core::config::Binding]) {
    *KEYMAP.lock().unwrap() = keymap.to_vec();
}

#[derive(Clone, Serialize)]
struct PageKey {
    id: String,
    name: String,
    repeat: bool,
}

/// Hands the key `name`, pressed in tab `id`'s page, to the window's keymap when it is a
/// shortcut there; true when the page must not get it. Focus goes back to the window, so
/// the rest of a chord is typed there.
fn page_key(app: &AppHandle, id: &str, name: &str, repeat: bool) -> bool {
    if !margin_core::config::page_shortcut(&KEYMAP.lock().unwrap(), name) {
        return false;
    }
    if let Some(main) = app.get_webview("main") {
        let _ = main.set_focus();
    }
    let _ = app.emit(
        "margin://browser-key",
        PageKey {
            id: id.into(),
            name: name.into(),
            repeat,
        },
    );
    true
}

/// Each open page's WKWebView, by its tab's ID, to tell which page has the keyboard.
#[cfg(target_os = "macos")]
static VIEWS: Mutex<Vec<(usize, String)>> = Mutex::new(Vec::new());

/// Watches the window's key presses for ones a page has the keyboard for, and clicks
/// that give a page the keyboard.
#[cfg(target_os = "macos")]
pub fn watch_keys(app: AppHandle) {
    use objc2::{runtime::AnyObject, MainThreadMarker, Message};
    use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags, NSView};
    use std::ptr::NonNull;

    // The named keys, by macOS key code.
    const NAMED: &[(u16, &str)] = &[
        (53, "Esc"),
        (36, "CR"),
        (76, "CR"),
        (48, "Tab"),
        (49, "Space"),
        (51, "BS"),
        (117, "Del"),
        (126, "Up"),
        (125, "Down"),
        (123, "Left"),
        (124, "Right"),
        (115, "Home"),
        (119, "End"),
        (116, "PageUp"),
        (121, "PageDown"),
        (122, "F1"),
        (120, "F2"),
        (99, "F3"),
        (118, "F4"),
        (96, "F5"),
        (97, "F6"),
        (98, "F7"),
        (100, "F8"),
        (101, "F9"),
        (109, "F10"),
        (103, "F11"),
        (111, "F12"),
    ];
    let clicks = app.clone();
    /// The tab whose page `view` is part of.
    fn page_of(mut view: Option<objc2::rc::Retained<NSView>>) -> Option<String> {
        loop {
            let current = view?;
            let pointer = &*current as *const NSView as usize;
            if let Some((_, id)) = VIEWS.lock().unwrap().iter().find(|(p, _)| *p == pointer) {
                return Some(id.clone());
            }
            // SAFETY: on the main thread, where views live.
            view = unsafe { current.superview() };
        }
    }
    let pressed = move |event: &NSEvent| -> Option<bool> {
        let mtm = MainThreadMarker::new()?;
        let responder = event.window(mtm)?.firstResponder()?;
        let responder: &AnyObject = &responder;
        let id = page_of(responder.downcast_ref::<NSView>().map(|v| v.retain()))?;
        let flags = event.modifierFlags();
        let modifiers = [
            flags.contains(NSEventModifierFlags::Control),
            flags.contains(NSEventModifierFlags::Option),
            flags.contains(NSEventModifierFlags::Command),
            flags.contains(NSEventModifierFlags::Shift),
        ];
        let named = NAMED.iter().find(|(code, _)| *code == event.keyCode());
        let text = event
            .charactersIgnoringModifiers()
            .map(|text| text.to_string())
            .unwrap_or_default();
        let name = margin_core::config::key_name(named.map(|(_, n)| *n), &text, modifiers)?;
        Some(page_key(&app, &id, &name, event.isARepeat()))
    };
    let block = block2::RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit passes a valid event.
        if pressed(unsafe { event.as_ref() }) == Some(true) {
            std::ptr::null_mut()
        } else {
            event.as_ptr()
        }
    });
    // SAFETY: the block returns the event, or null to swallow it, as AppKit expects.
    let monitor = unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &block)
    };
    // The monitor lasts as long as the app.
    std::mem::forget(monitor);

    // A click in a page gives it the keyboard without the window's own page hearing of
    // it, so the window is told which page it was.
    let clicked = move |event: &NSEvent| -> Option<String> {
        let mtm = MainThreadMarker::new()?;
        let content = event.window(mtm)?.contentView()?;
        // hitTest takes a point in the view's superview, which for the window's frame
        // view is the window itself.
        let frame = unsafe { content.superview() }.unwrap_or(content);
        page_of(frame.hitTest(event.locationInWindow()))
    };
    let block = block2::RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit passes a valid event.
        if let Some(id) = clicked(unsafe { event.as_ref() }) {
            let _ = clicks.emit("margin://browser-focus", id);
        }
        event.as_ptr()
    });
    let mask =
        NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown | NSEventMask::OtherMouseDown;
    // SAFETY: the block returns the event unchanged, as AppKit expects.
    let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &block) };
    std::mem::forget(monitor);
}

/// WebView2 hands a page's shortcut keys (Ctrl, Alt, Escape, function keys) to its
/// accelerator handler before the page; this sends bound ones to the window instead. It
/// also tells the window when the page gets the keyboard, as when it is clicked.
#[cfg(target_os = "windows")]
fn watch_page_keys(view: &tauri::Webview, app: AppHandle, id: String) -> Result<(), String> {
    use ::windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
    use webview2_com::{
        AcceleratorKeyPressedEventHandler, FocusChangedEventHandler,
        Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
            COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN, COREWEBVIEW2_PHYSICAL_KEY_STATUS,
        },
    };
    /// What a virtual key types, without and with Shift, on a US layout.
    fn typed(key: u32, shift: bool) -> Option<String> {
        let pair = match key {
            0x41..=0x5A => {
                let c = char::from(key as u8);
                return Some(if shift { c } else { c.to_ascii_lowercase() }.to_string());
            }
            0x30..=0x39 => {
                let c = char::from(key as u8);
                (
                    c,
                    b")!@#$%^&*("
                        .get(key as usize - 0x30)
                        .map(|b| char::from(*b))?,
                )
            }
            0xBA => (';', ':'),
            0xBB => ('=', '+'),
            0xBC => (',', '<'),
            0xBD => ('-', '_'),
            0xBE => ('.', '>'),
            0xBF => ('/', '?'),
            0xC0 => ('`', '~'),
            0xDB => ('[', '{'),
            0xDC => ('\\', '|'),
            0xDD => (']', '}'),
            0xDE => ('\'', '"'),
            _ => return None,
        };
        Some(if shift { pair.1 } else { pair.0 }.to_string())
    }
    fn named(key: u32) -> Option<String> {
        Some(match key {
            0x1B => "Esc".into(),
            0x0D => "CR".into(),
            0x09 => "Tab".into(),
            0x20 => "Space".into(),
            0x08 => "BS".into(),
            0x2E => "Del".into(),
            0x26 => "Up".into(),
            0x28 => "Down".into(),
            0x25 => "Left".into(),
            0x27 => "Right".into(),
            0x24 => "Home".into(),
            0x23 => "End".into(),
            0x21 => "PageUp".into(),
            0x22 => "PageDown".into(),
            0x70..=0x7B => format!("F{}", key - 0x6F),
            _ => return None,
        })
    }
    let (focus_app, focus_id) = (app.clone(), id.clone());
    view.with_webview(move |platform| {
        let focused = FocusChangedEventHandler::create(Box::new(move |_, _| {
            let _ = focus_app.emit("margin://browser-focus", focus_id.clone());
            Ok(())
        }));
        let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
            let mut key = 0u32;
            let mut status = COREWEBVIEW2_PHYSICAL_KEY_STATUS::default();
            unsafe {
                args.KeyEventKind(&mut kind)?;
                args.VirtualKey(&mut key)?;
                args.PhysicalKeyStatus(&mut status)?;
            }
            if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
            {
                return Ok(());
            }
            // SAFETY: GetKeyState only reads the thread's keyboard state.
            let down = |key: i32| unsafe { GetKeyState(key) } < 0;
            let modifiers = [down(0x11), down(0x12), down(0x5B) || down(0x5C), down(0x10)];
            let name = match named(key) {
                Some(name) => margin_core::config::key_name(Some(&name), "", modifiers),
                None => typed(key, modifiers[3])
                    .and_then(|text| margin_core::config::key_name(None, &text, modifiers)),
            };
            if let Some(name) = name {
                if page_key(&app, &id, &name, status.WasKeyDown.as_bool()) {
                    unsafe { args.SetHandled(true)? };
                }
            }
            Ok(())
        }));
        let mut token = 0i64;
        // SAFETY: the controller is the page's own, on its thread.
        let _ = unsafe {
            platform
                .controller()
                .add_AcceleratorKeyPressed(&handler, &mut token)
        };
        // SAFETY: as above.
        let _ = unsafe { platform.controller().add_GotFocus(&focused, &mut token) };
    })
    .map_err(|e| e.to_string())
}

fn label(id: &str) -> Result<String, String> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("A browser tab's ID must be letters, digits and dashes.".into());
    }
    Ok(format!("browser-{id}"))
}

/// Web pages and local files, given as file:// URLs or paths (`~/` included): no
/// javascript:, data: or app-internal schemes.
fn page(url: &str) -> Result<Url, String> {
    let home = margin_core::paths::home().unwrap_or_default();
    let url = match margin_core::paths::local_page(url, &home) {
        Some(file) => file?,
        None => url.to_string(),
    };
    let parsed = Url::parse(&url).map_err(|e| format!("{url} is not an address: {e}"))?;
    match parsed.scheme() {
        "http" | "https" | "file" => Ok(parsed),
        other => Err(format!(
            "Browser tabs open http and https pages and local files, not {other}:"
        )),
    }
}

/// [`page`], through a portal when the window shows another computer's `localhost`.
fn shown_page(app: &AppHandle, url: &str) -> Result<Url, String> {
    app.state::<Arc<Link>>().through_portal(page(url)?)
}

/// On Linux, Tauri packs each page into the window's vertical box below the app's own
/// webview, where it cannot be placed: pages showed under the app instead of in their
/// panes. So the app's webview goes into an overlay whose top layer is a fixed layout,
/// and each page moves into that layer, where it is placed like on other systems.
#[cfg(target_os = "linux")]
mod layer {
    use gtk::prelude::*;

    /// Moves `page` from the window's box into the layer above the app, making the
    /// layer the first time.
    pub fn contain(page: gtk::Widget) {
        let Some(vbox) = page.parent().and_then(|p| p.downcast::<gtk::Box>().ok()) else {
            return;
        };
        let fixed = match vbox
            .children()
            .into_iter()
            .find_map(|child| child.downcast::<gtk::Overlay>().ok())
        {
            Some(overlay) => fixed_of(&overlay),
            None => {
                let overlay = gtk::Overlay::new();
                for app in vbox.children() {
                    if app != page {
                        vbox.remove(&app);
                        overlay.add(&app);
                    }
                }
                let fixed = gtk::Fixed::new();
                overlay.add_overlay(&fixed);
                // Clicks outside a page reach the app below.
                overlay.set_overlay_pass_through(&fixed, true);
                vbox.pack_start(&overlay, true, true, 0);
                overlay.show_all();
                Some(fixed)
            }
        };
        if let Some(fixed) = fixed {
            vbox.remove(&page);
            fixed.put(&page, 0, 0);
            page.show();
        }
    }

    fn fixed_of(overlay: &gtk::Overlay) -> Option<gtk::Fixed> {
        overlay
            .children()
            .into_iter()
            .find_map(|child| child.downcast::<gtk::Fixed>().ok())
    }

    /// Places `page` in its layer, in the window's logical pixels.
    pub fn place(page: gtk::Widget, x: f64, y: f64, width: f64, height: f64) {
        if let Some(fixed) = page.parent().and_then(|p| p.downcast::<gtk::Fixed>().ok()) {
            fixed.move_(&page, x.round() as i32, y.round() as i32);
            page.set_size_request(width.max(1.0) as i32, height.max(1.0) as i32);
        }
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
        #[cfg(target_os = "linux")]
        view.with_webview(move |platform| {
            use gtk::prelude::Cast;
            layer::place(platform.inner().upcast(), x, y, width, height)
        })
        .map_err(|e| e.to_string())?;
        #[cfg(not(target_os = "linux"))]
        view.set_bounds(bounds(x, y, width, height))
            .map_err(|e| e.to_string())?;
        view.show().map_err(|e| e.to_string())
    }
}

fn webview(app: &AppHandle, id: &str) -> Result<tauri::Webview, String> {
    app.get_webview(&label(id)?)
        .ok_or_else(|| "That browser tab is not open.".to_string())
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn bounds(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        position: LogicalPosition::new(x, y).into(),
        size: LogicalSize::new(width.max(1.0), height.max(1.0)).into(),
    }
}

/// Opens tab `id` on `url` at the given place in the window, or moves it there if open.
/// A hidden page still loads and runs, so `ht2 browser` can drive tabs off screen.
/// Async so it runs off the window's thread: on Windows, creating a webview from a
/// synchronous command deadlocks, as WebView2 waits on the message loop it is blocking.
#[tauri::command(async)]
pub fn browser_open(
    app: AppHandle,
    id: String,
    url: String,
    place: Place,
    visible: bool,
) -> Result<(), String> {
    let Place {
        x,
        y,
        width,
        height,
    } = place;
    if let Ok(existing) = webview(&app, &id) {
        return arrange(&existing, x, y, width, height, visible);
    }
    let window = app
        .get_window("main")
        .ok_or_else(|| "The main window is gone.".to_string())?;
    let (loads, titles, windows) = (app.clone(), app.clone(), app.clone());
    let (load_id, title_id, window_id) = (id.clone(), id.clone(), id.clone());
    let builder = WebviewBuilder::new(label(&id)?, WebviewUrl::External(shown_page(&app, &url)?))
        .on_page_load(move |_, payload| {
            let started = matches!(payload.event(), PageLoadEvent::Started);
            // The shown computer's address, which the layout keeps for every device.
            let address = loads
                .state::<Arc<Link>>()
                .remote_address(payload.url().clone())
                .to_string();
            with_page(&load_id, |page| {
                page.url = address.clone();
                if started {
                    page.started += 1;
                } else {
                    page.finished += 1;
                }
            });
            let _ = loads.emit(
                "margin://browser",
                BrowserEvent {
                    id: load_id.clone(),
                    url: Some(address),
                    title: None,
                    loading: Some(matches!(payload.event(), PageLoadEvent::Started)),
                    opened: None,
                    icon: None,
                },
            );
            if matches!(payload.event(), PageLoadEvent::Finished) {
                report_icon(loads.clone(), load_id.clone());
            }
        })
        .on_document_title_changed(move |_, title| {
            with_page(&title_id, |page| page.title = title.clone());
            let _ = titles.emit(
                "margin://browser",
                BrowserEvent {
                    id: title_id.clone(),
                    url: None,
                    title: Some(title),
                    loading: None,
                    opened: None,
                    icon: None,
                },
            );
        })
        .initialization_script_for_all_frames(NEW_TAB_CLICKS)
        // Links that open a new window, target="_blank" ones included, open a new tab.
        .on_new_window(move |url, _| {
            let _ = windows.emit(
                "margin://browser",
                BrowserEvent {
                    id: window_id.clone(),
                    url: None,
                    title: None,
                    loading: None,
                    opened: Some(url.to_string()),
                    icon: None,
                },
            );
            NewWindowResponse::Deny
        });
    {
        let mut pages = PAGES.lock().unwrap();
        pages.open.retain(|page| page.id != id);
        pages.open.push(Page {
            id: id.clone(),
            url: url.clone(),
            title: String::new(),
            started: 0,
            finished: 0,
        });
    }
    let view = window
        .add_child(
            builder,
            LogicalPosition::new(x, y),
            LogicalSize::new(width.max(1.0), height.max(1.0)),
        )
        .map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    {
        let key_id = id.clone();
        view.with_webview(move |platform| {
            VIEWS
                .lock()
                .unwrap()
                .push((platform.inner() as usize, key_id));
            unsafe { native::contain(platform.inner()) }
        })
        .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "linux")]
    view.with_webview(|platform| {
        use gtk::prelude::Cast;
        layer::contain(platform.inner().upcast())
    })
    .map_err(|e| e.to_string())?;
    #[cfg(target_os = "windows")]
    watch_page_keys(&view, app.clone(), id.clone())?;
    arrange(&view, x, y, width, height, visible)?;
    // A new page takes the keyboard as it is added, so the window's keys, such as Enter
    // at startup, went nowhere; the app keeps it until the page is entered or clicked.
    if let Some(main) = app.get_webview("main") {
        let _ = main.set_focus();
    }
    Ok(())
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
        .navigate(shown_page(&app, &url)?)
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

/// Runs `script`, which must end in a string, in tab `id`'s page and answers with that
/// string: the window's own keyboard actions, such as scrolling and finding text.
#[tauri::command]
pub async fn browser_script(app: AppHandle, id: String, script: String) -> Result<String, String> {
    evaluate(&webview(&app, &id)?, script).await
}

/// Zooms tab `id`'s page; 1 is its normal size.
#[tauri::command]
pub fn browser_zoom(app: AppHandle, id: String, scale: f64) -> Result<(), String> {
    webview(&app, &id)?
        .set_zoom(scale.clamp(0.25, 5.0))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn browser_focus(app: AppHandle, id: String) -> Result<(), String> {
    webview(&app, &id)?.set_focus().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn browser_close(app: AppHandle, id: String) -> Result<(), String> {
    PAGES.lock().unwrap().open.retain(|page| page.id != id);
    #[cfg(target_os = "macos")]
    VIEWS.lock().unwrap().retain(|(_, open)| *open != id);
    match webview(&app, &id) {
        Ok(view) => {
            #[cfg(target_os = "macos")]
            let _ = view.with_webview(|platform| unsafe { native::remove(platform.inner()) });
            view.close().map_err(|e| e.to_string())
        }
        Err(_) => Ok(()),
    }
}

/// Closes every tab's page, such as when the window switches to another computer, whose
/// tabs it then opens anew.
pub fn close_all(app: &AppHandle) {
    let ids: Vec<String> = PAGES
        .lock()
        .unwrap()
        .open
        .iter()
        .map(|page| page.id.clone())
        .collect();
    for id in ids {
        let _ = browser_close(app.clone(), id);
    }
}

/// Opens an http or https page in the user's own browser.
#[tauri::command]
pub fn open_external(url: String) -> Result<(), String> {
    let url = page(&url)?;
    if url.scheme() == "file" {
        return Err("Only web pages open in your browser.".into());
    }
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

/// The answer a native page call gives once, later, on the main thread.
type Reply<T> = Box<dyn FnOnce(Result<T, String>)>;

/// Starts a native call on the page's own thread and waits, off that thread, for its
/// answer, which comes back through a channel.
async fn ask<T: Send + 'static>(
    view: &tauri::Webview,
    start: impl FnOnce(tauri::webview::PlatformWebview, Reply<T>) -> Result<(), String> + Send + 'static,
) -> Result<T, String> {
    let (send, receive) = tokio::sync::oneshot::channel();
    let send = std::sync::Arc::new(Mutex::new(Some(send)));
    view.with_webview(move |platform| {
        let answer = send.clone();
        let reply: Reply<T> = Box::new(move |result| {
            if let Some(send) = answer.lock().unwrap().take() {
                let _ = send.send(result);
            }
        });
        if let Err(error) = start(platform, reply) {
            if let Some(send) = send.lock().unwrap().take() {
                let _ = send.send(Err(error));
            }
        }
    })
    .map_err(|e| e.to_string())?;
    tokio::time::timeout(Duration::from_secs(10), receive)
        .await
        .map_err(|_| "The page did not answer in time.".to_string())?
        .map_err(|_| "The page closed before it answered.".to_string())?
}

/// Evaluates `script`, which must end in a string, in the page.
async fn evaluate(view: &tauri::Webview, script: String) -> Result<String, String> {
    ask(view, move |platform, reply| {
        #[cfg(target_os = "macos")]
        return unsafe { page::evaluate(platform.inner(), &script, reply) };
        #[cfg(target_os = "windows")]
        return page::evaluate(&platform.controller(), &script, reply);
        #[cfg(target_os = "linux")]
        return page::evaluate(&platform.inner(), &script, reply);
        #[allow(unreachable_code)]
        {
            let _ = (platform, script, reply);
            Err("Browser tabs cannot run scripts on this platform.".into())
        }
    })
    .await
}

/// The visible page as PNG.
async fn snapshot(view: &tauri::Webview) -> Result<Vec<u8>, String> {
    ask(view, move |platform, reply| {
        #[cfg(target_os = "macos")]
        return unsafe { page::snapshot(platform.inner(), reply) };
        #[cfg(target_os = "windows")]
        return page::snapshot(&platform.controller(), reply);
        #[cfg(target_os = "linux")]
        return page::snapshot(&platform.inner(), reply);
        #[allow(unreachable_code)]
        {
            let _ = (platform, reply);
            Err("Browser tabs cannot take snapshots on this platform.".into())
        }
    })
    .await
}

/// A snapshot of tab `id`'s page as a PNG data URL, shown in its place while it is hidden
/// behind the app's own dialogs.
#[tauri::command]
pub async fn browser_snapshot(app: AppHandle, id: String) -> Result<String, String> {
    let png = snapshot(&webview(&app, &id)?).await?;
    Ok(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    ))
}

/// Runs `body`, a function body that may await, in the page and answers with what it
/// returns. The platforms only hand back a script's immediate value, so the body runs
/// in the background and its result, as JSON, is collected from the page afterwards.
/// With `expression`, `body` is tried first as an expression to return.
async fn run(view: &tauri::Webview, body: &str, expression: bool) -> Result<Value, String> {
    let key = serde_json::to_string(&margin_core::model::id()).unwrap_or_default();
    let start = |body: &str| {
        format!(
            r#"(() => {{
  if (!window.__ht2Results) Object.defineProperty(window, "__ht2Results", {{ value: {{}} }});
  const results = window.__ht2Results;
  const settle = (ok, value) => {{
    let text;
    try {{ text = JSON.stringify({{ ok, value: value === undefined ? null : value }}); }} catch (e) {{}}
    results[{key}] = text === undefined ? JSON.stringify({{ ok, value: String(value) }}) : text;
  }};
  results[{key}] = "";
  (async () => {{
{body}
  }})().then((value) => settle(true, value), (error) => settle(false, String(error)));
  return "started";
}})()"#
        )
    };
    let started = if expression {
        match evaluate(view, start(&format!("return (\n{body}\n);"))).await {
            Ok(answer) if answer == "started" => Ok(answer),
            _ => evaluate(view, start(body)).await,
        }
    } else {
        evaluate(view, start(body)).await
    }
    .map_err(|e| format!("The script did not run: {e}"))?;
    if started != "started" {
        return Err("The script did not run.".into());
    }
    let collect = format!(
        r#"(() => {{
  const results = window.__ht2Results;
  if (!results || !({key} in results)) return "gone";
  const text = results[{key}];
  if (text) delete results[{key}];
  return text;
}})()"#
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let text = evaluate(view, collect.clone()).await?;
        if text == "gone" {
            return Err("The page moved on before the script finished.".into());
        }
        if !text.is_empty() {
            let answer: Value = serde_json::from_str(&text)
                .map_err(|e| format!("Unreadable script result: {e}"))?;
            return if answer["ok"] == true {
                Ok(answer["value"].clone())
            } else {
                Err(format!(
                    "The script failed: {}",
                    answer["value"].as_str().unwrap_or("unknown error")
                ))
            };
        }
        if Instant::now() > deadline {
            return Err("The script did not finish within 30 seconds.".into());
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
}

/// The page's text and its visible interactive elements, each marked with its number so
/// click and type can find it again.
const READ: &str = r#"
const clip = (text, length) => {
  const flat = String(text || "").replace(/\s+/g, " ").trim();
  return flat.length > length ? flat.slice(0, length) + "…" : flat;
};
document.querySelectorAll("[data-ht2-index]").forEach((el) => el.removeAttribute("data-ht2-index"));
const interactive = 'a[href], button, input:not([type="hidden"]), textarea, select, summary, [role="button"], [role="link"], [role="checkbox"], [role="radio"], [role="tab"], [role="menuitem"], [role="option"], [role="switch"], [role="textbox"], [role="combobox"], [contenteditable=""], [contenteditable="true"], [onclick]';
const shown = (el) => {
  const box = el.getBoundingClientRect();
  if (box.width < 1 || box.height < 1) return false;
  const style = getComputedStyle(el);
  return style.visibility !== "hidden" && style.display !== "none";
};
const elements = [];
let more = false;
for (const el of document.querySelectorAll(interactive)) {
  if (!shown(el)) continue;
  if (elements.length >= 300) { more = true; break; }
  const index = elements.length + 1;
  el.setAttribute("data-ht2-index", String(index));
  const tag = el.tagName.toLowerCase();
  const type = (el.getAttribute("type") || "").toLowerCase();
  const role = el.getAttribute("role");
  const kind = tag === "input" ? `input ${type || "text"}` : tag === "a" ? "link" : role && tag !== "button" ? role : tag;
  const label = clip(
    el.getAttribute("aria-label") ||
      (el.labels && el.labels[0] && el.labels[0].innerText) ||
      el.innerText ||
      el.getAttribute("placeholder") ||
      el.getAttribute("title") ||
      el.getAttribute("alt") ||
      (el.querySelector("img[alt]") || {}).alt ||
      el.getAttribute("name"),
    80,
  );
  const item = { index, kind, label };
  if (type === "checkbox" || type === "radio") item.value = el.checked ? "checked" : "unchecked";
  else if (["input", "textarea", "select"].includes(tag) && type !== "password" && el.value) item.value = clip(el.value, 80);
  if (tag === "a") item.href = clip(el.href, 160);
  if (el.disabled) item.disabled = true;
  elements.push(item);
}
const limit = 20000;
const text = (document.body ? document.body.innerText : "").replace(/\n{3,}/g, "\n\n").trim();
return { title: document.title, url: location.href, text: text.slice(0, limit), truncated: text.length > limit, elements, more };
"#;

/// Finds `target`, a number from the last read or a CSS selector, as `el`.
fn find(target: &str) -> String {
    let target = serde_json::to_string(target).unwrap_or_default();
    format!(
        r#"
const target = {target};
const numbered = /^\d+$/.test(target);
const el = numbered ? document.querySelector(`[data-ht2-index="${{target}}"]`) : document.querySelector(target);
if (!el) throw new Error(numbered ? `There is no element ${{target}}; the page may have changed, so read it again.` : `Nothing matches ${{target}}.`);
el.scrollIntoView({{ block: "center", inline: "center" }});
const name = String(el.getAttribute("aria-label") || el.innerText || el.getAttribute("placeholder") || el.getAttribute("name") || el.tagName.toLowerCase()).replace(/\s+/g, " ").trim().slice(0, 60);
"#
    )
}

const CLICK: &str = r#"
const box = el.getBoundingClientRect();
const at = { bubbles: true, cancelable: true, composed: true, view: window, button: 0, clientX: box.left + box.width / 2, clientY: box.top + box.height / 2 };
el.dispatchEvent(new PointerEvent("pointerdown", at));
el.dispatchEvent(new MouseEvent("mousedown", at));
if (el.focus) el.focus();
el.dispatchEvent(new PointerEvent("pointerup", at));
el.dispatchEvent(new MouseEvent("mouseup", at));
el.click();
return `Clicked "${name}"`;
"#;

fn type_script(text: &str, submit: bool) -> String {
    let text = serde_json::to_string(text).unwrap_or_default();
    format!(
        r#"
const text = {text};
if (el.focus) el.focus();
if (el.isContentEditable) {{
  el.textContent = text;
  el.dispatchEvent(new InputEvent("input", {{ bubbles: true, inputType: "insertText", data: text }}));
}} else if ("value" in el) {{
  // Through the element's own setter, so frameworks such as React see the change.
  const setter = (Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), "value") || {{}}).set;
  if (setter) setter.call(el, text); else el.value = text;
  el.dispatchEvent(new Event("input", {{ bubbles: true }}));
  el.dispatchEvent(new Event("change", {{ bubbles: true }}));
}} else {{
  throw new Error(`"${{name}}" does not take text.`);
}}
if ({submit}) {{
  const key = {{ key: "Enter", code: "Enter", keyCode: 13, which: 13, bubbles: true, cancelable: true }};
  const allowed = el.dispatchEvent(new KeyboardEvent("keydown", key));
  el.dispatchEvent(new KeyboardEvent("keypress", key));
  el.dispatchEvent(new KeyboardEvent("keyup", key));
  if (allowed && el.form && el.tagName !== "TEXTAREA") {{
    if (el.form.requestSubmit) el.form.requestSubmit(); else el.form.submit();
  }}
  return `Typed into "${{name}}" and pressed Enter`;
}}
return `Typed into "${{name}}"`;
"#
    )
}

/// A browser tab `ht2 browser` can act on: one with an open page, or one in any
/// workspace of the window's layout, whose page loads when a command needs it.
struct Tab {
    id: String,
    title: String,
    url: String,
    workspace: Option<String>,
    loaded: bool,
}

/// Open pages in the order they opened, then the window's other browser tabs.
fn tabs(app: &AppHandle) -> Vec<Tab> {
    let mut tabs: Vec<Tab> = PAGES
        .lock()
        .unwrap()
        .open
        .iter()
        .map(|page| Tab {
            id: page.id.clone(),
            title: page.title.clone(),
            url: page.url.clone(),
            workspace: None,
            loaded: true,
        })
        .collect();
    let layout = app.state::<crate::LastLayout>().0.lock().unwrap().clone();
    for found in layout.as_ref().map(browser_tabs).unwrap_or_default() {
        match tabs.iter_mut().find(|tab| tab.id == found.id) {
            Some(tab) => tab.workspace = Some(found.workspace),
            None => tabs.push(Tab {
                id: found.id,
                title: String::new(),
                url: found.url,
                workspace: Some(found.workspace),
                loaded: false,
            }),
        }
    }
    tabs
}

/// The tab a command acts on: an ID prefix, else the tab last used, else the only one.
fn resolve(app: &AppHandle, tab: Option<&str>) -> Result<String, String> {
    let tabs = tabs(app);
    let mut pages = PAGES.lock().unwrap();
    let id = match tab {
        Some(prefix) => {
            let found: Vec<&Tab> = tabs
                .iter()
                .filter(|tab| tab.id.starts_with(prefix))
                .collect();
            match found.as_slice() {
                [tab] => tab.id.clone(),
                [] => {
                    return Err(format!(
                        "No browser tab starts with {prefix}. See ht2 browser list."
                    ))
                }
                many => {
                    return Err(format!(
                        "{prefix} matches {} browser tabs; give more of the ID.",
                        many.len()
                    ))
                }
            }
        }
        None => {
            let last = pages
                .last
                .clone()
                .filter(|last| tabs.iter().any(|tab| &tab.id == last));
            match (last, tabs.as_slice()) {
                (Some(last), _) => last,
                (None, [tab]) => tab.id.clone(),
                (None, []) => {
                    return Err(
                        "No browser tabs are open. Open one with ht2 browser open ADDRESS.".into(),
                    )
                }
                (None, _) => {
                    return Err(
                        "Several browser tabs are open. Choose one with --tab ID; see ht2 browser list."
                            .into(),
                    )
                }
            }
        }
    };
    pages.last = Some(id.clone());
    Ok(id)
}

/// Waits up to ten seconds for the window to open tab `id`'s page, then for it to load.
async fn opened(id: &str) -> bool {
    let begun = Instant::now();
    while loads(id).is_none() {
        if begun.elapsed() > Duration::from_secs(10) {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    settle(id, 0, Duration::from_secs(5)).await;
    true
}

/// Tab `id`'s page. A tab whose workspace has not shown it yet loads first, hidden,
/// without switching the window to it.
async fn page_of(app: &AppHandle, id: &str) -> Result<tauri::Webview, String> {
    if loads(id).is_none() {
        crate::to_window(
            app,
            serde_json::json!({ "command": "loadBrowser", "tab": id }),
            false,
        );
        if !opened(id).await {
            return Err(format!(
                "Browser tab {id} did not load. Close any dialog over heffatron2000 and try again."
            ));
        }
    }
    webview(app, id)
}

/// Loads (started, finished) of tab `id`, if it is open.
fn loads(id: &str) -> Option<(u64, u64)> {
    PAGES
        .lock()
        .unwrap()
        .open
        .iter()
        .find(|page| page.id == id)
        .map(|page| (page.started, page.finished))
}

/// Waits for a load to start after `before` (within `start`), then for it to finish.
async fn settle(id: &str, before: u64, start: Duration) {
    let begun = Instant::now();
    loop {
        match loads(id) {
            Some((started, finished)) if started > before => {
                if finished >= started || begun.elapsed() > Duration::from_secs(20) {
                    return;
                }
            }
            Some(_) if begun.elapsed() < start => {}
            _ => return,
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Where the page is now, from the page itself, else from its events.
async fn location(view: &tauri::Webview, id: &str) -> Value {
    if let Ok(here) = run(
        view,
        "return { title: document.title, url: location.href };",
        false,
    )
    .await
    {
        return json!({ "tab": id, "title": here["title"], "url": here["url"] });
    }
    let pages = PAGES.lock().unwrap();
    let page = pages.open.iter().find(|page| page.id == id);
    json!({
        "tab": id,
        "title": page.map(|page| page.title.clone()),
        "url": page.map(|page| page.url.clone()),
    })
}

/// Answers an `ht2 browser` request. Open's tab has been asked of the window already.
pub async fn handle(app: AppHandle, request: BrowserRequest) -> Result<Value, String> {
    match request {
        BrowserRequest::List => {
            let tabs = tabs(&app);
            let current = PAGES
                .lock()
                .unwrap()
                .last
                .clone()
                .filter(|last| tabs.iter().any(|tab| &tab.id == last))
                .or_else(|| (tabs.len() == 1).then(|| tabs[0].id.clone()));
            Ok(Value::Array(
                tabs.iter()
                    .map(|tab| {
                        json!({
                            "tab": tab.id,
                            "title": tab.title,
                            "url": tab.url,
                            "workspace": tab.workspace,
                            "loaded": tab.loaded,
                            "current": current.as_deref() == Some(tab.id.as_str()),
                        })
                    })
                    .collect(),
            ))
        }
        BrowserRequest::Open { address, tab, .. } => {
            let id = tab.ok_or("The app did not name the new tab.")?;
            PAGES.lock().unwrap().last = Some(id.clone());
            // The window opens the page, hidden when its workspace is not on screen.
            if !opened(&id).await {
                return Ok(json!({
                    "tab": id,
                    "url": address,
                    "note": "The page has not loaded yet; the next ht2 browser command waits for it (close any dialog over heffatron2000).",
                }));
            }
            Ok(location(&webview(&app, &id)?, &id).await)
        }
        BrowserRequest::Navigate { tab, address } => {
            let id = resolve(&app, tab.as_deref())?;
            let view = page_of(&app, &id).await?;
            let before = loads(&id).map_or(0, |(started, _)| started);
            view.navigate(page(&address)?).map_err(|e| e.to_string())?;
            settle(&id, before, Duration::from_secs(5)).await;
            Ok(location(&view, &id).await)
        }
        BrowserRequest::Read { tab } => {
            let id = resolve(&app, tab.as_deref())?;
            let mut read = run(&page_of(&app, &id).await?, READ, false).await?;
            read["tab"] = json!(id);
            Ok(read)
        }
        BrowserRequest::Click { tab, target } => {
            let id = resolve(&app, tab.as_deref())?;
            let view = page_of(&app, &id).await?;
            let before = loads(&id).map_or(0, |(started, _)| started);
            let done = run(&view, &format!("{}{CLICK}", find(&target)), false).await?;
            settle(&id, before, Duration::from_millis(700)).await;
            let mut answer = location(&view, &id).await;
            answer["done"] = done;
            Ok(answer)
        }
        BrowserRequest::Type {
            tab,
            target,
            text,
            submit,
        } => {
            let id = resolve(&app, tab.as_deref())?;
            let view = page_of(&app, &id).await?;
            let before = loads(&id).map_or(0, |(started, _)| started);
            let script = format!("{}{}", find(&target), type_script(&text, submit));
            let done = run(&view, &script, false).await?;
            if submit {
                settle(&id, before, Duration::from_millis(700)).await;
            }
            let mut answer = location(&view, &id).await;
            answer["done"] = done;
            Ok(answer)
        }
        BrowserRequest::Eval { tab, script } => {
            let id = resolve(&app, tab.as_deref())?;
            let value = run(&page_of(&app, &id).await?, &script, true).await?;
            Ok(json!({ "tab": id, "value": value }))
        }
        BrowserRequest::Screenshot { tab } => {
            let id = resolve(&app, tab.as_deref())?;
            let png = snapshot(&page_of(&app, &id).await?).await?;
            Ok(json!({
                "tab": id,
                "png": base64::engine::general_purpose::STANDARD.encode(png),
            }))
        }
    }
}
