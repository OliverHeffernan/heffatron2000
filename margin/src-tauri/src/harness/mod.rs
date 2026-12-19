//! A neutral interface over local agent CLIs. Everything outside this module
//! talks to a harness only through these types and never names a specific CLI.
//! To add a CLI, implement `Harness` and `Session` in a new submodule and list
//! it in `all()`.
use crate::model::{Approval, HarnessInfo, ModelOption};
use async_trait::async_trait;
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

pub mod amp;
pub mod claude;
pub mod codex;
pub mod opencode;
mod process;
pub use process::executable;

/// A coding session: it edits the checkout, and risky actions arrive as approval requests.
pub struct SessionConfig<'a> {
    /// None uses the CLI's own default model.
    pub model: Option<&'a str>,
    /// None uses the CLI's default reasoning level for the model.
    pub effort: Option<&'a str>,
    /// A thread ID from an earlier session of this harness to continue.
    pub resume: Option<&'a str>,
    /// Folders outside the checkout that coding turns may also edit, such as the app's config.
    pub writable: &'a [PathBuf],
    /// The checkout's Git folders, which commits and branches write: its shared one and,
    /// for a worktree, its own one inside it.
    pub git: &'a [PathBuf],
}

/// One part of a turn's input.
pub enum Input {
    Text(String),
    /// An image file the model should see, such as a screenshot.
    Image {
        path: PathBuf,
        mime_type: String,
    },
}

/// What happened during a turn, in terms the app understands. Item IDs are
/// unique across turns of the same thread.
pub enum Event {
    AssistantDelta {
        item: String,
        text: String,
    },
    /// The complete text of an assistant message, replacing any deltas.
    AssistantMessage {
        item: String,
        text: String,
    },
    CommandStarted {
        item: String,
        command: String,
        cwd: Option<String>,
    },
    CommandOutput {
        item: String,
        text: String,
    },
    CommandCompleted {
        item: String,
        command: String,
        cwd: Option<String>,
        exit_code: Option<i32>,
        output: Option<String>,
    },
    /// Files may have changed. The summary is set once the change is complete.
    FileChange {
        summary: Option<String>,
    },
    /// A tool call that neither runs a command nor edits files, such as a search.
    ToolUsed {
        summary: String,
    },
    ApprovalRequested(Approval),
    ApprovalResolved(String),
    /// A request the app refused because it cannot handle it.
    Unsupported(String),
    /// Something the user should know that does not end the turn, such as a warning
    /// or an error the CLI is retrying.
    Notice(String),
    /// A notice the thread needs only once, such as a failure the CLI reports each time
    /// it starts, every turn: it is not added again while the thread already shows it.
    NoticeOnce(String),
    /// The agent called the harness's ask-the-user tool, which the app answers by
    /// telling it to ask in its final message; the turn then ends waiting on the user.
    AskedUser,
    TurnEnded(TurnEnd),
}

pub enum TurnEnd {
    /// The final answer of the turn.
    Completed(String),
    Interrupted,
    Failed(String),
    /// The CLI stopped or its pipe broke, with the reason, such as the end of its stderr.
    Disconnected(String),
}

#[async_trait]
pub trait Harness: Send + Sync {
    fn info(&self) -> HarnessInfo;
    async fn version(&self, executable: &str) -> Result<String, String>;
    /// Whether the CLI is signed in, and a label for the account.
    async fn account(&self, executable: &str, cwd: &Path)
        -> Result<(bool, Option<String>), String>;
    async fn models(&self, executable: &str, cwd: &Path) -> Result<Vec<ModelOption>, String>;
    async fn start(
        &self,
        executable: &str,
        cwd: &Path,
        config: SessionConfig<'_>,
    ) -> Result<Arc<dyn Session>, String>;
}

/// One running conversation thread. Turns run one at a time.
#[async_trait]
pub trait Session: Send + Sync {
    /// Persist this to continue the conversation in a later session. Known once the
    /// first `send` returns; a CLI may name a new thread only when it reads input.
    fn thread_id(&self) -> String;
    /// Starts a turn with the given input parts, in order.
    async fn send(&self, input: &[Input]) -> Result<(), String>;
    /// Adds the user's input to the running turn, which reads it as soon as it can.
    async fn steer(&self, input: &[Input]) -> Result<(), String>;
    /// The next event of the current turn.
    async fn next_event(&self) -> Event;
    async fn interrupt(&self) -> Result<(), String>;
    async fn respond(&self, approval_id: &str, accept: bool) -> Result<(), String>;
    async fn close(&self);
}

pub fn all() -> [&'static dyn Harness; 4] {
    [
        &codex::Codex,
        &claude::Claude,
        &amp::Amp,
        &opencode::Opencode,
    ]
}

pub fn get(id: &str) -> Result<&'static dyn Harness, String> {
    all()
        .into_iter()
        .find(|harness| harness.info().id == id)
        .ok_or_else(|| format!("Unknown agent CLI \"{id}\"."))
}

/// Renders a JSON value for display: strings as-is, anything else as JSON.
pub(crate) fn display(value: &Value) -> String {
    value
        .as_str()
        .map(String::from)
        .unwrap_or_else(|| serde_json::to_string(value).unwrap_or_default())
}
