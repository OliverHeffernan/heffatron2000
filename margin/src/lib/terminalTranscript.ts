import type { CSSProperties } from "react";
import type { IBufferCell, Terminal } from "@xterm/xterm";

/** The terminal's scrollback and screen as plain text, with wrapped lines joined. */
export function plainTranscript(terminal: Terminal) {
  const buffer = terminal.buffer.active;
  const lines: string[] = [];
  for (let index = 0; index < buffer.length; index++) {
    const line = buffer.getLine(index);
    if (!line) continue;
    const text = line.translateToString(true);
    if (line.isWrapped && lines.length) lines[lines.length - 1] += text;
    else lines.push(text);
  }
  while (lines.length && !lines.at(-1)?.trim()) lines.pop();
  return lines.join("\n");
}

const ESC = "\x1b[";

function colorCodes(mode: "fg" | "bg", cell: IBufferCell): string[] {
  const fg = mode === "fg";
  if (fg ? cell.isFgDefault() : cell.isBgDefault()) return [];
  const value = fg ? cell.getFgColor() : cell.getBgColor();
  if (fg ? cell.isFgRGB() : cell.isBgRGB()) {
    return [fg ? "38" : "48", "2", String((value >> 16) & 255), String((value >> 8) & 255), String(value & 255)];
  }
  if (value < 8) return [String((fg ? 30 : 40) + value)];
  if (value < 16) return [String((fg ? 90 : 100) + value - 8)];
  return [fg ? "38" : "48", "5", String(value)];
}

/** The SGR parameters that give a cell its colours and attributes, from a reset state. */
function cellStyle(cell: IBufferCell) {
  const codes: string[] = [];
  if (cell.isBold()) codes.push("1");
  if (cell.isDim()) codes.push("2");
  if (cell.isItalic()) codes.push("3");
  if (cell.isUnderline()) codes.push("4");
  if (cell.isInverse()) codes.push("7");
  if (cell.isInvisible()) codes.push("8");
  if (cell.isStrikethrough()) codes.push("9");
  if (cell.isOverline()) codes.push("53");
  codes.push(...colorCodes("fg", cell), ...colorCodes("bg", cell));
  return codes.join(";");
}

/**
 * The terminal's scrollback and screen with their colours and attributes, as text with
 * SGR escape sequences, so a reopened chat can show the terminal as it looked. Every line
 * starts from the default style, so the saved text can be trimmed at any line break.
 */
