//! Applies checked app actions to the daemon's workspaces, in order. An action that fails
//! is reported and skipped. This is the only place agents, Heff, `ht2`, init.lua's
//! commands and scheduled jobs change workspaces, so they work with no window open.
use crate::app_actions::{ActionResult, AppAction, AppActionBatch, Chat, Open};
use crate::model::HEFF_ID;
use ht2_client::layout::{self as layout, Edge, Node, Pane, Tab, Widget, Workspace, Workspaces};
use std::collections::{HashMap, HashSet};

/// What actions that name nothing act on.
#[derive(Clone, Debug)]
pub enum Home {
    /// Where the thread's chat is, else the workspace on screen.
    Thread,
    /// A workspace, pane or tab, such as the tab of the terminal `ht2` ran in.
    At(String),
    /// Nothing: such actions must name something.
    Nothing,
}

pub struct Options<'a> {
    /// The user's own batch, such as a palette command's: it may close any tab or
    /// workspace, and what it opens is not marked as a thread's.
    pub trusted: bool,
    pub home: Home,
    /// The pane with keyboard focus on the device last used, if any.
    pub focused_pane: Option<String>,
    /// Why closing these tabs would interrupt something, such as a program running in a
    /// terminal or a chat's active turn; empty when nothing would.
    pub busy: &'a dyn Fn(&[&Tab]) -> Vec<String>,
}

/// Text to type into a terminal tab once its shell runs.
#[derive(Clone, Debug)]
pub struct Typing {
    pub result: ActionResult,
    pub tab: String,
    pub text: String,
    pub run: bool,
}

#[derive(Debug)]
pub struct Applied {
    pub state: Workspaces,
    pub results: Vec<ActionResult>,
    /// The workspace and tab to show afterwards, if an action asked for focus.
    pub focus: Option<(String, String)>,
    pub typing: Vec<Typing>,
    /// Heff asked to clear its context, which the user must confirm.
    pub clear_heff: bool,
    /// Panes the batch opened, changed or focused something in.
    pub touched: Vec<String>,
    /// Tabs opened without focus, which must not take the keyboard when they start.
    pub background: Vec<String>,
}

#[derive(Clone, Debug, Default)]
struct Place {
    workspace: String,
    pane: Option<String>,
    tab: Option<String>,
}

struct Run<'a> {
    spaces: Workspaces,
    options: &'a Options<'a>,
    owner: String,
    closes_anything: bool,
    labels: HashMap<String, Place>,
    focus: Option<(String, String)>,
    background: Vec<String>,
    /// What the current action made or acted on, for its result.
    ids: ActionResult,
    opened_terminal: Option<String>,
    moved: String,
}

type Out<T> = Result<T, String>;

