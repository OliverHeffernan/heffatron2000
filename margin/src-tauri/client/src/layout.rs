//! Workspaces and their pane layouts, which the daemon owns and every client shows. A
//! layout is a binary tree of splits whose leaves are panes of tabs; every tab is a
//! terminal, a chat, a browser page or a rendered Markdown file. The functions here never
//! change a layout in place; each returns a new one, as the desktop's `layout.ts` does, so
//! a client can apply an edit at once and send the result.
use serde::{Deserialize, Serialize};

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Every workspace, and the one on screen.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Workspaces {
    pub workspaces: Vec<Workspace>,
    pub active: String,
}

/// A folder and its panes of tabs. New terminals start in the folder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub folder: String,
    /// None for a workspace whose last tab closed, which then closes too.
    pub layout: Option<Node>,
    /// The thread whose app actions made the workspace; only that thread may close it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opened_by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Node {
    Pane(Pane),
    Split(Split),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pane {
    pub id: String,
    pub tabs: Vec<Tab>,
    pub active_tab: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Split {
    pub id: String,
    pub axis: Axis,
    /// The share of the split that goes to `first`, from 0.1 to 0.9.
    pub ratio: f64,
    pub first: Box<Node>,
    pub second: Box<Node>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    /// Side by side.
    Horizontal,
    /// One above the other.
    Vertical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Widget {
    Terminal,
    Chat,
    Browser,
    Markdown,
}

/// A terminal tab is a shell started in `cwd` (else its workspace's folder), or Neovim on
/// `file` in the worktree of the chat `task_id` it was opened from. A chat tab shows thread
/// `task_id`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tab {
    pub id: String,
    pub widget: Widget,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<FileReference>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// A browser tab's page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// A Markdown tab's file, by its full path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The thread whose app actions opened the tab; only that thread may close it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opened_by: Option<String>,
    /// A name the user gave the tab, shown instead of its automatic one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileReference {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_line: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

impl Edge {
    fn axis(self) -> Axis {
        match self {
            Edge::Left | Edge::Right => Axis::Horizontal,
            Edge::Top | Edge::Bottom => Axis::Vertical,
        }
    }
    /// Whether the new pane goes first, on the left or top.
    fn before(self) -> bool {
        matches!(self, Edge::Left | Edge::Top)
    }
}

impl Tab {
    fn new(widget: Widget) -> Self {
        Self {
            id: new_id(),
            widget,
            file: None,
            task_id: None,
            cwd: None,
            url: None,
            path: None,
            opened_by: None,
            name: None,
        }
    }
    pub fn terminal(cwd: Option<String>) -> Self {
        Self {
            cwd,
            ..Self::new(Widget::Terminal)
        }
    }
    pub fn chat(task_id: &str) -> Self {
        Self {
            task_id: Some(task_id.into()),
            ..Self::new(Widget::Chat)
        }
    }
    pub fn browser(url: &str) -> Self {
        Self {
            url: Some(url.into()),
            ..Self::new(Widget::Browser)
        }
    }
    pub fn markdown(path: &str) -> Self {
        Self {
            path: Some(path.into()),
            ..Self::new(Widget::Markdown)
        }
    }
    /// The thread whose chat this tab shows.
    pub fn chat_of(&self) -> Option<&str> {
        match self.widget {
            Widget::Chat => self.task_id.as_deref(),
            _ => None,
        }
    }
    /// A shell, not Neovim on a file.
    pub fn is_shell(&self) -> bool {
        self.widget == Widget::Terminal && self.file.is_none()
    }
}

impl Node {
    pub fn id(&self) -> &str {
        match self {
            Node::Pane(pane) => &pane.id,
            Node::Split(split) => &split.id,
        }
    }
}

/// A pane holding one tab.
pub fn leaf(tab: Tab) -> Node {
    Node::Pane(Pane {
        id: new_id(),
        active_tab: Some(tab.id.clone()),
        tabs: vec![tab],
    })
}

/// Where a node sits, in percent of its workspace.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Every pane in a layout, with where it sits, in order.
pub fn pane_areas(root: Option<&Node>) -> Vec<(&Pane, Area)> {
    fn walk<'a>(node: &'a Node, area: Area, out: &mut Vec<(&'a Pane, Area)>) {
        match node {
            Node::Pane(pane) => out.push((pane, area)),
            Node::Split(split) => {
                let Area {
                    x,
                    y,
                    width,
                    height,
                } = area;
                let (first, second) = match split.axis {
                    Axis::Horizontal => (
                        Area {
                            width: width * split.ratio,
                            ..area
                        },
                        Area {
                            x: x + width * split.ratio,
                            y,
                            width: width * (1.0 - split.ratio),
                            height,
                        },
                    ),
                    Axis::Vertical => (
                        Area {
                            height: height * split.ratio,
                            ..area
                        },
                        Area {
                            x,
                            y: y + height * split.ratio,
                            width,
                            height: height * (1.0 - split.ratio),
                        },
                    ),
                };
                walk(&split.first, first, out);
                walk(&split.second, second, out);
            }
        }
    }
    let mut out = Vec::new();
    if let Some(root) = root {
        let whole = Area {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 100.0,
        };
        walk(root, whole, &mut out);
    }
    out
}

/// Every pane in a layout.
pub fn panes(root: Option<&Node>) -> Vec<&Pane> {
    pane_areas(root).into_iter().map(|(pane, _)| pane).collect()
}

/// Every tab in a layout.
pub fn tabs(root: Option<&Node>) -> Vec<&Tab> {
    panes(root)
        .into_iter()
        .flat_map(|pane| &pane.tabs)
        .collect()
}

/// The pane holding a tab, and the tab.
pub fn find_tab<'a>(root: Option<&'a Node>, tab: &str) -> Option<(&'a Pane, &'a Tab)> {
    panes(root)
        .into_iter()
        .find_map(|pane| Some((pane, pane.tabs.iter().find(|item| item.id == tab)?)))
}

pub fn find_pane<'a>(root: Option<&'a Node>, pane: &str) -> Option<&'a Pane> {
    panes(root).into_iter().find(|item| item.id == pane)
}

