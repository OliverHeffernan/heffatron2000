import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

/** What a browser tab's page reported: where it is, its title, or whether it is loading. */
export interface BrowserEvent {
  id: string;
  url?: string;
  title?: string;
  loading?: boolean;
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
  open: (id: string, url: string, place: Place, visible: boolean) =>
    invoke("browser_open", { id, url, place, visible }),
  place: (id: string, place: Place, visible: boolean) =>
    invoke("browser_place", { id, ...place, visible }),
  navigate: (id: string, url: string) => invoke("browser_navigate", { id, url }),
  history: (id: string, action: "back" | "forward" | "reload") =>
    invoke("browser_history", { id, action }),
  focus: (id: string) => invoke("browser_focus", { id }),
  close: (id: string) => invoke("browser_close", { id }),
  /** The visible page as a PNG data URL. */
  snapshot: (id: string) => invoke<string>("browser_snapshot", { id }),
  listen: (listener: (event: BrowserEvent) => void) =>
    listen<BrowserEvent>("margin://browser", (event) => listener(event.payload)),
};

/** What was typed in the address bar as a page: an address, a bare domain, or a search. */
export function addressOf(typed: string) {
  const text = typed.trim();
  if (/^https?:\/\//i.test(text)) return text;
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

/** Opens a web link: in a browser tab, or with Cmd (Ctrl elsewhere) held, in the user's
 *  own browser. Anything but http and https is ignored. */
export function openLink(
  url: string,
  event?: { metaKey?: boolean; ctrlKey?: boolean; target?: EventTarget | null },
) {
  if (!/^https?:\/\//i.test(url)) return;
  const own = navigator.platform.startsWith("Mac") ? event?.metaKey : event?.ctrlKey;
  if (own || !showPage) {
    void invoke("open_external", { url }).catch(() => window.open(url, "_blank", "noopener"));
    return;
  }
  // In the pane the link was clicked in.
  const target = event?.target instanceof Element ? event.target : null;
  const paneId = target?.closest<HTMLElement>("[data-pane-id]")?.dataset.paneId;
  showPage(url, paneId);
}
