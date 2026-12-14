//! Reading saved chat attachments back so the app can show attached images.
//!
//! Attachments live under `<data dir>/attachments/<thread id>/<id>/<file>`. The app asks
//! for one by the path stored on its message; this only ever reads image files inside
//! that folder, so a crafted path cannot reach anything else on disk.

use std::{fs, path::Path};

/// The largest image this will read; matches the limit on saving attachments.
pub const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;

/// The image type for a file name, from its extension, if it is one the app shows.
pub fn image_mime(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        // Shown only through <img>, where SVG cannot run scripts or load anything.
        "svg" => "image/svg+xml",
        _ => return None,
    })
}

/// Reads an attached image, given the attachments folder and the attachment's path.
/// Fails unless the path, with symlinks and `..` resolved, is a regular image file of at
/// most 20 MB inside `root`.
pub fn read_image(root: &Path, path: &Path) -> Result<(Vec<u8>, &'static str), String> {
    let missing = || "The image is missing.".to_string();
    let root = fs::canonicalize(root).map_err(|_| missing())?;
    let file = fs::canonicalize(path).map_err(|_| missing())?;
    if file == root || !file.starts_with(&root) {
        return Err("Only attachments can be read.".into());
    }
    let mime = image_mime(&file).ok_or("The attachment is not an image.")?;
    let metadata = fs::metadata(&file).map_err(|_| missing())?;
    if !metadata.is_file() {
        return Err(missing());
    }
    if metadata.len() > MAX_IMAGE_BYTES {
        return Err("The image is larger than 20 MB.".into());
    }
    let bytes = fs::read(&file).map_err(|_| missing())?;
    Ok((bytes, mime))
}
