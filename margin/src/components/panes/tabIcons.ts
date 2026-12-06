import {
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
import type { WidgetTab } from "../../lib/layout";
import { programIcon, tile, type TabIcon } from "./programIcons";

/** Neovim's green, for the tiles of editor tabs, which run Neovim. */
const editor = "#57a143";
const chat = tile("chat", MessageSquare, "var(--accent)");
const web = tile("browser", Globe, "#3b82f6");

/** A terminal tab shows the program running in it, an editor tab its file's type, and a
 *  chat tab the chat icon, each on a coloured tile. */
export function tabIcon(item: WidgetTab, program?: string): TabIcon {
  if (item.widget === "chat") return chat;
  if (item.widget === "browser") return web;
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
