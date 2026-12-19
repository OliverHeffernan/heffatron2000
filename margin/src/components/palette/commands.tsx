import {
  ArrowLeftRight,
  Bot,
  Clipboard,
  Columns2,
  Command,
  FileCode,
  FileText,
  BookOpen,
  FolderOpen,
  FolderPlus,
  Globe,
  Keyboard,
  LayoutGrid,
  MessageSquare,
  Move,
  Palette,
  PanelLeft,
  Pencil,
  RefreshCw,
  Clock,
  Square,
  SquareTerminal,
  Sun,
  Trash2,
  Type,
  X,
  Eraser,
  Sparkles,
  Monitor,
} from "lucide-react";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { api, desktop, devicesApi, type DeviceState } from "../../lib/api";
import type { AppAction } from "../../lib/appActions";
import { interruptible } from "../../lib/format";
import { loadHarnesses } from "../../lib/harnesses";
import { openHeff, requestHeffClear } from "../../lib/heff";
import { isLocalFile } from "../../lib/browser";
import { browserTab, chatTab, markdownTab, panesOf, terminalTab, type Pane, type SplitEdge, type WidgetTab } from "../../lib/layout";
import { paletteApi, type UserCommand } from "../../lib/paletteApi";
import { runPaneCommand } from "../../lib/paneCommands";
import { keysFor, modeNames, type Keymap } from "../../lib/shortcuts";
import type { LuaAsk, LuaRun } from "../../lib/paletteApi";
import { errorText } from "../../lib/format";
import type { Config } from "../../lib/themes";
import type { Task } from "../../lib/types";
import type { Workspace } from "../../lib/workspaces";
import { toast } from "../app/Toasts";
import type { PaletteItem, PaletteLevel, Placement } from "./types";

/** What the palette's built-in commands can see and do, captured as it opens. */
export interface PaletteContext {
  keymap: Keymap;
  config: Config | null;
  configDir: string;
  workspaces: Workspace[];
  workspace?: Workspace;
  /** Every daemon in the group, this computer's first; empty in the browser demo. */
  devices: DeviceState[];
  /** The focused pane of the workspace on screen, and its open tab. */
  pane?: Pane;
  tab?: WidgetTab;
  tasks: Task[];
  sidebarOpen: boolean;
  /** Where the focused tab works: a shell's current folder, a chat's worktree, else the
   *  workspace's folder. */
  folder: () => Promise<string>;
  /** The window's layout, as agents and `heffatron.app.state()` see it. */
  layout: () => unknown;
  selectWorkspace: (id: string) => void;
  /** A workspace on `device`, else on the device of the workspace on screen. */
  createWorkspace: (folder: string, tab?: WidgetTab, device?: string) => void;
  renameWorkspace: (id: string, name: string) => void;
  closeWorkspace: (id: string) => void;
  toggleSidebar: () => void;
  hideSidebar: () => void;
  /** A workspace in the home folder, as the new_workspace key does. */
  newWorkspace: () => void;
  selectThread: (id: string) => void;
  update: (task: Task) => void;
  /** Opens the palette at a level, such as a command's picker. */
  openLevel: (level: PaletteLevel) => void;
  /** Applies window changes a palette command from init.lua asked for. */
  applyActions: (actions: AppAction[]) => Promise<void>;
}

const edges: { edge: SplitEdge; name: string; direction: "left" | "down" | "up" | "right" }[] = [
  { edge: "left", name: "Left", direction: "left" },
  { edge: "right", name: "Right", direction: "right" },
  { edge: "top", name: "Up", direction: "up" },
  { edge: "bottom", name: "Down", direction: "down" },
];

const terminalPlacements: Placement[] = [
  { id: "tab", label: "New tab", keys: "enter" },
  { id: "right", label: "Split right", keys: "open_split_right" },
  { id: "down", label: "Split down", keys: "open_split_down" },
  { id: "workspace", label: "New workspace", keys: "open_new_workspace" },
];

const mac = /mac/i.test(navigator.platform);
const icon = (Icon: typeof Command) => <Icon size={15} aria-hidden="true" />;

async function copy(text: string, what: string) {
  if (desktop) await writeText(text);
  else await navigator.clipboard.writeText(text);
  toast(`Copied ${what}`);
}

