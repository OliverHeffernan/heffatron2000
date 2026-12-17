-- The app's own status bar, workspace tooltip and chat card, made with the same API as
-- init.lua and run before it. Each is kept in heffatron.ui.defaults, so init.lua can put
-- them back after replacing them, or build on them.
local app, ui = heffatron.app, heffatron.ui
local defaults = ui.defaults

-- The navigation mode, such as PANES.
function defaults.mode(state)
  return { text = state.mode, style = "mode" }
end

-- The workspace on screen and its folder.
function defaults.location()
  local workspace = app.workspace(app.focused().workspace)
  if not workspace then return nil end
  return { workspace.name, { icon = "chevron-right", fg = "faint" }, { text = workspace.folder, fg = "fg" } }
end

-- The keys of a chord typed so far.
function defaults.chord(state)
  if #state.chord == 0 then return nil end
  return { text = state.chord_text, style = "keys" }
end

local function plural(count, word)
  return ("%d %s%s"):format(count, word, count == 1 and "" or "s")
end
local pr_names = { open = "Open", draft = "Draft", merged = "Merged", closed = "Closed" }
local pr_colors = { open = "green", merged = "accent", closed = "red" }

-- A folder's branch, its changes since the default branch and its pull request, as rows.
function defaults.git_rows(git)
  local rows = {}
  if not git or not git.branch then return rows end
  local branch = { title = git.detached and "Detached HEAD" or git.branch }
  branch[1] = { icon = git.detached and "git-commit" or "git-branch" }
  branch[2] = { text = git.branch, style = "code" }
  if git.detached then branch[3] = { text = "detached", fg = "faint" } end
  rows[#rows + 1] = branch

  local notes = {}
  if git.ahead > 0 then notes[#notes + 1] = plural(git.ahead, "commit") .. " ahead" end
  if git.untracked > 0 then notes[#notes + 1] = git.untracked .. " untracked" end
  if git.files_changed > 0 or #notes > 0 then
    local delta = {
      style = "code",
      indent = true,
      title = git.base and ("Compared with " .. git.base .. ", including uncommitted changes") or "Uncommitted changes",
    }
    if git.files_changed > 0 then
      delta[#delta + 1] = {
        { text = "+" .. git.added, fg = "green" },
        " ",
        { text = "−" .. git.removed, fg = "red" },
        { text = " · " .. plural(git.files_changed, "file"), fg = "faint" },
      }
    end
    if #notes > 0 then delta[#delta + 1] = { text = table.concat(notes, " · "), fg = "faint" } end
    rows[#rows + 1] = delta
  end

  local pr = git.pr
  if pr then
    rows[#rows + 1] = {
      { icon = "git-pull-request" },
      { text = "#" .. pr.number, fg = "accent", link = pr.url, title = "Open pull request #" .. pr.number },
      { text = pr_names[pr.state], style = "badge", fg = pr_colors[pr.state] },
    }
  end
  return rows
end

-- Shown beside the sidebar when the pointer rests on a workspace.
function defaults.workspace_tooltip(workspace)
  local rows = {
    { title = workspace.folder, { icon = "folder" }, { text = workspace.folder, style = "code", small = true, fg = "muted" } },
  }
  for _, row in ipairs(defaults.git_rows(workspace.git)) do rows[#rows + 1] = row end
  return rows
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
  rows[#rows + 1] = {
    style = "heading",
    separator = #rows > 0,
    "Sub-threads",
    { text = working > 0 and ("%d of %d working"):format(working, #children) or tostring(#children), fg = "faint" },
  }
  for _, child in ipairs(children) do
    local status = child.approvals > 0 and "needsApproval" or child.status
    rows[#rows + 1] = {
      thread = child.id,
      title = "Open " .. child.title,
      { text = child.title, fg = "fg", grow = true },
      { icon = status_icons[status], text = child.status_text, fg = status_colors[status] or "faint", small = true },
    }
  end
  return rows
end

heffatron.statusbar.left = { defaults.mode, defaults.location }
heffatron.statusbar.right = { defaults.chord }
ui.workspace_tooltip = defaults.workspace_tooltip
ui.chat_card = defaults.chat_card
