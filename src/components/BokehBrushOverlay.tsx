import { useEffect, useRef, useState } from "react";
import { Eraser, Focus, Paintbrush, Trash2, Waves } from "lucide-react";
import { BRUSH_FEATHER, type Stroke } from "../gradients";
import { BarGrip, useFloatingBar } from "../floatingBar";
import HSlider from "./HSlider";
import { place, type PhotoFrame } from "../photoFrame";
import { BRUSH_PX_MAX, BRUSH_PX_MIN, stepSize, useBracketKeys, useSpacePan } from "../brushKeys";

/** What a stroke does: keeps what it covers sharp, blurs it, or takes paint away. */
export type BokehBrushMode = "keep" | "blur" | "erase";

interface Props {
  /** The displayed photo, as edited (cropped, turned, keystoned). */
  image: HTMLImageElement | null;
  /** How the whole upright photo (where the strokes live) lands on it; null: it is the photo. */
  frame?: PhotoFrame | null;
  keepStrokes: Stroke[];
  blurStrokes: Stroke[];
  /** A stroke finished: Keep sharp, Blur, or (erase) taken out of both. */
  onStroke: (mode: BokehBrushMode, stroke: Stroke) => void;
  onClear: () => void;
  /** Feather moved: the strokes painted already take it too (live). */
  onFeather?: (feather: number) => void;
  /** Blur depth (-100..100): how far back the Blur strokes send what they cover; live. */
  blurDepth?: number;
  onBlurDepth?: (depth: number) => void;
  onDone: () => void;
}

type Pt = [number, number];

/** The brush's starting size: screen pixels across, as every brush (CLAUDE.md "Brushes"; Chris,
 *  29 Nov: it started massive, and zoomed in it couldn't go small). The last size and feather used
 *  are kept for next time. */
const BOKEH_BRUSH_SIZE = 24;
const KEPT = "rapidone.bokehBrush.px";
function kept(): { size: number; feather: number } {
  try {
    const v = JSON.parse(localStorage.getItem(KEPT) ?? "null");
    if (v && typeof v.size === "number" && typeof v.feather === "number") return v;
  } catch {
    /* none kept */
  }
  return { size: BOKEH_BRUSH_SIZE, feather: BRUSH_FEATHER };
}

/**
 * Bokeh's mask refinement brush (Creative): paint over what the depth map got wrong. Keep sharp
 * (cyan) puts what it covers in the focus plane, Blur (orange) sends it to the background, Erase
 * (or Alt held) takes either away. Refine in the panel snaps the strokes to the photo's own edges,
 * so a rough stroke round hair is enough. Works with a mouse, a pen, or one finger on a touch
 * screen (a second finger cancels the stroke, so a pinch to zoom never paints). Esc / Done closes.
 */
