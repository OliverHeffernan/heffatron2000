/** Heff's exit after a turn that only acted: its window bursts into glowing particles,
 *  they gather into a short phrase, then stream off to the panes the actions touched,
 *  which flash as they land (or fly away when nothing on screen was touched).
 *
 *  Everything is drawn on one canvas over the app, with transforms and opacity only: no
 *  DOM is measured once it starts, so it holds 60 fps beside the app's own rendering. */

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

const BURST = 380;
const GATHER_START = 240;
const GATHER = 720;
const HOLD_END = 1500;
const STREAM = 640;
const PULSE = 560;

const easeInOut = (t: number) => (t < 0.5 ? 4 * t * t * t : 1 - (-2 * t + 2) ** 3 / 2);
const easeIn = (t: number) => t * t * t;
const clamp = (t: number) => Math.min(1, Math.max(0, t));

/** `color` (a theme's #rrggbb) at this opacity. */
function withAlpha(color: string, alpha: number) {
  const hex = /^#([0-9a-f]{6})$/i.exec(color.trim());
  if (!hex) return alpha > 0.5 ? color : "transparent";
  const n = parseInt(hex[1], 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${alpha})`;
}

/** A soft round glow in `color`, drawn once and stamped for every particle. */
function sprite(color: string, light: boolean) {
  const size = 64;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  const ctx = canvas.getContext("2d")!;
  const glow = ctx.createRadialGradient(size / 2, size / 2, 0, size / 2, size / 2, size / 2);
  glow.addColorStop(0, light ? color : "#ffffff");
  glow.addColorStop(0.18, withAlpha(color, 1));
  glow.addColorStop(0.45, withAlpha(color, 0.35));
  glow.addColorStop(1, withAlpha(color, 0));
  ctx.fillStyle = glow;
  ctx.fillRect(0, 0, size, size);
  return canvas;
}

/** Points inside the phrase's letters, centred on (cx, cy), at most `limit` of them. */
function phrasePoints(phrase: string, cx: number, cy: number, width: number, font: string, limit: number) {
  const canvas = document.createElement("canvas");
  const ctx = canvas.getContext("2d", { willReadFrequently: true })!;
  let size = 58;
  ctx.font = `600 ${size}px ${font}`;
  const measured = ctx.measureText(phrase).width;
  size = Math.max(26, Math.min(size, (size * width * 0.92) / Math.max(1, measured)));
  ctx.font = `600 ${size}px ${font}`;
  const textWidth = Math.ceil(ctx.measureText(phrase).width) + 8;
  const textHeight = Math.ceil(size * 1.4);
  canvas.width = textWidth;
  canvas.height = textHeight;
  ctx.font = `600 ${size}px ${font}`;
  ctx.textBaseline = "middle";
  ctx.fillStyle = "#fff";
  ctx.fillText(phrase, 4, textHeight / 2);
  const data = ctx.getImageData(0, 0, textWidth, textHeight).data;
  const points: [number, number][] = [];
  const step = size > 44 ? 3 : 2;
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
  return new Promise((resolve) => {
    const root = getComputedStyle(document.documentElement);
    const accent = root.getPropertyValue("--accent").trim() || "#3574f0";
    const fg = root.getPropertyValue("--fg").trim() || "#ffffff";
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
    const count = Math.round(Math.min(1100, Math.max(420, (from.width * from.height) / 90)));
    const { points, size: textSize } = phrasePoints(phrase, cx, cy, Math.max(320, from.width), font, count);
    const glow = sprite(accent, light);
    const spark = sprite(fg, light);

    const particles: Particle[] = [];
    for (let i = 0; i < count; i++) {
      // Spread over the window's area, denser towards its middle.
      const x = from.left + from.width * (0.5 + (Math.random() - 0.5) * Math.random() * 1.05);
      const y = from.top + from.height * (0.5 + (Math.random() - 0.5) * Math.random() * 1.05);
      const angle = Math.atan2(y - cy, x - cx) + (Math.random() - 0.5) * 0.9;
      const speed = 0.12 + Math.random() * 0.5;
      const [px, py] = points.length ? points[i % points.length] : [cx, cy];
      particles.push({
        x,
        y,
        vx: Math.cos(angle) * speed,
        vy: Math.sin(angle) * speed - 0.05,
        px: px + (Math.random() - 0.5) * 1.5,
        py: py + (Math.random() - 0.5) * 1.5,
        tx: 0,
        ty: 0,
        cx: 0,
        cy: 0,
        target: -1,
        size: 3 + Math.random() * 4.5 * (textSize / 58 + 0.4),
        delay: Math.random() * 220,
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
        const bend = (Math.random() - 0.5) * 0.6 + 0.25;
        p.cx = sx + dx * 0.5 - dy * bend;
        p.cy = sy + dy * 0.5 + dx * bend;
        // The phrase unravels from its first letter to its last.
        p.streamDelay = ((p.px - (cx - span / 2)) / span) * 260 + Math.random() * 80;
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
      const t = now - start;
      if (!aimed && t >= HOLD_END - 120) {
        // Measured once, after the window's actions have been laid out.
        aim();
        aimed = true;
      }
      ctx.clearRect(0, 0, width, height);
      ctx.globalCompositeOperation = light ? "source-over" : "lighter";
      let alive = false;

      // The phrase itself, faintly, while the particles hold it.
      const hold = clamp((t - (GATHER_START + GATHER * 0.7)) / 260) * (1 - clamp((t - HOLD_END) / 220));
      if (hold > 0) {
        ctx.save();
        ctx.globalAlpha = hold * (light ? 0.5 : 0.35);
        ctx.font = `600 ${textSize}px ${font}`;
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";
        ctx.shadowColor = accent;
        ctx.shadowBlur = 24;
        ctx.fillStyle = light ? accent : fg;
        ctx.fillText(phrase, cx, cy);
        ctx.restore();
      }

      for (const [i, p] of particles.entries()) {
        let x: number;
        let y: number;
        let alpha: number;
        let scale = 1;
        const gather = clamp((t - GATHER_START - p.delay) / GATHER);
        // Thrown out of the window, slowing as it goes.
        const thrown = Math.min(t, GATHER_START + p.delay + GATHER);
        const drag = (1 - Math.exp(-thrown / 260)) * 260;
        const bx = p.x + p.vx * drag;
        const by = p.y + p.vy * drag;
        if (t < HOLD_END + p.streamDelay || !aimed) {
          const e = easeInOut(gather);
          x = bx + (p.px - bx) * e;
          y = by + (p.py - by) * e;
          // A shimmer while it holds its place in the phrase.
          const shimmer = gather >= 1 ? Math.sin(t / 120 + p.twinkle) * 0.6 : 0;
          x += shimmer;
          y += shimmer * 0.5;
          alpha = clamp(t / BURST) * (0.55 + 0.45 * Math.sin(t / 90 + p.twinkle) ** 2);
          scale = 1.25 - 0.5 * e;
          alive = true;
        } else {
          const k = clamp((t - HOLD_END - p.streamDelay) / STREAM);
          const e = easeIn(k);
          const u = 1 - e;
          x = u * u * p.px + 2 * u * e * p.cx + e * e * p.tx;
          y = u * u * p.py + 2 * u * e * p.cy + e * e * p.ty;
          alpha = 1 - clamp((k - 0.75) / 0.25);
          scale = 0.75 + k * 0.5;
          if (k < 1) alive = true;
          else if (p.target >= 0 && !landed.has(p.target)) {
            landed.add(p.target);
            pulses.push({ rect: targets[p.target], start: now });
          }
          // A faint trail behind the fastest part of the flight.
          if (k > 0.15 && k < 0.95) {
            const back = easeIn(Math.max(0, k - 0.06));
            const v = 1 - back;
            const ox = v * v * p.px + 2 * v * back * p.cx + back * back * p.tx;
            const oy = v * v * p.py + 2 * v * back * p.cy + back * back * p.ty;
            ctx.globalAlpha = alpha * 0.35;
            ctx.drawImage(glow, ox - p.size * 0.6, oy - p.size * 0.6, p.size * 1.2, p.size * 1.2);
          }
        }
        if (alpha <= 0) continue;
        const r = p.size * scale;
        ctx.globalAlpha = alpha;
        ctx.drawImage(i % 7 === 0 ? spark : glow, x - r, y - r, r * 2, r * 2);
      }

      // Each target pane glows where the stream lands.
      ctx.globalCompositeOperation = "source-over";
      for (const pulse of pulses) {
        const k = (now - pulse.start) / PULSE;
        if (k >= 1) continue;
        alive = true;
        const grow = 2 + easeInOut(k) * 10;
        const { left, top, width: w, height: h } = pulse.rect;
        ctx.save();
        ctx.globalAlpha = (1 - k) * 0.9;
        ctx.strokeStyle = accent;
        ctx.lineWidth = 2;
        ctx.shadowColor = accent;
        ctx.shadowBlur = 18;
        ctx.beginPath();
        ctx.roundRect(left - grow, top - grow, w + grow * 2, h + grow * 2, 10 + grow);
        ctx.stroke();
        ctx.restore();
      }

      if (alive || t < HOLD_END + 400) frame = requestAnimationFrame(tick);
      else stop();
    };
    frame = requestAnimationFrame(tick);
    // Never left on screen, whatever happens to the frames.
    window.setTimeout(stop, 5000);
  });
}

/** Stops an exit still playing, such as when Heff is opened again. */
export function cancelHeffExit() {
  running?.stop();
}
