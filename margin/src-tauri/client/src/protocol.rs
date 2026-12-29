//! What a client and a daemon say to each other. Every connection starts with the
//! client's [`Hello`] and the daemon's [`Welcome`], one JSON line each; after that, the
//! client sends [`ClientFrame`]s and the daemon sends [`DaemonFrame`]s, one per line.
//!
//! Peers are often different versions: a phone or a Raspberry Pi lags the desktop. So
//! every enum here has an `Unknown` case that a newer message decodes to, a call the
//! daemon does not know gets an error reply rather than a dropped connection, and new
//! fields must be optional. The protocol describes data, never a screen.
use crate::layout::Workspaces;
use crate::model::{CreateTaskOptions, NewAttachment, StreamedText, Task, TerminalEvent};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

/// The version this build speaks. Raise it when a change is not backward compatible.
pub const PROTOCOL_VERSION: u32 = 1;
/// The oldest client version a daemon of this build still serves.
pub const OLDEST_SUPPORTED: u32 = 1;

/// A device in the group: a computer running a daemon, or a client such as the desktop app.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    /// Stable across restarts; addresses the device whatever transport reaches it.
    pub id: String,
    /// What people call it, such as "pi" or "Oliver's MacBook".
    pub name: String,
    pub kind: DeviceKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DeviceKind {
    Daemon,
    Desktop,
    Phone,
    /// The `ht2` command.
    Cli,
    #[serde(other)]
    Unknown,
}

/// What a daemon can do, so clients hide what it cannot instead of guessing. A headless
/// daemon, such as one on a Raspberry Pi, has no web views or system dialogs.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Capability {
    Threads,
    Terminals,
    /// Browser tabs a desktop client on the daemon's computer can load and drive.
    Browser,
    /// Reveal in Finder and open in Terminal, on the daemon's own screen.
    RevealFiles,
    /// The system folder picker on the daemon's own screen.
    SystemPicker,
    /// Neovim, for opening file references in a terminal tab.
    Editor,
    /// Git, for worktrees, branches and the config repository.
    Git,
    #[serde(other)]
    Unknown,
}

/// The client's first line.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hello {
    pub protocol: u32,
    pub device: Device,
    /// What this client can do for the daemon, such as load browser tabs.
    #[serde(default)]
    pub capabilities: Vec<Capability>,
}

/// The daemon's first line, once it accepts the client.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Welcome {
    pub protocol: u32,
    pub daemon: Device,
    pub capabilities: Vec<Capability>,
    /// The daemon's release, such as "0.1.42".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The commit its config folder is on, so a device that has not pulled shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_commit: Option<String>,
}

/// The daemon's first line when it refuses the client, such as for a protocol too old.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Refusal {
    pub refused: String,
}

/// A line from a client after the handshake.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ClientFrame {
    /// A request; the daemon answers with a [`DaemonFrame::Reply`] carrying the same `id`.
    Call { id: u64, call: Call },
    /// The answer to the daemon's [`DaemonFrame::Request`] with this `id`.
    Reply {
        id: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
}

/// A line from the daemon after the handshake.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum DaemonFrame {
    /// The answer to the call with this `id`: its value, or why it failed.
    Reply {
        id: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    Event {
        event: Event,
    },
    /// Something only a client can do, such as driving a browser tab it shows. The client
    /// answers with a [`ClientFrame::Reply`] carrying the same `id`.
    Request {
        id: u64,
        request: ClientRequest,
    },
    #[serde(other)]
    Unknown,
}