impl Run<'_> {
    fn space(&self, id: &str) -> Option<&Workspace> {
        self.spaces.get(id)
    }
    /// The pane on screen in a workspace: the focused one, else its first.
    fn shown_pane(&self, item: &Workspace) -> Option<Pane> {
        let panes = layout::panes(item.layout.as_ref());
        let focused = self
            .options
            .focused_pane
            .as_deref()
            .filter(|_| item.id == self.spaces.active)
            .and_then(|id| panes.iter().find(|pane| pane.id == id));
        focused.or(panes.first()).map(|pane| (*pane).clone())
    }
    fn here(&self) -> Option<Place> {
        match &self.options.home {
            Home::At(home) => return self.place(Some(home)).ok(),
            Home::Nothing => return None,
            Home::Thread if self.options.trusted => return None,
            Home::Thread => {}
        }
        let (item, pane, tab) = self.spaces.find_chat(&self.owner)?;
        Some(Place {
            workspace: item.id.clone(),
            pane: Some(pane.id.clone()),
            tab: Some(tab.id.clone()),
        })
    }
    fn place(&self, reference: Option<&str>) -> Out<Place> {
        let Some(reference) = reference else {
            if matches!(self.options.home, Home::Nothing) {
                return Err(
                    "it names no workspace, pane or tab to act on (ht2 workspace ls lists them)"
                        .into(),
                );
            }
            return match self.here() {
                Some(place) => Ok(place),
                None => self.place(Some("active")),
            };
        };
        if reference == "here" {
            return self
                .here()
                .ok_or_else(|| "this thread's chat is not open in any workspace".into());
        }
        if reference == "active" {
            let item = self
                .space(&self.spaces.active)
                .ok_or("no workspace is on screen")?;
            let pane = self.shown_pane(item);
            return Ok(Place {
                workspace: item.id.clone(),
                pane: pane.as_ref().map(|pane| pane.id.clone()),
                tab: pane.and_then(|pane| pane.active_tab),
            });
        }
        if let Some(label) = reference.strip_prefix('@') {
            return self
                .labels
                .get(label)
                .cloned()
                .ok_or_else(|| format!("{reference} was not made"));
        }
        for item in &self.spaces.workspaces {
            if item.id == reference {
                return Ok(Place {
                    workspace: item.id.clone(),
                    ..Place::default()
                });
            }
            for pane in layout::panes(item.layout.as_ref()) {
                if pane.id == reference {
                    return Ok(Place {
                        workspace: item.id.clone(),
                        pane: Some(pane.id.clone()),
                        tab: pane.active_tab.clone(),
                    });
                }
                if pane.tabs.iter().any(|tab| tab.id == reference) {
                    return Ok(Place {
                        workspace: item.id.clone(),
                        pane: Some(pane.id.clone()),
                        tab: Some(reference.into()),
                    });
                }
            }
        }
        Err(format!("there is no workspace, pane or tab {reference}"))
    }
    fn workspace_at(&self, reference: Option<&str>) -> Out<Workspace> {
        let at = self.place(reference)?;
        self.space(&at.workspace)
            .cloned()
            .ok_or_else(|| format!("workspace {} is gone", reference.unwrap_or("here")))
    }
    fn pane_at(&self, reference: Option<&str>) -> Out<(Workspace, Pane)> {
        let at = self.place(reference)?;
        let item = self.space(&at.workspace);
        let pane = item.and_then(|item| match &at.pane {
            Some(id) => layout::find_pane(item.layout.as_ref(), id).cloned(),
            None => self.shown_pane(item),
        });
        match (item, pane) {
            (Some(item), Some(pane)) => Ok((item.clone(), pane)),
            _ => Err(format!("{} has no pane", reference.unwrap_or("here"))),
        }
    }
    fn tab_at(&self, reference: Option<&str>) -> Out<(Workspace, Pane, Tab)> {
        let at = self.place(reference)?;
        let found = self.space(&at.workspace).and_then(|item| {
            let id = at
                .tab
                .clone()
                .or_else(|| self.shown_pane(item)?.active_tab)?;
            let (pane, tab) = layout::find_tab(item.layout.as_ref(), &id)?;
            Some((item.clone(), pane.clone(), tab.clone()))
        });
        found.ok_or_else(|| format!("{} has no tab", reference.unwrap_or("here")))
    }

    fn opened(&self, mut tab: Tab) -> Tab {
        if !self.options.trusted {
            tab.opened_by = Some(self.owner.clone());
        }
        tab
    }
    fn shell(&mut self, cwd: Option<String>) -> Tab {
        let tab = self.opened(Tab::terminal(cwd));
        self.opened_terminal = Some(tab.id.clone());
        tab
    }
    /// The tab an action opens. `target` is the pane it goes in, if it is known.
    fn tab_for(
        &mut self,
        open: Option<&Open>,
        fallback: Option<String>,
        target: Option<&str>,
    ) -> Out<Tab> {
        let Some(open) = open else {
            return Ok(self.shell(fallback));
        };
        match open {
            Open::Terminal { cwd } => Ok(self.shell(cwd.clone())),
            Open::Browser(url) => Ok(self.opened(Tab::browser(url))),
            Open::Markdown(path) => Ok(self.opened(Tab::markdown(path))),
            Open::File { path, line } => {
                let file = |path: &str| layout::FileReference {
                    path: path.into(),
                    line: *line,
                    end_line: None,
                };
                // Heff opens files by their full path, from a terminal in their folder.
                let absolute = path.starts_with('/')
                    || (path.len() > 2
                        && path.as_bytes()[1] == b':'
                        && path.as_bytes()[0].is_ascii_alphabetic());
                let slash = path.rfind(['/', '\\']).unwrap_or(0);
                if self.owner == HEFF_ID && absolute && slash > 0 {
                    let mut tab = Tab::terminal(Some(path[..slash].into()));
                    tab.file = Some(file(&path[slash + 1..]));
                    return Ok(self.opened(tab));
                }
                let mut tab = Tab::terminal(None);
                tab.file = Some(file(path));
                if !self.options.trusted {
                    tab.task_id = Some(self.owner.clone());
                }
                Ok(self.opened(tab))
            }
            Open::Chat(Chat::New(_)) => Err("the chat was not started".into()),
            Open::Chat(Chat::Thread(task)) => {
                // A chat shows in one tab at a time, so opening it again moves its tab here.
                let Some((item, pane, tab)) = self.spaces.find_chat(task) else {
                    return Ok(self.opened(Tab::chat(task)));
                };
                if Some(pane.id.as_str()) == target {
                    return Err(format!(
                        "that chat is already open in tab {} of this pane; use focus to show it",
                        tab.id
                    ));
                }
                let (item, pane, tab) = (item.clone(), pane.id.clone(), tab.clone());
                let closed = layout::close_tab(item.layout.as_ref(), &pane, &tab.id);
                if closed.is_some() {
                    self.spaces.set_layout(&item.id, closed);
                } else {
                    // Its workspace had nothing else, so it goes, as with move_tab.
                    self.spaces.remove(&item.id);
                }
                self.moved = format!(" Moved the chat there from pane {pane}.");
                Ok(tab)
            }
        }
    }
    /// Notes what an action made, for its result; a tab opened without focus stays in the
    /// background.
    fn made(&mut self, workspace: &str, pane: Option<&str>, tab: Option<&Tab>, focused: bool) {
        self.ids = ActionResult {
            workspace: Some(workspace.into()),
            pane: pane.map(String::from),
            tab: tab.map(|tab| tab.id.clone()),
            thread: tab.and_then(Tab::chat_of).map(String::from),
            ..ActionResult::default()
        };
        if let (Some(tab), false) = (tab, focused) {
            self.background.push(tab.id.clone());
        }
    }
    fn focus_on(&mut self, workspace: &str, tab: &str) {
        self.spaces.active = workspace.into();
        self.focus = Some((workspace.into(), tab.into()));
    }
    fn label(&mut self, label: &Option<String>, place: Place) {
        if let Some(label) = label {
            self.labels.insert(label.clone(), place);
        }
    }
    /// Busy tabs close only when the user closes them and confirms.
    fn not_busy(&self, tabs: &[&Tab]) -> Out<()> {
        let reasons = (self.options.busy)(tabs);
        if reasons.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "{}, so only the user can close it",
                reasons.join("; ")
            ))
        }
    }
    /// A tab may be closed only by the thread that opened it, and never that thread's chat.
    fn closable(&self, tab: &Tab) -> Out<()> {
        if !self.closes_anything {
            if tab.chat_of() == Some(self.owner.as_str()) {
                return Err("a thread cannot close its own chat".into());
            }
            if tab.opened_by.as_deref() != Some(self.owner.as_str()) {
                return Err("only tabs this thread's app actions opened can be closed".into());
            }
        }
        self.not_busy(&[tab])
    }

    fn run(&mut self, action: &AppAction) -> Out<String> {
        match action {
            AppAction::NewWorkspace {
                folder,
                name,
                open,
                focus,
                label,
            } => {
                let folder = folder.clone().ok_or("it names no folder")?;
                let tab = self.tab_for(open.as_ref(), Some(folder.clone()), None)?;
                let mut added = layout::new_workspace(&folder, tab.clone());
                if let Some(name) = name {
                    added.name = name.clone();
                }
                if !self.options.trusted {
                    added.opened_by = Some(self.owner.clone());
                }
                let pane = added.layout.as_ref().map(|node| node.id().to_string());
                self.spaces.workspaces.push(added.clone());
                self.label(label, Place {
                    workspace: added.id.clone(),
                    pane: pane.clone(),
                    tab: Some(tab.id.clone()),
                });
                if *focus {
                    self.focus_on(&added.id, &tab.id);
                }
                self.made(&added.id, pane.as_deref(), Some(&tab), *focus);
                Ok(format!(
                    "Made workspace {} \"{}\" in {}, with {} tab {} in pane {}{}.",
                    added.id,
                    added.name,
                    added.folder,
                    describe(&tab),
                    tab.id,
                    pane.unwrap_or_default(),
                    as_label(label)
                ))
            }
            AppAction::SelectWorkspace { workspace } => {
                let item = self.workspace_at(Some(workspace))?;
                self.spaces.active = item.id.clone();
                if let Some(tab) = self.shown_pane(&item).and_then(|pane| pane.active_tab) {
                    self.focus = Some((item.id.clone(), tab));
                }
                self.made(&item.id, None, None, true);
                Ok(format!("Showed workspace {} \"{}\".", item.id, item.name))
            }
            AppAction::RenameWorkspace { workspace, name } => {
                let item = self.workspace_at(Some(workspace))?;
                for space in &mut self.spaces.workspaces {
                    if space.id == item.id {
                        space.name = name.clone();
                    }
                }
                self.made(&item.id, None, None, true);
                Ok(format!("Renamed workspace {} to \"{name}\".", item.id))
            }
            AppAction::CloseWorkspace { workspace } => {
                let item = self.workspace_at(Some(workspace))?;
                if !self.closes_anything && item.opened_by.as_deref() != Some(self.owner.as_str()) {
                    return Err("only workspaces this thread's app actions made can be closed".into());
                }
                if self.here().is_some_and(|here| here.workspace == item.id) {
                    return Err("it holds this thread's chat".into());
                }
                self.not_busy(&layout::tabs(item.layout.as_ref()))?;
                self.spaces.remove(&item.id);
                self.made(&item.id, None, None, true);
                Ok(format!("Closed workspace {} \"{}\".", item.id, item.name))
            }
            AppAction::OpenTab {
                workspace,
                pane,
                open,
                focus,
                label,
            } => {
                let (item, pane) = match workspace {
                    Some(workspace) => {
                        let item = self.workspace_at(Some(workspace))?;
                        let pane = self.shown_pane(&item);
                        (item, pane)
                    }
                    None => {
                        let (item, pane) = self.pane_at(pane.as_deref())?;
                        (item, Some(pane))
                    }
                };
                let pane_id = pane.map(|pane| pane.id);
                let tab = self.tab_for(Some(open), None, pane_id.as_deref())?;
                let target = self
                    .space(&item.id)
                    .cloned()
                    .ok_or("its workspace was closed to move the chat out of it")?;
                // A pane on screen keeps showing its tab unless the action asks for focus.
                let select = *focus || item.id != self.spaces.active;
                let next = layout::add_tab(target.layout.as_ref(), tab.clone(), pane_id.as_deref(), select);
                let holder = layout::find_tab(next.as_ref(), &tab.id)
                    .map(|(pane, _)| pane.id.clone())
                    .unwrap_or_default();
                self.spaces.set_layout(&item.id, next);
                self.label(label, Place {
                    workspace: item.id.clone(),
                    pane: Some(holder.clone()),
                    tab: Some(tab.id.clone()),
                });
                if *focus {
                    self.focus_on(&item.id, &tab.id);
                }
                self.made(&item.id, Some(&holder), Some(&tab), *focus);
                Ok(format!(
                    "Opened {} tab {} in pane {holder} of workspace {}{}.",
                    describe(&tab),
                    tab.id,
                    item.id,
                    as_label(label)
                ))
            }
            AppAction::Split {
                pane,
                tab,
                edge,
                open,
                focus,
                label,
            } => {
                let pane_id = layout::new_id();
                if let (Some(tab), None) = (tab, open) {
                    let (item, pane, tab) = self.tab_at(Some(tab))?;
                    if pane.tabs.len() == 1 {
                        return Err("the tab is alone in its pane, so there is nothing to split it from".into());
                    }
                    let next = layout::split_tab(item.layout.as_ref(), &tab.id, &pane.id, *edge, pane_id.clone());
                    self.spaces.set_layout(&item.id, next);
                    self.label(label, Place {
                        workspace: item.id.clone(),
                        pane: Some(pane_id.clone()),
                        tab: Some(tab.id.clone()),
                    });
                    if *focus {
                        self.focus_on(&item.id, &tab.id);
                    }
                    self.made(&item.id, Some(&pane_id), Some(&tab), true);
                    return Ok(format!(
                        "Moved tab {} to new pane {pane_id} on the {} of pane {}{}.",
                        tab.id,
                        edge_name(*edge),
                        pane.id,
                        as_label(label)
                    ));
                }
                let (item, pane) = match tab {
                    Some(tab) => {
                        let (item, pane, _) = self.tab_at(Some(tab))?;
                        (item, pane)
                    }
                    None => self.pane_at(pane.as_deref())?,
                };
                let source = pane
                    .active_tab
                    .as_deref()
                    .and_then(|id| pane.tabs.iter().find(|tab| tab.id == id));
                let fallback = source
                    .filter(|tab| tab.is_shell())
                    .and_then(|tab| tab.cwd.clone())
                    .or(Some(item.folder.clone()));
                let tab = self.tab_for(open.as_ref(), fallback, Some(&pane.id))?;
                let target = self
                    .space(&item.id)
                    .cloned()
                    .ok_or("its workspace was closed to move the chat out of it")?;
                let next = layout::split_pane(target.layout.as_ref(), &pane.id, *edge, pane_id.clone(), tab.clone());
                self.spaces.set_layout(&item.id, next);
                self.label(label, Place {
                    workspace: item.id.clone(),
                    pane: Some(pane_id.clone()),
                    tab: Some(tab.id.clone()),
                });
                if *focus {
                    self.focus_on(&item.id, &tab.id);
                }
                self.made(&item.id, Some(&pane_id), Some(&tab), *focus);
                Ok(format!(
                    "Split pane {}: new pane {pane_id} on its {} with {} tab {}{}.",
                    pane.id,
                    edge_name(*edge),
                    describe(&tab),
                    tab.id,
                    as_label(label)
                ))
            }
            AppAction::MoveTab { tab, pane, before } => {
                let (from, from_pane, moving) = self.tab_at(Some(tab))?;
                let (to, to_pane) = self.pane_at(Some(pane))?;
                let before = match before {
                    Some(before) => Some(self.tab_at(Some(before))?.2.id),
                    None => None,
                };
                if from.id == to.id {
                    let next = layout::move_tab(from.layout.as_ref(), &moving.id, &to_pane.id, before.as_deref());
                    self.spaces.set_layout(&from.id, next);
                } else {
                    let closed = layout::close_tab(from.layout.as_ref(), &from_pane.id, &moving.id);
                    let emptied = closed.is_none();
                    self.spaces.set_layout(&from.id, closed);
                    let target = self.space(&to.id).cloned().ok_or("its workspace is gone")?;
                    let next = layout::insert_tab(target.layout.as_ref(), &to_pane.id, moving.clone(), before.as_deref());
                    self.spaces.set_layout(&to.id, next);
                    // A workspace left with no tabs goes, without removing any worktree.
                    if emptied {
                        self.spaces.workspaces.retain(|item| item.id != from.id);
                    }
                }
                self.made(&to.id, Some(&to_pane.id), Some(&moving), true);
                Ok(format!("Moved tab {} to pane {}.", moving.id, to_pane.id))
            }
            AppAction::SwapPanes { pane, with } => {
                let (first, a) = self.pane_at(Some(pane))?;
                let (second, b) = self.pane_at(Some(with))?;
                if first.id != second.id {
                    return Err("both panes must be in the same workspace".into());
                }
                let next = layout::swap_panes(first.layout.as_ref(), &a.id, &b.id);
                self.spaces.set_layout(&first.id, next);
                self.made(&first.id, None, None, true);
                Ok(format!("Swapped panes {} and {}.", a.id, b.id))
            }
            AppAction::Focus { tab, pane } => {
                let (item, tab) = match tab {
                    Some(tab) => {
                        let (item, _, tab) = self.tab_at(Some(tab))?;
                        (item, tab)
                    }
                    None => {
                        let (item, pane) = self.pane_at(pane.as_deref())?;
                        let tab = pane
                            .tabs
                            .iter()
                            .find(|tab| Some(&tab.id) == pane.active_tab.as_ref())
                            .or(pane.tabs.first())
                            .cloned()
                            .ok_or("the pane has no tabs")?;
                        (item, tab)
                    }
                };
                let next = layout::select_tab(item.layout.as_ref(), &tab.id);
                self.spaces.set_layout(&item.id, next);
                self.focus_on(&item.id, &tab.id);
                let pane = layout::find_tab(item.layout.as_ref(), &tab.id).map(|(pane, _)| pane.id.clone());
                self.made(&item.id, pane.as_deref(), Some(&tab), true);
                Ok(format!("Focused {} tab {}.", describe(&tab), tab.id))
            }
            AppAction::Resize { pane, ratio } => {
                let (item, pane) = self.pane_at(Some(pane))?;
                if matches!(&item.layout, Some(Node::Pane(only)) if only.id == pane.id) {
                    return Err("the pane is not split, so there is nothing to resize".into());
                }
                let next = layout::set_ratio(item.layout.as_ref(), &pane.id, *ratio);
                self.spaces.set_layout(&item.id, next);
                self.made(&item.id, Some(&pane.id), None, true);
                Ok(format!(
                    "Gave pane {} {}% of its split.",
                    pane.id,
                    (ratio * 100.0).round()
                ))
            }
            AppAction::CloseTab { tab } => {
                let (item, pane, tab) = self.tab_at(Some(tab))?;
                self.closable(&tab)?;
                self.made(&item.id, Some(&pane.id), Some(&tab), true);
                let next = layout::close_tab(item.layout.as_ref(), &pane.id, &tab.id);
                if next.is_none() {
                    // Closing the last tab closes its workspace, which only its maker may do.
                    if !self.closes_anything && item.opened_by.as_deref() != Some(self.owner.as_str()) {
                        return Err("it is the last tab of a workspace this thread did not make".into());
                    }
                    self.spaces.workspaces.retain(|space| space.id != item.id);
                    if self.spaces.active == item.id {
                        self.spaces.active = self
                            .spaces
                            .workspaces
                            .first()
                            .map(|space| space.id.clone())
                            .unwrap_or_default();
                    }
                    return Ok(format!("Closed tab {} and its workspace {}.", tab.id, item.id));
                }
                self.spaces.set_layout(&item.id, next);
                Ok(format!("Closed {} tab {}.", describe(&tab), tab.id))
            }
            AppAction::Type { tab, .. } => {
                let (_, _, tab) = self.tab_at(Some(tab))?;
                if !tab.is_shell() {
                    return Err("text can only be typed into a shell's terminal tab".into());
                }
                Ok(tab.id)
            }
            AppAction::ClearHeffContext {} => Ok(
                "Asked the user to confirm clearing Heff's context; it is cleared only if they confirm.".into(),
            ),
            // Made by the service when Heff's turn ends; nothing is left to apply.
            AppAction::NewThread { .. } => Err("new_thread is not a window change".into()),
        }
    }

    /// The pane a reference ends up in, if it still exists.
    fn pane_of(&self, reference: &str) -> Option<String> {
        let at = self.place(Some(reference)).ok()?;
        at.pane.or_else(|| {
            let item = self.space(&at.workspace)?;
            let (pane, _) = layout::find_tab(item.layout.as_ref(), at.tab.as_deref()?)?;
            Some(pane.id.clone())
        })
    }
}