/// A split whose side became empty gives its place to the other side.
fn join(split: &Split, first: Option<Node>, second: Option<Node>) -> Option<Node> {
    match (first, second) {
        (Some(first), Some(second)) => Some(Node::Split(Split {
            first: Box::new(first),
            second: Box::new(second),
            ..split.clone()
        })),
        (first, second) => first.or(second),
    }
}

/// Puts what `replace` returns in place of node `id`; None removes it.
pub fn replace_node(
    root: Option<&Node>,
    id: &str,
    replace: &mut dyn FnMut(&Node) -> Option<Node>,
) -> Option<Node> {
    let root = root?;
    if root.id() == id {
        return replace(root);
    }
    match root {
        Node::Pane(_) => Some(root.clone()),
        Node::Split(split) => join(
            split,
            replace_node(Some(&split.first), id, replace),
            replace_node(Some(&split.second), id, replace),
        ),
    }
}

/// Changes pane `id` with `change`.
fn change_pane(
    root: Option<&Node>,
    id: &str,
    change: impl FnOnce(&Pane) -> Option<Pane>,
) -> Option<Node> {
    let mut change = Some(change);
    replace_node(root, id, &mut |node| match node {
        Node::Pane(pane) => (change.take().expect("one pane has this ID"))(pane).map(Node::Pane),
        other => Some(other.clone()),
    })
}

/// Adds a tab to a pane, the first one by default, and shows it there unless `select` is
/// false, as for a tab opened in the background beside one on screen.
pub fn add_tab(root: Option<&Node>, tab: Tab, pane: Option<&str>, select: bool) -> Option<Node> {
    let Some(node) = root else {
        return Some(leaf(tab));
    };
    let all = panes(Some(node));
    let Some(target) = pane
        .and_then(|id| all.iter().find(|item| item.id == id))
        .or(all.first())
    else {
        return root.cloned();
    };
    let target = target.id.clone();
    change_pane(root, &target, |current| {
        let mut next = current.clone();
        if select || next.active_tab.is_none() {
            next.active_tab = Some(tab.id.clone());
        }
        next.tabs.push(tab);
        Some(next)
    })
}

/// Selects a tab in its pane.
pub fn select_tab(root: Option<&Node>, tab: &str) -> Option<Node> {
    let Some((pane, _)) = find_tab(root, tab) else {
        return root.cloned();
    };
    let id = pane.id.clone();
    change_pane(root, &id, |current| {
        Some(Pane {
            active_tab: Some(tab.into()),
            ..current.clone()
        })
    })
}