/// What a client asks the daemon to do.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(
    tag = "call",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Call {
    /// Every thread, without history, and the settings: [`crate::model::AppState`].
    State,
    /// One thread, without its saved diffs and command output: [`Task`].
    Task {
        task_id: String,
    },
    /// The agent CLIs the daemon can run: `Vec<`[`crate::model::HarnessInfo`]`>`.
    Harnesses,
    SendMessage {
        task_id: String,
        text: String,
        #[serde(default)]
        attachments: Vec<NewAttachment>,
    },
    Interrupt {
        task_id: String,
    },
    /// `decision` is "accept" or "decline".
    Approve {
        task_id: String,
        approval_id: String,
        decision: String,
    },
    /// A shell in a thread's worktree or in a folder, answering with its session ID. With
    /// `path`, Neovim opens that file at `line`.
    OpenTerminal {
        #[serde(default)]
        task_id: Option<String>,
        #[serde(default)]
        folder: Option<String>,
        cols: u16,
        rows: u16,
        #[serde(default)]
        path: Option<String>,
        #[serde(default)]
        line: Option<u32>,
        /// The tab showing it, so app actions can type into it.
        #[serde(default)]
        tab_id: Option<String>,
    },
    WriteTerminal {
        session_id: String,
        data: String,
    },
    ResizeTerminal {
        session_id: String,
        cols: u16,
        rows: u16,
    },
    TerminalState {
        session_id: String,
    },
    CloseTerminal {
        session_id: String,
    },
    /// Shows a running terminal on this client at this size: answers its screen as a
    /// [`crate::model::TerminalScreen`], and its output follows as terminal events.
    AttachTerminal {
        session_id: String,
        cols: u16,
        rows: u16,
    },
    /// This client no longer shows the terminal; it keeps running, sized for the rest.
    DetachTerminal {
        session_id: String,
    },
    /// Removes the Git worktrees closed workspaces were in when they have nothing
    /// uncommitted, keeping `keep` and running threads' folders. Answers with the removed.
    RemoveCleanWorktrees {
        folders: Vec<String>,
        keep: Vec<String>,
    },

    /// The models an agent CLI offers.
    ListModels {
        harness: String,
    },
    CreateTask {
        repo_path: String,
        title: String,
        #[serde(default)]
        model: Option<String>,
        #[serde(default)]
        options: Option<CreateTaskOptions>,
        #[serde(default)]
        harness: Option<String>,
        #[serde(default)]
        effort: Option<String>,
    },
    /// A chat in `folder`, as `ht2` starts one from a terminal.
    NewChat {
        folder: String,
        #[serde(default)]
        harness: Option<String>,
    },
    SetTaskArchived {
        task_id: String,
        archived: bool,
    },
    RenameTask {
        task_id: String,
        title: String,
    },
    SetTaskModel {
        task_id: String,
        #[serde(default)]
        model: Option<String>,
    },
    /// Re-reads a thread's checkout, such as after the user changed files.
    RefreshTask {
        task_id: String,
    },
    /// Adds a message to the running turn.
    SteerMessage {
        task_id: String,
        text: String,
        #[serde(default)]
        attachments: Vec<NewAttachment>,
    },
    ProvideSecrets {
        task_id: String,
        values: HashMap<String, String>,
    },
    CaptureDiff {
        task_id: String,
    },
    AddInlineTerminal {
        task_id: String,
    },
    SaveTerminalTranscript {
        task_id: String,
        message_id: String,
        text: String,
        #[serde(default)]
        styled: Option<String>,
    },
    /// The folder a thread works in.
    TaskWorktree {
        task_id: String,
    },
    /// Branches of the project at `repo_path`, for a new thread to start from.
    ProjectBranches {
        repo_path: String,
    },
    /// Branches a thread's changes can be compared with.
    Branches {
        task_id: String,
    },
    CompareBranch {
        task_id: String,
        base_ref: String,
    },
    /// Commits, checks and pull request of a thread, for its sidebar entry.
    ThreadDetails {
        task_id: String,
    },
    /// The Git state and pull request of a folder, for a chat's info panel.
    ThreadInfo {
        path: String,
        #[serde(default)]
        refresh_pr: bool,
    },
    ListFiles {
        task_id: String,
        path: String,
    },
    /// A Markdown file, or null when it has not changed since `since`.
    ReadMarkdown {
        path: String,
        #[serde(default)]
        since: Option<u64>,
    },
    /// An attached image, as base64.
    ReadAttachment {
        path: String,
    },
    /// An image file anywhere on the daemon's disk, as base64.
    ReadImage {
        path: String,
    },
    /// What a partly typed path on the daemon's disk could become.
    CompletePath {
        input: String,
        #[serde(default)]
        base: Option<String>,
        #[serde(default)]
        files: bool,
    },
    /// Custom icons for the projects at `repo_paths`, as data URLs by path.
    ProjectIcons {
        repo_paths: Vec<String>,
    },
    /// Sets a project's icon from an image file's bytes, in base64.
    SetProjectIcon {
        repo_path: String,
        file_name: String,
        data: String,
    },
    ResetProjectIcon {
        repo_path: String,
    },

    /// Heff's conversation, made the first time it is asked for.
    Heff,
    SendHeff {
        text: String,
        /// The key of the device whose window the user asked from, when another daemon forwards
        /// this to the home daemon, which hosts Heff. Heff's actions that name no device
        /// apply there.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
    },
    ClearHeff,

    /// The workspaces and their version, a [`VersionedWorkspaces`].
    Workspaces,
    /// Replaces the workspaces with `state`, a client's edit, if they are still at version
    /// `base`. Answers with a [`WorkspacesEdit`]: when another change came first, the edit
    /// is refused with the current workspaces, which the client then shows.
    SetWorkspaces {
        base: u64,
        state: Workspaces,
    },
    /// What this device keeps: values shared by every device, and its own, as a
    /// [`Preferences`].
    Preferences,
    /// Keeps `value` under `key`, for this device only unless `shared`; None forgets it.
    /// Every client of the same scope hears it as [`Event::Preference`].
    SetPreference {
        key: String,
        #[serde(default)]
        value: Option<Value>,
        #[serde(default)]
        shared: bool,
    },
    /// The pane with keyboard focus on this client, which "active" app actions act on.
    Focus {
        #[serde(default)]
        pane: Option<String>,
    },
    /// The workspaces as agents see them in their context.
    Layout,
    /// Applies app actions that [`Call::CheckActions`] accepted, as the user's own, and
    /// answers with their results in order.
    ApplyActions {
        actions: Value,
    },
    /// Runs a scheduled job now, as if it fell due.
    RunJob {
        name: String,
    },
    /// `heffatron.git.branches` or `.worktrees` for a folder on the daemon's computer,
    /// relative to `base`: `name` is "branches" or "worktrees".
    Git {
        name: String,
        folder: String,
        #[serde(default)]
        base: Option<String>,
    },
    /// Checks app actions that init.lua recorded, as `ht2 actions` does, and starts the
    /// chats they ask for. Answers with the accepted actions, numbered, for the window.
    CheckActions {
        actions: Value,
        #[serde(default)]
        folder: Option<String>,
    },

    /// The config folder's text files, for a client with no config folder of its own, such
    /// as a phone: a [`ConfigFiles`]. Leaves out Git's files and `local.lua`, which belongs
    /// to this computer alone.
    ConfigFiles,

    /// Stops the agent CLIs and shells, then the daemon itself.
    Shutdown,

    /// A one-time code another device joins the group with, granting it `scope`. Answers
    /// a [`PairingCode`].
    PairingCode {
        #[serde(default = "Scope::full")]
        scope: Scope,
    },
    /// Joins the group of the daemon that made `code`, from this daemon. Answers the
    /// [`Member`] joined.
    Join {
        code: String,
    },
    /// Sent by a device the daemon does not know yet, over the network, with the secret
    /// from a pairing code. Answers the daemon's [`Group`].
    Pair {
        secret: String,
        name: String,
        /// Where other daemons reach this one, `HOST:PORT`, if it is a daemon.
        #[serde(default)]
        address: Option<String>,
        kind: DeviceKind,
    },
    /// The group as this daemon knows it.
    Group,
    /// A member daemon's copy of the group, to merge.
    SyncGroup {
        group: Group,
    },
    /// Every member, with whether it answers and what it reports, as [`DeviceStatus`]es.
    Devices,
    /// Removes a device from the group, on every member.
    Unpair {
        key: String,
    },
    /// App actions Heff, on the home daemon, asked of this device, checked here by Heff's
    /// rules: `heff` is Heff without its history, with the terminals it opened on this
    /// device. Answers with [`ActionResult`](crate::actions::ActionResult)s, numbered as
    /// `actions` is.
    HeffActions {
        heff: Box<crate::model::Task>,
        actions: Value,
    },
    /// Makes a daemon the group's home: the hub for the config and Heff.
    SetHome {
        key: String,
    },
}

