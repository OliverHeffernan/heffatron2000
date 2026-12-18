-- The app's own status bar, title band, sidebar header, workspace tooltip and chat card, made with the same API as
-- init.lua and run before it. Each is kept in heffatron.ui.defaults, so init.lua can put
-- them back after replacing them, or build on them. They use the builders
-- (heffatron.ui.part, .row and .card); plain tables such as { text = "…", fg = "red" }
-- work the same.
local app, ui = heffatron.app, heffatron.ui
local defaults = ui.defaults
local part, row = ui.part, ui.row

-- The navigation mode, such as PANES.
function defaults.mode(state)
  return part(state.mode):style("mode")
end

-- The workspace on screen and its folder.
function defaults.location()
  local workspace = app.workspace(app.focused().workspace)
  if not workspace then return nil end
  return row(workspace.name, part():icon("chevron-right"):fg("faint"), part(workspace.folder):fg("fg"))
end

-- The workspace on screen's name, for the middle of the title band.
function defaults.title()
  local workspace = app.workspace(app.focused().workspace)
  if not workspace then return nil end
  return part(workspace.name):fg("muted")
end

-- Buttons for the bar above the sidebar: a new workspace in the home folder, and hiding
-- the sidebar.
function defaults.new_workspace()
  return part():icon("folder-plus"):style("button"):tooltip("New workspace")
    :on_click(function() app.command("workspace.new-home") end)
end
function defaults.hide_sidebar()
  return part():icon("minus"):style("button"):tooltip("Hide workspaces")
    :on_click(function() app.command("view.hide-sidebar") end)
end

-- The keys of a chord typed so far.
function defaults.chord(state)
  if #state.chord == 0 then return nil end
  return part(state.chord_text):style("keys")
end

local function plural(count, word)
  return ("%d %s%s"):format(count, word, count == 1 and "" or "s")
end
local pr_names = { open = "Open", draft = "Draft", merged = "Merged", closed = "Closed" }
local pr_colors = { open = "green", merged = "accent", closed = "red" }

-- A folder's branch, its changes since the default branch and its pull request, as a
-- card's rows.
function defaults.git_rows(git)
  local rows = ui.card()
  if not git or not git.branch then return rows end
  local branch = row(part():icon(git.detached and "git-commit" or "git-branch"), part(git.branch):style("code"))
    :tooltip(git.detached and "Detached HEAD" or git.branch)
  if git.detached then branch:add(part("detached"):fg("faint")) end
  rows:row(branch)

  local notes = {}
  if git.ahead > 0 then notes[#notes + 1] = plural(git.ahead, "commit") .. " ahead" end
  if git.untracked > 0 then notes[#notes + 1] = git.untracked .. " untracked" end
  if git.files_changed > 0 or #notes > 0 then
    local delta = row():style("code"):indent()
      :tooltip(git.base and ("Compared with " .. git.base .. ", including uncommitted changes") or "Uncommitted changes")
    if git.files_changed > 0 then
      delta:add(part():add(
        part("+" .. git.added):fg("green"),
        " ",
        part("−" .. git.removed):fg("red"),
        part(" · " .. plural(git.files_changed, "file")):fg("faint")
      ))
    end
    if #notes > 0 then delta:add(part(table.concat(notes, " · ")):fg("faint")) end
    rows:row(delta)
  end

  local pr = git.pr
  if pr then
    rows:row(row(
      part():icon("git-pull-request"),
      part("#" .. pr.number):fg("accent"):link(pr.url):tooltip("Open pull request #" .. pr.number),
      part(pr_names[pr.state]):style("badge"):fg(pr_colors[pr.state])
    ))
  end
  return rows
end

-- Shown beside the sidebar when the pointer rests on a workspace.
function defaults.workspace_tooltip(workspace)
  return ui.card()
    :row(row(part():icon("folder"), part(workspace.folder):style("code"):small():fg("muted")):tooltip(workspace.folder))
    :rows(defaults.git_rows(workspace.git))
end

local dot_colors = { idle = "faint", running = "accent", needsApproval = "warning", error = "red" }

-- A workspace's entry in the sidebar: its name, its folder's name, and a status line with
-- a dot, the most urgent count and the rest.
function defaults.workspace_row(workspace)
  local folder = workspace.folder:match("([^/\\]+)[/\\]*$") or (workspace.folder ~= "" and workspace.folder or "Home")
  local status = row(part():icon("dot"):fg(dot_colors[workspace.status] or "faint"), workspace.label)
  if workspace.detail and workspace.detail ~= "" then status:add(part(workspace.detail):fg("faint"):small()) end
  return ui.card()
    :heading(workspace.name)
    :row(row(folder):style("code"))
    :row(status)
end

local status_icons = { running = "spinner", asking = "question", needsApproval = "shield-alert", error = "circle-alert" }
local status_colors = { idle = "green", asking = "warning", needsApproval = "warning", error = "red" }

-- The card at the top right of a chat: its branch, changes and pull request, and its
-- sub-threads. Nothing to show hides it.
function defaults.chat_card(thread)
  local rows = defaults.git_rows(not thread.archived and thread.git or nil)
  local children, working = {}, 0
  for _, id in ipairs(thread.subthreads) do
    local child = app.thread(id)
    if child and not child.archived then
      children[#children + 1] = child
      if child.working then working = working + 1 end
    end
  end
  if #children == 0 then return rows end
  if #rows > 0 then rows:separator() end
  rows:heading(
    "Sub-threads",
    part(working > 0 and ("%d of %d working"):format(working, #children) or tostring(#children)):fg("faint")
  )
  for _, child in ipairs(children) do
    local status = child.approvals > 0 and "needsApproval" or child.status
    rows:row(row(
      part(child.title):fg("fg"):grow(),
      part(child.status_text):icon(status_icons[status]):fg(status_colors[status] or "faint"):small()
    ):thread(child.id):tooltip("Open " .. child.title))
  end
  return rows
end

heffatron.statusbar.left = { defaults.mode, defaults.location }
heffatron.statusbar.right = { defaults.chord }
heffatron.titlebar.center = { defaults.title }
heffatron.sidebar_header.right = { defaults.hide_sidebar, defaults.new_workspace }
ui.workspace_tooltip = defaults.workspace_tooltip
ui.workspace_row = defaults.workspace_row
ui.chat_card = defaults.chat_card
