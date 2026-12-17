import { useEffect, useMemo, useRef, useState } from "react";

/**
 * Timelapse's timeline (Chris, 15 Dec plan; looks as the promo mockup): one strip across the top, first
 * frame on the left, last on the right. It draws each frame's measured brightness as a filled band
 * (flicker shows as a ragged edge), Deflicker's target line over it, the ramp of a few sliders (each its
 * own colour) with the keyframes as diamonds on every line, and the playhead at the frame on screen.
 * Click or drag to move through the frames; right-click toggles a keyframe (as K does; 5 stars makes one too).
 * Drawn on a canvas in the app's own colours, read from its CSS variables.
 */

export interface TimelineLine {
  id: string;
  label: string;
  colour: string;
  /** One value per frame. */
  values: number[];
}

interface Props {
  frames: { path: string; fileName: string }[];
  current: number;
  keyframes: Set<string>;
  brightness: (number | null)[];
  target: (number | null)[] | null;
  lines: TimelineLine[];
  onSeek: (index: number) => void;
  onToggleKey: (index: number) => void;
  /** A note in the corner (fewer than two keyframes, measuring). */
  note?: string | null;
  /** Prepare's progress bar across the plot (Chris, 16 Dec): total 0 = working, count not known yet. */
  progress?: { done: number; total: number } | null;
}

const PAD_X = 18;
const PAD_TOP = 12;
const AXIS_H = 20;
const DIAMOND = 5;

function cssColour(el: Element, name: string, fallback: string): string {
  const v = getComputedStyle(el).getPropertyValue(name).trim();
  return v ? `rgb(${v})` : fallback;
}
function cssColourA(el: Element, name: string, a: number, fallback: string): string {
  const v = getComputedStyle(el).getPropertyValue(name).trim();
  return v ? `rgba(${v}, ${a})` : fallback;
}

/** About a dozen whole-frame ticks across, like the mockup's 1, 13, 25 … 144. */
function ticks(n: number): number[] {
  if (n <= 1) return [0];
  const step = Math.max(1, Math.round((n - 1) / 12));
  const out: number[] = [];
  for (let i = 0; i < n - 1; i += step) out.push(i);
  if (out[out.length - 1] !== n - 1) {
    if (n - 1 - out[out.length - 1] < step / 2) out.pop();
    out.push(n - 1);
  }
  return out;
}

/** The strip's height (Chris, 16 Dec: adjustable): dragged by its bottom edge, kept on this computer. */
const HEIGHT_KEY = "rapidone.timelapse.timelineHeight";
const HEIGHT_DEFAULT = 120;
const HEIGHT_MIN = 90;
const HEIGHT_MAX = 360;
const clampHeight = (h: number) => Math.round(Math.min(HEIGHT_MAX, Math.max(HEIGHT_MIN, h)));
function loadHeight(): number {
  try {
    const v = Number(localStorage.getItem(HEIGHT_KEY));
    return Number.isFinite(v) && v > 0 ? clampHeight(v) : HEIGHT_DEFAULT;
  } catch {
    return HEIGHT_DEFAULT;
  }
}
function saveHeight(h: number) {
  try {
    localStorage.setItem(HEIGHT_KEY, String(h));
  } catch {
    // No storage: the default next time.
  }
}