/// Puts `next` in place of tab `tab`, keeping its place and selection.
pub fn replace_tab(root: Option<&Node>, tab: &str, next: Tab) -> Option<Node> {
    let Some((pane, _)) = find_tab(root, tab) else {
        return root.cloned();
    };
    let id = pane.id.clone();
    change_pane(root, &id, |current| {
        let mut changed = current.clone();
        if changed.active_tab.as_deref() == Some(tab) {
            changed.active_tab = Some(next.id.clone());
        }
        for item in &mut changed.tabs {
            if item.id == tab {
                *item = next.clone();
            }
        }
        Some(changed)
    })
}

/// Closes a tab; the tab after it, else before it, is shown in its place. A pane left
/// with no tabs closes.
pub fn close_tab(root: Option<&Node>, pane: &str, tab: &str) -> Option<Node> {
    change_pane(root, pane, |current| {
        let Some(index) = current.tabs.iter().position(|item| item.id == tab) else {
            return Some(current.clone());
        };
        let mut next = current.clone();
        next.tabs.remove(index);
        if next.tabs.is_empty() {
            return None;
        }
        if next.active_tab.as_deref() == Some(tab) {
            next.active_tab = Some(next.tabs[index.min(next.tabs.len() - 1)].id.clone());
        }
        Some(next)
    })
}

/// Moves tab `tab` into pane `target`, before tab `before` or last, and shows it there.
pub fn move_tab(
    root: Option<&Node>,
    tab: &str,
    target: &str,
    before: Option<&str>,
) -> Option<Node> {
    let Some((source, moving)) = find_tab(root, tab) else {
        return root.cloned();
    };
    if find_pane(root, target).is_none() || before == Some(tab) {
        return root.cloned();
    }
    let moving = moving.clone();
    let source = source.id.clone();
    // Reordering a lone tab within its own pane must not remove its destination.
    let removed = if source == target {
        change_pane(root, &source, |current| {
            let mut next = current.clone();
            next.tabs.retain(|item| item.id != tab);
            Some(next)
        })
    } else {
        close_tab(root, &source, tab)
    };
    insert_tab(removed.as_ref(), target, moving, before)
}

/// Puts `tab` in pane `target`, before tab `before` or last, and shows it.
pub fn insert_tab(
    root: Option<&Node>,
    target: &str,
    tab: Tab,
    before: Option<&str>,
) -> Option<Node> {
    change_pane(root, target, |current| {
        let mut next = current.clone();
        let at = before
            .and_then(|before| next.tabs.iter().position(|item| item.id == before))
            .unwrap_or(next.tabs.len());
        next.active_tab = Some(tab.id.clone());
        next.tabs.insert(at, tab);
        Some(next)
    })
}

fn split_node(current: &Node, added: Node, edge: Edge) -> Node {
    let (first, second) = if edge.before() {
        (added, current.clone())
    } else {
        (current.clone(), added)
    };
    Node::Split(Split {
        id: new_id(),
        axis: edge.axis(),
        ratio: 0.5,
        first: Box::new(first),
        second: Box::new(second),
    })
}

/// Moves tab `tab` into a new pane `pane_id` on `edge` of pane `target`.
pub fn split_tab(
    root: Option<&Node>,
    tab: &str,
    target: &str,
    edge: Edge,
    pane_id: String,
) -> Option<Node> {
    let Some((source, moving)) = find_tab(root, tab) else {
        return root.cloned();
    };
    // Splitting the only tab away from itself would leave an empty pane.
    if find_pane(root, target).is_none() || (source.id == target && source.tabs.len() == 1) {
        return root.cloned();
    }
    let opened = Node::Pane(Pane {
        id: pane_id,
        active_tab: Some(moving.id.clone()),
        tabs: vec![moving.clone()],
    });
    let removed = close_tab(root, &source.id.clone(), tab);
    let mut opened = Some(opened);
    replace_node(removed.as_ref(), target, &mut |current| {
        Some(split_node(current, opened.take()?, edge))
    })
}

/// Splits pane `pane` and puts a new pane `pane_id` holding `opened` on its `edge`.
pub fn split_pane(
    root: Option<&Node>,
    pane: &str,
    edge: Edge,
    pane_id: String,
    opened: Tab,
) -> Option<Node> {
    let mut added = Some(Node::Pane(Pane {
        id: pane_id,
        active_tab: Some(opened.id.clone()),
        tabs: vec![opened],
    }));
    replace_node(root, pane, &mut |current| match current {
        Node::Pane(_) => Some(split_node(current, added.take()?, edge)),
        other => Some(other.clone()),
    })
}