/// The answer to [`Call::ConfigFiles`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigFiles {
    /// The commit the folder is on, when it is a Git repository.
    #[serde(default)]
    pub commit: Option<String>,
    pub files: Vec<ConfigFile>,
}

/// A file in the config folder, by its path inside it with `/` between folders.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConfigFile {
    pub path: String,
    pub text: String,
}

/// What a paired device may do on every daemon in the group.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Scope {
    /// See threads, workspaces and terminals.
    Read,
    /// Also send messages, answer approvals and arrange workspaces.
    Chat,
    /// Everything: terminals, Heff, app actions and the group itself.
    Full,
}

impl Scope {
    pub fn full() -> Self {
        Scope::Full
    }
}

/// A device in the group, known by its key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    /// The fingerprint of its certificate; see `tailnet::fingerprint`.
    pub key: String,
    pub name: String,
    pub kind: DeviceKind,
    /// Where daemons reach it, `HOST:PORT` on the tailnet. None for clients.
    #[serde(default)]
    pub address: Option<String>,
    pub scope: Scope,
    /// Kept, so the removal reaches every member instead of the device coming back.
    #[serde(default)]
    pub revoked: bool,
    /// Milliseconds since 1970 of the last change; the newer copy wins a merge.
    pub updated: i64,
}