export function styledTranscript(terminal: Terminal) {
  const buffer = terminal.buffer.active;
  const cell = buffer.getNullCell();
  const lines: string[] = [];
  let style = "";
  for (let index = 0; index < buffer.length; index++) {
    const line = buffer.getLine(index);
    if (!line) continue;
    const continues = line.isWrapped && lines.length > 0;
    if (!continues && style) {
      // Each saved line starts unstyled, so close the style the previous one ended in.
      lines[lines.length - 1] += `${ESC}0m`;
      style = "";
    }
    // Trailing blank cells in the default background are padding, not output, unless
    // the line wraps onto the next row and they are part of it.
    let end = line.length;
    while (end > 0 && !buffer.getLine(index + 1)?.isWrapped) {
      line.getCell(end - 1, cell);
      const chars = cell.getChars();
      if ((chars && chars !== " ") || !cell.isBgDefault() || cell.isInverse()) break;
      end--;
    }
    let text = "";
    for (let x = 0; x < end; x++) {
      if (!line.getCell(x, cell) || cell.getWidth() === 0) continue;
      const next = cellStyle(cell);
      if (next !== style) {
        text += next ? `${ESC}0;${next}m` : `${ESC}0m`;
        style = next;
      }
      text += cell.getChars() || " ";
    }
    if (continues) lines[lines.length - 1] += text;
    else lines.push(text);
  }
  if (lines.length && style) lines[lines.length - 1] += `${ESC}0m`;
  while (lines.length && !lines.at(-1)?.replace(/\x1b\[[0-9;:]*m/g, "").trim()) lines.pop();
  return lines.join("\n");
}

/** A run of transcript text in one style. */
export interface StyledRun {
  text: string;
  style?: CSSProperties;
}

const PALETTE = [
  "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
  "brightBlack", "brightRed", "brightGreen", "brightYellow",
  "brightBlue", "brightMagenta", "brightCyan", "brightWhite",
];

/** The xterm 256-colour palette entry, using the theme's terminal colours for the first 16. */
function paletteColor(index: number) {
  if (index < 16) return `var(--terminal-${PALETTE[index]})`;
  if (index < 232) {
    const level = (value: number) => (value ? value * 40 + 55 : 0);
    const n = index - 16;
    return `rgb(${level(Math.floor(n / 36))}, ${level(Math.floor(n / 6) % 6)}, ${level(n % 6)})`;
  }
  const gray = (index - 232) * 10 + 8;
  return `rgb(${gray}, ${gray}, ${gray})`;
}

interface Attributes {
  fg?: string;
  bg?: string;
  /** The palette index of fg, so bold text can use the bright colour as xterm does. */
  fgIndex?: number;
  bold?: boolean;
  dim?: boolean;
  italic?: boolean;
  underline?: boolean;
  inverse?: boolean;
  invisible?: boolean;
  strike?: boolean;
  overline?: boolean;
}

function extendedColor(params: number[], at: number): [string | undefined, number | undefined, number] {
  if (params[at + 1] === 5 && params[at + 2] !== undefined) {
    return [paletteColor(params[at + 2]), params[at + 2], at + 2];
  }
  if (params[at + 1] === 2 && params.length > at + 4) {
    const [r, g, b] = params.slice(at + 2, at + 5);
    return [`rgb(${r}, ${g}, ${b})`, undefined, at + 4];
  }
  return [undefined, undefined, at];
}

function applySgr(attrs: Attributes, raw: string): Attributes {
  const params = raw === "" ? [0] : raw.split(/[;:]/).map((part) => Number(part) || 0);
  let next = { ...attrs };
  for (let i = 0; i < params.length; i++) {
    const code = params[i];
    if (code === 0) next = {};
    else if (code === 1) next.bold = true;
    else if (code === 2) next.dim = true;
    else if (code === 3) next.italic = true;
    else if (code === 4) next.underline = true;
    else if (code === 7) next.inverse = true;
    else if (code === 8) next.invisible = true;
    else if (code === 9) next.strike = true;
    else if (code === 22) next.bold = next.dim = false;
    else if (code === 23) next.italic = false;
    else if (code === 24) next.underline = false;
    else if (code === 27) next.inverse = false;
    else if (code === 28) next.invisible = false;
    else if (code === 29) next.strike = false;
    else if (code === 53) next.overline = true;
    else if (code === 55) next.overline = false;
    else if (code >= 30 && code <= 37) [next.fg, next.fgIndex] = [paletteColor(code - 30), code - 30];
    else if (code >= 90 && code <= 97) [next.fg, next.fgIndex] = [paletteColor(code - 82), code - 82];
    else if (code === 39) next.fg = next.fgIndex = undefined;
    else if (code >= 40 && code <= 47) next.bg = paletteColor(code - 40);
    else if (code >= 100 && code <= 107) next.bg = paletteColor(code - 92);
    else if (code === 49) next.bg = undefined;
    else if (code === 38) [next.fg, next.fgIndex, i] = extendedColor(params, i);
    else if (code === 48) [next.bg, , i] = extendedColor(params, i);
  }
  return next;
}

function cssFor(attrs: Attributes): CSSProperties | undefined {
  let fg = attrs.fg;
  // xterm draws bold text in the bright variant of the first eight colours.
  if (attrs.bold && attrs.fgIndex !== undefined && attrs.fgIndex < 8) fg = paletteColor(attrs.fgIndex + 8);
  let bg = attrs.bg;
  if (attrs.inverse) {
    [fg, bg] = [bg ?? "var(--terminal-background)", fg ?? "var(--terminal-foreground)"];
  }
  const style: CSSProperties = {};
  if (fg) style.color = fg;
  if (bg) style.backgroundColor = bg;
  if (attrs.bold) style.fontWeight = 700;
  if (attrs.dim) style.opacity = 0.5;
  if (attrs.italic) style.fontStyle = "italic";
  const lines = [attrs.underline && "underline", attrs.strike && "line-through", attrs.overline && "overline"]
    .filter(Boolean)
    .join(" ");
  if (lines) style.textDecoration = lines;
  if (attrs.invisible) style.visibility = "hidden";
  return Object.keys(style).length ? style : undefined;
}

/** Splits a styled transcript into runs of text, dropping escape sequences it does not draw. */
export function parseStyledTranscript(styled: string): StyledRun[] {
  const runs: StyledRun[] = [];
  let attrs: Attributes = {};
  let style: CSSProperties | undefined;
  // SGR sequences set the style; any other escape sequence is removed.
  const pattern = /\x1b\[([0-9;:]*)m|\x1b\[[0-9;:?<=>]*[ -\/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)?|\x1b[@-_]?/g;
  let last = 0;
  const push = (text: string) => {
    if (!text) return;
    const previous = runs.at(-1);
    if (previous && previous.style === style) previous.text += text;
    else runs.push({ text, style });
  };
  for (const match of styled.matchAll(pattern)) {
    const at = match.index ?? last;
    push(styled.slice(last, at));
    last = at + match[0].length;
    if (match[1] !== undefined) {
      attrs = applySgr(attrs, match[1]);
      style = cssFor(attrs);
    }
  }
  push(styled.slice(last));
  return runs;
}