/** Opens `tab` in the focused pane, or next to it for a split. */
function place(context: PaletteContext, tab: WidgetTab, placement: string, folder: string) {
  if (placement === "workspace" || !context.workspace) return context.createWorkspace(folder, tab);
  if (placement === "right") return runPaneCommand({ kind: "split", edge: "right", tab });
  if (placement === "down") return runPaneCommand({ kind: "split", edge: "bottom", tab });
  runPaneCommand({ kind: "add", tab });
}

/** Starts a chat on `harness`, else the default agent, in the focused tab's folder, and
 *  opens it in a tab in the focused pane. */
export async function openNewChat(context: PaletteContext, harness?: string) {
  const folder = await context.folder();
  const created = await paletteApi.newChat(folder, harness, context.workspace?.device);
  context.update(created);
  place(context, chatTab(created.id), "tab", folder);
}

const parent = (path: string) => path.replace(/[\\/][^\\/]*$/, "") || "/";
const base = (path: string) => path.split(/[\\/]/).at(-1) ?? path;

/** A web address from what was typed: `example.com` becomes `https://example.com`. A local
 *  HTML file, by file:// URL or path, is left for the app to open. */
function webAddress(text: string) {
  if (isLocalFile(text)) return text;
  const url = /^[a-z][a-z0-9+.-]*:\/\//i.test(text) ? text : `https://${text}`;
  const parsed = new URL(url);
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") throw new Error("Only http and https pages open in a browser tab.");
  return parsed.href;
}

function threadItems(context: PaletteContext, action: (task: Task) => void, topLevel = false): PaletteItem[] {
  const byId = new Map(context.tasks.map((task) => [task.id, task]));
  return context.tasks
    .filter((task) => !task.archived && (!topLevel || !task.parentId))
    .sort((a, b) => (b.statusSince ?? b.createdAt).localeCompare(a.statusSince ?? a.createdAt))
    .map((task) => {
      const parentTitle = task.parentId ? byId.get(task.parentId)?.title : undefined;
      return {
        id: task.id,
        title: task.title || "Untitled thread",
        description: [parentTitle && `in ${parentTitle}`, task.status, task.worktreePath].filter(Boolean).join(" · "),
        icon: icon(task.parentId ? Bot : MessageSquare),
        keywords: task.id,
        run: () => action(task),
      };
    });
}

