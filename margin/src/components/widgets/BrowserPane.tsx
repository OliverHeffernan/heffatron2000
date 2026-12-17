import { useEffect, useRef, useState } from "react";
import { ArrowLeft, ArrowRight, LoaderCircle, RotateCw } from "lucide-react";
import { addressOf, browser, inBackground, openLink, type Place } from "../../lib/browser";
import { pressKey } from "../../lib/keymap";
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

/** How long a snapshot may hold up hiding the page before it is hidden without one. */
const SNAPSHOT_WAIT = 150;

/** Resolves after the next two frames, by when what was rendered has been painted. */
const painted = () =>
  new Promise<void>((done) => requestAnimationFrame(() => requestAnimationFrame(() => done())));

/** A browser tab: an address bar, and a native web page kept exactly over the space below
 *  it, following every split, move, resize and animation, and hidden whenever this tab is. */
export default function BrowserPane({ tabId, url, navigated, retitle }: BrowserPaneProps) {
  const surface = useRef<HTMLDivElement>(null);
  const [address, setAddress] = useState(url);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  /** The page as it looked when a dialog came over it, shown while the page is hidden. */
  const [frozen, setFrozen] = useState<string | null>(null);
  const report = useRef({ navigated, retitle });
  report.current = { navigated, retitle };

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
          : browser.open(tabId, url, visible ? place : size, visible).then(() => (opened = true));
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
      const host = surface.current?.closest<HTMLElement>("[data-widget]");
      if (key.id !== tabId || !host) return;
      host.focus({ preventScroll: true });
      if (pressKey(key.name, host, key.repeat)) return;
      // Once what the key opened, such as the palette, has taken focus.
      void painted().then(() => {
        if (document.activeElement === host && !covered()) void browser.focus(tabId).catch(() => {});
      });
    });
    return () => {
      alive = false;
      cancelAnimationFrame(frame);
      void unlisten.then((stop) => stop());
      void unlistenKeys.then((stop) => stop());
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
          void browser.navigate(tabId, next).catch((failure) => setError(String(failure)));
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
          className="browser-address"
          aria-label="Address"
          spellCheck={false}
          value={address}
          onFocus={(event) => event.currentTarget.select()}
          onChange={(event) => setAddress(event.target.value)}
        />
      </form>
      {error && (
        <div className="banner error" role="alert">
          {error}
        </div>
      )}
      <div
        ref={surface}
        className="browser-surface"
        onPointerDown={() => void browser.focus(tabId).catch(() => {})}
      >
        {frozen && <img className="browser-snapshot" src={frozen} alt="" draggable={false} />}
      </div>
    </div>
  );
}
