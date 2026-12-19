//! The config folder is a Git repository, and the daemons are each other's remotes. Git
//! runs `git-remote-ht2` for `ht2://DEVICE/config` URLs; the helper reaches that device's
//! daemon through the transport, and the daemon runs `git upload-pack` or `git
//! receive-pack` in its config folder. Pairing is the authentication: no server, no SSH.
use crate::git;
use ht2_client::transport::Stream;
use serde::{Deserialize, Serialize};
use std::{fs, path::Path, process::Stdio};
use tokio::{io::AsyncWriteExt, process::Child};

/// The Git service a stream asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GitService {
    /// Fetching and cloning.
    UploadPack,
    /// Pushing, which needs full scope: whoever pushes to the config can add a job that
    /// runs on every device.
    ReceivePack,
}

impl GitService {
    /// The service Git names in a remote helper's `connect` command.
    pub fn from_git(name: &str) -> Option<Self> {
        match name {
            "git-upload-pack" => Some(Self::UploadPack),
            "git-receive-pack" => Some(Self::ReceivePack),
            _ => None,
        }
    }

    fn command(self) -> &'static str {
        match self {
            Self::UploadPack => "upload-pack",
            Self::ReceivePack => "receive-pack",
        }
    }
}

/// The first line of a stream to the config repository, instead of a greeting.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GitRequest {
    pub git: GitService,
}

/// The daemon's answer when the service runs; Git's own bytes follow it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GitOpen {
    pub serving: GitService,
}

/// Commits a config folder that is not in a repository yet, and lets other devices push
/// into its checked-out branch: `updateInstead` updates the files when they have no
/// uncommitted edits and refuses the push otherwise. A folder inside another repository,
/// such as a dotfiles checkout, is left to that repository.
pub fn prepare(dir: &Path) -> Result<(), String> {
    match git::text(dir, &["rev-parse", "--show-toplevel"]) {
        Ok(top) if same_folder(Path::new(&top), dir) => {}
        Ok(_) => return Ok(()),
        Err(_) => {
            // Configs from before local.lua existed have no .gitignore.
            let ignore = dir.join(".gitignore");
            if !ignore.exists() {
                fs::write(&ignore, "local.lua\n").map_err(|e| e.to_string())?;
            }
            git::output(dir, &["init", "-q"])?;
            git::output(dir, &["symbolic-ref", "HEAD", "refs/heads/main"])?;
            git::output(dir, &["add", "-A"])?;
            commit(dir, "Start the heffatron2000 config")?;
        }
    }
    git::output(
        dir,
        &["config", "receive.denyCurrentBranch", "updateInstead"],
    )?;
    Ok(())
}

/// Commits with the user's Git identity, or a stand-in when Git has none, as on a fresh Pi.
fn commit(dir: &Path, message: &str) -> Result<(), String> {
    let mut args = Vec::new();
    if git::text(dir, &["config", "user.email"]).is_err() {
        args.extend([
            "-c",
            "user.name=heffatron2000",
            "-c",
            "user.email=heffatron2000@localhost",
        ]);
    }
    args.extend(["commit", "-q", "--allow-empty", "-m", message]);
    git::output(dir, &args).map(|_| ())
}

fn same_folder(a: &Path, b: &Path) -> bool {
    matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

/// Starts `service` in `dir`, for [`pipe`].
pub fn start(dir: &Path, service: GitService) -> Result<Child, String> {
    tokio::process::Command::new(crate::harness::executable("git")?)
        .arg(service.command())
        .arg(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Could not run Git: {e}"))
}

/// Answers that `service` runs, then joins `stream` to `child` until Git is done.
pub async fn pipe(mut child: Child, service: GitService, stream: Box<dyn Stream>) {
    let (Some(mut stdin), Some(mut stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return;
    };
    let (mut read, mut write) = tokio::io::split(stream);
    let mut answer = serde_json::to_vec(&GitOpen { serving: service }).unwrap_or_default();
    answer.push(b'\n');
    if write.write_all(&answer).await.is_err() {
        return;
    }
    // Git's input ends when the device hangs up; its output ends when it is done.
    let input = tokio::spawn(async move {
        let _ = tokio::io::copy(&mut read, &mut stdin).await;
    });
    let _ = tokio::io::copy(&mut stdout, &mut write).await;
    let _ = write.shutdown().await;
    input.abort();
    let _ = child.wait().await;
}
