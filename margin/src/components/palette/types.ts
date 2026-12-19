import type { ReactNode } from "react";

/** One row of the palette. It runs (`run`), opens a nested level (`open`), or, with
 *  neither, only shows something, such as a keyboard shortcut. */
export interface PaletteItem {
  /** Stable within its level, so recently used commands can be ranked first. */
  id: string;
  title: string;
  description?: string;
  /** The section it belongs to, shown beside it and searched too. */
  group?: string;
  icon?: ReactNode;
  /** Keys to show, in canonical Vim notation such as ["<D-S-p>"]. */
  shortcut?: string[];
  /** More words to match. */
  keywords?: string;
  run?: () => void | Promise<void>;
  open?: () => PaletteLevel | Promise<PaletteLevel>;
}

/** A way to open the chosen path, with the keys that choose it: Enter, or the keymap
 *  action that does. */
export interface Placement {
  id: string;
  label: string;
  keys: "enter" | "open_split_right" | "open_split_down" | "open_new_workspace";
}

export type PaletteLevel =
  | {
      kind: "list";
      title: string;
      placeholder?: string;
      items: PaletteItem[] | (() => Promise<PaletteItem[]>);
      /** Items that arrive later and are added at the end, such as init.lua's commands. */
      more?: () => Promise<PaletteItem[]>;
      empty?: string;
    }
  | {
      kind: "input";
      title: string;
      placeholder?: string;
      initial?: string;
      hint?: string;
      submit: (text: string) => void | Promise<void>;
    }
  | {
      kind: "path";
      title: string;
      placeholder?: string;
      /** Folders only, or files too. */
      mode: "dir" | "file";
      /** Where relative paths start. */
      base?: string;
      /** The device whose folders are listed, by its key; this computer when unset. */
      device?: string;
      initial?: string;
      placements?: Placement[];
      submit: (path: string, placement: string) => void | Promise<void>;
    };
