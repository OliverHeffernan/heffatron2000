import { useEffect, useRef, useState, type FormEvent } from "react";
import { ArrowLeft, ArrowRight, Compass, LoaderCircle, RotateCw } from "lucide-react";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { desktop, mobile } from "../../lib/api";
import { useWorkspaceDevice } from "../../lib/device";
import { addressOf, browser, inBackground, openInSafari, openLink, type Place } from "../../lib/browser";
import {
  findScript,
  hideHintsScript,
  pickHintScript,
  scrollScript,
  showHintsScript,
  type Scroll,
} from "../../lib/browserPage";
import { pressKey, useKeyActions, type KeyHandler } from "../../lib/keymap";
import { browserActions } from "../../lib/shortcuts";
import { setFavicon } from "../panes/tabIcons";

interface BrowserPaneProps {
  tabId: string;
  url: string;
  /** The page moved to `url`, so the tab reopens there. */
  navigated: (url: string) => void;
  /** The page's title, for the tab's name. */
  retitle: (title: string) => void;
}

/** Closes that wait a moment, so a widget that unmounts and mounts again straight away,
 *  as React does in development, keeps its page rather than racing a close and an open. */
const closing = new Map<string, number>();

/** Whether anything the native page would cover is in front of the app: a dialog, a drag,
 *  or the split preview. The page draws above all of the app's own interface. */
let dragging = false;
document.addEventListener("dragstart", () => (dragging = true), true);
document.addEventListener("dragend", () => (dragging = false), true);
document.addEventListener("drop", () => (dragging = false), true);
function covered() {
  return (
    dragging ||
    !!document.querySelector(
      'dialog[open], [role="dialog"][aria-modal="true"]:not(.pane-modal), .pane-group-dragging, .pane-drop-preview, .tab-drag-ghost',
    )
  );
}

/** Link hints in the theme's hint colours and the interface's mono font and size. Fonts
 *  the app bundles are not the page's, so the system's monospace stands behind them. */
function hintStyle() {
  const root = getComputedStyle(document.documentElement);
  const get = (name: string) => root.getPropertyValue(name).trim();
  return {
    background: get("--hint"),
    color: get("--hint_fg"),
    border: get("--hint_border"),
    font: `${get("--mono")}, ui-monospace, Menlo, monospace`,
    size: Math.round(10 * (parseFloat(get("--font-scale")) || 1.1)),
  };
}

/** Zoom levels the zoom actions step through, as in a browser. */
const ZOOMS = [0.5, 0.67, 0.75, 0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2, 2.5, 3];

/** How long a snapshot may hold up hiding the page before it is hidden without one. */
const SNAPSHOT_WAIT = 150;

/** Resolves after the next two frames, by when what was rendered has been painted. */
const painted = () =>
  new Promise<void>((done) => requestAnimationFrame(() => requestAnimationFrame(() => done())));

/** A browser tab: on a phone or tablet, an address that opens in a Safari sheet, since
 *  pages cannot sit in a pane there; elsewhere the page itself. */
export default function BrowserPane(props: BrowserPaneProps) {
  return mobile ? <SafariPane {...props} /> : <PagePane {...props} />;
}

/** A browser tab on a phone or tablet: its address, which opens in a Safari sheet over the
 *  app. A page on the workspace computer's localhost loads through a portal to it. */
function SafariPane({ url, navigated }: BrowserPaneProps) {
  const device = useWorkspaceDevice();
  const [address, setAddress] = useState(url);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => setAddress(url), [url]);
  function open(event: FormEvent) {
    event.preventDefault();
    const next = addressOf(address);
    setAddress(next);
    setError(null);
    if (next !== url) navigated(next);
    openInSafari(next, device).catch((failure) => setError(String(failure)));
  }
  return (
    <div className="browser-pane">
      <form className="browser-bar" onSubmit={open}>
        <input
          className="browser-address"
          aria-label="Address"
          type="url"
          inputMode="url"
          autoCapitalize="off"
          autoCorrect="off"
          spellCheck={false}
          value={address}
          onChange={(event) => setAddress(event.target.value)}
        />
        <button type="submit" className="safari-open">
          Open
        </button>
      </form>
      {error && (
        <div className="banner error" role="alert">
          {error}
        </div>
      )}
      <div className="safari-pane">
        <Compass size={28} aria-hidden="true" />
        <p>Pages open in Safari on this device.</p>
      </div>
    </div>
  );
}

/** A browser tab: an address bar, and a native web page kept exactly over the space below
 *  it, following every split, move, resize and animation, and hidden whenever this tab is. */
