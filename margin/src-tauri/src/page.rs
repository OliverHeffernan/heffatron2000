//! What browser tabs need from each platform's web view that Tauri does not offer: a
//! script's result, and a PNG snapshot of the page. Each function takes the native view,
//! runs on the main thread where the view lives, and calls `done` once, later, on that
//! thread. An error returned straight away means `done` will not be called.
//!
//! Scripts given to `evaluate` must end in a string, which is what `done` receives.

#[cfg(target_os = "linux")]
pub use linux::{evaluate, snapshot};
#[cfg(target_os = "macos")]
pub use mac::{evaluate, snapshot};
#[cfg(target_os = "windows")]
pub use windows::{evaluate, snapshot};

#[cfg(target_os = "macos")]
mod mac {
    use block2::RcBlock;
    use objc2::runtime::AnyObject;
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage};
    use objc2_foundation::{NSDictionary, NSError, NSString};
    use objc2_web_kit::WKWebView;
    use std::{cell::Cell, ffi::c_void};

    fn describe(error: *mut NSError) -> String {
        // SAFETY: WebKit passes either null or a valid NSError.
        unsafe { error.as_ref() }.map_or("The page did not answer.".into(), |error| {
            error.localizedDescription().to_string()
        })
    }

    /// # Safety
    /// `pointer` must be Tauri's pointer to the page's WKWebView, on the main thread.
    pub unsafe fn evaluate(
        pointer: *mut c_void,
        script: &str,
        done: impl FnOnce(Result<String, String>) + 'static,
    ) -> Result<(), String> {
        let done = Cell::new(Some(done));
        let handler = RcBlock::new(move |value: *mut AnyObject, error: *mut NSError| {
            let Some(done) = done.take() else { return };
            // SAFETY: WebKit passes either null or a valid object.
            let text = unsafe { value.as_ref() }
                .and_then(|value| value.downcast_ref::<NSString>())
                .map(|text| text.to_string());
            done(text.ok_or_else(|| describe(error)));
        });
        let view = &*(pointer as *const WKWebView);
        view.evaluateJavaScript_completionHandler(&NSString::from_str(script), Some(&handler));
        Ok(())
    }

    /// The visible part of the page, as PNG.
    ///
    /// # Safety
    /// `pointer` must be Tauri's pointer to the page's WKWebView, on the main thread.
    pub unsafe fn snapshot(
        pointer: *mut c_void,
        done: impl FnOnce(Result<Vec<u8>, String>) + 'static,
    ) -> Result<(), String> {
        let done = Cell::new(Some(done));
        let handler = RcBlock::new(move |image: *mut NSImage, error: *mut NSError| {
            let Some(done) = done.take() else { return };
            // SAFETY: WebKit passes either null or a valid image.
            done(match unsafe { image.as_ref() } {
                Some(image) => png(image),
                None => Err(describe(error)),
            });
        });
        let view = &*(pointer as *const WKWebView);
        view.takeSnapshotWithConfiguration_completionHandler(None, &handler);
        Ok(())
    }

    fn png(image: &NSImage) -> Result<Vec<u8>, String> {
        let failed = || "Could not encode the page's snapshot.".to_string();
        let tiff = image.TIFFRepresentation().ok_or_else(failed)?;
        let bitmap = NSBitmapImageRep::imageRepWithData(&tiff).ok_or_else(failed)?;
        // SAFETY: an empty dictionary is a valid set of properties.
        let data = unsafe {
            bitmap.representationUsingType_properties(
                NSBitmapImageFileType::PNG,
                &NSDictionary::new(),
            )
        }
        .ok_or_else(failed)?;
        Ok(data.to_vec())
    }
}

#[cfg(target_os = "windows")]
mod windows {
    use ::windows::core::HSTRING;
    use ::windows::Win32::{
        System::Com::{IStream, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET},
        UI::Shell::SHCreateMemStream,
    };
    use webview2_com::{
        CapturePreviewCompletedHandler, ExecuteScriptCompletedHandler,
        Microsoft::Web::WebView2::Win32::{
            ICoreWebView2Controller, COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
        },
    };

