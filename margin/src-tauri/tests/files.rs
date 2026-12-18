use margin_core::{files, git};
use std::{
    fs,
    path::{Path, PathBuf},
};

struct Repo {
    _temp: tempfile::TempDir,
    root: PathBuf,
}

impl Repo {
    fn new(entries: &[(&str, &str)]) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let repo = temp.path().join("repo");
        fs::create_dir(&repo).unwrap();
        run(&repo, &["init", "-b", "main"]);
        run(&repo, &["config", "user.name", "Margin"]);
        run(&repo, &["config", "user.email", "test@example.invalid"]);
        run(&repo, &["config", "core.autocrlf", "false"]);
        for (name, content) in entries {
            let path = repo.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
        run(&repo, &["add", "."]);
        run(&repo, &["commit", "--allow-empty", "-m", "base"]);
        let base = git::text(&repo, &["rev-parse", "HEAD"]).unwrap();
        let root = temp.path().join("worktree");
        run(
            &repo,
            &[
                "worktree",
                "add",
                "-b",
                "task",
                root.to_str().unwrap(),
                &base,
            ],
        );
        Self { _temp: temp, root }
    }

    fn write(&self, path: &str, content: impl AsRef<[u8]>) {
        fs::write(self.root.join(path), content).unwrap();
    }
}

fn run(root: &Path, args: &[&str]) {
    git::output(root, args).unwrap();
}

#[test]
fn lists_one_level_dirs_first_with_git_ignore_negations_and_tracked_exceptions() {
    let repo = Repo::new(&[
        ("src/nested/file.rs", "ok"),
        ("z.txt", "z"),
        ("tracked.log", "keep"),
    ]);
    repo.write(".gitignore", "node_modules/\ndist/\n*.log\n!keep.log\n");
    for dir in ["node_modules", "dist", "empty"] {
        fs::create_dir(repo.root.join(dir)).unwrap();
    }
    repo.write("skip.log", "skip");
    repo.write("keep.log", "keep");
    let before = git::output(&repo.root, &["status", "--porcelain=v1", "-z"])
        .unwrap()
        .stdout;
    let entries = files::list(&repo.root, "").unwrap();
    let paths: Vec<_> = entries.iter().map(|entry| entry.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "empty",
            "src",
            ".gitignore",
            "keep.log",
            "tracked.log",
            "z.txt"
        ]
    );
    assert!(entries[0].directory && entries[1].directory && !entries[2].directory);
    let nested = files::list(&repo.root, "src").unwrap();
    assert_eq!(nested.len(), 1);
    assert_eq!(nested[0].path, "src/nested");
    assert_eq!(
        files::list(&repo.root, "src/nested").unwrap()[0].path,
        "src/nested/file.rs"
    );
    assert!(files::list(&repo.root, "z.txt").is_err());
    assert_eq!(
        git::output(&repo.root, &["status", "--porcelain=v1", "-z"])
            .unwrap()
            .stdout,
        before
    );
}

#[test]
fn rejects_unsafe_directory_paths() {
    let repo = Repo::new(&[("good", "ok")]);
    for path in [
        "../repo/good",
        "/etc/passwd",
        "src/../../good",
        ".git",
        ".git/config",
        "C:\\windows",
        "./good",
    ] {
        assert!(files::list(&repo.root, path).is_err(), "{path}");
    }
}

#[cfg(unix)]
#[test]
fn rejects_symlink_directories_and_skips_nonregular_entries() {
    use std::os::unix::fs::symlink;
    let repo = Repo::new(&[("dir/good", "ok")]);
    symlink("dir/good", repo.root.join("link")).unwrap();
    symlink("dir", repo.root.join("linked-dir")).unwrap();
    symlink("/etc", repo.root.join("outside")).unwrap();
    assert!(files::list(&repo.root, "linked-dir").is_err());
    assert!(files::list(&repo.root, "outside").is_err());
    assert!(std::process::Command::new("mkfifo")
        .arg(repo.root.join("fifo"))
        .status()
        .unwrap()
        .success());
    let entries = files::list(&repo.root, "").unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].path, "dir");
}

#[test]
fn markdown_tabs_read_only_markdown_and_again_only_after_it_changes() {
    let temp = tempfile::tempdir().unwrap();
    let notes = temp.path().join("Plan.MD");
    fs::write(&notes, "# Plan\n").unwrap();
    let first = files::read_markdown(&notes, None).unwrap().unwrap();
    assert_eq!(first.text, "# Plan\n");
    // Unchanged since the last read: nothing to send.
    assert_eq!(
        files::read_markdown(&notes, Some(first.modified)).unwrap(),
        None
    );
    // Saved again: the new text. The time is set, so a coarse clock cannot hide it.
    fs::write(&notes, "# Plan\n\nDone.\n").unwrap();
    let later = std::time::UNIX_EPOCH + std::time::Duration::from_millis(first.modified + 5000);
    fs::File::options()
        .write(true)
        .open(&notes)
        .unwrap()
        .set_modified(later)
        .unwrap();
    let changed = files::read_markdown(&notes, Some(first.modified))
        .unwrap()
        .unwrap();
    assert_eq!(changed.text, "# Plan\n\nDone.\n");

    let secret = temp.path().join("id_rsa");
    fs::write(&secret, "key").unwrap();
    assert!(files::read_markdown(&secret, None).is_err());
    let big = temp.path().join("big.md");
    fs::write(&big, vec![b'a'; 2 * 1024 * 1024 + 1]).unwrap();
    assert!(files::read_markdown(&big, None).is_err());
    assert!(files::read_markdown(&temp.path().join("missing.md"), None).is_err());
    let binary = temp.path().join("binary.md");
    fs::write(&binary, [0xff, 0xfe, 0x00]).unwrap();
    assert!(files::read_markdown(&binary, None).is_err());
}
