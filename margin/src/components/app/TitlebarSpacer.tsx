import { useLayoutEffect, useRef, useState } from "react";
import { desktop } from "../../lib/api";
import { useConfig } from "../ConfigProvider";

/** On macOS the window has no title bar: its close, minimise and zoom buttons float over
 *  the top-left corner of the app (see trafficLightPosition in tauri.conf.json). Windows
 *  and Linux keep their system title bar above the app, so nothing goes under theirs. */
export const macTitlebar = desktop && navigator.userAgent.includes("Mac");
/** The right and bottom edges of the window buttons, in pixels, with some room. */
const buttonsRight = 80;
const buttonsBottom = 44;

/** Room for the window buttons at the start of a row (or, with `vertical`, a column) that
 *  may sit under them. It measures where it is and only takes up space while it is under
 *  them, so it follows the sidebar, splits and window size. It also drags the window. */
export function TitlebarSpacer({ vertical = false }: { vertical?: boolean }) {
  const element = useRef<HTMLSpanElement>(null);
  const [size, setSize] = useState(0);
  const layout = useConfig().config?.titlebar ?? "align";
  // The title band holds the window buttons, so nothing below it needs room.
  const right = layout === "band" ? 0 : buttonsRight;
  // Every render: the row may have moved, as when panes swap places.
  useLayoutEffect(() => {
    if (!macTitlebar) return;
    const own = element.current;
    if (!own) return;
    const measure = () => {
      const rect = own.getBoundingClientRect();
      const under = rect.left < right && rect.top < buttonsBottom;
      const next = !under ? 0 : vertical ? buttonsBottom - rect.top : right - rect.left;
      setSize((current) => (Math.abs(current - next) < 1 ? current : Math.max(0, next)));
    };
    measure();
    const observer = new ResizeObserver(measure);
    if (own.parentElement) observer.observe(own.parentElement);
    window.addEventListener("resize", measure);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", measure);
    };
  });
  if (!macTitlebar) return null;
  return (
    <span
      ref={element}
      className="titlebar-spacer"
      data-tauri-drag-region
      aria-hidden="true"
      style={vertical ? { height: size, flexBasis: size } : { width: size, flexBasis: size }}
    />
  );
}
