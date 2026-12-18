//! What a client and a daemon say to each other. Every connection starts with the
//! client's [`Hello`] and the daemon's [`Welcome`], one JSON line each; after that, the
//! client sends [`ClientFrame`]s and the daemon sends [`DaemonFrame`]s, one per line.
//!
//! Peers are often different versions: a phone or a Raspberry Pi lags the desktop. So
//! every enum here has an `Unknown` case that a newer message decodes to, a call the
//! daemon does not know gets an error reply rather than a dropped connection, and new
//! fields must be optional. The protocol describes data, never a screen.
use crate::model::{NewAttachment, StreamedText, Task, TerminalEvent};
use serde::{Deserialize, Serialize};
use serde_json::Value;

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
    #[serde(other)]
    Unknown,
}

/// The client's first line.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hello {
    pub protocol: u32,
    pub device: Device,
}

/// The daemon's first line, once it accepts the client.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Welcome {
    pub protocol: u32,
    pub daemon: Device,
    pub capabilities: Vec<Capability>,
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
    /// Window changes a thread's turn asked for. Until layouts move into the daemon, a
    /// desktop client applies them and reports the results.
    AppActions(Value),
    /// What `ht2` asked a window to show. Until layouts move into the daemon, a desktop
    /// client shows it.
    Window(Value),
    #[serde(other)]
    Unknown,
}
