import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { themeColour } from "../theme";
import { Brush, Eraser, Loader2, RefreshCw, SquareDashed, X } from "lucide-react";
import { cancelGpuRemoverDownload, getGpuRemoverDownload, startGpuRemoverDownload, subscribeGpuRemoverDownload, type Outline, type RemovalMode, type RemovalModes } from "../api";
import { BarGrip, useFloatingBar } from "../floatingBar";
import { IS_MAC } from "../macKeys";
import { BRUSH_PX_MAX, BRUSH_PX_MIN, stepSize, useSpacePan } from "../brushKeys";
import HSlider from "./HSlider";
import { place, type PhotoFrame } from "../photoFrame";

type Area = [number, number, number, number];

interface Props {
  /** The displayed photo, as edited (cropped, turned, keystoned). */
  image: HTMLImageElement | null;
  /** How the whole upright photo (where every mark lives) lands on it; null: it is the photo. */
  frame?: PhotoFrame | null;
  /** A removal or search is running. */
  busy: boolean;
  /** Removals on this photo so far. */
  count: number;
  /** SAM 3 is set up: Ctrl+E finds objects by words and shows them first. */
  canFind: boolean;
  /** Remove what's in `area` (fractions of the photo); `what` names it, or ""; `outline` is SAM 3's shape. */
  onRemove: (area: Area, what: string, outline?: string) => void;
  /** Remove several found objects, one after another. */
  onRemoveAll: (found: Outline[], what: string) => void;
  /** Brush: remove the painted shape (a white-on-black PNG data URL of the whole photo). */
  onRemovePainted: (painted: string, what: string) => void;
  /** SAM 3: the objects matching `words`, or (with `area`, no words) the object in that box. */
  onFind: (words: string, area?: Area) => Promise<Outline[]>;
  onClearAll: () => void;
  /** The removers installed and which is in use (the switch shows when more than one is). */
  modes?: RemovalModes | null;
  onMode?: (mode: RemovalMode) => void;
  /** Try again: the last removal, the model's next version in its place. */
  onRetry?: () => void;
  onDone: () => void;
  /** Start with the whole photo selected (Ctrl+E): say what to remove, Enter. */
  startWhole?: boolean;
  /** This photo's removals (not patches), in the order made: a pin on each undoes just that one. */
  removed?: { file: string; area: Area }[];
  onUndoOne?: (file: string) => void;
}

const MIN_PX = 6; // a smaller drag is a click, not a box
/** What GPU (Smarter) needs. On a Mac it runs on the shared memory (fp16 model, about 9 GB in use). */
const GPU_NEEDS = IS_MAC
  ? "On a Mac it uses about 9 GB of memory and takes up to a minute (less on newer Macs)"
  : "Needs at least 8 GB of graphics memory; 12 GB or more for full detail";

/** A brush stroke: points as fractions of the photo, radius as a fraction of its width. */
interface Stroke {
  r: number;
  pts: { x: number; y: number }[];
}

/** Draws strokes onto a canvas the photo's size (w x h), in `colour`. */
/** Bytes as "1.2 GB", for the GPU (Smarter) download's progress. */
function gbOf(bytes: number): string {
  return `${(bytes / 1e9).toFixed(1)} GB`;
}

function paint(ctx: CanvasRenderingContext2D, strokes: Stroke[], w: number, h: number, colour: string) {
  ctx.strokeStyle = colour;
  ctx.fillStyle = colour;
  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  for (const s of strokes) {
    const r = s.r * w;
    ctx.lineWidth = r * 2;
    if (s.pts.length === 1) {
      ctx.beginPath();
      ctx.arc(s.pts[0].x * w, s.pts[0].y * h, r, 0, Math.PI * 2);
      ctx.fill();
      continue;
    }
    ctx.beginPath();
    s.pts.forEach((p, i) => (i === 0 ? ctx.moveTo(p.x * w, p.y * h) : ctx.lineTo(p.x * w, p.y * h)));
    ctx.stroke();
  }
}

/**
 * The Remove tool.
 * - Drag a box round an object (loosely is fine) and press Enter; a word
 *   ("sign") is optional. With SAM 3, the object in the box is outlined as
 *   soon as the box is drawn (Enter removes it; Esc to type a word or
 *   redraw); if SAM 3 finds nothing the whole box is removed.
 * - Ctrl+E: type what to remove and press Enter. With SAM 3 every match is
 *   outlined first: Tab picks the next, Enter removes the picked one,
 *   Shift+Enter removes them all. Without SAM 3 (or if it finds nothing),
 *   Klein looks for it in the whole photo.
 * The photo shows as edited; the marks are drawn through `frame` (photoFrame.ts). Esc: back / done.
 */