fn describe(tab: &Tab) -> String {
    match tab.widget {
        Widget::Chat => "chat".into(),
        Widget::Browser => format!("browser on {}", tab.url.as_deref().unwrap_or_default()),
        Widget::Markdown => format!(
            "Markdown preview of {}",
            tab.path.as_deref().unwrap_or_default()
        ),
        Widget::Terminal => match &tab.file {
            Some(file) => format!("Neovim on {}", file.path),
            None => "terminal".into(),
        },
    }
}

fn as_label(label: &Option<String>) -> String {
    label
        .as_ref()
        .map(|label| format!(" as @{label}"))
        .unwrap_or_default()
}

fn edge_name(edge: Edge) -> &'static str {
    match edge {
        Edge::Left => "left",
        Edge::Right => "right",
        Edge::Top => "top",
        Edge::Bottom => "bottom",
    }
}

/// Each pane's shown tab and its tabs, to tell which panes a batch changed.
fn pane_keys(state: &Workspaces) -> HashMap<String, String> {
    state
        .workspaces
        .iter()
        .flat_map(|item| layout::panes(item.layout.as_ref()))
        .map(|pane| {
            let tabs: Vec<&str> = pane.tabs.iter().map(|tab| tab.id.as_str()).collect();
            (
                pane.id.clone(),
                format!("{:?} {}", pane.active_tab, tabs.join(",")),
            )
        })
        .collect()
}

