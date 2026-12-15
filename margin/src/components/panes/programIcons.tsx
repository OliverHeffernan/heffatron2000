import type { ComponentType, CSSProperties } from "react";
import {
  Activity,
  BookOpen,
  Bot,
  Cloud,
  Code,
  Download,
  Eye,
  FilePen,
  Globe,
  Hammer,
  KeyRound,
  Layers,
  Moon,
  Network,
  Package,
  ScrollText,
  Search,
  SquareTerminal,
  Terminal,
} from "lucide-react";
import {
  siAlacritty,
  siAnaconda,
  siAstro,
  siBun,
  siCaddy,
  siClaude,
  siCloudflare,
  siCrystal,
  siDart,
  siDeno,
  siDocker,
  siDuckdb,
  siElixir,
  siEsbuild,
  siFfmpeg,
  siFishshell,
  siFlutter,
  siGit,
  siGithub,
  siGitlab,
  siGnubash,
  siGnuemacs,
  siGo,
  siGooglecloud,
  siGooglegemini,
  siGradle,
  siHelix,
  siHelm,
  siHomebrew,
  siJest,
  siJulia,
  siJupyter,
  siKotlin,
  siKubernetes,
  siLua,
  siMocha,
  siMongodb,
  siMysql,
  siNano,
  siNeovim,
  siNetlify,
  siNextdotjs,
  siNginx,
  siNixos,
  siNodedotjs,
  siNpm,
  siNushell,
  siNuxt,
  siOllama,
  siOpenjdk,
  siPerl,
  siPhp,
  siPnpm,
  siPodman,
  siPoetry,
  siPostgresql,
  siPrisma,
  siPulumi,
  siPython,
  siRailway,
  siRclone,
  siRedis,
  siRender,
  siRuby,
  siRust,
  siSqlite,
  siStripe,
  siSublimetext,
  siSupabase,
  siSwift,
  siTailscale,
  siTerraform,
  siTmux,
  siTurborepo,
  siTypescript,
  siUv,
  siVercel,
  siVim,
  siVite,
  siVitest,
  siWebpack,
  siXcode,
  siYarn,
  siZig,
  siZsh,
  type SimpleIcon,
} from "simple-icons";

/** An icon for a tab: a lucide icon, or a brand logo drawn the same way. */
export type TabIcon = ComponentType<{ size?: number; "aria-hidden"?: boolean | "true" }>;
type Glyph = ComponentType<{ size?: number; strokeWidth?: number }>;

/** A one-colour brand logo in the current colour. */
function brand(icon: SimpleIcon): Glyph {
  function BrandGlyph({ size = 16 }: { size?: number }) {
    return (
      <svg viewBox="0 0 24 24" width={size} height={size} fill="currentColor" aria-hidden="true">
        <path d={icon.path} />
      </svg>
    );
  }
  BrandGlyph.displayName = `BrandGlyph(${icon.title})`;
  return BrandGlyph;
}

/** Relative luminance of a #rrggbb colour, 0 (black) to 1 (white). */
function luminance(hex: string) {
  const channel = (index: number) => {
    const value = parseInt(hex.slice(index, index + 2), 16) / 255;
    return value <= 0.03928 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5);
}

const tiles = new Map<string, TabIcon>();

/** A glyph on a rounded tile of `color`, as Rex draws its tab icons: a gradient from a
 *  lighter tint at the top, a fine highlight, and a white glyph, or a dark one on light
 *  colours. `color` is #rrggbb or a CSS colour such as var(--accent). Tiles are cached,
 *  so a tab's icon keeps its identity between renders. */
export function tile(key: string, glyph: Glyph, color: string): TabIcon {
  const cached = tiles.get(key);
  if (cached) return cached;
  const hex = /^#[0-9a-f]{6}$/i.test(color);
  const ink = hex && luminance(color) > 0.55 ? "#1d1f23" : "#fff";
  const style = { "--tile": color, "--tile-ink": ink } as CSSProperties;
  const Inner = glyph;
  function Tile({ size = 16, ...props }: { size?: number; "aria-hidden"?: boolean | "true" }) {
    return (
      <span
        className="program-tile"
        style={{ ...style, "--tile-size": `${size + 5}px` } as CSSProperties}
        {...props}
      >
        <Inner size={Math.round(size * 0.8)} strokeWidth={2.4} />
      </span>
    );
  }
  Tile.displayName = `Tile(${key})`;
  tiles.set(key, Tile);
  return Tile;
}