/** The palette's own commands, for what the window and the app can do now. */
export function builtinCommands(context: PaletteContext): PaletteItem[] {
  const { keymap, workspace, workspaces, config } = context;
  const keys = (name: string) => keysFor(keymap, name);
  const task = context.tab?.widget === "chat" ? context.tasks.find((item) => item.id === context.tab?.taskId) : undefined;
  const items: PaletteItem[] = [];
  const add = (group: string, list: PaletteItem[]) => items.push(...list.map((item) => ({ group, ...item })));

  // Workspaces
  const index = workspaces.findIndex((item) => item.id === workspace?.id);
  const neighbour = (step: number) => workspaces[(index + step + workspaces.length) % workspaces.length];
  add("Workspace", [
    {
      id: "workspace.new",
      title: "New workspace…",
      description: "Choose its folder",
      icon: icon(FolderPlus),
      shortcut: keys("new_workspace"),
      open: async () => ({
        kind: "path",
        title: "New workspace",
        mode: "dir",
        base: await context.folder(),
        // On the device of the workspace on screen, whose folder the path starts from.
        device: workspace?.device,
        placements: [{ id: "workspace", label: "Open workspace", keys: "enter" }],
        submit: (path) => context.createWorkspace(path),
      }),
    },
    {
      id: "workspace.new-on-device",
      title: "Create workspace on device…",
      description: "Choose a computer in the group, then its folder",
      icon: icon(Monitor),
      keywords: "new add remote computer daemon pi tailscale group pair",
      open: () => ({
        kind: "list",
        title: "Create workspace on device",
        placeholder: "Device",
        empty: "No devices. Pair one with ht2 pair in a terminal.",
        items: async () => {
          const devices = desktop ? await devicesApi.list() : context.devices;
          return devices.map((device) => {
            const reachable = device.this || device.connected;
            return {
              id: `device:${device.key}`,
              title: device.name,
              description: device.this
                ? "This computer"
                : reachable
                  ? "Connected"
                  : `Unavailable: ${device.error ?? "connecting"}`,
              icon: icon(Monitor),
              // An unreachable device is listed, with why, but cannot be chosen.
              open: reachable
                ? (): PaletteLevel => ({
                    kind: "path",
                    title: `New workspace on ${device.name}`,
                    mode: "dir",
                    device: device.key,
                    placements: [{ id: "workspace", label: "Open workspace", keys: "enter" }],
                    submit: (path) => context.createWorkspace(path, undefined, device.key),
                  })
                : undefined,
            };
          });
        },
      }),
    },
    {
      id: "workspace.new-home",
      title: "New workspace in home folder",
      icon: icon(FolderPlus),
      keywords: "add create",
      run: context.newWorkspace,
    },
    {
      id: "workspace.switch",
      title: "Switch workspace…",
      icon: icon(LayoutGrid),
      open: () => ({
        kind: "list",
        title: "Switch workspace",
        placeholder: "Workspace name or folder",
        items: workspaces.map((item) => ({
          id: item.id,
          title: item.name,
          description: item.folder,
          icon: icon(LayoutGrid),
          run: () => context.selectWorkspace(item.id),
        })),
      }),
    },
    ...(workspace
      ? [
          {
            id: "workspace.rename",
            title: "Rename workspace…",
            description: workspace.name,
            icon: icon(Pencil),
            open: (): PaletteLevel => ({
              kind: "input",
              title: "Rename workspace",
              initial: workspace.name,
              placeholder: "Workspace name",
              submit: (name) => context.renameWorkspace(workspace.id, name.slice(0, 64)),
            }),
          },
          {
            id: "workspace.close",
            title: "Close workspace",
            description: workspace.name,
            icon: icon(X),
            run: () => context.closeWorkspace(workspace.id),
          },
        ]
      : []),
    ...(workspaces.length > 1
      ? [
          {
            id: "workspace.next",
            title: "Next workspace",
            description: neighbour(1)?.name,
            icon: icon(LayoutGrid),
            shortcut: keys("next_workspace"),
            run: () => context.selectWorkspace(neighbour(1).id),
          },
          {
            id: "workspace.previous",
            title: "Previous workspace",
            description: neighbour(-1)?.name,
            icon: icon(LayoutGrid),
            shortcut: keys("previous_workspace"),
            run: () => context.selectWorkspace(neighbour(-1).id),
          },
        ]
      : []),
  ]);

  // Heff. Run once the palette has closed, so its focus goes back first.
  const later = (run: () => void) => () => void window.setTimeout(run, 0);
  add("Heff", [
    {
      id: "heff.open",
      title: "Heff: open",
      description: "The meta-agent that drives heffatron2000",
      icon: icon(Sparkles),
      shortcut: keys("heff"),
      keywords: "assistant agent ask",
      run: later(openHeff),
    },
    {
      id: "heff.clear",
      title: "Heff: clear context",
      description: "Asks you to confirm first",
      icon: icon(Eraser),
      keywords: "reset forget conversation",
      run: later(requestHeffClear),
    },
  ]);

  // Tabs and panes
  const paneCount = workspace?.layout ? panesOf(workspace.layout).length : 0;
  add("Tab", [
    {
      id: "tab.terminal",
      title: "New terminal",
      description: "Where the focused tab is",
      icon: icon(SquareTerminal),
      shortcut: keys("new_tab"),
      run: () => (workspace ? runPaneCommand({ kind: "add" }) : context.createWorkspace("~")),
    },
    {
      id: "tab.terminal-at",
      title: "Open terminal at…",
      description: "Pick a folder; ⌘↵ splits right, ⌥↵ opens a workspace",
      icon: icon(FolderOpen),
      keywords: "cd directory folder path",
      open: async () => ({
        kind: "path",
        title: "Open terminal at",
        mode: "dir",
        base: await context.folder(),
        device: workspace?.device,
        placements: terminalPlacements,
        submit: (path, placement) => place(context, terminalTab(path), placement, path),
      }),
    },
    {
      id: "tab.chat",
      title: "New chat…",
      description: "Choose an agent",
      icon: icon(MessageSquare),
      keywords: "thread agent",
      open: () => ({
        kind: "list",
        title: "New chat",
        items: async () =>
          (await loadHarnesses()).map((harness) => ({
            id: harness.id,
            title: harness.name,
            description: harness.id === config?.agent ? "Default agent" : undefined,
            icon: icon(Bot),
            run: () => openNewChat(context, harness.id),
          })),
      }),
    },
    {
      id: "tab.url",
      title: "Open URL…",
      icon: icon(Globe),
      keywords: "browser web page link",
      open: () => ({
        kind: "input",
        title: "Open URL",
        placeholder: "example.com, https://… or ~/page.html",
        hint: "Opens a browser tab in the focused pane.",
        submit: (text) => place(context, browserTab(webAddress(text)), "tab", workspace?.folder ?? "~"),
      }),
    },
    {
      id: "tab.file",
      title: "Open file…",
      description: "In Neovim",
      icon: icon(FileText),
      keywords: "edit nvim",
      open: async () => ({
        kind: "path",
        title: "Open file",
        mode: "file",
        base: await context.folder(),
        placements: [
          { id: "tab", label: "New tab", keys: "enter" },
          { id: "right", label: "Split right", keys: "open_split_right" },
          { id: "down", label: "Split down", keys: "open_split_down" },
        ],
        submit: (path, placement) =>
          place(context, { ...terminalTab(parent(path)), file: { path: base(path) } }, placement, parent(path)),
      }),
    },
    {
      id: "tab.markdown",
      title: "Preview Markdown…",
      description: "Rendered, with diagrams",
      icon: icon(BookOpen),
      keywords: "md readme docs viewer mermaid render",
      open: async () => ({
        kind: "path",
        title: "Preview Markdown",
        mode: "file",
        base: await context.folder(),
        placements: [
          { id: "tab", label: "New tab", keys: "enter" },
          { id: "right", label: "Split right", keys: "open_split_right" },
          { id: "down", label: "Split down", keys: "open_split_down" },
        ],
        submit: (path, placement) => place(context, markdownTab(path), placement, parent(path)),
      }),
    },
    ...(context.tab
      ? [
          {
            id: "tab.close",
            title: "Close tab",
            icon: icon(X),
            shortcut: keys("close_tab"),
            run: () => runPaneCommand({ kind: "close" }),
          },
          {
            id: "tab.rename",
            title: "Rename tab",
            icon: icon(Pencil),
            shortcut: keys("rename_tab"),
            run: () => runPaneCommand({ kind: "rename" }),
          },
        ]
      : []),
    ...((context.pane?.tabs.length ?? 0) > 1
      ? [
          {
            id: "tab.next",
            title: "Next tab",
            icon: icon(Columns2),
            shortcut: keys("next_tab"),
            run: () => runPaneCommand({ kind: "cycle", step: 1 }),
          },
          {
            id: "tab.previous",
            title: "Previous tab",
            icon: icon(Columns2),
            shortcut: keys("previous_tab"),
            run: () => runPaneCommand({ kind: "cycle", step: -1 }),
          },
        ]
      : []),
  ]);
  if (workspace?.layout) {
    add(
      "Pane",
      edges.map(({ edge, name, direction }) => ({
        id: `pane.split.${direction}`,
        title: `Split ${name.toLowerCase()}`,
        icon: icon(Columns2),
        shortcut: keys(`split_${direction}`),
        run: () => runPaneCommand({ kind: "split", edge }),
      })),
    );
    add(
      "Pane",
      edges.map(({ edge, name, direction }) => ({
        id: `pane.move.${direction}`,
        title: `Move tab ${name.toLowerCase()}`,
        description: "Split it off that way, or into the next pane",
        icon: icon(Move),
        shortcut: keys(`move_pane_${direction}`),
        run: () => runPaneCommand({ kind: "move", edge }),
      })),
    );
    if (paneCount > 1) {
      add(
        "Pane",
        edges.map(({ edge, name, direction }) => ({
          id: `pane.focus.${direction}`,
          title: `Focus pane ${name.toLowerCase()}`,
          icon: icon(Square),
          shortcut: keys(`pane_${direction}`),
          run: () => runPaneCommand({ kind: "focus", edge }),
        })),
      );
      add("Pane", [
        {
          id: "pane.swap",
          title: "Swap pane with…",
          icon: icon(ArrowLeftRight),
          open: () => ({
            kind: "list",
            title: "Swap pane with",
            items: edges.map(({ edge, name }) => ({
              id: edge,
              title: `The pane ${name === "Up" ? "above" : name === "Down" ? "below" : `to the ${name.toLowerCase()}`}`,
              icon: icon(ArrowLeftRight),
              run: () => runPaneCommand({ kind: "swap", edge }),
            })),
          }),
        },
        {
          id: "pane.equalize",
          title: "Equalize splits",
          description: "Give every split half its space",
          icon: icon(Columns2),
          run: () => runPaneCommand({ kind: "equalize" }),
        },
      ]);
    }
  }

  // Threads
  add("Thread", [
    {
      id: "thread.go",
      title: "Go to thread…",
      icon: icon(MessageSquare),
      keywords: "chat find",
      open: () => ({
        kind: "list",
        title: "Go to thread",
        placeholder: "Thread title or ID",
        empty: "No threads yet",
        items: threadItems(context, (task) => context.selectThread(task.id)),
      }),
    },
    ...(workspace
      ? [
          {
            id: "thread.split",
            title: "Open thread in split…",
            icon: icon(Columns2),
            open: (): PaletteLevel => ({
              kind: "list",
              title: "Open thread in split",
              placeholder: "Thread title or ID",
              empty: "No threads yet",
              items: threadItems(
                context,
                (task) => {
                  const open = workspaces.some((item) =>
                    panesOf(item.layout).some((pane) =>
                      pane.tabs.some((tab) => tab.widget === "chat" && tab.taskId === task.id),
                    ),
                  );
                  // A chat shows in one tab only; an open one is shown where it is.
                  if (open) context.selectThread(task.id);
                  else runPaneCommand({ kind: "split", edge: "right", tab: chatTab(task.id) });
                },
                true,
              ),
            }),
          },
        ]
      : []),
  ]);
  if (task) {
    const title = task.title || "this thread";
    add("Thread", [
      ...(interruptible(task)
        ? [
            {
              id: "thread.stop",
              title: "Stop thread",
              description: title,
              icon: icon(Square),
              run: () => api.interrupt(task.id),
            },
          ]
        : []),
      {
        id: "thread.rename",
        title: "Rename thread…",
        description: title,
        icon: icon(Pencil),
        open: () => ({
          kind: "input",
          title: "Rename thread",
          initial: task.title,
          placeholder: "Thread title",
          submit: async (text) => context.update(await api.renameTask(task.id, text)),
        }),
      },
      {
        id: "thread.archive",
        title: "Archive thread",
        description: `${title}; it can be restored from ht2 ls`,
        icon: icon(Trash2),
        keywords: "delete remove",
        run: async () => context.update(await api.setTaskArchived(task.id, true)),
      },
      {
        id: "thread.model",
        title: "Change model…",
        description: task.model ?? "CLI default",
        icon: icon(Bot),
        open: () => ({
          kind: "list",
          title: "Change model",
          items: async () =>
            (await api.listModels(task.harness)).map((model) => ({
              id: model.id,
              title: model.name,
              description: [model.id === task.model && "Current", model.isDefault && "Default", model.description]
                .filter(Boolean)
                .join(" · "),
              icon: icon(Bot),
              run: async () => context.update(await api.setTaskModel(task.id, model.id)),
            })),
        }),
      },
      {
        id: "thread.copy-id",
        title: "Copy thread ID",
        description: task.id,
        icon: icon(Clipboard),
        run: () => copy(task.id, "the thread ID"),
      },
    ]);
  }

  // Config
  const fontScale = config?.fontScale ?? 1.1;
  const scale = (value: number) => Math.round(Math.max(0.5, Math.min(2, value)) * 100) / 100;
  add("Config", [
    {
      id: "config.open",
      title: "Open init.lua",
      icon: icon(FileCode),
      keywords: "settings config edit",
      run: () => {
        if (!context.configDir) throw new Error("The config folder is not known yet.");
        const tab = { ...terminalTab(context.configDir), file: { path: "init.lua" } };
        place(context, tab, "tab", context.configDir);
      },
    },
    {
      id: "config.reload",
      title: "Reload config",
      icon: icon(RefreshCw),
      run: async () => {
        await paletteApi.reloadConfig();
        toast("Reloaded init.lua");
      },
    },
    {
      id: "config.run-job",
      title: "Run scheduled job…",
      description: "Now, as if it fell due",
      icon: icon(Clock),
      keywords: "schedule cron timer",
      open: () => ({
        kind: "list",
        title: "Run scheduled job",
        empty: "No jobs; add one with heffatron.schedule.add",
        items: (config?.jobs ?? []).map((job) => ({
          id: job.name,
          title: job.name,
          description: `${job.summary} · on ${job.on.join(", ")}`,
          icon: icon(Clock),
          run: () => paletteApi.runJob(job.name),
        })),
      }),
    },
    {
      id: "config.theme",
      title: "Switch theme…",
      icon: icon(Palette),
      open: () => ({
        kind: "list",
        title: "Switch theme",
        empty: "No themes in themes/",
        items: async () => {
          const themes = await paletteApi.themes();
          return themes.names.map((name) => ({
            id: name,
            title: name,
            description: name === themes.active ? "Active" : `themes/${name}.lua`,
            icon: icon(Palette),
            run: () => paletteApi.setTheme(name),
          }));
        },
      }),
    },
    {
      id: "config.scheme",
      title: `Use ${config?.scheme === "light" ? "dark" : "light"} scheme`,
      description: "For colours the theme leaves unset",
      icon: icon(Sun),
      keywords: "toggle dark light mode",
      run: () => paletteApi.setValue("scheme", config?.scheme === "light" ? "dark" : "light"),
    },
    {
      id: "config.sidebar-side",
      title: `Move sidebar to the ${config?.sidebar === "right" ? "left" : "right"}`,
      icon: icon(PanelLeft),
      keywords: "toggle side",
      run: () => paletteApi.setValue("sidebar", config?.sidebar === "right" ? "left" : "right"),
    },
    {
      id: "config.font-up",
      title: "Increase font size",
      description: `${Math.round(fontScale * 100)}% → ${Math.round(scale(fontScale + 0.1) * 100)}%`,
      icon: icon(Type),
      keywords: "zoom bigger larger",
      run: () => paletteApi.setValue("font_scale", scale(fontScale + 0.1)),
    },
    {
      id: "config.font-down",
      title: "Decrease font size",
      description: `${Math.round(fontScale * 100)}% → ${Math.round(scale(fontScale - 0.1) * 100)}%`,
      icon: icon(Type),
      keywords: "zoom smaller",
      run: () => paletteApi.setValue("font_scale", scale(fontScale - 0.1)),
    },
    {
      id: "config.font-reset",
      title: "Reset font size",
      description: "Removes heffatron.font_scale from init.lua",
      icon: icon(Type),
      keywords: "zoom default",
      run: () => paletteApi.setValue("font_scale", null),
    },
  ]);

  // View and folder
  add("View", [
    {
      id: "view.sidebar",
      title: context.sidebarOpen ? "Hide sidebar" : "Show sidebar",
      icon: icon(PanelLeft),
      keywords: "toggle workspaces",
      run: context.toggleSidebar,
    },
    {
      id: "view.hide-sidebar",
      title: "Hide sidebar",
      icon: icon(PanelLeft),
      keywords: "close workspaces",
      run: context.hideSidebar,
    },
    {
      id: "view.shortcuts",
      title: "Keyboard shortcuts",
      icon: icon(Keyboard),
      keywords: "keys keymap bindings help",
      open: () => ({ kind: "list", title: "Keyboard shortcuts", placeholder: "Action or key", items: shortcutItems(keymap) }),
    },
    {
      id: "view.command-ids",
      title: "Command IDs for key bindings…",
      description: "Choose one to copy heffatron.app.command(\"…\")",
      icon: icon(Keyboard),
      keywords: "keymap lua heffatron.app.command",
      open: () => ({
        kind: "list",
        title: "Command IDs",
        placeholder: "Command",
        // The commands available now; some, such as next tab, need more than one tab.
        items: items.map((item) => ({
          id: item.id,
          title: item.title,
          description: item.id,
          keywords: item.id,
          icon: icon(Command),
          run: () => copy(`heffatron.app.command("${item.id}")`, "the call"),
        })),
      }),
    },
  ]);
  add("Folder", [
    {
      id: "folder.copy",
      title: "Copy working directory path",
      icon: icon(Clipboard),
      keywords: "pwd cwd",
      run: async () => copy(await context.folder(), "the path"),
    },
    {
      id: "folder.reveal",
      title: mac ? "Reveal in Finder" : "Show in file manager",
      icon: icon(FolderOpen),
      keywords: "open explorer",
      run: async () => paletteApi.revealFolder(await context.folder(), workspace?.device),
    },
  ]);
  return items;
}