/// Applies a batch to a copy of `start`. Nothing changes the workspace on screen or the
/// tab a visible pane shows unless an action asks for focus.
pub fn apply(batch: &AppActionBatch, start: &Workspaces, options: &Options) -> Applied {
    let mut run = Run {
        spaces: start.clone(),
        options,
        owner: batch.task_id.clone(),
        closes_anything: options.trusted || batch.task_id == HEFF_ID,
        labels: HashMap::new(),
        focus: None,
        background: Vec::new(),
        ids: ActionResult::default(),
        opened_terminal: None,
        moved: String::new(),
    };
    let mut results = Vec::new();
    let mut typing = Vec::new();
    let mut clear_heff = false;
    let mut touched: HashSet<String> = HashSet::new();
    for numbered in &batch.actions {
        let action = &numbered.action;
        run.opened_terminal = None;
        run.moved.clear();
        run.ids = ActionResult::default();
        match run.run(action) {
            Ok(tab) if matches!(action, AppAction::Type { .. }) => {
                let AppAction::Type {
                    text, run: enter, ..
                } = action
                else {
                    unreachable!()
                };
                touched.extend(run.pane_of(&tab));
                typing.push(Typing {
                    result: ActionResult {
                        index: numbered.index,
                        ok: true,
                        tab: Some(tab.clone()),
                        ..ActionResult::default()
                    },
                    tab,
                    text: text.clone(),
                    run: *enter,
                });
            }
            Ok(summary) => {
                clear_heff |= matches!(action, AppAction::ClearHeffContext {});
                results.push(ActionResult {
                    index: numbered.index,
                    ok: true,
                    summary: summary + &run.moved,
                    terminal: run.opened_terminal.clone(),
                    ..run.ids.clone()
                });
                if let Some(pane) = action
                    .label()
                    .and_then(|label| run.labels.get(label))
                    .and_then(|place| place.pane.clone())
                {
                    touched.insert(pane);
                }
                for reference in action.references() {
                    touched.extend(run.pane_of(reference));
                }
            }
            Err(reason) => results.push(ActionResult {
                index: numbered.index,
                ok: false,
                summary: format!("{}: {reason}.", action.name()),
                ..ActionResult::default()
            }),
        }
    }
    if let Some((_, tab)) = &run.focus {
        touched.extend(run.pane_of(tab));
    }
    // Panes that are new, or whose tabs changed.
    let before = pane_keys(start);
    for (pane, key) in pane_keys(&run.spaces) {
        if before.get(&pane) != Some(&key) {
            touched.insert(pane);
        }
    }
    Applied {
        state: run.spaces,
        results,
        focus: run.focus,
        typing,
        clear_heff,
        touched: touched.into_iter().collect(),
        background: run.background,
    }
}