/// The devices in the group, as each daemon keeps and syncs them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub members: Vec<Member>,
    /// The home daemon's key.
    #[serde(default)]
    pub home: Option<String>,
    #[serde(default)]
    pub home_updated: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingCode {
    pub code: String,
    pub expires_in_secs: u64,
}

/// A member as `Devices` found it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceStatus {
    pub member: Member,
    /// This daemon itself.
    pub this: bool,
    pub home: bool,
    /// What it said when it answered.
    #[serde(default)]
    pub welcome: Option<Welcome>,
    /// Why it did not answer.
    #[serde(default)]
    pub error: Option<String>,
}

/// What the daemon asks of a client.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ClientRequest {
    /// An `ht2 browser` request for a client with [`Capability::Browser`], in the form
    /// `ht2` sends it.
    Browser { request: Value },
    #[serde(other)]
    Unknown,
}

/// What the daemon tells its clients as it happens.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "camelCase")]
pub enum Event {
    /// A thread as just saved, without its saved diffs and command output.
    Task(Box<Task>),
    /// Reply text streamed into a thread since it was last sent.
    Text(StreamedText),
    /// Heff as just saved.
    Heff(Box<Task>),
    /// Output from a terminal, or its exit.
    Terminal(TerminalEvent),
    /// The workspaces changed, a [`VersionedWorkspaces`]. `active` is the workspace this
    /// device shows: each device keeps its own.
    Workspaces(VersionedWorkspaces),
    /// A preference changed, shared or for this device.
    Preference(PreferenceChange),
    /// A file in the config folder changed; [`Call::ConfigFiles`] reads them again.
    Config,
    /// Something only a window can do, such as bringing a tab forward, loading a browser
    /// tab's page or showing a message. `raise` brings the window to the front.
    Window(Value),
    #[serde(other)]
    Unknown,
}

/// The workspaces, numbered by every change, so an edit made from a stale copy is refused.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VersionedWorkspaces {
    pub version: u64,
    pub state: Workspaces,
}

/// The answer to [`Call::SetWorkspaces`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspacesEdit {
    pub accepted: bool,
    pub version: u64,
    /// The current workspaces, when the edit was refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<Workspaces>,
}

/// What a device keeps in its daemon instead of on itself: views, recents and drafts.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Preferences {
    /// The same on every device, such as recent palette commands and message drafts.
    pub shared: serde_json::Map<String, Value>,
    /// This device's own, such as the sidebar's width.
    pub device: serde_json::Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PreferenceChange {
    pub key: String,
    /// None when it was forgotten.
    #[serde(default)]
    pub value: Option<Value>,
    pub shared: bool,
    /// The device it belongs to, for a device's own; clients only hear their own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
}