export default function BokehBrushOverlay({ image, frame, keepStrokes, blurStrokes, onStroke, onClear, onFeather, blurDepth = 0, onBlurDepth, onDone }: Props) {
  const layer = useRef<HTMLDivElement>(null);
  const bar = useFloatingBar("bokeh-brush");
  // Blur first (Chris, 29 Nov): it's usually blur the depth map missed.
  const [mode, setMode] = useState<BokehBrushMode>("blur");
  const [size, setSize] = useState(() => kept().size);
  const [feather, setFeather] = useState(() => kept().feather);
  // The size on screen as the stroke's radius over the photo's width (what strokes store).
  const sizeFrac = () => {
    const r = photoRect();
    return r && r.width > 0 ? size / 2 / r.width : 0.01;
  };
  useEffect(() => {
    try {
      localStorage.setItem(KEPT, JSON.stringify({ size, feather }));
    } catch {
      /* not kept */
    }
  }, [size, feather]);

  const [show, setShow] = useState(true);
  const [altHeld, setAltHeld] = useState(false);
  const [cursor, setCursor] = useState<Pt | null>(null);
  // The stroke being painted (fractions of the photo), and the pointer painting it.
  const [painting, setPainting] = useState<Pt[] | null>(null);
  const painter = useRef<number | null>(null);
  const [, setTick] = useState(0);
  const using: BokehBrushMode = altHeld ? (mode === "erase" ? "keep" : "erase") : mode;

  // The keys all brushes share (brushKeys.ts): [ ] size, Shift+[ ] feather (the strokes painted
  // already too), Space held pans.
  const featherRef = useRef(onFeather);
  featherRef.current = onFeather;
  useBracketKeys(
    true,
    (larger) => setSize((v) => stepSize(v, larger, BRUSH_PX_MIN, BRUSH_PX_MAX, Math.round)),
    (softer) =>
      setFeather((f) => {
        const v = Math.min(100, Math.max(0, f + (softer ? 10 : -10)));
        if (v !== f) featherRef.current?.(v);
        return v;
      }),
  );
  const spaceHeld = useSpacePan(true, () => painter.current !== null);
  useEffect(() => {
    const on = (e: KeyboardEvent) => setAltHeld(e.altKey);
    window.addEventListener("keydown", on);
    window.addEventListener("keyup", on);
    return () => {
      window.removeEventListener("keydown", on);
      window.removeEventListener("keyup", on);
    };
  }, []);
  // Redrawn when the photo moves or resizes (zoom, pan, window).
  useEffect(() => {
    const again = () => setTick((t) => t + 1);
    window.addEventListener("resize", again);
    const ro = image ? new ResizeObserver(again) : null;
    if (image && ro) ro.observe(image);
    let raf = 0;
    let last = "";
    const watch = () => {
      const r = image?.getBoundingClientRect();
      const key = r ? `${r.left},${r.top},${r.width},${r.height}` : "";
      if (key !== last) {
        last = key;
        again();
      }
      raf = requestAnimationFrame(watch);
    };
    watch();
    return () => {
      window.removeEventListener("resize", again);
      ro?.disconnect();
      cancelAnimationFrame(raf);
    };
  }, [image]);
  // Esc closes (a stroke in progress is dropped first).
  const live = useRef({ onDone });
  live.current = { onDone };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const tgt = e.target as HTMLElement | null;
      if (tgt && (tgt.tagName === "INPUT" || tgt.tagName === "TEXTAREA" || tgt.tagName === "SELECT" || tgt.isContentEditable)) return;
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopImmediatePropagation();
      if (painter.current !== null) {
        painter.current = null;
        setPainting(null);
      } else live.current.onDone();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);
  // Touch: every finger on the screen is counted (on the window, before the viewer's own pinch
  // handling can swallow it). A second finger means a pinch or a pan: the stroke is dropped.
  useEffect(() => {
    const fingers = new Set<number>();
    const down = (e: PointerEvent) => {
      if (e.pointerType !== "touch") return;
      fingers.add(e.pointerId);
      if (fingers.size > 1 && painter.current !== null) {
        painter.current = null;
        setPainting(null);
      }
    };
    const up = (e: PointerEvent) => {
      fingers.delete(e.pointerId);
      // The viewer's pinch may keep the lift from reaching the layer: a stroke whose pointer is gone ends here.
      if (painter.current === e.pointerId && e.type === "pointercancel") {
        painter.current = null;
        setPainting(null);
      }
    };
    window.addEventListener("pointerdown", down, true);
    window.addEventListener("pointerup", up, true);
    window.addEventListener("pointercancel", up, true);
    return () => {
      window.removeEventListener("pointerdown", down, true);
      window.removeEventListener("pointerup", up, true);
      window.removeEventListener("pointercancel", up, true);
    };
  }, []);

  // The whole photo's space in this layer (photoFrame.ts): sized, placed, turned and warped over
  // the picture as shown. The strokes and the ring are drawn in it.
  const photoRect = () => place(image, layer.current, frame);
  const toFraction = (clientX: number, clientY: number): Pt | null => {
    const p = photoRect();
    if (!p || p.width < 1) return null;
    return p.toFraction(clientX, clientY);
  };
  const finish = () => {
    const pts = painting;
    painter.current = null;
    setPainting(null);
    // Stored as the radius over the photo's width (as the mask brush's), from the size on screen now.
    if (pts && pts.length) onStroke(using, { points: pts, size: sizeFrac(), feather, erase: using === "erase" });
  };

  const p = photoRect();
  const pathOf = (pts: Pt[]) =>
    p ? pts.map(([x, y], i) => `${i ? "L" : "M"}${(x * p.width).toFixed(1)},${(y * p.height).toFixed(1)}`).join(" ") + (pts.length === 1 ? " l0.01,0" : "") : "";
  // A list's paint as the engine applies it, roughly: its strokes in order in a mask, paint white and
  // erase black, so a later erase takes paint away and later paint goes back over it.
  // Each stroke drawn as the engine paints it (Chris, 29 Nov): full out to (1 - feather) of its
  // radius, fading to nothing at the radius. A line at the fade's middle, blurred over the fade's
  // width, gives the same soft edge in the tint as in the render.
  const strokeOf = (key: string, pts: Pt[], radius: number, feather: number, erase: boolean, filterBase: string) => {
    if (!p) return null;
    const r = Math.max(0.5, radius * p.width);
    const band = r * Math.min(1, Math.max(0, feather / 100));
    const width = Math.max(1, 2 * (r - band / 2));
    const sigma = band / 4;
    const fid = `${filterBase}-${key}`;
    return (
      <g key={key}>
        {sigma > 0.3 && (
          <filter id={fid} filterUnits="userSpaceOnUse" x="-50%" y="-50%" width="200%" height="200%">
            <feGaussianBlur stdDeviation={sigma} />
          </filter>
        )}
        <path d={pathOf(pts)} stroke={erase ? "black" : "white"} strokeWidth={width} strokeLinecap="round" strokeLinejoin="round" fill="none" filter={sigma > 0.3 ? `url(#${fid})` : undefined} />
      </g>
    );
  };
  const maskOf = (id: string, list: Stroke[], extra: { pts: Pt[]; erase: boolean } | null) =>
    p && (
      <mask id={id} maskUnits="userSpaceOnUse" x="0" y="0" width="100%" height="100%">
        {list.map((s, i) => strokeOf(String(i), s.points as Pt[], s.size, s.feather, !!s.erase, `${id}-f`))}
        {extra && strokeOf("live", extra.pts, sizeFrac(), feather, extra.erase, `${id}-f`)}
      </mask>
    );
  const live2 = painting ? { pts: painting, erase: using === "erase" } : null;
  const keepPaint = keepStrokes.length > 0 || (live2 && using !== "blur");
  const blurPaint = blurStrokes.length > 0 || (live2 && using !== "keep");
  const radiusPx = size / 2;

  return (
    <div
      ref={layer}
      className="remove-layer bokehbrush-layer"
      style={spaceHeld ? { cursor: "grab", pointerEvents: "none" } : { cursor: "none" }}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        const f = toFraction(e.clientX, e.clientY);
        if (!f) return;
        e.stopPropagation();
        (e.target as Element).setPointerCapture?.(e.pointerId);
        painter.current = e.pointerId;
        setPainting([f]);
        setCursor(f);
      }}
      onPointerMove={(e) => {
        const f = toFraction(e.clientX, e.clientY);
        setCursor(f);
        if (!f || painter.current !== e.pointerId) return;
        setPainting((d) => {
          if (!d) return d;
          const [lx, ly] = d[d.length - 1];
          // Points closer than a tenth of the brush add nothing but size to the file.
          return Math.hypot(f[0] - lx, (f[1] - ly) * ((p?.height ?? 1) / (p?.width ?? 1))) < sizeFrac() * 0.1 ? d : [...d, f];
        });
      }}
      onPointerUp={(e) => {
        if (painter.current === e.pointerId) finish();
      }}
      onPointerCancel={(e) => {
        if (painter.current === e.pointerId) {
          painter.current = null;
          setPainting(null);
        }
      }}
      onPointerLeave={(e) => {
        if (e.pointerType !== "touch") setCursor(null);
      }}
      onContextMenu={(e) => {
        e.preventDefault();
        e.stopPropagation();
      }}
    >
      {p && (
        <div className="photo-space" style={p.style}>
        <svg className="patch-svg bokehbrush-svg" width="100%" height="100%" style={{ clipPath: p.clip }}>
          <defs>
            {keepPaint && maskOf("bokehbrush-keep", keepStrokes, live2 && using !== "blur" ? live2 : null)}
            {blurPaint && maskOf("bokehbrush-blur", blurStrokes, live2 && using !== "keep" ? live2 : null)}
          </defs>
          {/* Show mask: in red, as the RAW masks (Chris, 29 Nov), the strokes of the mode picked (both while erasing). */}
          {show && keepPaint && mode !== "blur" && <rect x="0" y="0" width="100%" height="100%" className="bokehbrush-mask" mask="url(#bokehbrush-keep)" />}
          {show && blurPaint && mode !== "keep" && <rect x="0" y="0" width="100%" height="100%" className="bokehbrush-mask" mask="url(#bokehbrush-blur)" />}
          {cursor && !spaceHeld && (
            <circle
              cx={cursor[0] * p.width}
              cy={cursor[1] * p.height}
              r={Math.max(2, radiusPx)}
              className={`bokehbrush-cursor bokehbrush-cursor--${using}`}
            />
          )}
          {cursor && !spaceHeld && feather > 0 && radiusPx * (1 - feather / 100) > 2 && (
            <circle cx={cursor[0] * p.width} cy={cursor[1] * p.height} r={radiusPx * (1 - feather / 100)} className="bokehbrush-cursor bokehbrush-cursor--inner" />
          )}
        </svg>
        </div>
      )}
      <div ref={bar.ref} style={spaceHeld ? { ...bar.style, pointerEvents: "auto" } : bar.style} className="cropbar removebar bokehbrushbar" onPointerDown={(e) => e.stopPropagation()}>
        <BarGrip bar={bar} />
        <span className="cropbar__what">
          <Paintbrush size={13} /> Bokeh brush
        </span>
        <span className="removebar__tools removebar__mode" role="radiogroup" aria-label="Brush">
          <button type="button" role="radio" aria-checked={mode === "keep"} className={mode === "keep" ? "is-on" : undefined} onClick={() => setMode("keep")} title="Keep sharp: paint what should stay in focus">
            <Focus size={13} /> Keep sharp
          </button>
          <button type="button" role="radio" aria-checked={mode === "blur"} className={mode === "blur" ? "is-on" : undefined} onClick={() => setMode("blur")} title="Blur: paint what should melt into the background">
            <Waves size={13} /> Blur
          </button>
          <button type="button" role="radio" aria-checked={mode === "erase"} className={mode === "erase" ? "is-on" : undefined} onClick={() => setMode("erase")} title="Erase: take paint away (or hold Alt while painting)">
            <Eraser size={13} /> Erase
          </button>
        </span>
        <label className="patchbar__feather" title="Brush size ( [ smaller, ] larger )">
          Size
          <HSlider min={BRUSH_PX_MIN} max={BRUSH_PX_MAX} step={1} value={size} reset={BOKEH_BRUSH_SIZE} width={90} onChange={(v) => setSize(Math.round(v))} aria-label="Brush size" />
          <span className="patchbar__value">{size}</span>
        </label>
        <label className="patchbar__feather" title="Brush feather: how soft its edge is ( Shift+[ harder, Shift+] softer )">
          Feather
          <HSlider min={0} max={100} step={1} value={feather} reset={BRUSH_FEATHER} width={90} onChange={(v) => {
              setFeather(v);
              onFeather?.(v);
            }} aria-label="Brush feather" />
          <span className="patchbar__value">{feather}</span>
        </label>
        {/* Depth only moves Blur strokes: shown with the Blur brush only. */}
        {onBlurDepth && mode === "blur" && (
          <label className="patchbar__feather" title="Blur depth: how far back the Blur strokes go. 0 matches the background around the brush; right is further back (more blur), left nearer the sharp zone (less). Changes the strokes already painted.">
            Depth
            <HSlider min={-100} max={100} step={1} value={blurDepth} reset={0} width={90} onChange={(v) => onBlurDepth(Math.round(v))} aria-label="Blur depth" />
            <span className="patchbar__value">{blurDepth > 0 ? `+${blurDepth}` : blurDepth}</span>
          </label>
        )}
        <label className="masklayers__show" title="Show the strokes of the brush picked (Keep sharp or Blur) in red over the photo">
          <input type="checkbox" checked={show} onChange={() => setShow((v) => !v)} />
          Show mask
        </label>
        <button type="button" onClick={onClear} disabled={!keepStrokes.length && !blurStrokes.length} title="Clear every stroke">
          <Trash2 size={13} />
        </button>
        <button type="button" onClick={onDone} title="Done (Esc)">
          Done
        </button>
      </div>
    </div>
  );
}