function PagePane({ tabId, url, navigated, retitle }: BrowserPaneProps) {
  /** Another computer's localhost pages load from there. */
  const device = useWorkspaceDevice();
  const surface = useRef<HTMLDivElement>(null);
  const [address, setAddress] = useState(url);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  /** The page as it looked when a dialog came over it, shown while the page is hidden. */
  const [frozen, setFrozen] = useState<string | null>(null);
  const report = useRef({ navigated, retitle });
  report.current = { navigated, retitle };
  /** Focused while the page has the keyboard, so the window is in PROMPT mode. */
  const pageKeys = useRef<HTMLDivElement>(null);
  const addressInput = useRef<HTMLInputElement>(null);
  const hintKeys = useRef<HTMLInputElement>(null);
  /** The find box, when open: "/" searches forward, "?" backward. */
  const [find, setFind] = useState<"/" | "?" | null>(null);
  const [query, setQuery] = useState("");
  const [status, setStatus] = useState<string | null>(null);
  const lastFind = useRef<{ text: string; backward: boolean } | null>(null);
  const [hinting, setHinting] = useState(false);
  const hintTyped = useRef("");
  const zoom = useRef(1);

  const host = () => surface.current?.closest<HTMLElement>("[data-widget]") ?? null;
  const mine = (target: Element | null) => !!target && !!host()?.contains(target);
  /** Back to BROWSER mode: the app has the keyboard. */
  const toBrowser = () => host()?.focus({ preventScroll: true });
  /** Gives the page the keyboard, in PROMPT mode. */
  const toPage = () => {
    const element = pageKeys.current;
    if (!element) return;
    element.focus({ preventScroll: true });
    // A window without the system's focus defers focus events, but the mode must follow.
    if (!document.hasFocus()) element.dispatchEvent(new FocusEvent("focusin", { bubbles: true }));
    void browser.focus(tabId).catch(() => {});
  };
  const script = (text: string) => browser.script(tabId, text);
  const fail = (failure: unknown) => setStatus(String(failure));

  const scrolls: Record<string, Scroll> = {
    browser_down: "down",
    browser_up: "up",
    browser_left: "left",
    browser_right: "right",
    browser_half_down: "half_down",
    browser_half_up: "half_up",
    browser_page_down: "page_down",
    browser_page_up: "page_up",
    browser_top: "top",
    browser_bottom: "bottom",
  };
  function runFind(text: string, backward: boolean, fresh: boolean) {
    void script(findScript(text, backward, fresh))
      .then((found) => setStatus(found === "true" ? `${backward ? "?" : "/"}${text}` : `Pattern not found: ${text}`))
      .catch(fail);
  }
  function setZoom(step: number) {
    const index = ZOOMS.findIndex((level) => level >= zoom.current - 0.001);
    const next = step === 0 ? 1 : ZOOMS[Math.min(ZOOMS.length - 1, Math.max(0, (index < 0 ? 5 : index) + step))];
    zoom.current = next;
    void browser.zoom(tabId, next).catch(fail);
    setStatus(`Zoom ${Math.round(next * 100)}%`);
  }
  function run(action: string) {
    if (action in scrolls) return void script(scrollScript(scrolls[action])).catch(fail);
    switch (action) {
      case "browser_back":
        return void browser.history(tabId, "back");
      case "browser_forward":
        return void browser.history(tabId, "forward");
      case "browser_reload":
        return void browser.history(tabId, "reload");
      case "browser_address":
        return addressInput.current?.focus();
      case "browser_copy_url":
        void (desktop ? writeText(address) : navigator.clipboard.writeText(address))
          .then(() => setStatus("Copied the address"))
          .catch(fail);
        return;
      case "browser_zoom_in":
        return setZoom(1);
      case "browser_zoom_out":
        return setZoom(-1);
      case "browser_zoom_reset":
        return setZoom(0);
      case "browser_search":
      case "browser_search_backward":
        setQuery("");
        setStatus(null);
        return setFind(action === "browser_search" ? "/" : "?");
      case "browser_next_match":
      case "browser_previous_match": {
        const last = lastFind.current;
        if (!last) return setStatus("No previous search");
        return runFind(last.text, last.backward !== (action === "browser_previous_match"), false);
      }
      case "browser_hints":
        void script(showHintsScript(hintStyle()))
          .then((count) => {
            if (count === "0") return setStatus("No links to follow");
            hintTyped.current = "";
            setHinting(true);
            requestAnimationFrame(() => hintKeys.current?.focus());
          })
          .catch(fail);
        return;
    }
  }
  const actions: Record<string, KeyHandler> = {};
  for (const action of browserActions) {
    actions[action] = ({ target, event }) => {
      if (!mine(target)) return false;
      // Held keys repeat only the motions.
      if (event.repeat && !(action in scrolls)) return true;
      run(action);
      return true;
    };
  }
  // Enter in BROWSER mode gives the page the keyboard.
  actions.enter = ({ target, mode }) => {
    if (mode !== "b" || !mine(target) || target !== host()) return false;
    toPage();
    return true;
  };
  // Escape from the page or the address bar comes back to BROWSER mode.
  actions.back = ({ target, mode }) => {
    if (mode !== "i" || !mine(target)) return false;
    toBrowser();
    return true;
  };
  useKeyActions(actions);

  const closeFind = () => {
    setFind(null);
    toBrowser();
  };
  const submitFind = (event: FormEvent) => {
    event.preventDefault();
    // An empty query repeats the last one, as in Vim.
    const text = query || lastFind.current?.text || "";
    const backward = find === "?";
    closeFind();
    if (!text) return;
    lastFind.current = { text, backward };
    runFind(text, backward, true);
  };
  const endHints = (next: "browser" | "page" | "stay") => {
    setHinting(false);
    if (next === "page") toPage();
    else if (next === "browser") toBrowser();
  };
  useEffect(() => {
    if (!status) return;
    const timeout = window.setTimeout(() => setStatus(null), 4000);
    return () => window.clearTimeout(timeout);
  }, [status]);

  useEffect(() => {
    let frame = 0;
    let last = "";
    let opened = false;
    let alive = true;
    /** While covered: "capturing" keeps the page up until its snapshot is painted. Each
     *  cover gets a new `generation`, so a late snapshot of an earlier one is dropped. */
    let freeze: "none" | "capturing" | "ready" = "none";
    let generation = 0;
    const capture = () => {
      const mine = ++generation;
      freeze = "capturing";
      const shot = browser.snapshot(tabId).then(async (url) => {
        const image = new Image();
        image.src = url;
        await image.decode();
        if (mine !== generation) return;
        setFrozen(url);
        await painted();
      });
      const timeout = new Promise((done) => window.setTimeout(done, SNAPSHOT_WAIT));
      // Hidden once the snapshot shows, or after a moment without it (as on a platform
      // that cannot take one), so the dialog is never held up for long.
      void Promise.race([shot, timeout])
        .catch(() => {})
        .then(() => {
          if (mine === generation && freeze === "capturing") freeze = "ready";
        });
    };
    const pending = closing.get(tabId);
    if (pending !== undefined) {
      window.clearTimeout(pending);
      closing.delete(tabId);
    }
    const measure = (): { place: Place; visible: boolean; cover: boolean } => {
      const el = surface.current!;
      const rect = el.getBoundingClientRect();
      const onScreen =
        el.offsetParent !== null && !el.closest("[inert]") && rect.width > 1 && rect.height > 1;
      const cover = onScreen && covered();
      return {
        place: { x: rect.left, y: rect.top, width: rect.width, height: rect.height },
        visible: onScreen && !cover,
        cover,
      };
    };
    // Checked every frame, so the page keeps up with animations as well as layout changes.
    const tick = () => {
      if (!alive) return;
      const { place, visible, cover } = measure();
      if (visible && freeze !== "none") {
        // Uncovered: the snapshot stays until the page is back over it.
        freeze = "none";
        generation++;
        last = "";
      }
      // Covered while showing: keep the page up until its snapshot is painted in its place.
      if (cover && opened && last !== "hidden" && freeze !== "ready") {
        if (freeze === "none") capture();
        frame = requestAnimationFrame(tick);
        return;
      }
      const key = visible
        ? `${Math.round(place.x)},${Math.round(place.y)},${Math.round(place.width)},${Math.round(place.height)}`
        : "hidden";
      // Off screen, a page opens only for ht2, at the window's size so it lays out as a
      // person would see it.
      if (key !== last && (opened || visible || inBackground(tabId))) {
        last = key;
        const size = { x: 0, y: 0, width: window.innerWidth, height: window.innerHeight };
        const call = opened
          ? browser.place(tabId, place, visible)
          : browser.open(tabId, url, visible ? place : size, visible, device).then(() => (opened = true));
        if (visible) {
          const shown = generation;
          void call.then(painted).then(() => {
            if (shown === generation) setFrozen(null);
          });
        }
        call.catch((failure) => setError(String(failure)));
      }
      frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    const unlisten = browser.listen((event) => {
      if (event.id !== tabId) return;
      if (event.loading !== undefined) setLoading(event.loading);
      if (event.url) {
        setAddress(event.url);
        report.current.navigated(event.url);
      }
      if (event.title) report.current.retitle(event.title);
      if (event.icon !== undefined) setFavicon(tabId, event.icon);
      // In this tab's pane.
      if (event.opened) openLink(event.opened, { target: surface.current });
    });
    // The page keeps keys from the window, so the backend hands over bound ones. They run
    // from the tab, in BROWSER mode; the page gets the keyboard back unless the key moved
    // focus elsewhere or started a chord, whose next keys the window then takes.
    const unlistenKeys = browser.listenKeys((key) => {
      const keys = pageKeys.current;
      if (key.id !== tabId || !keys) return;
      keys.focus({ preventScroll: true });
      if (pressKey(key.name, keys, key.repeat)) return;
      // Once what the key opened, such as the palette, has taken focus. Escape has
      // already moved focus to the tab, in BROWSER mode.
      void painted().then(() => {
        if (document.activeElement === keys && !covered()) void browser.focus(tabId).catch(() => {});
      });
    });
    // A click in the page gave it the keyboard: the window follows, in PROMPT mode.
    const unlistenFocus = browser.listenFocus((id) => {
      const keys = pageKeys.current;
      if (id !== tabId || !keys || document.activeElement === keys) return;
      keys.focus({ preventScroll: true });
      if (!document.hasFocus()) keys.dispatchEvent(new FocusEvent("focusin", { bubbles: true }));
    });
    return () => {
      alive = false;
      cancelAnimationFrame(frame);
      void unlisten.then((stop) => stop());
      void unlistenKeys.then((stop) => stop());
      void unlistenFocus.then((stop) => stop());
      // Hidden at once; closed unless it mounts again straight away.
      void browser.place(tabId, { x: 0, y: 0, width: 1, height: 1 }, false).catch(() => {});
      closing.set(
        tabId,
        window.setTimeout(() => {
          closing.delete(tabId);
          setFavicon(tabId, null);
          void browser.close(tabId);
        }, 100),
      );
    };
    // The page's own navigation changes `url`; it must not reopen the page.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tabId]);

  return (
    <div className="browser-pane">
      <form
        className="browser-bar"
        onSubmit={(event) => {
          event.preventDefault();
          const next = addressOf(address);
          setError(null);
          void browser.navigate(tabId, next, device).catch((failure) => setError(String(failure)));
        }}
      >
        <button type="button" className="icon" aria-label="Back" onClick={() => void browser.history(tabId, "back")}>
          <ArrowLeft size={14} aria-hidden="true" />
        </button>
        <button type="button" className="icon" aria-label="Forward" onClick={() => void browser.history(tabId, "forward")}>
          <ArrowRight size={14} aria-hidden="true" />
        </button>
        <button type="button" className="icon" aria-label="Reload" onClick={() => void browser.history(tabId, "reload")}>
          {loading ? (
            <LoaderCircle className="spin" size={14} aria-hidden="true" />
          ) : (
            <RotateCw size={14} aria-hidden="true" />
          )}
        </button>
        <input
          ref={addressInput}
          className="browser-address"
          aria-label="Address"
          spellCheck={false}
          value={address}
          onFocus={(event) => event.currentTarget.select()}
          onChange={(event) => setAddress(event.target.value)}
        />
      </form>
      {find && (
        <form className="browser-find chat-search" onSubmit={submitFind}>
          <span aria-hidden="true">{find}</span>
          <input
            autoFocus
            aria-label={find === "?" ? "Find in page backward" : "Find in page"}
            value={query}
            spellCheck={false}
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={(event) => {
              if (event.key !== "Escape") return;
              event.preventDefault();
              closeFind();
            }}
            onBlur={() => setFind(null)}
          />
        </form>
      )}
      {!find && status && (
        <div className="browser-find chat-search chat-search-status" role="status">
          {status}
        </div>
      )}
      {hinting && (
        <input
          ref={hintKeys}
          className="browser-hint-keys"
          aria-label="Type a link hint"
          value=""
          readOnly
          onBlur={() => {
            void script(hideHintsScript()).catch(() => {});
            setHinting(false);
          }}
          onKeyDown={(event) => {
            event.preventDefault();
            if (event.key === "Escape") {
              void script(hideHintsScript()).catch(() => {});
              return endHints("browser");
            }
            if (!/^[a-z]$/i.test(event.key)) return;
            hintTyped.current += event.key.toLowerCase();
            void script(pickHintScript(hintTyped.current))
              .then((result) => {
                if (result === "typed") endHints("page");
                else if (result === "clicked" || result === "none") endHints("browser");
              })
              .catch((failure) => {
                fail(failure);
                endHints("browser");
              });
          }}
        />
      )}
      <div ref={pageKeys} className="browser-page-keys" tabIndex={-1} aria-label="Web page" />
      {error && (
        <div className="banner error" role="alert">
          {error}
        </div>
      )}
      <div
        ref={surface}
        className="browser-surface"
        onPointerDown={toPage}
      >
        {frozen && <img className="browser-snapshot" src={frozen} alt="" draggable={false} />}
      </div>
    </div>
  );
}
