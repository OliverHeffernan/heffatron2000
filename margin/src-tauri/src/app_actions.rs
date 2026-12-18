//! Changes to heffatron2000's own window that an agent asks for at the end of a turn,
//! with an `app-actions` block: workspaces, tabs, split panes, browser pages, and text
//! typed into terminals without pressing Enter. The backend checks what it can, such as
//! the block's shape, folders, files, links and typed text; the window, which owns the
//! layout, resolves the panes and tabs named and applies the rest.
use crate::model::Task;
use serde::{de::Error as _, Deserialize, Deserializer, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

pub const ACTIONS_PER_TURN: usize = 20;
/// The task ID on `ht2`'s batches, which act for the user like palette commands.
pub const CLI_ID: &str = "ht2";
const WORKSPACES_PER_TURN: usize = 5;
const TYPED_LIMIT: usize = 1000;
const NAME_LIMIT: usize = 64;
/// The window's layout as it last reported it, at most this large.
pub const LAYOUT_LIMIT: usize = 200_000;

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
    fn new_chat(&self) -> bool {
        matches!(self, Open::Chat(Chat::New(_)))
    }
}

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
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
    fn label(&self) -> Option<&str> {
        match self {
            Self::NewWorkspace { label, .. }
            | Self::OpenTab { label, .. }
            | Self::Split { label, .. }
            | Self::NewThread { label, .. } => label.as_deref(),
            _ => None,
        }
    }
    /// Every workspace, pane or tab the action names.
    fn references(&self) -> Vec<&str> {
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
    fn opens_terminal(&self) -> bool {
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
}

/// The actions in an agent's final answer, from its `app-actions` block.
pub fn requests(answer: &str) -> Option<Result<Vec<AppAction>, String>> {
    let body = crate::prompts::fenced_block(answer, "app-actions")?;
    Some(
        serde_json::from_str::<Vec<AppAction>>(body)
            .map_err(|e| format!("the app-actions block is not valid: {e}"))
            .and_then(|actions| {
                if actions.is_empty() || actions.len() > ACTIONS_PER_TURN {
                    Err(format!(
                        "a turn can ask for 1 to {ACTIONS_PER_TURN} app actions."
                    ))
                } else {
                    Ok(actions)
                }
            }),
    )
}

/// Checks each action and fills in what the window cannot know, such as the thread's
/// folder, a sub-thread's top-level chat and text with its control characters removed.
/// Returns the accepted actions and, for the others, their number and why.
pub fn check(
    actions: Vec<AppAction>,
    task: &Task,
    tasks: &[Task],
) -> (Vec<Numbered>, Vec<(usize, String)>) {
    // Heff has no project: its relative paths start from the home folder.
    let root = match crate::paths::home().filter(|_| task.is_heff()) {
        Some(home) => home,
        None => PathBuf::from(&task.worktree_path),
    };
    check_with(actions, &root, tasks, Some(task))
}

/// Like [`check`], for actions whose folders and files are relative to `root`, such as
/// the palette's commands, relative to the workspace on screen.
pub fn check_in(
    actions: Vec<AppAction>,
    root: &Path,
    tasks: &[Task],
) -> (Vec<Numbered>, Vec<(usize, String)>) {
    check_with(actions, root, tasks, None)
}

/// `task` is the thread whose turn asked, if a thread did; Heff's rules depend on it.
fn check_with(
    actions: Vec<AppAction>,
    root: &Path,
    tasks: &[Task],
    task: Option<&Task>,
) -> (Vec<Numbered>, Vec<(usize, String)>) {
    let heff = task.is_some_and(Task::is_heff);
    let mut accepted = Vec::new();
    let mut rejected = Vec::new();
    let mut labels: HashSet<String> = HashSet::new();
    // Labels of the shells this block opens, which Heff may type into.
    let mut terminal_labels: HashSet<String> = HashSet::new();
    // Labels of the threads this block makes, which {"chat": "@label"} opens.
    let mut thread_labels: HashSet<String> = HashSet::new();
    let mut workspaces = 0;
    for (index, action) in actions.into_iter().enumerate() {
        let label = action.label().map(String::from);
        let new_workspace = matches!(action, AppAction::NewWorkspace { .. });
        let opens_terminal = action.opens_terminal();
        let new_thread = matches!(action, AppAction::NewThread { .. });
        let result = (|| {
            if let Some(label) = &label {
                if !valid_label(label) {
                    return Err(format!(
                        "\"{label}\" is not a valid label: use 1 to 32 letters, digits, - or _."
                    ));
                }
                if labels.contains(label) {
                    return Err(format!("the label \"{label}\" is used twice."));
                }
            }
            for reference in action.references() {
                check_reference(reference, &labels)?;
            }
            if new_workspace && workspaces >= WORKSPACES_PER_TURN {
                return Err(format!(
                    "a turn can make at most {WORKSPACES_PER_TURN} workspaces."
                ));
            }
            heff_rules(&action, task, &terminal_labels)?;
            resolve(action, root, tasks, &thread_labels, heff)
        })();
        match result {
            Ok(action) => {
                if let Some(label) = label {
                    if opens_terminal {
                        terminal_labels.insert(label.clone());
                    }
                    if new_thread {
                        thread_labels.insert(label.clone());
                    }
                    labels.insert(label);
                }
                workspaces += usize::from(new_workspace);
                accepted.push(Numbered { index, action });
            }
            Err(error) => rejected.push((index, error)),
        }
    }
    (accepted, rejected)
}

/// What only Heff may do, and what it may not: Heff types, and runs commands, only in
/// the terminals it opened itself, never in the user's own.
fn heff_rules(
    action: &AppAction,
    task: Option<&Task>,
    terminal_labels: &HashSet<String>,
) -> Result<(), String> {
    let heff = task.filter(|task| task.is_heff());
    match action {
        AppAction::ClearHeffContext {} if heff.is_none() => {
            Err("only Heff can clear its own context.".into())
        }
        AppAction::NewThread { .. } if heff.is_none() => {
            Err("only Heff can make threads with new_thread; use a sub-threads block.".into())
        }
        // init.lua and ht2 act for the user; a coding thread makes sub-threads instead.
        _ if task.is_some() && heff.is_none() && starts_chat(action) => Err(
            "only Heff, init.lua and ht2 can start chats with {\"chat\": {...}}; use a sub-threads block."
                .into(),
        ),
        AppAction::Type { run: true, .. } if heff.is_none() => {
            Err("only Heff can run commands; type leaves the command for the user to run.".into())
        }
        AppAction::Type { tab, .. } if heff.is_some() => {
            let owned = match tab.strip_prefix('@') {
                Some(label) => terminal_labels.contains(label),
                None => heff.is_some_and(|heff| heff.owned_terminals.iter().any(|id| id == tab)),
            };
            if owned {
                Ok(())
            } else {
                Err(format!("Heff can only type into terminals it opened itself, and {tab} is not one of them. Open a terminal with open_tab, split or new_workspace (with \"as\") and type into that."))
            }
        }
        _ => Ok(()),
    }
}

fn starts_chat(action: &AppAction) -> bool {
    let mut action = action.clone();
    action.open_mut().is_some_and(|open| open.new_chat())
}

fn valid_label(label: &str) -> bool {
    (1..=32).contains(&label.len())
        && label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn check_reference(reference: &str, labels: &HashSet<String>) -> Result<(), String> {
    if reference.trim().is_empty() || reference.len() > 100 {
        return Err("a workspace, pane or tab reference is empty or too long.".into());
    }
    match reference.strip_prefix('@') {
        Some(label) if !labels.contains(label) => Err(format!(
            "\"{reference}\" names nothing an earlier action in this block made with \"as\"."
        )),
        _ => Ok(()),
    }
}

fn resolve(
    action: AppAction,
    root: &Path,
    tasks: &[Task],
    threads: &HashSet<String>,
    heff: bool,
) -> Result<AppAction, String> {
    let resolve_open = |open: Open| resolve_open_in(open, root, tasks, threads, heff, None);
    Ok(match action {
        AppAction::NewWorkspace {
            folder,
            name,
            open,
            focus,
            label,
        } => {
            // A workspace for a chat is in that chat's folder unless it names another. A
            // thread made earlier in the block, or a new chat, gets its folder once it
            // exists; a new chat starts in the workspace's folder when it names one.
            let folder = match (folder, open.as_ref().and_then(Open::thread)) {
                (Some(folder), _) => Some(folder_in(root, Some(&folder))?),
                (None, Some(id)) if id.starts_with('@') => None,
                (None, Some(id)) => match tasks.iter().find(|task| task.id == id) {
                    Some(task) => Some(thread_folder(task)),
                    None => Some(folder_in(root, None)?),
                },
                (None, None) if open.as_ref().is_some_and(Open::new_chat) => None,
                (None, None) => Some(folder_in(root, None)?),
            };
            let open = open
                .map(|open| resolve_open_in(open, root, tasks, threads, heff, folder.as_deref()))
                .transpose()?;
            AppAction::NewWorkspace {
                folder,
                name: name.map(|name| check_name(&name)).transpose()?,
                open,
                focus,
                label,
            }
        }
        AppAction::RenameWorkspace { workspace, name } => AppAction::RenameWorkspace {
            workspace,
            name: check_name(&name)?,
        },
        AppAction::OpenTab {
            workspace,
            pane,
            open,
            focus,
            label,
        } => {
            if workspace.is_some() && pane.is_some() {
                return Err("name a workspace or a pane, not both.".into());
            }
            AppAction::OpenTab {
                workspace,
                pane,
                open: resolve_open(open)?,
                focus,
                label,
            }
        }
        AppAction::Split {
            pane,
            tab,
            edge,
            open,
            focus,
            label,
        } => {
            if pane.is_some() && tab.is_some() {
                return Err("name a pane to split, or a tab to split off, not both.".into());
            }
            AppAction::Split {
                pane,
                tab,
                edge,
                open: open.map(resolve_open).transpose()?,
                focus,
                label,
            }
        }
        AppAction::Focus { tab, pane } => {
            if tab.is_some() == pane.is_some() {
                return Err("focus needs a tab or a pane.".into());
            }
            AppAction::Focus { tab, pane }
        }
        AppAction::Resize { pane, ratio } => {
            if !(0.1..=0.9).contains(&ratio) {
                return Err("ratio must be from 0.1 to 0.9.".into());
            }
            AppAction::Resize { pane, ratio }
        }
        AppAction::NewThread {
            title,
            prompt,
            agent,
            model,
            folder,
            worktree,
            branch,
            base,
            label,
        } => {
            let title = title.map(|title| title.trim().to_string());
            if title
                .as_ref()
                .is_some_and(|t| t.is_empty() || t.len() > 200 || t.contains('\n'))
            {
                return Err("a thread's title needs 1 to 200 bytes on one line.".into());
            }
            let prompt = prompt.filter(|prompt| !prompt.trim().is_empty());
            if prompt.as_ref().is_some_and(|p| p.len() > 100_000) {
                return Err("a thread's prompt can be at most 100,000 bytes.".into());
            }
            let blank =
                |value: &Option<String>| value.as_ref().is_some_and(|v| v.trim().is_empty());
            if blank(&agent) || blank(&model) || blank(&branch) || blank(&base) {
                return Err("leave agent, model, branch or base out rather than blank.".into());
            }
            if (worktree || branch.is_some() || base.is_some()) && folder.is_none() {
                return Err("worktree, branch and base need a folder in a Git repository.".into());
            }
            AppAction::NewThread {
                title,
                prompt,
                agent,
                model,
                folder: folder
                    .map(|folder| folder_in(root, Some(&folder)))
                    .transpose()?,
                worktree,
                branch,
                base,
                label,
            }
        }
        AppAction::Type { tab, text, run } => AppAction::Type {
            tab,
            text: typed(&text)?,
            run,
        },
        other => other,
    })
}

/// Text to type into a terminal: control characters, including newlines, are removed so
/// the user is the one who presses Enter and nothing runs without them.
/// A browser tab in the window's layout report, in whichever workspace holds it.
#[derive(Debug, PartialEq)]
pub struct LayoutBrowserTab {
    pub id: String,
    pub url: String,
    pub workspace: String,
}

/// Every browser tab in `layout`, the window's last layout report, workspace by workspace.
pub fn browser_tabs(layout: &Value) -> Vec<LayoutBrowserTab> {
    let list = |value: &Value, key: &str| value[key].as_array().cloned().unwrap_or_default();
    let mut tabs = Vec::new();
    for workspace in list(layout, "workspaces") {
        for pane in list(&workspace, "panes") {
            for tab in list(&pane, "tabs") {
                if let (Some("browser"), Some(id)) = (tab["kind"].as_str(), tab["id"].as_str()) {
                    tabs.push(LayoutBrowserTab {
                        id: id.to_owned(),
                        url: tab["url"].as_str().unwrap_or_default().to_owned(),
                        workspace: workspace["name"].as_str().unwrap_or_default().to_owned(),
                    });
                }
            }
        }
    }
    tabs
}

pub fn typed(text: &str) -> Result<String, String> {
    let clean: String = text.chars().filter(|c| !c.is_control()).collect();
    if clean.trim().is_empty() || clean.chars().count() > TYPED_LIMIT {
        return Err(format!(
            "type needs 1 to {TYPED_LIMIT} characters of text (control characters and newlines are removed)."
        ));
    }
    Ok(clean)
}

fn check_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > NAME_LIMIT || name.chars().any(char::is_control) {
        return Err(format!(
            "a name needs 1 to {NAME_LIMIT} characters on one line."
        ));
    }
    Ok(name.into())
}

/// An existing folder, relative to the thread's working directory or under the home
/// folder for `~/`, as a plain path.
fn folder_in(root: &Path, folder: Option<&str>) -> Result<String, String> {
    let path = match folder {
        Some(folder) => crate::paths::expand(folder, root),
        None => root.to_path_buf(),
    };
    let full = fs::canonicalize(&path)
        .ok()
        .filter(|full| full.is_dir())
        .ok_or_else(|| format!("{} is not a folder.", path.display()))?;
    Ok(plain(full))
}

/// The folder a thread works in, in the plain form people and agents read, without
/// the `\\?\` prefix Windows paths are saved with.
pub fn thread_folder(task: &Task) -> String {
    plain(PathBuf::from(&task.worktree_path))
}

fn plain(path: PathBuf) -> String {
    crate::terminal::plain_path(&path)
        .to_string_lossy()
        .into_owned()
}

/// `folder` is the folder of the workspace the tab opens in, when the action makes one.
fn resolve_open_in(
    open: Open,
    root: &Path,
    tasks: &[Task],
    threads: &HashSet<String>,
    heff: bool,
    folder: Option<&str>,
) -> Result<Open, String> {
    Ok(match open {
        Open::Terminal { cwd } => Open::Terminal {
            cwd: Some(folder_in(root, cwd.as_deref())?),
        },
        // A thread new_thread makes earlier in the block, named once it exists.
        Open::Chat(Chat::Thread(id))
            if id
                .strip_prefix('@')
                .is_some_and(|label| threads.contains(label)) =>
        {
            Open::Chat(Chat::Thread(id))
        }
        Open::Chat(Chat::Thread(id)) => Open::Chat(Chat::Thread(top_level(&id, tasks)?)),
        Open::Chat(Chat::New(chat)) => Open::Chat(Chat::New(new_chat(chat, root, heff, folder)?)),
        Open::Browser(url) => Open::Browser(web_address(&url, root)?),
        Open::Markdown(path) => {
            let full = fs::canonicalize(crate::paths::expand(&path, root))
                .ok()
                .filter(|full| full.is_file() && crate::files::is_markdown(full))
                .ok_or_else(|| format!("{path} is not a Markdown file."))?;
            Open::Markdown(plain(full))
        }
        Open::File { path, line } => {
            if line == Some(0) {
                return Err("line numbers start at 1.".into());
            }
            if heff {
                // Heff opens any file, by its full path, in a terminal in its folder.
                let full = fs::canonicalize(crate::paths::expand(&path, root))
                    .ok()
                    .filter(|full| full.is_file())
                    .ok_or_else(|| format!("{path} is not a file."))?;
                return Ok(Open::File {
                    path: plain(full),
                    line,
                });
            }
            crate::git::contained_file(root, &path)
                .map_err(|_| format!("{path} is not a file in this thread's working directory."))?;
            Open::File { path, line }
        }
    })
}

/// Checks a new chat and makes its folders absolute. Without a folder it works in the
/// new workspace's folder, else in `root`; Heff's gets a private scratch folder instead.
fn new_chat(
    chat: NewChat,
    root: &Path,
    heff: bool,
    workspace: Option<&str>,
) -> Result<NewChat, String> {
    let blank = |value: &Option<String>| value.as_ref().is_some_and(|v| v.trim().is_empty());
    if [
        &chat.title,
        &chat.agent,
        &chat.model,
        &chat.folder,
        &chat.branch,
        &chat.worktree,
    ]
    .into_iter()
    .any(blank)
    {
        return Err("leave a new chat's title, agent, model, folder, branch or worktree out rather than blank.".into());
    }
    if chat
        .title
        .as_ref()
        .is_some_and(|t| t.trim().len() > 200 || t.contains('\n'))
    {
        return Err("a chat's title needs 1 to 200 bytes on one line.".into());
    }
    let prompt = chat.prompt.filter(|prompt| !prompt.trim().is_empty());
    if prompt.as_ref().is_some_and(|p| p.len() > 100_000) {
        return Err("a chat's prompt can be at most 100,000 bytes.".into());
    }
    if chat.branch.is_some() && chat.worktree.is_some() {
        return Err("give a new chat a branch or an existing worktree, not both.".into());
    }
    if chat.worktree.is_some() && chat.folder.is_some() {
        return Err(
            "a chat in an existing worktree works in that worktree; leave folder out.".into(),
        );
    }
    let worktree = chat
        .worktree
        .map(|path| folder_in(root, Some(&path)))
        .transpose()?;
    let folder = match (chat.folder, workspace) {
        (Some(folder), _) => Some(folder_in(root, Some(&folder))?),
        (None, Some(folder)) => Some(folder.to_string()),
        (None, None) if heff || worktree.is_some() => None,
        (None, None) => Some(folder_in(root, None)?),
    };
    if chat.branch.is_some() && folder.is_none() {
        return Err("a new chat's branch needs a folder in a Git repository.".into());
    }
    Ok(NewChat {
        prompt,
        title: chat.title.map(|t| t.trim().to_string()),
        folder: if worktree.is_some() { None } else { folder },
        worktree,
        ..chat
    })
}

/// The thread whose chat shows `id`: a sub-thread is shown inside its top-level thread's.
fn top_level(id: &str, tasks: &[Task]) -> Result<String, String> {
    let find = |id: &str| tasks.iter().find(|task| task.id == id && !task.archived);
    let mut thread = find(id).ok_or_else(|| format!("there is no open thread {id}."))?;
    for _ in 0..tasks.len() {
        match thread.parent_id.as_deref().and_then(find) {
            Some(parent) => thread = parent,
            None => break,
        }
    }
    Ok(thread.id.clone())
}

/// An http or https address, or a local file (a file:// URL, or a path, relative ones from
/// `root`) as its file:// address.
fn web_address(url: &str, root: &Path) -> Result<String, String> {
    if let Some(file) = crate::paths::local_page(url, root) {
        return file.map_err(|e| e.trim_end_matches('.').to_string() + ".");
    }
    let url = url.trim();
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .filter(|rest| !rest.is_empty() && !rest.starts_with('/'));
    if rest.is_none() || url.len() > 2048 || url.chars().any(|c| c.is_control() || c == ' ') {
        return Err(format!(
            "{url} is not an http or https address or a local file."
        ));
    }
    Ok(url.into())
}

/// The window as an agent sees it: the layout the window last reported, with where this
/// thread's chat is, and how the last batch of actions went.
pub fn context(layout: Option<&Value>, task: &Task, last: &[ActionResult]) -> Value {
    let Some(layout) = layout else {
        return json!({"available": false});
    };
    let here = layout["workspaces"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|workspace| {
            workspace["panes"].as_array()?.iter().find_map(|pane| {
                let tab = pane["tabs"].as_array()?.iter().find(|tab| {
                    tab["kind"] == "chat" && tab["thread"].as_str() == Some(task.id.as_str())
                })?;
                Some(json!({"workspace": workspace["id"], "pane": pane["id"], "tab": tab["id"]}))
            })
        });
    let mut view = layout.clone();
    view["here"] = here.unwrap_or(Value::Null);
    if !last.is_empty() {
        view["lastAppActions"] = json!(last);
    }
    view
}

/// The agent and model for a thread Heff makes. Unset, they are the defaults for new
/// threads; a model alone picks the agent that offers it. `catalog` holds the models each
/// agent listed, by agent ID; an agent missing from it is not checked. A combination that
/// does not fit is refused, never swapped for another.
pub fn choose_agent(
    agent: Option<&str>,
    model: Option<&str>,
    catalog: &std::collections::BTreeMap<String, Vec<String>>,
    default_agent: &str,
    default_model: Option<&str>,
) -> Result<(String, Option<String>), String> {
    let known = |agent: &str| catalog.get(agent).filter(|models| !models.is_empty());
    let offers = |agent: &str, model: &str| {
        known(agent).map(|models| models.iter().any(|m| m.eq_ignore_ascii_case(model)))
    };
    let exact = |agent: &str, model: &str| {
        known(agent)
            .and_then(|models| {
                models
                    .iter()
                    .find(|m| m.eq_ignore_ascii_case(model))
                    .cloned()
            })
            .unwrap_or_else(|| model.to_string())
    };
    match (agent, model) {
        (Some(agent), model) => {
            let agent = crate::harness::get(agent)
                .map_err(|_| format!("there is no agent \"{agent}\"; agents: {}.", agent_ids()))?
                .info()
                .id;
            match model {
                Some(model) if offers(&agent, model) == Some(false) => Err(format!(
                    "{agent} does not offer the model \"{model}\"; its models are: {}.",
                    known(&agent).unwrap().join(", ")
                )),
                Some(model) => {
                    let model = exact(&agent, model);
                    Ok((agent, Some(model)))
                }
                // A default model belongs to the default agent.
                None if agent == default_agent => Ok((agent, default_model.map(String::from))),
                None => Ok((agent, None)),
            }
        }
        (None, Some(model)) => {
            let matching: Vec<&String> = catalog
                .keys()
                .filter(|agent| offers(agent, model) == Some(true))
                .collect();
            match matching.as_slice() {
                [one] => Ok(((*one).clone(), Some(exact(one, model)))),
                [] => Err(format!(
                    "no agent offers the model \"{model}\". {}",
                    listing(catalog)
                )),
                several if several.iter().any(|a| *a == default_agent) => {
                    Ok((default_agent.into(), Some(exact(default_agent, model))))
                }
                several => Err(format!(
                    "the model \"{model}\" is offered by {}; name the agent too.",
                    several
                        .iter()
                        .map(|a| a.as_str())
                        .collect::<Vec<_>>()
                        .join(" and ")
                )),
            }
        }
        (None, None) => Ok((default_agent.into(), default_model.map(String::from))),
    }
}

fn agent_ids() -> String {
    crate::harness::all().map(|h| h.info().id).join(", ")
}

fn listing(catalog: &std::collections::BTreeMap<String, Vec<String>>) -> String {
    let known: Vec<String> = catalog
        .iter()
        .filter(|(_, models)| !models.is_empty())
        .map(|(agent, models)| format!("{agent}: {}", models.join(", ")))
        .collect();
    if known.is_empty() {
        "No agent's models are known yet; name the agent as well as the model.".into()
    } else {
        format!("Models by agent: {}.", known.join("; "))
    }
}