export default function RemoveOverlay({ image, frame, busy, count, canFind, onRemove, onRemoveAll, onRemovePainted, onFind, onClearAll, onRetry, onDone, modes, onMode, startWhole = false, removed, onUndoOne }: Props) {
  const download = useSyncExternalStore(subscribeGpuRemoverDownload, getGpuRemoverDownload);
  const bar = useFloatingBar("remove");
  const layer = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const [box, setBox] = useState<Area | null>(startWhole ? [0, 0, 1, 1] : null);
  const whole = box !== null && box[0] <= 0 && box[1] <= 0 && box[2] >= 1 && box[3] >= 1;
  const [what, setWhat] = useState("");
  // GPU (Smarter) takes no words at all (Chris, 29 Nov): it removes exactly what's marked, with its
  // own fixed instruction, so the words box isn't shown and nothing typed earlier is used.
  const gpu = modes?.mode === "medium";
  const said = gpu ? "" : what.trim();
  const [finding, setFinding] = useState(false);
  const [matches, setMatches] = useState<Outline[] | null>(null);
  const [picked, setPicked] = useState(0);
  const [note, setNote] = useState<string | null>(null);
  const drag = useRef<{ x: number; y: number } | null>(null);
  // Brush: paint over the object instead of a box. [ and ] change its size.
  const [tool, setTool] = useState<"box" | "brush">("box");
  const [strokes, setStrokes] = useState<Stroke[]>([]);
  const [brushPx, setBrushPx] = useState(24);
  // Where the pointer is over the layer (px), for the brush's outline: its size as it paints.
  const [cursor, setCursor] = useState<{ x: number; y: number } | null>(null);
  const painting = useRef(false);
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    if (startWhole) input.current?.focus();
  }, [startWhole]);
  // "Remove by words" (Ctrl+E, the whole photo selected) isn't offered on GPU (Smarter).
  useEffect(() => {
    if (gpu && whole) setBox(null);
  }, [gpu, whole]);

  // The whole photo's space in this layer (photoFrame.ts): its size in pixels, placed (and turned,
  // warped) over the picture as shown.
  const photoRect = () => place(image, layer.current, frame);

  const toFraction = (clientX: number, clientY: number) => {
    const f = photoRect()?.toFraction(clientX, clientY);
    if (!f) return null;
    return { x: Math.min(1, Math.max(0, f[0])), y: Math.min(1, Math.max(0, f[1])) };
  };

  const reset = () => {
    setBox(null);
    setWhat("");
    setMatches(null);
    setNote(null);
    setStrokes([]);
  };

  // The brush strokes on screen.
  useEffect(() => {
    const c = canvas.current;
    const r = photoRect();
    if (!c || !r) return;
    c.width = Math.round(r.width);
    c.height = Math.round(r.height);
    const ctx = c.getContext("2d");
    if (!ctx) return;
    ctx.clearRect(0, 0, c.width, c.height);
    paint(ctx, strokes, c.width, c.height, themeColour("accent", 0.45));
  });

  const submitPainted = () => {
    if (!strokes.length || busy || !image) return;
    // The mask at the preview's own resolution (the whole photo at the picture's scale): white where painted.
    const [w, h] = photoRect()?.natural ?? [image.naturalWidth || 2400, image.naturalHeight || 1600];
    const off = document.createElement("canvas");
    off.width = w;
    off.height = h;
    const ctx = off.getContext("2d");
    if (!ctx) return;
    ctx.fillStyle = "#000";
    ctx.fillRect(0, 0, w, h);
    paint(ctx, strokes, w, h, "#fff");
    onRemovePainted(off.toDataURL("image/png"), said);
    reset();
  };

  const removePicked = (all: boolean) => {
    if (!matches?.length || busy) return;
    const words = said;
    if (all) {
      onRemoveAll(matches, words);
      reset();
      return;
    }
    const m = matches[picked];
    onRemove(m.area, words, m.outline);
    const rest = matches.filter((_, i) => i !== picked);
    if (rest.length) {
      setMatches(rest);
      setPicked(0);
    } else {
      reset();
    }
  };

  // SAM 3's outline of what's in a newly drawn box (the newest box wins).
  const outlineSeq = useRef(0);
  const outlineBox = async (b: Area) => {
    const seq = ++outlineSeq.current;
    setFinding(true);
    setNote(null);
    try {
      const found = (await onFind("", b)).slice(0, 1);
      if (seq !== outlineSeq.current) return;
      if (found.length) {
        setMatches(found);
        setPicked(0);
      } else {
        setNote("Nothing outlined in the box: Enter removes the whole box");
      }
    } catch (e) {
      if (seq === outlineSeq.current) setNote(`Couldn't outline: ${e}`);
    } finally {
      if (seq === outlineSeq.current) setFinding(false);
    }
  };

  const submit = async (all = false) => {
    if (busy || finding) return;
    if (tool === "brush") {
      submitPainted();
      return;
    }
    if (matches) {
      removePicked(all);
      return;
    }
    if (!box) return;
    const words = said;
    // The whole photo needs words to find the object by.
    if (whole && !words) {
      input.current?.focus();
      return;
    }
    // Box, no words: show SAM 3's outline of the object in it first.
    const inBox = !whole && !words;
    if ((whole || inBox) && canFind) {
      setFinding(true);
      setNote(null);
      try {
        const found = inBox ? (await onFind("", box)).slice(0, 1) : await onFind(words);
        if (found.length) {
          setMatches(found);
          setPicked(0);
          return;
        }
        setNote(inBox ? "Nothing outlined in the box; removing the whole box…" : `No "${words}" outlined; looking for it in the whole photo instead…`);
      } catch (e) {
        setNote(`Couldn't search: ${e}`);
        return;
      } finally {
        setFinding(false);
      }
    }
    onRemove(box, words);
    reset();
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // Typing in a box (its words box, or any other): it handles its own keys.
      const tgt = e.target as HTMLElement | null;
      if (e.target === input.current || (tgt && (tgt.tagName === "INPUT" || tgt.tagName === "TEXTAREA" || tgt.tagName === "SELECT" || tgt.isContentEditable))) return;
      if ((e.key === "[" || e.key === "]") && tool === "brush") {
        e.preventDefault();
        setBrushPx((s) => stepSize(s, e.key === "]", BRUSH_PX_MIN, BRUSH_PX_MAX, Math.round));
        return;
      }
      // B (or Ctrl+B): box or brush. Erase takes B first while it's open, so it doesn't reach the
      // Blacks slider's key.
      if (e.code === "KeyB" && !e.altKey && !e.shiftKey) {
        e.preventDefault();
        e.stopPropagation();
        setTool((t) => (t === "box" ? "brush" : "box"));
        reset();
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        if (strokes.length) setStrokes([]);
        else if (matches) setMatches(null);
        else if (box) setBox(null);
        else onDone();
      } else if (e.key === "Enter" && (box || matches || strokes.length)) {
        e.preventDefault();
        void submit(e.shiftKey);
      } else if (e.key === "Tab" && matches?.length) {
        e.preventDefault();
        e.stopPropagation();
        setPicked((i) => (i + (e.shiftKey ? matches.length - 1 : 1)) % matches.length);
      }
    };
    // Capture: ahead of the app's own keys (Tab here steps through what was found).
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  });

  const p = photoRect();
  // A box on the photo, in the photo space's pixels.
  const at = (a: Area) => (p ? { left: a[0] * p.width, top: a[1] * p.height, width: (a[2] - a[0]) * p.width, height: (a[3] - a[1]) * p.height } : undefined);
  const shown = box && !matches ? at(box) : undefined;
  const working = busy || finding;
  // Space held: the brush steps aside so a drag pans the zoomed photo (CLAUDE.md, "Brushes").
  const spaceHeld = useSpacePan(tool === "brush", () => painting.current);

  return (
    <div
      ref={layer}
      className="remove-layer"
      // The brush shows its own ring instead of the crosshair.
      style={tool === "brush" ? (spaceHeld ? { cursor: "grab", pointerEvents: "none" } : { cursor: "none" }) : undefined}
      onPointerDown={(e) => {
        if (working || e.button !== 0) return;
        const f = toFraction(e.clientX, e.clientY);
        if (!f) return;
        if (tool === "brush") {
          const r = photoRect();
          if (!r) return;
          (e.target as Element).setPointerCapture(e.pointerId);
          painting.current = true;
          setStrokes((s) => [...s, { r: brushPx / 2 / r.width, pts: [f] }]);
          return;
        }
        // A click on a found object picks it.
        if (matches) {
          const hit = matches.findIndex((m) => f.x >= m.area[0] && f.x <= m.area[2] && f.y >= m.area[1] && f.y <= m.area[3]);
          if (hit >= 0) {
            setPicked(hit);
            return;
          }
          setMatches(null);
        }
        (e.target as Element).setPointerCapture(e.pointerId);
        drag.current = { x: f.x, y: f.y };
        setBox(null);
      }}
      onPointerMove={(e) => {
        if (tool === "brush") {
          const l = layer.current?.getBoundingClientRect();
          if (l) setCursor({ x: e.clientX - l.left, y: e.clientY - l.top });
        }
        if (painting.current) {
          const f = toFraction(e.clientX, e.clientY);
          if (f) setStrokes((s) => [...s.slice(0, -1), { ...s[s.length - 1], pts: [...s[s.length - 1].pts, f] }]);
          return;
        }
        const start = drag.current;
        if (!start) return;
        const f = toFraction(e.clientX, e.clientY);
        if (!f) return;
        setBox([Math.min(start.x, f.x), Math.min(start.y, f.y), Math.max(start.x, f.x), Math.max(start.y, f.y)]);
      }}
      onPointerLeave={() => setCursor(null)}
      // The wheel resizes the brush (up: bigger), in proportion, so a touchpad's small steps are smooth.
      onWheel={(e) => {
        if (tool !== "brush" || working) return;
        const dy = e.deltaMode === 1 ? e.deltaY * 33 : e.deltaY;
        if (dy === 0) return;
        // About 8% a mouse notch, and at least a pixel, so a small brush still changes.
        setBrushPx((s) => {
          let next = Math.round(s * Math.exp(-dy * 0.0008));
          if (next === s) next = s + (dy < 0 ? 1 : -1);
          return Math.min(300, Math.max(4, next));
        });
      }}
      onPointerUp={() => {
        if (painting.current) {
          painting.current = false;
          setTimeout(() => input.current?.focus(), 0);
          return;
        }
        if (!drag.current) return;
        drag.current = null;
        const r = photoRect();
        const b = box;
        const big = Boolean(b && r && (b[2] - b[0]) * r.width >= MIN_PX && (b[3] - b[1]) * r.height >= MIN_PX);
        setBox(big ? b : null);
        // Outlined at once (no words needed); Esc drops it to type a word.
        if (big && b && canFind && !busy) void outlineBox(b);
        // Ready to type what it is, or press Enter.
        setTimeout(() => input.current?.focus(), 0);
      }}
    >
      {p && (
        <div className="photo-space" style={p.style}>
      {matches &&
        matches.map((m, i) => (
          <div key={m.outline}>
            <img
              className={`remove-outline${i === picked ? " remove-outline--picked" : ""}`}
              src={m.overlay}
              alt=""
              draggable={false}
              style={{ left: 0, top: 0, width: p.width, height: p.height, clipPath: p.clip }}
            />
            {i === picked && <div className={`remove-box remove-box--found${busy ? " remove-box--busy" : ""}`} style={at(m.area)} />}
          </div>
        ))}
      {shown && <div className={`remove-box${whole ? " remove-box--whole" : ""}${working ? " remove-box--busy" : ""}`} style={shown} />}
      {tool === "brush" && (
        <canvas
          ref={canvas}
          className="remove-paint"
          style={{ left: 0, top: 0, width: p.width, height: p.height, clipPath: p.clip }}
        />
      )}
        </div>
      )}
      {/* A pin on each removal, numbered in the order made: click to undo just that one (Chris, 21
          Nov). Hidden while a box is drawn or a removal runs. */}
      {onUndoOne &&
        !box &&
        !working &&
        removed?.map((r, i) => {
          if (!p) return null;
          // Upright on screen, at the middle of what was removed.
          const [px, py] = p.toLayer((r.area[0] + r.area[2]) / 2, (r.area[1] + r.area[3]) / 2);
          return (
            <button
              key={r.file}
              type="button"
              className="removepin"
              style={{ left: px, top: py }}
              title={`Removal ${i + 1}: click to undo it`}
              onPointerDown={(e) => e.stopPropagation()}
              onClick={(e) => {
                e.stopPropagation();
                onUndoOne(r.file);
              }}
            >
              <span className="removepin__n">{i + 1}</span>
              <X className="removepin__x" size={16} strokeWidth={2.8} aria-hidden="true" />
            </button>
          );
        })}
      {tool === "brush" && cursor && !working && !spaceHeld && (
        // As the mask brush's (Layers): a thin cyan ring the brush's size.
        <svg className="remove-brush-cursor gradient-cursor" width="100%" height="100%">
          <circle cx={cursor.x} cy={cursor.y} r={brushPx / 2} />
        </svg>
      )}
      <div ref={bar.ref} style={{ ...bar.style, pointerEvents: "auto" }} className="cropbar removebar" onPointerDown={(e) => e.stopPropagation()}>
        <BarGrip bar={bar} />
        <span className="cropbar__what">
          <Eraser size={13} /> Remove
        </span>
        {modes && onMode && (modes.lite || modes.medium) && (
          // CPU | GPU (Smarter) (Chris, 21 Nov): CPU is Lite (LaMa, any computer), GPU (Smarter) is
          // FLUX.2 Klein 4B + a removal LoRA on the graphics card (gpumax.rs; RORem when that isn't
          // installed). The hover text gives the graphics memory needed. A lit slider glides between them.
          <span className="removeswitch" role="radiogroup" aria-label="Remover">
            <span
              className="removeswitch__slider"
              style={{ transform: modes.mode === "medium" ? "translateX(100%)" : undefined }}
              aria-hidden="true"
            />
            {(
              [
                [
                  "lite",
                  modes.lite,
                  "CPU",
                  modes.lite
                    ? "CPU: works on any computer, no graphics card needed. Continues the surroundings; best on grass, foliage and plain backgrounds"
                    : "CPU: LaMa isn't installed on this computer",
                ],
                [
                  "medium",
                  true,
                  "GPU (Smarter)",
                  modes.medium
                    ? `GPU (Smarter): understands the scene and rebuilds what was behind (walls, railings, people's shadows). ${GPU_NEEDS}`
                    : download.running
                      ? download.checking
                        ? "Checking the download. Click to stop (it carries on from here next time)"
                        : `Downloading the GPU (Smarter) remover (${gbOf(download.done)} of ${gbOf(download.total)}). Click to stop (it carries on from here next time)`
                      : download.error
                        ? `The GPU (Smarter) remover's download stopped: ${download.error} Click to try again`
                        : download.paused
                          ? `The GPU (Smarter) remover's download is paused at ${gbOf(download.done)} of ${gbOf(download.total)}. Click to carry on`
                          : `GPU (Smarter): download the remover (about ${IS_MAC ? "7.9" : "4.4"} GB, once) to remove on the graphics card. ${GPU_NEEDS}`,
                ],
              ] as const
            ).map(([id, ok, label, tip]) => {
              const fetching = id === "medium" && !modes.medium && download.running;
              // While GPU (Smarter) holds the graphics card, the CPU side reads GPU OFF in red:
              // clicking it frees the card and goes back to CPU (Chris, 21 Nov).
              const gpuOff = id === "lite" && !!modes.gpuLoaded;
              const pct = download.total > 0 ? Math.floor((100 * download.done) / download.total) : 0;
              return (
                <button
                  key={id}
                  type="button"
                  role="radio"
                  aria-checked={modes.mode === id}
                  className={`removeswitch__option${modes.mode === id && !gpuOff ? " removeswitch__option--on" : ""}${fetching ? " removeswitch__option--fetching" : ""}${gpuOff ? " removeswitch__option--gpuoff" : ""}`}
                  style={fetching ? ({ "--fill": `${pct}%` } as React.CSSProperties) : undefined}
                  title={gpuOff ? "GPU OFF: free the graphics card (GPU (Smarter) unloads) and go back to CPU" : tip}
                  disabled={working || !ok}
                  onClick={(e) => {
                    if (e.detail > 0) e.currentTarget.blur();
                    if (id === "medium" && !modes.medium) {
                      if (download.running) void cancelGpuRemoverDownload();
                      else
                        void startGpuRemoverDownload().then((done) => {
                          if (done) onMode("medium");
                        });
                      return;
                    }
                    if (modes.mode === id && !gpuOff) return;
                    onMode(id);
                    reset();
                  }}
                >
                  {fetching ? (download.checking ? "Checking…" : `${pct}%`) : gpuOff ? "GPU OFF" : id === "medium" && !modes.medium && download.paused ? `Paused ${pct}%` : label}
                </button>
              );
            })}
          </span>
        )}
        {modes && !modes.medium && download.error && !download.running && (
          // A failed download says why where it can be seen, not only on hover.
          <span className="removebar__dlerror" role="alert" title={download.error}>
            Download stopped: {download.error}
          </span>
        )}
        <span className="removebar__tools" title="B: switch between box and brush">
          <button type="button" className={tool === "box" ? "is-on" : undefined} onClick={() => { setTool("box"); reset(); }} title="Box: drag round an object">
            <SquareDashed size={13} />
          </button>
          <button type="button" className={tool === "brush" ? "is-on" : undefined} onClick={() => { setTool("brush"); reset(); }} title="Brush: paint over the object (scroll wheel, or [ and ], for size)">
            <Brush size={13} />
          </button>
        </span>
        {tool === "brush" && (
          <label className="patchbar__feather" title="Brush size, in screen pixels (the scroll wheel and [ ] change it too)">
            Size
            <HSlider min={BRUSH_PX_MIN} max={BRUSH_PX_MAX} step={1} value={brushPx} reset={24} width={110} aria-label="Brush size" onChange={(v) => setBrushPx(Math.round(v))} />
            <span className="patchbar__value">{brushPx}</span>
          </label>
        )}
        {working ? (
          <span className="removebar__busy">
            <Loader2 size={13} className="spin" /> {finding ? "Finding it…" : whole ? "Finding and removing it…" : "Removing…"} (the first one loads the models)
          </span>
        ) : matches ? (
          <>
            <span className="removebar__found">
              {!said
                ? "Outlined: Enter removes it, Esc to redraw"
                : matches.length === 1
                  ? `1 "${said}" found`
                  : `${picked + 1} of ${matches.length} "${said}" found`}
            </span>
            {matches.length > 1 && <span className="removebar__keys">Tab: next</span>}
            <button type="button" className="is-primary" onClick={() => removePicked(false)} title="Remove the outlined one (Enter)">
              Remove
            </button>
            {matches.length > 1 && (
              <button type="button" onClick={() => removePicked(true)} title="Remove every one found (Shift+Enter)">
                Remove all {matches.length}
              </button>
            )}
          </>
        ) : (
          <>
            {gpu ? (
              <span className="removebar__found">
                {tool === "brush" ? (strokes.length ? "Enter to remove" : `Paint over what to remove ([ ] size: ${brushPx} px)`) : box ? "Enter to remove" : "Drag a box round what to remove"}
              </span>
            ) : (
            <input
              ref={input}
              type="text"
              value={what}
              placeholder={
                tool === "brush"
                  ? strokes.length
                    ? "Enter to remove (words optional)"
                    : `Paint over what to remove ([ ] size: ${brushPx} px)`
                  : whole
                    ? "What to remove? e.g. sign, lamp post"
                    : box
                      ? canFind
                        ? "What is it? (optional)"
                        : "What is it? One word helps, e.g. sign"
                      : "Type what to remove, or drag a box round it"
              }
              disabled={tool === "brush" && !strokes.length}
              // Typing with no box drawn: look for it in the whole photo (as Ctrl+E).
              onFocus={() => {
                if (tool === "box" && !box) setBox([0, 0, 1, 1]);
              }}
              onChange={(e) => setWhat(e.currentTarget.value)}
              onKeyDown={(e) => {
                e.stopPropagation();
                if (e.key === "Enter") void submit(e.shiftKey);
                // Esc: out of the box too, so the tool's keys (B, [ ]) work again.
                if (e.key === "Escape") {
                  setBox(null);
                  e.currentTarget.blur();
                }
              }}
            />
            )}
            <button
              type="button"
              className="is-primary"
              disabled={tool === "brush" ? !strokes.length : !box || (whole && !said)}
              onClick={() => void submit()}
              title={whole && canFind ? "Find it (Enter)" : "Remove it (Enter)"}
            >
              {whole && canFind ? "Find" : "Remove"}
            </button>
          </>
        )}
        {note && !working && <span className="removebar__note">{note}</span>}
        {onRetry && !working && !matches && (
          <button type="button" onClick={onRetry} title="Didn't come out right? Replace the last removal with a different version">
            <RefreshCw size={13} /> Try again
          </button>
        )}
        {count > 0 && !working && (
          <button type="button" onClick={onClearAll} title="Put back everything removed from this photo">
            Undo all ({count})
          </button>
        )}
        <button type="button" onClick={onDone} title="Done (Esc)">
          Done
        </button>
      </div>
    </div>
  );
}