fn kind(tab: &Tab) -> &'static str {
    match tab.widget {
        Widget::Terminal if tab.file.is_some() => "editor",
        Widget::Terminal => "terminal",
        Widget::Chat => "chat",
        Widget::Browser => "browser",
        Widget::Markdown => "markdown",
    }
}

/// The workspaces as agents see them in their context, and `ht2 workspace ls` lists them.
pub fn report(
    state: &Workspaces,
    focused_pane: Option<&str>,
    tasks: &[crate::model::Task],
) -> serde_json::Value {
    use serde_json::json;
    let percent = |value: f64| value.round() as i64;
    let workspaces: Vec<serde_json::Value> = state
        .workspaces
        .iter()
        .take(20)
        .map(|item| {
            let panes: Vec<serde_json::Value> = layout::pane_areas(item.layout.as_ref())
                .into_iter()
                .map(|(pane, area)| {
                    let tabs: Vec<serde_json::Value> = pane
                        .tabs
                        .iter()
                        .take(30)
                        .map(|tab| {
                            let mut value = json!({ "id": tab.id, "kind": kind(tab) });
                            if pane.active_tab.as_deref() == Some(tab.id.as_str()) {
                                value["active"] = json!(true);
                            }
                            if let Some(thread) = tab.chat_of() {
                                value["thread"] = json!(thread);
                                if let Some(task) = tasks.iter().find(|task| task.id == thread) {
                                    value["title"] = json!(task.title);
                                }
                            }
                            for (key, field) in [
                                ("cwd", &tab.cwd),
                                ("url", &tab.url),
                                ("path", &tab.path),
                                ("openedBy", &tab.opened_by),
                            ] {
                                if let Some(field) = field {
                                    value[key] = json!(field);
                                }
                            }
                            if let Some(file) = &tab.file {
                                value["file"] = json!(file.path);
                            }
                            value
                        })
                        .collect();
                    json!({
                        "id": pane.id,
                        "area": format!(
                            "x {}–{}%, y {}–{}%",
                            percent(area.x),
                            percent(area.x + area.width),
                            percent(area.y),
                            percent(area.y + area.height)
                        ),
                        "tabs": tabs,
                    })
                })
                .collect();
            let mut value = json!({
                "id": item.id,
                "name": item.name,
                "folder": item.folder,
                "panes": panes,
            });
            if let Some(by) = &item.opened_by {
                value["openedBy"] = json!(by);
            }
            value
        })
        .collect();
    json!({
        "active": state.active,
        "focusedPane": focused_pane,
        "workspaces": workspaces,
    })
}

