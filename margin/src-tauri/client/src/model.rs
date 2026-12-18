use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

/// The ID of Heff, the user's meta-agent: one persistent conversation that is never
/// listed with the threads or shown as a tab, only in its floating window.
pub const HEFF_ID: &str = "heff";

pub fn id() -> String {
    Uuid::new_v4().to_string()
}
pub fn now() -> String {
    Utc::now().to_rfc3339()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Branch {
    pub name: String,
    pub r#ref: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectBranch {
    pub name: String,
    pub r#ref: String,
    pub checkout_path: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckoutMode {
    New,
    Reuse,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateTaskOptions {
    pub branch_ref: String,
    pub checkout_mode: CheckoutMode,
    /// The new worktree's branch name, such as one for a pull request. Without it the
    /// branch is named after the thread, as margin/task-<ID>.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_branch: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckoutIdentity {
    pub git_dir: String,
    pub common_dir: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelOption {
    /// Selectable model slug, not the catalog's internal ID.
    pub id: String,
    pub name: String,
    pub description: String,
    pub is_default: bool,
    /// Reasoning levels this model accepts, such as "low" or "high". Empty when it has none.
    pub efforts: Vec<String>,
    /// The level the CLI uses for this model when none is chosen, when it says.
    pub default_effort: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalEvent {
    pub session_id: String,
    /// How many bytes of output came before `data`, so a client that attached with a
    /// [`TerminalScreen`] skips the output its screen already shows.
    #[serde(default)]
    pub offset: u64,
    pub data: Vec<u8>,
    pub exited: bool,
    pub exit_code: Option<u32>,
}

/// A terminal as it looks now, for a client attaching to it: bytes that redraw its
/// scrollback, screen, cursor and input modes in an empty terminal of the same size.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalScreen {
    pub data: Vec<u8>,
    /// The output `data` covers; later [`TerminalEvent`]s start here.
    pub offset: u64,
    pub cols: u16,
    pub rows: u16,
}

/// Reply text a coding turn streamed into a thread's message, which the window appends.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamedText {
    pub task_id: String,
    pub message_id: String,
    pub text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub role: String,
    pub text: String,
    pub created_at: String,
    /// Files the user attached to this message.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<Attachment>,
    /// For a "terminal" message, whose text is an inline terminal's transcript: how many
    /// bytes of it the agent has already been given.
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub delivered: usize,
    /// For a "terminal" message: its transcript with colours and attributes kept as SGR
    /// escape sequences, so a reopened chat shows the terminal as it looked. Only for
    /// display; the agent gets the plain text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub styled: Option<String>,
    /// For a "thread" message: the ID of the thread whose agent sent it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
}
fn is_zero_usize(value: &usize) -> bool {
    *value == 0
}
impl Message {
    pub fn new(role: &str, text: &str) -> Self {
        Self {
            id: id(),
            role: role.into(),
            text: text.into(),
            created_at: now(),
            attachments: Vec::new(),
            delivered: 0,
            styled: None,
            from: None,
        }
    }
}

/// A file attached to a chat message, saved in the app's data folder outside the checkout.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub name: String,
    pub path: String,
    pub mime_type: String,
    pub size: u64,
}
impl Attachment {
    /// Whether the agent CLIs accept this file as an image input.
    pub fn is_image(&self) -> bool {
        ["image/png", "image/jpeg", "image/gif", "image/webp"].contains(&self.mime_type.as_str())
    }
}

/// A file the user is attaching, as sent by the app: its contents are base64.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewAttachment {
    pub name: String,
    pub mime_type: String,
    pub data: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hunk {
    pub id: String,
    pub file: String,
    pub header: String,
    pub diff: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedFile {
    pub path: String,
    pub status: String,
    pub untracked: bool,
    pub binary: bool,
    pub omitted: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub id: String,
    pub created_at: String,
    pub fingerprint: String,
    pub base_commit: String,
    pub diff: String,
    pub hunks: Vec<Hunk>,
    pub files: Vec<ChangedFile>,
    pub stale: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Evidence {
    pub id: String,
    pub command: String,
    pub cwd: String,
    pub exit_code: Option<i32>,
    pub output: String,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub snapshot_id: Option<String>,
    pub stale: bool,
    #[serde(default)]
    pub fingerprint: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    pub id: String,
    pub method: String,
    pub command: String,
    pub cwd: String,
    pub reason: String,
    pub details: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub archived: bool,
    /// Frozen at creation; None means the CLI default, never the current app setting.
    #[serde(default)]
    pub model: Option<String>,
    /// Reasoning level, one the model listed. None means the CLI default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// The agent CLI this thread runs on, frozen at creation.
    #[serde(default = "default_harness")]
    pub harness: String,
    /// Set for a sub-thread: the thread whose agent started it. Sub-threads are
    /// shown inside their parent's chat rather than as threads of their own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    /// Empty for a project-free thread, whose worktree_path is a private scratch folder.
    pub repo_path: String,
    pub worktree_path: String,
    /// Frozen Git identity allows explicitly selected external checkouts, not arbitrary paths.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkout_identity: Option<CheckoutIdentity>,
    pub branch: String,
    pub thread_id: Option<String>,
    pub status: String,
    /// When the thread entered its current status. Missing for older threads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_since: Option<String>,
    pub messages: Vec<Message>,
    pub snapshots: Vec<Snapshot>,
    pub evidence: Vec<Evidence>,
    pub approvals: Vec<Approval>,
    pub error: Option<String>,
    pub created_at: String,
    pub base_commit: String,
    /// Messages from other threads accepted since the user last messaged this
    /// thread. Capped so threads cannot keep each other running unattended.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub automatic_messages: u32,
    /// Heff only: the terminal tabs Heff's own app actions opened, the only ones it may
    /// type into and run commands in. Pruned when they close.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub owned_terminals: Vec<String>,
}
impl Task {
    /// The thread as the app's window gets it: without its saved diffs and command
    /// output, which the window does not show.
    pub fn without_history(mut self) -> Self {
        self.snapshots = Vec::new();
        self.evidence = Vec::new();
        self
    }
    pub fn is_heff(&self) -> bool {
        self.id == HEFF_ID
    }
}
fn is_zero(value: &u32) -> bool {
    *value == 0
}
fn default_harness() -> String {
    "codex".into()
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "SavedSettings")]
pub struct Settings {
    /// The agent CLI new threads use unless another is chosen.
    pub harness: String,
    /// Executable paths by harness ID; a missing entry uses the harness default.
    pub executables: BTreeMap<String, String>,
    /// Default model for the default harness; None is the CLI default.
    pub model: Option<String>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            harness: default_harness(),
            executables: BTreeMap::new(),
            model: None,
        }
    }
}
/// Settings as saved by any version, including the single-CLI `codexPath` form.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedSettings {
    #[serde(default = "default_harness")]
    harness: String,
    #[serde(default)]
    executables: BTreeMap<String, String>,
    #[serde(default)]
    model: Option<String>,
    codex_path: Option<String>,
}
impl From<SavedSettings> for Settings {
    fn from(saved: SavedSettings) -> Self {
        let mut executables = saved.executables;
        if let Some(path) = saved.codex_path.filter(|p| p.trim() != "codex") {
            executables.entry("codex".into()).or_insert(path);
        }
        Self {
            harness: saved.harness,
            executables,
            model: saved.model,
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppState {
    pub tasks: Vec<Task>,
    pub settings: Settings,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessInfo {
    pub id: String,
    pub name: String,
    pub default_executable: String,
    pub setup_hint: String,
    /// The provider's mark as standalone SVG markup.
    pub icon: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessDiagnostics {
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub authenticated: Option<bool>,
    pub account_label: Option<String>,
    pub error: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostics {
    pub git_version: Option<String>,
    pub platform: String,
    pub error: Option<String>,
    pub harnesses: Vec<HarnessDiagnostics>,
}