/** init.lua's own commands, from heffatron.palette.add, at one level. */
export async function userCommands(context: PaletteContext, parentId: number | null = null): Promise<PaletteItem[]> {
  const layout = context.layout();
  const commands = await paletteApi.commands(parentId, layout);
  return commands.map((command: UserCommand) => ({
    // IDs change with every listing; titles stay, so recent use is kept by title.
    id: `lua:${command.title}`,
    title: command.title,
    description: command.description ?? undefined,
    group: parentId === null ? "init.lua" : undefined,
    icon: icon(Command),
    ...(command.hasChildren
      ? {
          open: (): PaletteLevel => ({
            kind: "list",
            title: command.title,
            items: () => userCommands(context, command.id),
          }),
        }
      : {
          run: async () =>
            applyLuaRun(
              context,
              await paletteApi.run(command.id, layout, context.workspace?.folder, context.workspace?.device),
            ),
        }),
  }));
}

/** Applies what a Lua function asked for in order: its app actions, with the built-in
 *  palette commands it ran with heffatron.app.command between them. */
export async function applyLuaRun(context: PaletteContext, run: LuaRun) {
  if (run.copy !== null) await writeText(run.copy);
  let done = 0;
  for (const step of run.commands) {
    if (step.after > done) await context.applyActions(run.actions.slice(done, step.after));
    done = step.after;
    await runCommand(context, step.id);
  }
  if (run.actions.length > done) await context.applyActions(run.actions.slice(done));
  if (run.ask) context.openLevel(await askLevel(context, run.ask));
}