    pub fn evaluate(
        controller: &ICoreWebView2Controller,
        script: &str,
        done: impl FnOnce(Result<String, String>) + 'static,
    ) -> Result<(), String> {
        let script = HSTRING::from(script);
        // WebView2 answers with the result as JSON, and `null` when the script failed.
        let handler = ExecuteScriptCompletedHandler::create(Box::new(move |result, json| {
            done(result.map_err(|error| error.to_string()).and_then(|()| {
                serde_json::from_str::<String>(&json)
                    .map_err(|_| "The script failed in the page.".to_string())
            }));
            Ok(())
        }));
        unsafe {
            controller
                .CoreWebView2()
                .and_then(|webview| webview.ExecuteScript(&script, &handler))
        }
        .map_err(|error| error.to_string())
    }

    /// The visible part of the page, as PNG.
    pub fn snapshot(
        controller: &ICoreWebView2Controller,
        done: impl FnOnce(Result<Vec<u8>, String>) + 'static,
    ) -> Result<(), String> {
        let stream = unsafe { SHCreateMemStream(None) }
            .ok_or("Could not make room for the page's snapshot.")?;
        let written = stream.clone();
        let handler = CapturePreviewCompletedHandler::create(Box::new(move |result| {
            done(
                result
                    .map_err(|error| error.to_string())
                    .and_then(|()| read(&written)),
            );
            Ok(())
        }));
        unsafe {
            controller.CoreWebView2().and_then(|webview| {
                webview.CapturePreview(
                    COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                    &stream,
                    &handler,
                )
            })
        }
        .map_err(|error| error.to_string())
    }

    fn read(stream: &IStream) -> Result<Vec<u8>, String> {
        unsafe {
            let mut stat = STATSTG::default();
            stream
                .Stat(&mut stat, STATFLAG_NONAME)
                .map_err(|error| error.to_string())?;
            stream
                .Seek(0, STREAM_SEEK_SET, None)
                .map_err(|error| error.to_string())?;
            let mut bytes = vec![0u8; stat.cbSize as usize];
            let mut read = 0u32;
            stream
                .Read(
                    bytes.as_mut_ptr().cast(),
                    bytes.len() as u32,
                    Some(&mut read),
                )
                .ok()
                .map_err(|error| error.to_string())?;
            bytes.truncate(read as usize);
            Ok(bytes)
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use gdk::cairo;
    use webkit2gtk::{gio::Cancellable, SnapshotOptions, SnapshotRegion, WebView, WebViewExt};

    pub fn evaluate(
        view: &WebView,
        script: &str,
        done: impl FnOnce(Result<String, String>) + 'static,
    ) -> Result<(), String> {
        view.evaluate_javascript(script, None, None, None::<&Cancellable>, move |result| {
            done(
                result
                    .map(|value| value.to_string())
                    .map_err(|error| error.to_string()),
            )
        });
        Ok(())
    }

    /// The visible part of the page, as PNG.
    pub fn snapshot(
        view: &WebView,
        done: impl FnOnce(Result<Vec<u8>, String>) + 'static,
    ) -> Result<(), String> {
        view.snapshot(
            SnapshotRegion::Visible,
            SnapshotOptions::NONE,
            None::<&Cancellable>,
            move |result| {
                done(
                    result
                        .map_err(|error| error.to_string())
                        .and_then(|surface| png(&surface)),
                )
            },
        );
        Ok(())
    }

    fn png(surface: &cairo::Surface) -> Result<Vec<u8>, String> {
        let image = cairo::ImageSurface::try_from(surface.clone())
            .map_err(|_| "The page's snapshot is not an image.".to_string())?;
        gdk::pixbuf_get_from_surface(surface, 0, 0, image.width(), image.height())
            .ok_or_else(|| "Could not read the page's snapshot.".to_string())?
            .save_to_bufferv("png", &[])
            .map_err(|error| error.to_string())
    }
}
