/** Scripts a browser tab runs in its page for the keyboard: scrolling, finding text and
 *  link hints. Each ends in a string, as `browser.script` needs. */

const call = (args: unknown, body: string) => `(() => {\nconst args = ${JSON.stringify(args)};\n${body}\n})()`;

/** The element scrolling the middle of the view: an inner panel, as on sites that scroll
 *  one, or else the page itself. */
const SCROLLER = `
const scroller = () => {
  for (let el = document.elementFromPoint(innerWidth / 2, innerHeight / 2); el && el !== document.body && el !== document.documentElement; el = el.parentElement) {
    const style = getComputedStyle(el);
    const scrolls = (overflow, size, client) => /(auto|scroll|overlay)/.test(overflow) && size > client + 1;
    if (scrolls(style.overflowY, el.scrollHeight, el.clientHeight) || scrolls(style.overflowX, el.scrollWidth, el.clientWidth)) return el;
  }
  return document.scrollingElement || document.documentElement;
};`;

export type Scroll =
  | "down"
  | "up"
  | "left"
  | "right"
  | "half_down"
  | "half_up"
  | "page_down"
  | "page_up"
  | "top"
  | "bottom";

export const scrollScript = (kind: Scroll) =>
  call(
    { kind },
    `${SCROLLER}
const el = scroller();
const page = el === document.scrollingElement ? innerHeight : el.clientHeight;
const style = getComputedStyle(document.body || document.documentElement);
const line = Math.max(20, parseFloat(style.lineHeight) || parseFloat(style.fontSize) * 1.5 || 24);
// Line steps jump straight there: smooth short steps judder while a key is held.
const steps = {
  down: [0, line, "auto"], up: [0, -line, "auto"], left: [-line, 0, "auto"], right: [line, 0, "auto"],
  half_down: [0, page / 2, "smooth"], half_up: [0, -page / 2, "smooth"],
  page_down: [0, page * 0.9, "smooth"], page_up: [0, -page * 0.9, "smooth"],
};
if (args.kind === "top") el.scrollTo({ top: 0, behavior: "smooth" });
else if (args.kind === "bottom") el.scrollTo({ top: el.scrollHeight, behavior: "smooth" });
else {
  const [left, top, behavior] = steps[args.kind];
  el.scrollBy({ left, top, behavior });
}
return "ok";`,
  );

/** Finds `text` in the page and selects it, from the current match or, for a new search,
 *  from the start. Capitals make it case-sensitive, as in the chat's search. */
export const findScript = (text: string, backward: boolean, fresh: boolean) =>
  call(
    { text, backward, fresh },
    `if (args.fresh) getSelection()?.removeAllRanges();
const found = window.find(args.text, /[A-Z]/.test(args.text), args.backward, true, false, false, false);
// In the middle of the view, clear of anything that appears at its edges.
if (found) getSelection()?.anchorNode?.parentElement?.scrollIntoView({ block: "center" });
return String(found);`,
  );

const HINT_KEYS = "asdfghjkl";
const HINTS = "__ht2Hints";

/** How link hints look, from the theme and fonts. */
export interface HintStyle {
  background: string;
  color: string;
  border: string;
  font: string;
  size: number;
}

/** Labels every visible link, button and field with keys to type; answers how many. */
export const showHintsScript = (style: HintStyle) =>
  call(
    { keys: HINT_KEYS, name: HINTS, style },
    `document.getElementById(args.name)?.remove();
const clickable = 'a[href], button, input:not([type="hidden"]), textarea, select, summary, [role="button"], [role="link"], [role="checkbox"], [role="radio"], [role="tab"], [role="menuitem"], [role="option"], [role="switch"], [contenteditable=""], [contenteditable="true"], [onclick]';
const found = [];
for (const el of document.querySelectorAll(clickable)) {
  const box = el.getBoundingClientRect();
  if (box.width < 1 || box.height < 1 || box.bottom < 0 || box.right < 0 || box.top > innerHeight || box.left > innerWidth) continue;
  const style = getComputedStyle(el);
  if (style.visibility === "hidden" || el.closest("[aria-hidden='true'], [inert]")) continue;
  // Skip what something else covers.
  const x = Math.min(innerWidth - 1, Math.max(0, box.left + box.width / 2));
  const y = Math.min(innerHeight - 1, Math.max(0, box.top + box.height / 2));
  const hit = document.elementFromPoint(x, y);
  if (hit && !el.contains(hit) && !hit.contains(el)) continue;
  found.push({ el, box });
}
const keys = args.keys;
let length = 1;
while (keys.length ** length < found.length) length++;
const container = document.createElement("div");
container.id = args.name;
container.style.cssText = "position:fixed;inset:0;pointer-events:none;z-index:2147483647;";
const hints = found.map(({ el, box }, index) => {
  let label = "";
  for (let n = index, i = 0; i < length; i++, n = Math.floor(n / keys.length)) label = keys[n % keys.length] + label;
  const span = document.createElement("span");
  span.textContent = label.toUpperCase();
  span.style.cssText = "position:absolute;padding:1px 4px;border-radius:3px;border:1px solid;font-weight:bold;line-height:1.2;box-shadow:0 1px 3px rgba(0,0,0,.35);";
  Object.assign(span.style, { background: args.style.background, color: args.style.color, borderColor: args.style.border, fontFamily: args.style.font, fontSize: args.style.size + "px" });
  span.style.left = Math.max(0, box.left) + "px";
  span.style.top = Math.max(0, box.top) + "px";
  container.append(span);
  return { el, label, span };
});
document.documentElement.append(container);
Object.defineProperty(window, args.name, { value: hints, configurable: true, writable: true });
return String(hints.length);`,
  );

/** Narrows the hints to those starting with `typed`. Answers "typed" when it focused a
 *  field to type in, "clicked" when it clicked something, "none" when no hint is left,
 *  or "more" while several are. */
export const pickHintScript = (typed: string) =>
  call(
    { typed, name: HINTS },
    `const hints = window[args.name] || [];
const left = hints.filter((hint) => hint.label.startsWith(args.typed));
for (const hint of hints) hint.span.style.display = hint.label.startsWith(args.typed) ? "" : "none";
const done = () => { document.getElementById(args.name)?.remove(); window[args.name] = []; };
if (!left.length) { done(); return "none"; }
if (left.length > 1 || left[0].label !== args.typed) return "more";
done();
const el = left[0].el;
const field = 'input:not([type="button"], [type="submit"], [type="reset"], [type="checkbox"], [type="radio"], [type="file"], [type="image"], [type="range"], [type="color"]), textarea, select, [contenteditable=""], [contenteditable="true"]';
if (el.matches(field)) { el.focus(); return "typed"; }
el.focus?.({ preventScroll: true });
el.click();
return "clicked";`,
  );

export const hideHintsScript = () =>
  call({ name: HINTS }, `document.getElementById(args.name)?.remove(); window[args.name] = []; return "ok";`);
