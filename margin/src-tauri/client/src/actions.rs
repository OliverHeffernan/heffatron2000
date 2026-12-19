//! App actions: the changes to workspaces, panes and tabs that agents, Heff, `ht2`,
//! init.lua and scheduled jobs ask for, and how each one went. The daemon checks and
//! applies them; clients send the batches a key or palette command evaluated to.
pub use crate::layout::Edge;
use serde::{de::Error as _, Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// What a new tab holds.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum Open {
    /// A shell, in `cwd` or the thread's working directory.
    Terminal {
        #[serde(default)]
        cwd: Option<String>,
    },
    /// A thread's chat: an existing thread by ID, or a new one to start.
    Chat(Chat),
    /// A web page.
    Browser(String),
    /// A Markdown file rendered, by its path.
    Markdown(String),
    /// Neovim on a file in the thread's working directory.
    File {
        path: String,
        #[serde(default)]
        line: Option<u32>,
    },
}

/// The chat a tab opens: `"thread ID"`, or `{ prompt, agent, model, folder, title,
/// branch | worktree }` for a new thread, which the backend starts before the window opens
/// its chat, so the window only ever sees thread IDs.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(untagged)]
pub enum Chat {
    Thread(String),
    New(NewChat),
}

impl<'de> Deserialize<'de> for Chat {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match Value::deserialize(deserializer)? {
            Value::String(id) => Ok(Chat::Thread(id)),
            value @ Value::Object(_) => serde_json::from_value(value)
                .map(Chat::New)
                .map_err(|e| D::Error::custom(format!("in chat: {e}"))),
            _ => Err(D::Error::custom(
                "chat is a thread ID, or { prompt, agent, model, folder, title, branch or worktree } for a new thread",
            )),
        }
    }
}

/// A new thread for a chat tab. `folder` is the folder it works in: its Git checkout,
/// as `ht2` does, or the folder itself outside Git. `branch` gives it that branch: the
/// checkout already on it, else a new worktree on it (made from the folder's current
/// branch if it does not exist yet). `worktree` is an existing checkout to work in.
#[derive(Deserialize, Serialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct NewChat {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
}

impl Open {
    /// The existing thread a chat tab shows, if this is one.
    pub fn thread(&self) -> Option<&str> {
        match self {
            Open::Chat(Chat::Thread(id)) => Some(id),
            _ => None,
        }
    }
    pub fn new_chat(&self) -> bool {
        matches!(self, Open::Chat(Chat::New(_)))
    }
}

/// One change to the window. Workspaces, panes and tabs are named by an ID from the
/// `app` context, "here" (where this thread's chat is), "active" (what is on screen and
/// focused), or "@label" for something an earlier action in the block made with "as".
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum AppAction {
    NewWorkspace {
        #[serde(default)]
        folder: Option<String>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        open: Option<Open>,
        #[serde(default)]
        focus: bool,
        #[serde(default, rename = "as")]
        label: Option<String>,
    },
    SelectWorkspace {
        workspace: String,
    },
    RenameWorkspace {
        workspace: String,
        name: String,
    },
    CloseWorkspace {
        workspace: String,
    },
    OpenTab {
        #[serde(default)]
        workspace: Option<String>,
        #[serde(default)]
        pane: Option<String>,
        open: Open,
        #[serde(default)]
        focus: bool,
        #[serde(default, rename = "as")]
        label: Option<String>,
    },
    Split {
        #[serde(default)]
        pane: Option<String>,
        #[serde(default)]
        tab: Option<String>,
        edge: Edge,
        #[serde(default)]
        open: Option<Open>,
        #[serde(default)]
        focus: bool,
        #[serde(default, rename = "as")]
        label: Option<String>,
    },
    MoveTab {
        tab: String,
        pane: String,
        #[serde(default)]
        before: Option<String>,
    },
    SwapPanes {
        pane: String,
        with: String,
    },
    Focus {
        #[serde(default)]
        tab: Option<String>,
        #[serde(default)]
        pane: Option<String>,
    },
    Resize {
        pane: String,
        ratio: f64,
    },
    CloseTab {
        tab: String,
    },
    Type {
        tab: String,
        text: String,
        /// Heff only: press Enter after the text, in a terminal Heff opened.
        #[serde(default, skip_serializing_if = "is_false")]
        run: bool,
    },
    /// Heff only: asks the user to confirm clearing Heff's conversation.
    ClearHeffContext {},
    /// Heff only: a new top-level thread, like one the user starts, optionally with a
    /// first task. "as" names it for {"chat": "@label"} later in the block.
    NewThread {
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        prompt: Option<String>,
        #[serde(default)]
        agent: Option<String>,
        #[serde(default)]
        model: Option<String>,
        #[serde(default)]
        folder: Option<String>,
        /// In a Git checkout, give the thread its own worktree and branch.
        #[serde(default, skip_serializing_if = "is_false")]
        worktree: bool,
        /// The new worktree's branch name, such as one for a pull request.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
        /// The local or remote-tracking branch the new worktree starts from.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base: Option<String>,
        #[serde(default, rename = "as")]
        label: Option<String>,
    },
}

fn is_false(value: &bool) -> bool {
    !value
}