/// What init.lua sees of the workspaces when a job runs with no window to describe what
/// it shows: the same shape the window gives `heffatron.app.state()`, without what only a
/// window knows, such as tab titles, the key mode or Git state.
pub fn screen(
    state: &Workspaces,
    focused_pane: Option<&str>,
    tasks: &[crate::model::Task],
) -> serde_json::Value {
    use serde_json::json;
    let active = state.get(&state.active);
    let shown = active.and_then(|item| {
        let panes = layout::panes(item.layout.as_ref());
        focused_pane
            .and_then(|id| panes.iter().find(|pane| pane.id == id).copied())
            .or(panes.first().copied())
    });
    let workspaces: Vec<serde_json::Value> = state
        .workspaces
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let panes: Vec<serde_json::Value> = layout::pane_areas(item.layout.as_ref())
                .into_iter()
                .map(|(pane, area)| {
                    let tabs: Vec<serde_json::Value> = pane
                        .tabs
                        .iter()
                        .map(|tab| {
                            json!({
                                "id": tab.id,
                                "kind": kind(tab),
                                "active": pane.active_tab.as_deref() == Some(tab.id.as_str()),
                                "name": tab.name,
                                "thread": tab.chat_of(),
                                "cwd": if tab.is_shell() { Some(tab.cwd.clone().unwrap_or_else(|| item.folder.clone())) } else { None },
                                "url": tab.url,
                                "file": tab.file.as_ref().map(|file| &file.path),
                            })
                        })
                        .collect();
                    json!({
                        "id": pane.id,
                        "area": { "x": area.x, "y": area.y, "width": area.width, "height": area.height },
                        "active_tab": pane.active_tab,
                        "tabs": tabs,
                    })
                })
                .collect();
            json!({
                "id": item.id,
                "name": item.name,
                "folder": item.folder,
                "active": active.is_some_and(|active| active.id == item.id),
                "order": index + 1,
                "panes": panes,
            })
        })
        .collect();
    let threads: Vec<serde_json::Value> = tasks
        .iter()
        .map(|task| {
            json!({
                "id": task.id,
                "title": task.title,
                "status": task.status,
                "agent": task.harness,
                "model": task.model,
                "branch": task.branch,
                "worktree": task.worktree_path,
                "repo": task.repo_path,
                "archived": task.archived,
                "parent": task.parent_id,
                "created": task.created_at,
                "error": task.error,
            })
        })
        .collect();
    json!({
        "state": {
            "mode": "",
            "active": active.map(|item| &item.id),
            "workspaces": workspaces,
            "threads": threads,
        },
        "focused": {
            "workspace": active.map(|item| &item.id),
            "pane": shown.map(|pane| &pane.id),
            "tab": shown.and_then(|pane| pane.active_tab.as_ref()),
        },
    })
}