/// Swaps two panes' whole tab groups, keeping the split geometry.
pub fn swap_panes(root: Option<&Node>, first: &str, second: &str) -> Option<Node> {
    let (Some(a), Some(b)) = (find_pane(root, first), find_pane(root, second)) else {
        return root.cloned();
    };
    if first == second {
        return root.cloned();
    }
    let (a, b) = (Node::Pane(a.clone()), Node::Pane(b.clone()));
    fn swap(node: &Node, a: &Node, b: &Node) -> Node {
        match node {
            node if node == a => b.clone(),
            node if node == b => a.clone(),
            Node::Pane(_) => node.clone(),
            Node::Split(split) => Node::Split(Split {
                first: Box::new(swap(&split.first, a, b)),
                second: Box::new(swap(&split.second, a, b)),
                ..split.clone()
            }),
        }
    }
    root.map(|root| swap(root, &a, &b))
}

/// Gives pane `pane` `ratio` of the split it is directly in.
pub fn set_ratio(root: Option<&Node>, pane: &str, ratio: f64) -> Option<Node> {
    let root = root?;
    let Node::Split(split) = root else {
        return Some(root.clone());
    };
    if split.first.id() == pane {
        return Some(Node::Split(Split {
            ratio,
            ..split.clone()
        }));
    }
    if split.second.id() == pane {
        return Some(Node::Split(Split {
            ratio: 1.0 - ratio,
            ..split.clone()
        }));
    }
    Some(Node::Split(Split {
        first: Box::new(set_ratio(Some(&split.first), pane, ratio)?),
        second: Box::new(set_ratio(Some(&split.second), pane, ratio)?),
        ..split.clone()
    }))
}

/// The last folder name, as a workspace's default name.
pub fn folder_name(folder: &str) -> String {
    folder
        .split(['/', '\\'])
        .rfind(|part| !part.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            if folder.is_empty() {
                "Home".into()
            } else {
                folder.into()
            }
        })
}

/// A workspace for `folder` with one tab.
pub fn new_workspace(folder: &str, tab: Tab) -> Workspace {
    Workspace {
        id: new_id(),
        name: folder_name(folder),
        folder: folder.into(),
        layout: Some(leaf(tab)),
        opened_by: None,
    }
}

fn inside(folder: &str, parent: &str) -> bool {
    let trim = |path: &str| path.trim_end_matches(['/', '\\']).to_string();
    let (child, root) = (trim(folder), trim(parent));
    child == root
        || child.starts_with(&format!("{root}/"))
        || child.starts_with(&format!("{root}\\"))
}

/// The workspace for a folder: the one whose folder holds it most closely.
pub fn workspace_for<'a>(workspaces: &'a [Workspace], folder: &str) -> Option<&'a Workspace> {
    workspaces
        .iter()
        .filter(|item| inside(folder, &item.folder))
        .max_by_key(|item| item.folder.len())
}

impl Workspaces {
    pub fn get(&self, id: &str) -> Option<&Workspace> {
        self.workspaces.iter().find(|item| item.id == id)
    }
    /// Gives workspace `id` a new layout.
    pub fn set_layout(&mut self, id: &str, layout: Option<Node>) {
        if let Some(item) = self.workspaces.iter_mut().find(|item| item.id == id) {
            item.layout = layout;
        }
    }
    /// Removes workspace `id`; the one after it, else before it, goes on screen if it was.
    pub fn remove(&mut self, id: &str) {
        let Some(index) = self.workspaces.iter().position(|item| item.id == id) else {
            return;
        };
        self.workspaces.remove(index);
        if self.active == id {
            self.active = self
                .workspaces
                .get(index.min(self.workspaces.len().saturating_sub(1)))
                .map(|item| item.id.clone())
                .unwrap_or_default();
        }
    }
    /// The workspace and pane holding a tab.
    pub fn find_tab(&self, tab: &str) -> Option<(&Workspace, &Pane, &Tab)> {
        self.workspaces.iter().find_map(|item| {
            let (pane, found) = find_tab(item.layout.as_ref(), tab)?;
            Some((item, pane, found))
        })
    }
    /// The chat tab showing a thread, with its workspace and pane.
    pub fn find_chat(&self, task: &str) -> Option<(&Workspace, &Pane, &Tab)> {
        self.workspaces.iter().find_map(|item| {
            panes(item.layout.as_ref()).into_iter().find_map(|pane| {
                let tab = pane.tabs.iter().find(|tab| tab.chat_of() == Some(task))?;
                Some((item, pane, tab))
            })
        })
    }
}
