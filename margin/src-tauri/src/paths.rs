//! Paths the user types, such as in the palette's folder picker: `~` for the home folder,
//! absolute paths, or paths relative to a base folder, completed from what is on disk.
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Entries shown for one completion; more are left out.
const SHOWN: usize = 200;
/// Entries read from one folder, so a huge folder cannot stall completion.
const SCANNED: usize = 20_000;

/// The user's home folder.
pub fn home() -> Option<PathBuf> {
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE");
    #[cfg(not(windows))]
    let home = std::env::var_os("HOME");
    home.filter(|home| !home.is_empty()).map(PathBuf::from)
}

/// `path` with a leading `~` or `~/` as the home folder; a relative path is joined to `base`.
pub fn expand(path: &str, base: &Path) -> PathBuf {
    expand_with(path, base, home().as_deref())
}

fn expand_with(path: &str, base: &Path, home: Option<&Path>) -> PathBuf {
    let rest = if path == "~" {
        Some("")
    } else {
        path.strip_prefix("~/")
            .or_else(|| path.strip_prefix("~\\").filter(|_| cfg!(windows)))
    };
    match (rest, home) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => base.join(path),
    }
}

/// The file:// address of a local HTML file a browser tab can open, when `text` names one: a
/// file:// URL, an absolute or `~/` path, a `./` or `../` path, or a path to a file that
/// exists relative to `base`, such as `index.html`. None when `text` is something else,
/// such as a web address; an error when it names a file that is not there.
pub fn local_page(text: &str, base: &Path) -> Option<Result<String, String>> {
    let text = text.trim();
    let lower = text.to_ascii_lowercase();
    let (path, suffix) = if lower.starts_with("file:") {
        // file:///a/b.html#part: the path, then the query or fragment as typed.
        let rest = &text[5..];
        let rest = rest
            .strip_prefix("//localhost")
            .or_else(|| rest.strip_prefix("//"))
            .unwrap_or(rest);
        let end = rest.find(['?', '#']).unwrap_or(rest.len());
        let mut path = decode(&rest[..end]);
        // file:///C:/x.html names C:/x.html.
        if cfg!(windows) && path.len() > 2 && path.as_bytes()[2] == b':' {
            path.remove(0);
        }
        (PathBuf::from(path), &rest[end..])
    } else {
        let windows_drive = text.len() > 2
            && text.as_bytes()[1] == b':'
            && text.as_bytes()[0].is_ascii_alphabetic();
        let pathlike = text.starts_with('/')
            || text.starts_with('~')
            || text.starts_with("./")
            || text.starts_with("../")
            || (cfg!(windows) && (windows_drive || text.starts_with(".\\")));
        let existing = !text.contains("://")
            && !text.contains(char::is_whitespace)
            && base.join(text).is_file();
        if !pathlike && !existing {
            return None;
        }
        (expand(text, base), "")
    };
    let html = |file: &Path| {
        file.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| ["html", "htm", "xhtml"].contains(&e.to_ascii_lowercase().as_str()))
    };
    Some(match fs::canonicalize(&path) {
        // Only pages: other files, such as keys or configs, are not shown in a tab.
        Ok(file) if file.is_file() && !html(&file) => Err(format!(
            "Browser tabs open http and https pages and local HTML files, not {}.",
            path.display()
        )),
        Ok(file) if file.is_file() => Ok(format!("{}{suffix}", file_url(&file))),
        Ok(_) => Err(format!("{} is a folder, not a file.", path.display())),
        Err(_) => Err(format!("There is no file at {}.", path.display())),
    })
}

/// A file's file:// address, with the characters a URL cannot hold escaped.
fn file_url(path: &Path) -> String {
    let path = crate::terminal::plain_path(path)
        .to_string_lossy()
        .replace('\\', "/");
    let mut url = String::from("file://");
    if !path.starts_with('/') {
        url.push('/');
    }
    for byte in path.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' | b':' => {
                url.push(byte as char)
            }
            _ => url.push_str(&format!("%{byte:02X}")),
        }
    }
    url
}