/** The palette step a Lua function asked for; its answer runs the function it gave, which
 *  may ask the next. */
async function askLevel(context: PaletteContext, ask: LuaAsk): Promise<PaletteLevel> {
  const answer = (callback: number) => async (text: string) =>
    applyLuaRun(
      context,
      await paletteApi.answer(callback, text, context.layout(), context.workspace?.folder, context.workspace?.device),
    );
  switch (ask.kind) {
    case "input":
      return {
        kind: "input",
        title: ask.prompt,
        placeholder: ask.placeholder ?? undefined,
        initial: ask.default ?? undefined,
        submit: answer(ask.callback),
      };
    case "pick_path":
      return {
        kind: "path",
        title: ask.prompt,
        placeholder: ask.placeholder ?? undefined,
        mode: ask.mode,
        base: ask.base ?? (await context.folder()),
        device: context.workspace?.device,
        initial: ask.default ?? undefined,
        submit: answer(ask.callback),
      };
    case "list":
      return {
        kind: "list",
        title: ask.prompt,
        placeholder: ask.placeholder ?? undefined,
        items: () => userCommands(context, ask.parent),
      };
  }
}

/** Runs a built-in palette command by its ID, or opens its picker in the palette. */
async function runCommand(context: PaletteContext, id: string) {
  const item = builtinCommands(context).find((command) => command.id === id);
  try {
    if (!item) throw new Error(`There is no palette command "${id}" here now.`);
    if (item.run) await item.run();
    else if (item.open) context.openLevel(await item.open());
  } catch (failure) {
    toast(errorText(failure), "error");
  }
}

/** Every key binding, by mode, with what it runs. */
function shortcutItems(keymap: Keymap): PaletteItem[] {
  return keymap.map((binding) => {
    const what = binding.action ?? "Lua function";
    const title = binding.desc ?? `${what[0].toUpperCase()}${what.slice(1).replace(/_/g, " ")}`;
    return {
      id: `${binding.mode}:${binding.keys.join("")}`,
      title,
      description: `${modeNames[binding.mode]} · ${binding.action ?? "function"}`,
      keywords: `${what} ${modeNames[binding.mode]}`,
      icon: icon(Keyboard),
      shortcut: binding.keys,
    };
  });
}
