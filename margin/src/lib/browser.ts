import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

/** What a browser tab's page reported: where it is, its title, whether it is loading, or a
 *  link to open in a new tab. */
export interface BrowserEvent {
  id: string;
  url?: string;
  title?: string;
  loading?: boolean;
  /** A page the tab asked to open in a new tab. */
  opened?: string;
  /** The page's icon as a data URL; empty when it has none. */
  icon?: string;
}

export interface Place {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** The page tab `id` starts on when it is new. */
export const homePage = "https://duckduckgo.com/";

/** Browser tabs `ht2 browser` needs loaded although they are off screen. */
const background = new Set<string>();
export const backgroundEvent = "margin:browser-background";
/** Loads tab `tabId`'s page hidden, without showing its workspace. */
export function loadInBackground(tabId: string) {
  background.add(tabId);
  window.dispatchEvent(new Event(backgroundEvent));
}
export const inBackground = (tabId: string) => background.has(tabId);

export const browser = {
  /** `device` is the workspace's: another computer's localhost pages load from there. */
  open: (id: string, url: string, place: Place, visible: boolean, device: string | undefined) =>
    invoke("browser_open", { id, url, place, visible, device }),
  place: (id: string, place: Place, visible: boolean) =>
    invoke("browser_place", { id, ...place, visible }),
  navigate: (id: string, url: string, device: string | undefined) =>
    invoke("browser_navigate", { id, url, device }),
  history: (id: string, action: "back" | "forward" | "reload") =>
    invoke("browser_history", { id, action }),
  focus: (id: string) => invoke("browser_focus", { id }),
  /** Runs `script`, which must end in a string, in the page, and answers that string. */
  script: (id: string, script: string) => invoke<string>("browser_script", { id, script }),
  zoom: (id: string, scale: number) => invoke("browser_zoom", { id, scale }),
  /** A click in tab `id`'s page gave it the keyboard. */
  listenFocus: (listener: (id: string) => void) =>
    listen<string>("margin://browser-focus", (event) => listener(event.payload)),
  close: (id: string) => invoke("browser_close", { id }),
  /** The visible page as a PNG data URL. */
  snapshot: (id: string) => invoke<string>("browser_snapshot", { id }),
  listen: (listener: (event: BrowserEvent) => void) =>
    listen<BrowserEvent>("margin://browser", (event) => listener(event.payload)),
  /** Bound keys pressed in a page, which the page never got. */
  listenKeys: (listener: (key: { id: string; name: string; repeat: boolean }) => void) =>
    listen<{ id: string; name: string; repeat: boolean }>("margin://browser-key", (event) =>
      listener(event.payload),
    ),
};

/** A local file: a file:// URL, or an absolute or ~/ path, which the app turns into one. */
export const isLocalFile = (text: string) => /^file:/i.test(text) || /^(~|\/|[A-Za-z]:[\\/])/.test(text);

/** What was typed in the address bar as a page: an address, a local HTML file, a bare
 *  domain, or a search. */
export function addressOf(typed: string) {
  const text = typed.trim();
  if (/^https?:\/\//i.test(text) || isLocalFile(text)) return text;
  if (/^localhost(:\d+)?(\/|$)/.test(text) || /^[\d.]+:\d+/.test(text)) return `http://${text}`;
  if (!/\s/.test(text) && /^[^/]+\.[a-z]{2,}(\/|$|:)/i.test(text)) return `https://${text}`;
  return `https://duckduckgo.com/?q=${encodeURIComponent(text)}`;
}

/** The app's handler for links, set by the app once it has loaded. */
let showPage: ((url: string, paneId?: string) => void) | null = null;
export function handleLinks(show: (url: string, paneId?: string) => void) {
  showPage = show;
  return () => {
    if (showPage === show) showPage = null;
  };
}

/** A file:// link to a local HTML page, which opens in a browser tab like a web link. */
export const isLocalPage = (url: string) => /^file:\/\/[^?#]*\.x?html?([?#]|$)/i.test(url);

/** Opens a web link: in a browser tab, or with Cmd (Ctrl elsewhere) held, in the user's
 *  own browser. A local HTML page always opens in a tab. Anything else is ignored. */
/** Shows `url` in a Safari sheet over the app, on a phone or tablet. `device` is the
 *  workspace's: its localhost pages load from that computer. */
export const openInSafari = (url: string, device: string | undefined) =>
  invoke<void>("open_external", { url, device });

export function openLink(
  url: string,
  event?: { metaKey?: boolean; ctrlKey?: boolean; target?: EventTarget | null },
) {
  const local = isLocalPage(url);
  if (!/^https?:\/\//i.test(url) && !local) return;
  const own = !local && (navigator.platform.startsWith("Mac") ? event?.metaKey : event?.ctrlKey);
  if (local && !showPage) return;
  if (own || !showPage) {
    void invoke("open_external", { url }).catch(() => window.open(url, "_blank", "noopener"));
    return;
  }
  // In the pane the link was clicked in.
  const target = event?.target instanceof Element ? event.target : null;
  const paneId = target?.closest<HTMLElement>("[data-pane-id]")?.dataset.paneId;
  showPage(url, paneId);
}