/** Programs, by the name a terminal tab shows, with their icon and, for lucide icons,
 *  their tile's colour. Brand logos come from simple-icons, in the brand's own colour;
 *  programs without one there (some brands asked to be removed) and generic commands get
 *  a lucide icon. */
const groups: ([SimpleIcon, string[]] | [Glyph, string[], string])[] = [
  // Shells and multiplexers.
  [siZsh, ["zsh"]],
  [siGnubash, ["bash", "sh"]],
  [siFishshell, ["fish"]],
  [siNushell, ["nu", "nushell"]],
  [Terminal, ["pwsh", "powershell"], "#2671be"],
  [Terminal, ["dash", "ksh", "tcsh", "csh", "cmd", "elvish", "xonsh"], "#4b5563"],
  [siTmux, ["tmux"]],
  [SquareTerminal, ["screen", "zellij", "ht2"], "#374151"],
  [siAlacritty, ["alacritty"]],
  // Editors.
  [siNeovim, ["nvim", "neovim"]],
  [siVim, ["vim", "vi", "view", "vimdiff"]],
  [siGnuemacs, ["emacs", "emacsclient"]],
  [siHelix, ["hx", "helix"]],
  [siNano, ["nano"]],
  [FilePen, ["micro", "kak", "kakoune", "ed"], "#7c5cd6"],
  [siSublimetext, ["subl"]],
  [siXcode, ["xcodebuild", "xcrun", "xed"]],
  [Code, ["code", "cursor", "zed"], "#2f7fd6"],
  // JavaScript.
  [siNpm, ["npm", "npx"]],
  [siPnpm, ["pnpm", "pnpx"]],
  [siYarn, ["yarn"]],
  [siNodedotjs, ["node", "nodejs", "nodemon"]],
  [siDeno, ["deno"]],
  [siBun, ["bun", "bunx"]],
  [siTypescript, ["tsc", "tsx", "ts-node"]],
  [siVite, ["vite"]],
  [siVitest, ["vitest"]],
  [siJest, ["jest"]],
  [siMocha, ["mocha"]],
  [siNextdotjs, ["next"]],
  [siNuxt, ["nuxt", "nuxi"]],
  [siAstro, ["astro"]],
  [siWebpack, ["webpack"]],
  [siEsbuild, ["esbuild"]],
  [siTurborepo, ["turbo"]],
  [siPrisma, ["prisma"]],
  // Other languages and their tools.
  [siPython, ["python", "python3", "ipython", "pip", "pip3", "pipx", "pytest"]],
  [siUv, ["uv", "uvx"]],
  [siPoetry, ["poetry"]],
  [siAnaconda, ["conda", "mamba"]],
  [siJupyter, ["jupyter", "jupyter-lab"]],
  [siRust, ["cargo", "rustc", "rustup", "rust-analyzer"]],
  [siGo, ["go", "gopls", "dlv"]],
  [siSwift, ["swift", "swiftc"]],
  [siRuby, ["ruby", "irb", "gem", "bundle", "rails", "rake", "rspec"]],
  [siPhp, ["php", "composer", "artisan"]],
  [siLua, ["lua", "luajit"]],
  [siPerl, ["perl"]],
  [siOpenjdk, ["java", "javac", "jshell"]],
  [siKotlin, ["kotlin", "kotlinc"]],
  [siGradle, ["gradle", "gradlew"]],
  [siZig, ["zig"]],
  [siDart, ["dart"]],
  [siFlutter, ["flutter"]],
  [siElixir, ["elixir", "iex", "mix"]],
  [siJulia, ["julia"]],
  [siCrystal, ["crystal"]],
  [Hammer, ["make", "gmake", "cmake", "ninja", "bazel", "mvn", "gcc", "clang", "cc", "ld"], "#c2741a"],
  // Packages and environments.
  [siHomebrew, ["brew"]],
  [siNixos, ["nix", "nix-shell", "nix-build", "darwin-rebuild", "nixos-rebuild"]],
  [Package, ["apt", "apt-get", "dnf", "pacman", "port", "mise", "asdf", "devbox"], "#a86a32"],
  // Version control.
  [siGit, ["git", "lazygit", "tig", "gitui", "jj"]],
  [siGithub, ["gh"]],
  [siGitlab, ["glab"]],
  // Containers and cloud.
  [siDocker, ["docker", "docker-compose", "colima", "lazydocker"]],
  [siPodman, ["podman"]],
  [siKubernetes, ["kubectl", "k9s", "kind", "minikube", "k3d"]],
  [siHelm, ["helm"]],
  [siTerraform, ["terraform"]],
  [siPulumi, ["pulumi"]],
  [siGooglecloud, ["gcloud"]],
  [siVercel, ["vercel"]],
  [siNetlify, ["netlify"]],
  [siCloudflare, ["wrangler", "cloudflared"]],
  [siRailway, ["railway"]],
  [siRender, ["render"]],
  [siSupabase, ["supabase"]],
  [siStripe, ["stripe"]],
  [siTailscale, ["tailscale"]],
  [Cloud, ["aws", "az", "fly", "flyctl", "heroku", "tofu", "doctl"], "#2b8fd6"],
  // Databases and servers.
  [siPostgresql, ["psql", "postgres", "pg_ctl", "pgcli"]],
  [siMysql, ["mysql", "mysqld", "mycli"]],
  [siSqlite, ["sqlite3", "sqlite", "litecli"]],
  [siRedis, ["redis-cli", "redis-server"]],
  [siMongodb, ["mongosh", "mongo", "mongod"]],
  [siDuckdb, ["duckdb"]],
  [siNginx, ["nginx"]],
  [siCaddy, ["caddy"]],
  // AI agents and models.
  [siClaude, ["claude"]],
  [siGooglegemini, ["gemini"]],
  [siOllama, ["ollama"]],
  [Bot, ["codex", "aider", "goose", "opencode", "amp", "cursor-agent", "llm", "copilot"], "#10a37f"],
  // Everyday commands.
  [Activity, ["htop", "top", "btop", "btm", "glances", "watch"], "#2f9e5b"],
  [Network, ["ssh", "mosh", "scp", "sftp", "rsync", "ssh-agent"], "#1595a8"],
  [siRclone, ["rclone"]],
  [Globe, ["curl", "wget", "http", "xh"], "#3d6fe0"],
  [Download, ["aria2c", "yt-dlp"], "#5b5bd6"],
  [BookOpen, ["man", "less", "more", "bat", "glow", "tldr", "info"], "#9a6b2f"],
  [Search, ["fzf", "rg", "grep", "find", "fd", "ag"], "#c99a1a"],
  [ScrollText, ["tail", "journalctl", "log"], "#5d6b7e"],
  [Eye, ["watchexec", "entr"], "#c2477f"],
  [Moon, ["sleep", "caffeinate"], "#5850c9"],
  [KeyRound, ["gpg", "op", "pass"], "#c98a14"],
  [siFfmpeg, ["ffmpeg", "ffprobe"]],
  [Layers, ["magick", "convert"], "#b8407a"],
];

/** Tile colours for brands better known by another colour than their logo's. */
const brandColors: Record<string, string> = {
  rust: "#ce422b",
};

const isBrand = (icon: Glyph | SimpleIcon): icon is SimpleIcon =>
  typeof icon === "object" && icon !== null && "path" in icon;

const icons = new Map<string, TabIcon>(
  groups.flatMap(([icon, names, color]) => {
    const component = isBrand(icon)
      ? tile(`si:${icon.slug}`, brand(icon), brandColors[icon.slug] ?? `#${icon.hex}`)
      : tile(`lucide:${names[0]}`, icon, color ?? "#4b5563");
    return names.map((name) => [name, component] as const);
  }),
);
/** The plain terminal, for shells and programs without an icon of their own. */
const terminal = tile("terminal", Terminal, "#4b5563");

/** The icon for a program a terminal runs, or the plain terminal icon. */
export function programIcon(program?: string): TabIcon {
  if (!program) return terminal;
  const name = program.replace(/\.exe$/i, "").toLowerCase();
  return (
    icons.get(name) ??
    // python3.12, node22 and other versioned names.
    icons.get(name.replace(/[\d.]+$/, "")) ??
    terminal
  );
}