/// Undoes %XX escapes; anything else is kept as it is.
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match (
            bytes[i],
            bytes.get(i + 1).and_then(|b| hex(*b)),
            bytes.get(i + 2).and_then(|b| hex(*b)),
        ) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                i += 3;
            }
            (byte, _, _) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub name: String,
    pub dir: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    /// Absolute, with symlinks and `..` resolved.
    pub path: String,
    pub dir: bool,
}

/// What a partly typed path could become.
#[derive(Serialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Completion {
    /// The typed text to keep when completing an entry: `prefix + name + "/"`.
    pub prefix: String,
    /// The folder listed, absolute.
    pub dir: Option<String>,
    /// Entries of that folder matching the last typed segment: those starting with it
    /// first, then those containing it, ignoring case. Dotfiles only when the segment
    /// starts with a dot.
    pub entries: Vec<Entry>,
    /// What the whole input names, when it exists (a folder, or with `files` a file).
    pub target: Option<Target>,
    /// Why nothing could be listed, such as a folder that does not exist.
    pub error: Option<String>,
}

/// Completes `input`: lists the folder its last `/` ends in and keeps the folders (and
/// with `files`, the files) whose names match what follows it.
pub fn complete(input: &str, base: &Path, files: bool) -> Completion {
    complete_with(input, base, home().as_deref(), files)
}

pub fn complete_with(input: &str, base: &Path, home: Option<&Path>, files: bool) -> Completion {
    let separator = |c: char| c == '/' || (cfg!(windows) && c == '\\');
    let (prefix, segment) = if input == "~" {
        ("~/".to_string(), "")
    } else {
        match input.rfind(separator) {
            Some(at) => (input[..=at].to_string(), &input[at + 1..]),
            None => (String::new(), input),
        }
    };
    let folder = if prefix.is_empty() {
        base.to_path_buf()
    } else {
        expand_with(&prefix, base, home)
    };
    let mut completion = Completion {
        prefix,
        target: target(input, base, home, files),
        ..Completion::default()
    };
    let read = match fs::read_dir(&folder) {
        Ok(read) => read,
        Err(error) => {
            completion.error = Some(format!("{}: {error}", folder.display()));
            return completion;
        }
    };
    completion.dir = Some(plain(fs::canonicalize(&folder).unwrap_or(folder.clone())));
    let needle = segment.to_lowercase();
    let hidden = segment.starts_with('.');
    let mut starts = Vec::new();
    let mut contains = Vec::new();
    for entry in read.take(SCANNED).flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') && !hidden {
            continue;
        }
        let lower = name.to_lowercase();
        let bucket = if lower.starts_with(&needle) {
            &mut starts
        } else if !needle.is_empty() && lower.contains(&needle) {
            &mut contains
        } else {
            continue;
        };
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        // Follow symlinks, so a link to a folder completes like one.
        let dir = kind.is_dir() || (kind.is_symlink() && entry.path().is_dir());
        if dir || files {
            bucket.push(Entry { name, dir });
        }
    }
    let order = |a: &Entry, b: &Entry| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.name.cmp(&b.name))
    };
    starts.sort_by(order);
    contains.sort_by(order);
    completion.entries = starts.into_iter().chain(contains).take(SHOWN).collect();
    completion
}

fn target(input: &str, base: &Path, home: Option<&Path>, files: bool) -> Option<Target> {
    let full = if input.trim().is_empty() {
        base.to_path_buf()
    } else {
        expand_with(input, base, home)
    };
    let full = fs::canonicalize(full).ok()?;
    let dir = full.is_dir();
    (dir || (files && full.is_file())).then(|| Target {
        path: plain(full),
        dir,
    })
}

fn plain(path: PathBuf) -> String {
    crate::terminal::plain_path(&path)
        .to_string_lossy()
        .into_owned()
}
