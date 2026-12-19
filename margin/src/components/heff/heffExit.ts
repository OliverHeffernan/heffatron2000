/** Heff's exit after a turn that only acted: its window comes apart into faint motes,
 *  they settle briefly into a short phrase, then drift off to the panes the actions
 *  touched, which light up softly as they arrive (or drift away when nothing on screen
 *  was touched). Kept quiet on purpose: about a second, low contrast, no bloom.
 *
 *  Everything is drawn on one canvas over the app, with transforms and opacity only: no
 *  DOM is measured once it starts, so it holds 60 fps beside the app's own rendering. */
import { motionScale, reducedMotion } from "../../lib/motion";

interface Particle {
  /** Where the burst threw it, and its velocity there. */
  x: number;
  y: number;
  vx: number;
  vy: number;
  /** Its spot in the phrase. */
  px: number;
  py: number;
  /** Where it heads after the phrase, and the bend of the way there. */
  tx: number;
  ty: number;
  cx: number;
  cy: number;
  target: number;
  size: number;
  /** Per-particle offsets, so they move as a swarm rather than in lockstep. */
  delay: number;
  streamDelay: number;
  twinkle: number;
}

const FADE_IN = 200;
const GATHER_START = 60;
const GATHER = 380;
const HOLD_END = 600;
const STREAM = 380;
/** How long the first-to-last letter stagger spreads the stream. */
const UNRAVEL = 120;
const PULSE = 300;
/** Particle opacity at its brightest. */
const PEAK = 0.55;

const easeInOut = (t: number) => (1 - Math.cos(Math.PI * t)) / 2;
const easeOut = (t: number) => 1 - (1 - t) ** 2;
const clamp = (t: number) => Math.min(1, Math.max(0, t));