export default function TimelapseTimeline({ frames, current, keyframes, brightness, target, lines, onSeek, onToggleKey, note, progress }: Props) {
  const wrap = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  const [hover, setHover] = useState<number | null>(null);
  const [height, setHeight] = useState(loadHeight);
  const resize = useRef<{ y: number; h: number } | null>(null);
  const n = frames.length;

  useEffect(() => {
    const el = wrap.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setSize({ w: el.clientWidth, h: el.clientHeight }));
    ro.observe(el);
    setSize({ w: el.clientWidth, h: el.clientHeight });
    return () => ro.disconnect();
  }, []);

  const keyIdx = useMemo(() => frames.map((f, i) => (keyframes.has(f.path) ? i : -1)).filter((i) => i >= 0), [frames, keyframes]);

  const xOf = (i: number) => PAD_X + (n <= 1 ? 0 : (i / (n - 1)) * (size.w - 2 * PAD_X));
  const indexAt = (clientX: number) => {
    const r = canvas.current?.getBoundingClientRect();
    if (!r || n === 0) return 0;
    const f = (clientX - r.left - PAD_X) / Math.max(1, r.width - 2 * PAD_X);
    return Math.min(n - 1, Math.max(0, Math.round(f * (n - 1))));
  };

  useEffect(() => {
    const c = canvas.current;
    if (!c || size.w === 0 || size.h === 0) return;
    const dpr = window.devicePixelRatio || 1;
    c.width = Math.round(size.w * dpr);
    c.height = Math.round(size.h * dpr);
    const g = c.getContext("2d");
    if (!g) return;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, size.w, size.h);
    const accent = cssColour(c, "--c-accent", "#3ee6ff");
    const plotTop = PAD_TOP;
    const plotBottom = size.h - AXIS_H;
    const plotH = plotBottom - plotTop;
    if (n === 0) return;

    // Brightness: a filled band from the bottom up, scaled to the sequence's own range.
    const known = brightness.filter((b): b is number => b !== null);
    if (known.length > 0) {
      let lo = Math.min(...known, ...(target?.filter((t): t is number => t !== null) ?? []));
      let hi = Math.max(...known, ...(target?.filter((t): t is number => t !== null) ?? []));
      if (hi - lo < 0.5) {
        const mid = (hi + lo) / 2;
        lo = mid - 0.25;
        hi = mid + 0.25;
      }
      // Kept in the lower two thirds, as in the mockup, so the ramp lines stay readable above it.
      const bandTop = plotTop + plotH * 0.3;
      const yB = (v: number) => plotBottom - ((v - lo) / (hi - lo)) * (plotBottom - bandTop) * 0.9 - (plotBottom - bandTop) * 0.05;
      const grad = g.createLinearGradient(0, bandTop, 0, plotBottom);
      grad.addColorStop(0, cssColourA(c, "--c-deep", 0.42, "rgba(31,184,208,0.42)"));
      grad.addColorStop(1, cssColourA(c, "--c-deep", 0.08, "rgba(31,184,208,0.08)"));
      g.beginPath();
      g.moveTo(xOf(0), plotBottom);
      let last = known[0];
      for (let i = 0; i < n; i++) {
        const b = brightness[i] ?? last;
        last = b;
        g.lineTo(xOf(i), yB(b));
      }
      g.lineTo(xOf(n - 1), plotBottom);
      g.closePath();
      g.fillStyle = grad;
      g.fill();
      // Its top edge.
      g.beginPath();
      last = known[0];
      for (let i = 0; i < n; i++) {
        const b = brightness[i] ?? last;
        last = b;
        if (i === 0) g.moveTo(xOf(i), yB(b));
        else g.lineTo(xOf(i), yB(b));
      }
      g.strokeStyle = cssColourA(c, "--c-accent", 0.55, "rgba(62,230,255,0.55)");
      g.lineWidth = 1;
      g.stroke();
      // Deflicker's target, dashed.
      if (target) {
        g.beginPath();
        let started = false;
        for (let i = 0; i < n; i++) {
          const t = target[i];
          if (t === null) continue;
          if (!started) g.moveTo(xOf(i), yB(t));
          else g.lineTo(xOf(i), yB(t));
          started = true;
        }
        g.setLineDash([4, 3]);
        g.strokeStyle = "rgba(230, 240, 245, 0.7)";
        g.stroke();
        g.setLineDash([]);
      }
    }

    // The ramp lines: each scaled to its own range across the frames.
    for (const line of lines) {
      if (line.values.length !== n) continue;
      let lo = Math.min(...line.values);
      let hi = Math.max(...line.values);
      if (hi - lo < 1e-6) {
        lo -= 1;
        hi += 1;
      }
      const y = (v: number) => plotTop + 4 + (1 - (v - lo) / (hi - lo)) * (plotH - 8);
      g.beginPath();
      for (let i = 0; i < n; i++) {
        if (i === 0) g.moveTo(xOf(i), y(line.values[i]));
        else g.lineTo(xOf(i), y(line.values[i]));
      }
      g.strokeStyle = line.colour;
      g.lineWidth = 1.6;
      g.stroke();
      // Keyframes: diamonds on every line.
      for (const i of keyIdx) {
        const cx = xOf(i);
        const cy = y(line.values[i]);
        g.beginPath();
        g.moveTo(cx, cy - DIAMOND);
        g.lineTo(cx + DIAMOND, cy);
        g.lineTo(cx, cy + DIAMOND);
        g.lineTo(cx - DIAMOND, cy);
        g.closePath();
        g.fillStyle = "#06161b";
        g.fill();
        g.strokeStyle = accent;
        g.lineWidth = 1.5;
        g.stroke();
      }
    }

    // Frame numbers along the bottom.
    g.font = "11px 'Exo 2', system-ui, sans-serif";
    g.fillStyle = "#7d8a90";
    g.textBaseline = "middle";
    for (const i of ticks(n)) {
      const label = String(i + 1);
      const w = g.measureText(label).width;
      const x = Math.min(size.w - w - 2, Math.max(2, xOf(i) - w / 2));
      g.fillText(label, x, plotBottom + AXIS_H / 2);
    }

    // The playhead, with its tab at the top.
    const px = xOf(Math.min(n - 1, Math.max(0, current)));
    g.strokeStyle = accent;
    g.lineWidth = 1.5;
    g.shadowColor = accent;
    g.shadowBlur = 6;
    g.beginPath();
    g.moveTo(px, 2);
    g.lineTo(px, plotBottom);
    g.stroke();
    g.shadowBlur = 0;
    g.fillStyle = accent;
    g.beginPath();
    g.moveTo(px - 5, 1);
    g.lineTo(px + 5, 1);
    g.lineTo(px + 5, 5);
    g.lineTo(px, 9);
    g.lineTo(px - 5, 5);
    g.closePath();
    g.fill();

    // Hover: a faint line at the frame under the pointer.
    if (hover !== null && hover !== current) {
      g.strokeStyle = "rgba(255, 255, 255, 0.22)";
      g.lineWidth = 1;
      g.beginPath();
      g.moveTo(xOf(hover), plotTop);
      g.lineTo(xOf(hover), plotBottom);
      g.stroke();
    }
    // xOf reads size and n, both deps.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [size, n, current, keyIdx, brightness, target, lines, hover]);

  // Drag to scrub: one seek per frame crossed, at most once a display frame.
  const drag = useRef<{ last: number; raf: number | null; pending: number | null }>({ last: -1, raf: null, pending: null });
  const seek = (i: number) => {
    const d = drag.current;
    if (i === d.last) return;
    d.pending = i;
    if (d.raf !== null) return;
    d.raf = requestAnimationFrame(() => {
      d.raf = null;
      if (d.pending === null) return;
      d.last = d.pending;
      onSeek(d.pending);
      d.pending = null;
    });
  };

  const shown = hover ?? current;
  const showFrame = frames[shown];
  const hoverText =
    hover !== null && frames[hover]
      ? `Frame ${hover + 1}: ${frames[hover].fileName}${keyframes.has(frames[hover].path) ? " (keyframe)" : ""}` +
        lines.map((l) => `\n${l.label}: ${Math.round((l.values[hover] ?? 0) * 100) / 100}`).join("") +
        (brightness[hover] != null ? `\nBrightness: ${(brightness[hover] as number).toFixed(2)} EV` : "")
      : undefined;

  return (
    <div className="timeline" role="group" aria-label="Timeline" style={{ height }}>
      {/* The bottom edge: drag to make the strip taller or shorter; double-click for the usual height. */}
      <div
        className="timeline__resize"
        title="Drag to change the timeline's height (double-click: back to normal)"
        onPointerDown={(e) => {
          if (e.button !== 0) return;
          e.preventDefault();
          e.currentTarget.setPointerCapture(e.pointerId);
          resize.current = { y: e.clientY, h: height };
        }}
        onPointerMove={(e) => {
          const r = resize.current;
          if (r) setHeight(clampHeight(r.h + e.clientY - r.y));
        }}
        onPointerUp={() => {
          if (!resize.current) return;
          resize.current = null;
          saveHeight(height);
        }}
        onPointerCancel={() => {
          resize.current = null;
          saveHeight(height);
        }}
        onDoubleClick={() => {
          setHeight(HEIGHT_DEFAULT);
          saveHeight(HEIGHT_DEFAULT);
        }}
      />
      <div className="timeline__info">
        <div className="timeline__title">Timeline</div>
        <div className="timeline__count">
          <b>{n > 0 ? current + 1 : 0}</b> / {n}
        </div>
        <div className="timeline__file" title={showFrame?.fileName}>
          {frames[current]?.fileName ?? ""}
        </div>
        <div className="timeline__legend">
          {lines.map((l) => (
            <span key={l.id} className="timeline__legend-item">
              <i style={{ background: l.colour }} />
              {l.label}
            </span>
          ))}
          <span className="timeline__legend-item">
            <i className="timeline__legend-band" />
            Brightness
          </span>
        </div>
      </div>
      <div
        className="timeline__plot"
        ref={wrap}
        title={hoverText}
        onPointerDown={(e) => {
          if (e.button !== 0) return;
          e.currentTarget.setPointerCapture(e.pointerId);
          drag.current.last = current;
          seek(indexAt(e.clientX));
        }}
        onPointerMove={(e) => {
          const i = indexAt(e.clientX);
          setHover(i);
          if (e.buttons & 1) seek(i);
        }}
        onPointerLeave={() => setHover(null)}
        onContextMenu={(e) => {
          e.preventDefault();
          onToggleKey(indexAt(e.clientX));
        }}
      >
        <canvas ref={canvas} className="timeline__canvas" />
        {/* Over the plot, one line: the text column has no room for it (Chris, 16 Dec: squashed). */}
        {note && <div className="timeline__note">{note}</div>}
        {progress && (
          <div
            className={`timeline__progress${progress.total > 0 ? "" : " timeline__progress--busy"}`}
            role="progressbar"
            aria-valuemin={0}
            aria-valuemax={progress.total || undefined}
            aria-valuenow={progress.total > 0 ? progress.done : undefined}
          >
            <div
              className="timeline__progress-fill"
              style={progress.total > 0 ? { width: `${Math.min(100, (100 * progress.done) / progress.total)}%` } : undefined}
            />
          </div>
        )}
      </div>
    </div>
  );
}
