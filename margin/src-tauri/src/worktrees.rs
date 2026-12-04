//! Removing a closed workspace's Git worktree, when nothing would be lost.
use crate::git;
use std::{
    fs,
    path::{Path, PathBuf},
};

/// The resolved path, in the plain form Git understands: on Windows, `C:\dir` rather
/// than the `\\?\C:\dir` that `fs::canonicalize` returns.
fn canonical(path: &Path) -> PathBuf {
    crate::terminal::plain_path(&fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()))
}

/// The linked worktree holding `folder`, with its repository's shared Git folder to run
/// `git worktree` from. None for a main checkout, which is never removed, or outside Git.
pub fn linked_worktree(folder: &Path) -> Option<(PathBuf, PathBuf)> {
    let paths = git::text(
        folder,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--show-toplevel",
            "--git-dir",
            "--git-common-dir",
        ],
    )
    .ok()?;
    let mut lines = paths.lines().map(|line| canonical(Path::new(line)));
    let (top, own, common) = (lines.next()?, lines.next()?, lines.next()?);
    (own != common).then_some((top, common))
}

/// Removes the linked worktree each of `folders` is in, unless it has uncommitted or
/// untracked changes, or a folder in `keep` (another workspace's, or a running thread's)
/// is inside it. Its branch is kept. Returns the worktrees it removed.
pub fn remove_clean(folders: &[PathBuf], keep: &[PathBuf]) -> Vec<PathBuf> {
    let keep: Vec<PathBuf> = keep.iter().map(|path| canonical(path)).collect();
    let mut removed = Vec::new();
    for folder in folders {
        let Some((top, common)) = linked_worktree(folder) else {
            continue;
        };
        if removed.contains(&top) || keep.iter().any(|path| path.starts_with(&top)) {
            continue;
        }
        let clean = git::text(&top, &["status", "--porcelain", "--untracked-files=all"])
            .is_ok_and(|changes| changes.is_empty());
        if !clean {
            continue;
        }
        // Without --force, Git itself refuses again if anything changed in the meantime.
        if git::output(&common, &["worktree", "remove", &top.to_string_lossy()]).is_ok() {
            removed.push(top);
        }
    }
    removed
}
