import {
  Braces,
  File,
  FileCode2,
  FileImage,
  FileJson2,
  FileText,
  FolderTree,
  GitCompareArrows,
  MessageSquare,
  Plus,
  ShieldCheck,
  Terminal,
  type LucideIcon,
} from "lucide-react";
import type { Widget, WidgetTab } from "../../lib/layout";

export const widgetIcons: Record<Widget, LucideIcon> = {
  conversation: MessageSquare,
  brief: FileText,
  evidence: ShieldCheck,
  diff: GitCompareArrows,
  terminal: Terminal,
  explorer: FolderTree,
};

/** An editor tab shows its file type; other tabs show their widget. */
export function tabIcon(item: WidgetTab): LucideIcon {
  if (item.widget === "empty") return Plus;
  if (item.widget !== "terminal" || !item.file) return widgetIcons[item.widget];
  const extension = item.file.path.split(/[\\/]/).at(-1)!.split(".").at(-1)!.toLowerCase();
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