/** `color` (a theme's #rrggbb) at this opacity. */
function withAlpha(color: string, alpha: number) {
  const hex = /^#([0-9a-f]{6})$/i.exec(color.trim());
  if (!hex) return alpha > 0.5 ? color : "transparent";
  const n = parseInt(hex[1], 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${alpha})`;
}

/** A soft round dot in `color`, drawn once and stamped for every particle. */
function sprite(color: string) {
  const size = 32;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  const ctx = canvas.getContext("2d")!;
  const glow = ctx.createRadialGradient(size / 2, size / 2, 0, size / 2, size / 2, size / 2);
  glow.addColorStop(0, withAlpha(color, 1));
  glow.addColorStop(0.35, withAlpha(color, 0.7));
  glow.addColorStop(1, withAlpha(color, 0));
  ctx.fillStyle = glow;
  ctx.fillRect(0, 0, size, size);
  return canvas;
}

/** Points inside the phrase's letters, centred on (cx, cy), at most `limit` of them. */
function phrasePoints(phrase: string, cx: number, cy: number, width: number, font: string, limit: number) {
  const canvas = document.createElement("canvas");
  const ctx = canvas.getContext("2d", { willReadFrequently: true })!;
  let size = 34;
  ctx.font = `500 ${size}px ${font}`;
  const measured = ctx.measureText(phrase).width;
  size = Math.max(18, Math.min(size, (size * width * 0.8) / Math.max(1, measured)));
  ctx.font = `500 ${size}px ${font}`;
  const textWidth = Math.ceil(ctx.measureText(phrase).width) + 8;
  const textHeight = Math.ceil(size * 1.4);
  canvas.width = textWidth;
  canvas.height = textHeight;
  ctx.font = `500 ${size}px ${font}`;
  ctx.textBaseline = "middle";
  ctx.fillStyle = "#fff";
  ctx.fillText(phrase, 4, textHeight / 2);
  const data = ctx.getImageData(0, 0, textWidth, textHeight).data;
  const points: [number, number][] = [];
  const step = 2;
  for (let y = 0; y < textHeight; y += step) {
    for (let x = 0; x < textWidth; x += step) {
      if (data[(y * textWidth + x) * 4 + 3] > 140) {
        points.push([cx - textWidth / 2 + x, cy - textHeight / 2 + y]);
      }
    }
  }
  // An even sample, so every letter keeps its shape when there are too many points.
  if (points.length > limit) {
    const kept: [number, number][] = [];
    const stride = points.length / limit;
    for (let i = 0; i < limit; i++) kept.push(points[Math.floor(i * stride)]);
    return { points: kept, size };
  }
  return { points, size };
}

let running: { stop: () => void } | null = null;

/** Plays the exit from the window's rectangle `from` towards the panes `paneIds`, and
 *  resolves once it has finished. A new exit cuts short one still playing. */
export function playHeffExit(from: DOMRect, paneIds: string[], phrase: string): Promise<void> {
  running?.stop();
  if (reducedMotion()) return Promise.resolve();
  // Read as it starts, since the config reloads live: at 2 the exit plays at half speed.
  const pace = motionScale();
  return new Promise((resolve) => {
    const root = getComputedStyle(document.documentElement);
    const accent = root.getPropertyValue("--accent").trim() || "#3574f0";
    const muted = root.getPropertyValue("--muted").trim() || "#9aa0a6";
    const light = document.documentElement.dataset.theme === "light";
    const font = getComputedStyle(document.body).fontFamily || "sans-serif";

    const canvas = document.createElement("canvas");
    canvas.className = "heff-exit-canvas";
    canvas.setAttribute("aria-hidden", "true");
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    const width = window.innerWidth;
    const height = window.innerHeight;
    canvas.width = Math.round(width * dpr);
    canvas.height = Math.round(height * dpr);
    document.body.appendChild(canvas);
    const ctx = canvas.getContext("2d")!;
    ctx.scale(dpr, dpr);

    // Where the window was and where the phrase forms: its centre, a little high.
    const cx = from.left + from.width / 2;
    const cy = from.top + from.height / 2;
    const count = Math.round(Math.min(360, Math.max(160, (from.width * from.height) / 260)));
    const { points, size: textSize } = phrasePoints(phrase, cx, cy, Math.max(320, from.width), font, count);
    const glow = sprite(accent);

    const particles: Particle[] = [];
    for (let i = 0; i < count; i++) {
      // Spread over the window's area, denser towards its middle.
      const x = from.left + from.width * (0.5 + (Math.random() - 0.5) * Math.random() * 1.05);
      const y = from.top + from.height * (0.5 + (Math.random() - 0.5) * Math.random() * 1.05);
      const angle = Math.atan2(y - cy, x - cx) + (Math.random() - 0.5) * 0.9;
      const speed = 0.03 + Math.random() * 0.12;
      const [px, py] = points.length ? points[i % points.length] : [cx, cy];
      particles.push({
        x,
        y,
        vx: Math.cos(angle) * speed,
        vy: Math.sin(angle) * speed,
        px: px + (Math.random() - 0.5) * 1.5,
        py: py + (Math.random() - 0.5) * 1.5,
        tx: 0,
        ty: 0,
        cx: 0,
        cy: 0,
        target: -1,
        size: 1.2 + Math.random() * 1.6 * (textSize / 34 + 0.3),
        delay: Math.random() * 100,
        streamDelay: 0,
        twinkle: Math.random() * Math.PI * 2,
      });
    }

    let targets: DOMRect[] = [];
    const pulses: { rect: DOMRect; start: number }[] = [];
    /** Points each particle at a target pane, or away off screen. */
    function aim() {
      targets = paneIds
        .map((id) => document.querySelector<HTMLElement>(`[data-pane-id="${CSS.escape(id)}"]`))
        .filter((el): el is HTMLElement => !!el && !el.closest("[hidden]"))
        .map((el) => el.getBoundingClientRect())
        .filter((r) => r.width > 4 && r.height > 4 && r.bottom > 0 && r.right > 0 && r.top < height && r.left < width);
      const span = Math.max(1, from.width);
      for (const [i, p] of particles.entries()) {
        const sx = p.px;
        const sy = p.py;
        if (targets.length) {
          p.target = i % targets.length;
          const r = targets[p.target];
          // Into the pane's middle, spread over most of it.
          p.tx = r.left + r.width * (0.2 + Math.random() * 0.6);
          p.ty = r.top + r.height * (0.2 + Math.random() * 0.6);
        } else {
          const angle = -Math.PI / 2 + (p.px - cx) / span + (Math.random() - 0.5) * 0.5;
          const reach = Math.hypot(width, height) * 0.7;
          p.tx = cx + Math.cos(angle) * reach;
          p.ty = cy + Math.sin(angle) * reach;
        }
        // A bend to one side of the straight way, so the streams sweep rather than shoot.
        const dx = p.tx - sx;
        const dy = p.ty - sy;
        const bend = (Math.random() - 0.5) * 0.3 + 0.12;
        p.cx = sx + dx * 0.5 - dy * bend;
        p.cy = sy + dy * 0.5 + dx * bend;
        // The phrase unravels from its first letter to its last.
        p.streamDelay = clamp((p.px - (cx - span / 2)) / span) * UNRAVEL + Math.random() * 40;
      }
    }

    const start = performance.now();
    let frame = 0;
    let aimed = false;
    const landed = new Set<number>();
    const stop = () => {
      cancelAnimationFrame(frame);
      canvas.remove();
      if (running?.stop === stop) running = null;
      resolve();
    };
    running = { stop };

    const tick = (now: number) => {
      const t = (now - start) / pace;
      if (!aimed && t >= HOLD_END - 120) {
        // Measured once, after the window's actions have been laid out.
        aim();
        aimed = true;
      }
      ctx.clearRect(0, 0, width, height);
      let alive = false;

      // The phrase itself, softly, fading in as the particles settle and out as they leave.
      const hold =
        easeInOut(clamp((t - (GATHER_START + GATHER * 0.5)) / 240)) *
        (1 - easeInOut(clamp((t - HOLD_END) / 200)));
      if (hold > 0) {
        ctx.save();
        ctx.globalAlpha = hold * (light ? 0.7 : 0.6);
        ctx.font = `500 ${textSize}px ${font}`;
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";
        ctx.fillStyle = muted;
        ctx.fillText(phrase, cx, cy);
        ctx.restore();
      }

      for (const [i, p] of particles.entries()) {
        let x: number;
        let y: number;
        let alpha: number;
        let scale = 1;
        const gather = clamp((t - GATHER_START - p.delay) / GATHER);
        // Loosed from the window, drifting outwards and slowing as it goes.
        const thrown = Math.min(t, GATHER_START + p.delay + GATHER);
        const drag = (1 - Math.exp(-thrown / 200)) * 200;
        const bx = p.x + p.vx * drag;
        const by = p.y + p.vy * drag;
        if (t < HOLD_END + p.streamDelay || !aimed) {
          const e = easeInOut(gather);
          x = bx + (p.px - bx) * e;
          y = by + (p.py - by) * e;
          // A faint shimmer while it holds its place in the phrase.
          const shimmer = gather >= 1 ? Math.sin(t / 160 + p.twinkle) * 0.3 : 0;
          x += shimmer;
          y += shimmer * 0.5;
          alpha = PEAK * easeOut(clamp(t / FADE_IN)) * (0.75 + 0.25 * Math.sin(t / 140 + p.twinkle) ** 2);
          scale = 1.1 - 0.2 * e;
          alive = true;
        } else {
          const k = clamp((t - HOLD_END - p.streamDelay) / STREAM);
          const e = easeInOut(k);
          const u = 1 - e;
          x = u * u * p.px + 2 * u * e * p.cx + e * e * p.tx;
          y = u * u * p.py + 2 * u * e * p.cy + e * e * p.ty;
          alpha = PEAK * 0.8 * (1 - easeInOut(clamp((k - 0.55) / 0.45)));
          scale = 0.9 - k * 0.3;
          if (k < 1) alive = true;
          else if (p.target >= 0 && !landed.has(p.target)) {
            landed.add(p.target);
            pulses.push({ rect: targets[p.target], start: t });
          }
        }
        if (alpha <= 0) continue;
        const r = p.size * scale;
        ctx.globalAlpha = alpha;
        ctx.drawImage(glow, x - r, y - r, r * 2, r * 2);
      }

      // Each target pane lights up faintly where the stream arrives, then fades.
      for (const pulse of pulses) {
        const k = (t - pulse.start) / PULSE;
        if (k >= 1) continue;
        alive = true;
        const { left, top, width: w, height: h } = pulse.rect;
        ctx.save();
        ctx.globalAlpha = Math.sin(Math.PI * k) * (light ? 0.4 : 0.3);
        ctx.beginPath();
        ctx.roundRect(left + 0.5, top + 0.5, w - 1, h - 1, 10);
        ctx.fillStyle = withAlpha(accent, 0.06);
        ctx.fill();
        ctx.strokeStyle = accent;
        ctx.lineWidth = 1;
        ctx.stroke();
        ctx.restore();
      }

      if (alive || t < HOLD_END + 200) frame = requestAnimationFrame(tick);
      else stop();
    };
    frame = requestAnimationFrame(tick);
    // Never left on screen, whatever happens to the frames.
    window.setTimeout(stop, 3000 * pace);
  });
}

/** Stops an exit still playing, such as when Heff is opened again. */
export function cancelHeffExit() {
  running?.stop();
}
