import {
  BookOpen,
  Braces,
  File,
  FileCode2,
  FileImage,
  FileJson2,
  FileText,
  Globe,
  MessageSquare,
  type LucideIcon,
} from "lucide-react";
import { createElement, useSyncExternalStore } from "react";
import type { WidgetTab } from "../../lib/layout";
import { programIcon, tile, type TabIcon } from "./programIcons";

/** Neovim's green, for the tiles of editor tabs, which run Neovim. */
const editor = "#57a143";
const chat = tile("chat", MessageSquare, "var(--accent)");
const web = tile("browser", Globe, "#3b82f6");
const document = tile("markdown", BookOpen, "#8b5cf6");

/** Browser tabs' page icons as data URLs, by tab ID. */
let favicons: Record<string, string> = {};
const faviconListeners = new Set<() => void>();
/** Sets tab `tabId`'s page icon; empty or null goes back to the globe. */
export function setFavicon(tabId: string, icon: string | null) {
  if ((favicons[tabId] ?? "") === (icon ?? "")) return;
  const { [tabId]: _, ...rest } = favicons;
  favicons = icon ? { ...rest, [tabId]: icon } : rest;
  for (const listener of faviconListeners) listener();
}
/** Re-renders the caller when a page icon changes. */
export function useFavicons() {
  return useSyncExternalStore(
    (listener) => {
      faviconListeners.add(listener);
      return () => void faviconListeners.delete(listener);
    },
    () => favicons,
  );
}

/** Icons are cached by page icon, so a tab's icon keeps its identity between renders. */
const faviconIcons = new Map<string, TabIcon>();
function faviconIcon(src: string): TabIcon {
  const cached = faviconIcons.get(src);
  if (cached) return cached;
  // The same box a tile takes, so the label does not move when the icon arrives.
  const Favicon: TabIcon = ({ size = 16, ...props }) =>
    createElement(
      "span",
      { className: "tab-favicon", style: { "--tile-size": `${size + 5}px` }, ...props },
      createElement("img", { src, alt: "", width: size, height: size, draggable: false }),
    );
  faviconIcons.set(src, Favicon);
  return Favicon;
}

/** A terminal tab shows the program running in it, an editor tab its file's type, a chat
 *  tab the chat icon, each on a coloured tile, and a browser tab its page's icon. */
export function tabIcon(item: WidgetTab, program?: string): TabIcon {
  if (item.widget === "chat") return chat;
  if (item.widget === "browser") return favicons[item.id] ? faviconIcon(favicons[item.id]) : web;
  if (item.widget === "markdown") return document;
  if (!item.file) return programIcon(program);
  const glyph = fileGlyph(item.file.path);
  return tile(`file:${fileGlyphs.indexOf(glyph)}`, glyph, editor);
}

const fileGlyphs = [FileImage, FileJson2, Braces, FileText, FileCode2, File];

/** A file's type, from its extension. */
function fileGlyph(path: string): LucideIcon {
  const extension = path.split(/[\\/]/).at(-1)!.split(".").at(-1)!.toLowerCase();
  if (["png", "jpg", "jpeg", "gif", "webp", "svg", "ico", "avif"].includes(extension))
    return FileImage;
  if (["json", "jsonc", "jsonl"].includes(extension)) return FileJson2;
  if (["yaml", "yml", "toml", "xml", "ini", "env"].includes(extension)) return Braces;
  if (["md", "mdx", "txt", "rst", "log"].includes(extension)) return FileText;
  if (
    [
      "ts",
      "tsx",
      "js",
      "jsx",
      "mjs",
      "cjs",
      "py",
      "rs",
      "go",
      "java",
      "c",
      "h",
      "cpp",
      "cs",
      "rb",
      "php",
      "sh",
      "css",
      "scss",
      "html",
      "svelte",
      "vue",
      "sql",
      "swift",
      "kt",
    ].includes(extension)
  )
    return FileCode2;
  return File;
}
