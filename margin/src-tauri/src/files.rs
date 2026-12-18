//! Lazy directory listings for the current task worktree (independent of snapshots).
use crate::git;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
    process::{Output, Stdio},
};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub directory: bool,
}

// Check every component rather than just canonicalizing the final target: even
// symlinks pointing back inside the worktree are not explorer entries.
fn resolve(root: &Path, path: &str) -> Result<(PathBuf, String), String> {
    if path.contains('\\') || path.contains('\0') || path.starts_with('/') {
        return Err("Use a relative worktree path without traversal or symlinks.".into());
    }
    let mut full = root.to_path_buf();
    let mut parts = Vec::new();
    for component in Path::new(path).components() {
        let Component::Normal(part) = component else {
            return Err("Use a relative worktree path without traversal or symlinks.".into());
        };
        let part = part.to_str().ok_or("The filename must be UTF-8.")?;
        if part.eq_ignore_ascii_case(".git") || part.contains(':') {
            return Err("Git metadata and absolute paths cannot be opened.".into());
        }
        full.push(part);
        let meta =
            fs::symlink_metadata(&full).map_err(|e| format!("Cannot inspect {path}: {e}"))?;
        if meta.file_type().is_symlink() {
            return Err("Symlinks cannot be opened in the file explorer.".into());
        }
        parts.push(part);
    }
    Ok((full, parts.join("/")))
}

// Drain stdout while feeding stdin: large listings must not deadlock on pipe capacity.
fn with_input(root: &Path, args: &[&str], input: &[u8]) -> Result<Output, String> {
    let mut child = git::command(root)?
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not run Git: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("Could not open Git input.")?;
    std::thread::scope(|scope| {
        let writer = scope.spawn(move || stdin.write_all(input));
        let output = child.wait_with_output().map_err(|e| e.to_string())?;
        let written = writer.join().map_err(|_| "Could not send Git input.")?;
        if output.status.success() || output.status.code() == Some(1) {
            written.map_err(|e| format!("Could not send Git input: {e}"))?;
            Ok(output)
        } else {
            Err(String::from_utf8_lossy(&output.stderr).trim().into())
        }
    })
}

/// List just one directory, including project-free scratch folders.
/// In Git checkouts, ignore rules are honored while tracked files remain visible.
pub fn list(root: &Path, path: &str) -> Result<Vec<FileEntry>, String> {
    let (full, relative) = resolve(root, path)?;
    if !full.is_dir() {
        return Err("Select a directory inside this task worktree.".into());
    }
    let mut entries = Vec::new();
    let mut input = Vec::new();
    for entry in fs::read_dir(full).map_err(|e| format!("Cannot list {path}: {e}"))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "A filename is not UTF-8.")?;
        if name.eq_ignore_ascii_case(".git") {
            continue;
        }
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if !kind.is_dir() && !kind.is_file() {
            continue;
        }
        let path = if relative.is_empty() {
            name.clone()
        } else {
            format!("{relative}/{name}")
        };
        input.extend_from_slice(path.as_bytes());
        input.push(0);
        entries.push(FileEntry {
            name,
            path,
            directory: kind.is_dir(),
        });
    }
    if !input.is_empty() && root.join(".git").exists() {
        let ignored = with_input(root, &["check-ignore", "--stdin", "-z"], &input)?;
        let ignored: HashSet<&[u8]> = ignored.stdout.split(|b| *b == 0).collect();
        entries.retain(|entry| !ignored.contains(entry.path.as_bytes()));
    }
    entries.sort_by(|a, b| {
        b.directory
            .cmp(&a.directory)
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(entries)
}

/// A Markdown file as a markdown tab shows it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MarkdownFile {
    pub text: String,
    /// When the file last changed, in milliseconds since the Unix epoch.
    pub modified: u64,
}

const MARKDOWN_LIMIT: u64 = 2 * 1024 * 1024;

/// Whether a path names a Markdown file, by its extension.
pub fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["md", "markdown", "mdx"].contains(&e.to_ascii_lowercase().as_str()))
}

/// Reads a Markdown file for a markdown tab, or None when it has not changed since
/// `since`, the `modified` of the last read, so a tab can check often for little cost.
pub fn read_markdown(path: &Path, since: Option<u64>) -> Result<Option<MarkdownFile>, String> {
    if !is_markdown(path) {
        return Err(format!("{} is not a Markdown file.", path.display()));
    }
    let meta = fs::metadata(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("{} is not a file.", path.display()));
    }
    if meta.len() > MARKDOWN_LIMIT {
        return Err(format!("{} is larger than 2 MB.", path.display()));
    }
    let modified = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |time| time.as_millis() as u64);
    if since == Some(modified) {
        return Ok(None);
    }
    let bytes = fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    let text =
        String::from_utf8(bytes).map_err(|_| format!("{} is not UTF-8 text.", path.display()))?;
    Ok(Some(MarkdownFile { text, modified }))
}