impl AppAction {
    pub fn name(&self) -> &'static str {
        match self {
            Self::NewWorkspace { .. } => "new_workspace",
            Self::SelectWorkspace { .. } => "select_workspace",
            Self::RenameWorkspace { .. } => "rename_workspace",
            Self::CloseWorkspace { .. } => "close_workspace",
            Self::OpenTab { .. } => "open_tab",
            Self::Split { .. } => "split",
            Self::MoveTab { .. } => "move_tab",
            Self::SwapPanes { .. } => "swap_panes",
            Self::Focus { .. } => "focus",
            Self::Resize { .. } => "resize",
            Self::CloseTab { .. } => "close_tab",
            Self::Type { .. } => "type",
            Self::ClearHeffContext {} => "clear_heff_context",
            Self::NewThread { .. } => "new_thread",
        }
    }
    /// Whether the action changes what is on screen or where the keyboard is, which is
    /// the only time an action brings the window forward.
    pub fn asks_focus(&self) -> bool {
        match self {
            Self::SelectWorkspace { .. } | Self::Focus { .. } => true,
            Self::NewWorkspace { focus, .. }
            | Self::OpenTab { focus, .. }
            | Self::Split { focus, .. } => *focus,
            _ => false,
        }
    }
    pub fn label(&self) -> Option<&str> {
        match self {
            Self::NewWorkspace { label, .. }
            | Self::OpenTab { label, .. }
            | Self::Split { label, .. }
            | Self::NewThread { label, .. } => label.as_deref(),
            _ => None,
        }
    }
    /// Every workspace, pane or tab the action names.
    pub fn references(&self) -> Vec<&str> {
        let all: Vec<Option<&String>> = match self {
            Self::NewWorkspace { .. } | Self::ClearHeffContext {} | Self::NewThread { .. } => {
                vec![]
            }
            Self::SelectWorkspace { workspace }
            | Self::RenameWorkspace { workspace, .. }
            | Self::CloseWorkspace { workspace } => vec![Some(workspace)],
            Self::OpenTab {
                workspace, pane, ..
            } => vec![workspace.as_ref(), pane.as_ref()],
            Self::Split { pane, tab, .. } | Self::Focus { pane, tab } => {
                vec![pane.as_ref(), tab.as_ref()]
            }
            Self::MoveTab { tab, pane, before } => vec![Some(tab), Some(pane), before.as_ref()],
            Self::SwapPanes { pane, with } => vec![Some(pane), Some(with)],
            Self::Resize { pane, .. } => vec![Some(pane)],
            Self::CloseTab { tab } | Self::Type { tab, .. } => vec![Some(tab)],
        };
        all.into_iter().flatten().map(String::as_str).collect()
    }
    /// Every workspace, pane or tab the action names, to change in place.
    pub fn references_mut(&mut self) -> Vec<&mut String> {
        let all: Vec<Option<&mut String>> = match self {
            Self::NewWorkspace { .. } | Self::ClearHeffContext {} | Self::NewThread { .. } => {
                vec![]
            }
            Self::SelectWorkspace { workspace }
            | Self::RenameWorkspace { workspace, .. }
            | Self::CloseWorkspace { workspace } => vec![Some(workspace)],
            Self::OpenTab {
                workspace, pane, ..
            } => vec![workspace.as_mut(), pane.as_mut()],
            Self::Split { pane, tab, .. } | Self::Focus { pane, tab } => {
                vec![pane.as_mut(), tab.as_mut()]
            }
            Self::MoveTab { tab, pane, before } => vec![Some(tab), Some(pane), before.as_mut()],
            Self::SwapPanes { pane, with } => vec![Some(pane), Some(with)],
            Self::Resize { pane, .. } => vec![Some(pane)],
            Self::CloseTab { tab } | Self::Type { tab, .. } => vec![Some(tab)],
        };
        all.into_iter().flatten().collect()
    }
    /// What the action opens in a new tab, if anything.
    pub fn open_mut(&mut self) -> Option<&mut Open> {
        match self {
            Self::NewWorkspace { open, .. } | Self::Split { open, .. } => open.as_mut(),
            Self::OpenTab { open, .. } => Some(open),
            _ => None,
        }
    }
    /// Whether the action opens a new shell, which its label then stands for.
    pub fn opens_terminal(&self) -> bool {
        let terminal = |open: &Option<Open>| matches!(open, None | Some(Open::Terminal { .. }));
        match self {
            Self::NewWorkspace { open, .. } => terminal(open),
            Self::OpenTab { open, .. } => matches!(open, Open::Terminal { .. }),
            // With a tab and nothing to open, split moves an existing tab.
            Self::Split { open, tab, .. } => terminal(open) && (open.is_some() || tab.is_none()),
            _ => false,
        }
    }
}

/// An accepted action, numbered as it was in the block.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Numbered {
    pub index: usize,
    #[serde(flatten)]
    pub action: AppAction,
}

impl<'de> Deserialize<'de> for Numbered {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut fields = serde_json::Map::<String, Value>::deserialize(deserializer)?;
        let index = fields
            .remove("index")
            .and_then(|index| index.as_u64())
            .ok_or_else(|| D::Error::missing_field("index"))?;
        let action = serde_json::from_value(Value::Object(fields)).map_err(D::Error::custom)?;
        Ok(Self {
            index: index as usize,
            action,
        })
    }
}

/// What the window is asked to do for one turn.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppActionBatch {
    pub id: String,
    pub task_id: String,
    pub actions: Vec<Numbered>,
}

/// How the window applied one action: what it did, with the IDs it made, or why not.
#[derive(Deserialize, Serialize, Clone, Debug, Default, PartialEq)]
pub struct ActionResult {
    pub index: usize,
    pub ok: bool,
    pub summary: String,
    /// The terminal tab the action opened, if it opened one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<String>,
    /// What the action made or opened: its workspace, pane and tab, and the thread
    /// whose chat it shows or that it started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    /// The device it was applied on, when Heff sent it to another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
}
