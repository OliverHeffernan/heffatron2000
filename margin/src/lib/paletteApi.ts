import { invoke } from "@tauri-apps/api/core";
import { desktop } from "./api";
import type { AppAction } from "./appActions";
import type { Task } from "./types";

/** A command init.lua added with heffatron.palette.add. IDs last until the palette's top
 *  level is listed again. */
export interface UserCommand {
  id: number;
  title: string;
  description: string | null;
  hasChildren: boolean;
}
/** What a Lua function asked of the window: app actions, and built-in palette commands
 *  to run once `after` of the actions are done. */
export interface LuaRun {
  actions: AppAction[];
  commands: { after: number; id: string }[];
  /** A palette step to show once the rest is done, from heffatron.ui.input, .pick_path or
   *  .list; its answer goes back with `answer`. */
  ask: LuaAsk | null;
  /** Text for the clipboard, from heffatron.app.copy. */
  copy: string | null;
}
export type LuaAsk =
  | { kind: "input"; prompt: string; placeholder: string | null; default: string | null; callback: number }
  | {
      kind: "pick_path";
      prompt: string;
      placeholder: string | null;
      default: string | null;
      base: string | null;
      mode: "dir" | "file";
      callback: number;
    }
  | { kind: "list"; prompt: string; placeholder: string | null; parent: number };
export interface PathEntry {
  name: string;
  dir: boolean;
}
/** What a partly typed path could become: the typed text to keep when completing an entry
 *  (`prefix + name + "/"`), the folder listed, its matching entries, and what the whole
 *  input names if it exists. */
export interface PathCompletion {
  prefix: string;
  dir: string | null;
  entries: PathEntry[];
  target: { path: string; dir: boolean } | null;
  error: string | null;
}
export interface Themes {
  names: string[];
  active: string | null;
}

const unavailable = () => Promise.reject(new Error("This needs the desktop app."));

export const paletteApi = {
  commands: (parent: number | null, layout: unknown) =>
    desktop
      ? invoke<UserCommand[]>("palette_commands", { parent, layout })
      : Promise.resolve([] as UserCommand[]),
  /** `folder` and `device` are where the workspace on screen is; its daemon checks the
   *  app actions the command asks for. */
  run: (id: number, layout: unknown, folder: string | undefined, device: string | undefined) =>
    desktop ? invoke<LuaRun>("palette_run", { id, layout, folder, device }) : unavailable(),
  /** Calls the function a heffatron.ui.input or .pick_path step gave with the answer. */
  answer: (
    callback: number,
    answer: string,
    layout: unknown,
    folder: string | undefined,
    device: string | undefined,
  ) =>
    desktop
      ? invoke<LuaRun>("palette_answer", { callback, answer, layout, folder, device })
      : unavailable(),
  /** Has the daemon run a scheduled job now, as if it fell due. */
  runJob: (name: string) => (desktop ? invoke<void>("run_job", { name }) : unavailable()),
  /** Runs the Lua function a key binding names. */
  runBinding: (fn: number, layout: unknown, folder: string | undefined, device: string | undefined) =>
    desktop ? invoke<LuaRun>("keymap_run", { function: fn, layout, folder, device }) : unavailable(),
  /** Completes a path on `device`, else this computer. */
  completePath: (input: string, base: string | undefined, files: boolean, device?: string) =>
    desktop
      ? invoke<PathCompletion>("complete_path", { input, base, files, device })
      : Promise.resolve<PathCompletion>({ prefix: "", dir: null, entries: [], target: null, error: null }),
  themes: () => (desktop ? invoke<Themes>("config_themes") : Promise.resolve<Themes>({ names: [], active: null })),
  setTheme: (name: string) => (desktop ? invoke<void>("set_config_theme", { name }) : unavailable()),
  /** Edits init.lua's line for a setting; a null value removes it. */
  setValue: (key: "scheme" | "sidebar" | "font_scale", value: string | number | null) =>
    desktop ? invoke<void>("set_config_value", { key, value }) : unavailable(),
  reloadConfig: () => (desktop ? invoke<void>("reload_config") : unavailable()),
  revealFolder: (path: string, device: string | undefined) =>
    desktop ? invoke<void>("reveal_folder", { path, device }) : unavailable(),
  /** A chat in `folder` on `device`; without a harness, it uses the default agent. */
  newChat: (folder: string, harness: string | undefined, device: string | undefined) =>
    desktop ? invoke<Task>("new_chat", { folder, harness, device }) : unavailable(),
};
