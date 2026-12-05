import { useEffect, useRef, useState } from "react";
import { Lasso, Trash2 } from "lucide-react";
import type { Patch } from "../api";
import { BarGrip, useFloatingBar } from "../floatingBar";
import HSlider from "./HSlider";
import { affineAt, apply, invert, place, type PhotoFrame } from "../photoFrame";

type Pt = [number, number];

interface Props {
  /** The displayed photo, as edited (cropped, turned, keystoned). */
  image: HTMLImageElement | null;
  /** How the whole upright photo (where the patches live) lands on it; null: it is the photo. */
  frame?: PhotoFrame | null;
  /** The photo's patches, each with its place in the photo's removals list. */
  patches: { index: number; patch: Patch }[];
  /** Heal or Clone: for new patches, and the switch shows it. */
  mode: Patch["mode"];
  onMode: (mode: Patch["mode"]) => void;
  onAdd: (patch: Patch) => void;
  /** `key`: one undo step for a run of changes with the same key (a Feather drag). */
  onChange: (index: number, patch: Patch, key?: string) => void;
  onDelete: (index: number) => void;
  onDone: () => void;
}

const MIN_POINTS = 3;
/** Clone's edge softness, as a share of the area's size: the engine's own default (patch.rs). */
const CLONE_FEATHER = 0.15;

/**
 * The Patch tool (Photoshop's way): draw round what to fix, then drag it onto clean texture; on
 * letting go it takes what's there. Heal | Clone: Heal takes the texture and keeps the tone and
 * colour from round the area; Clone copies exactly. Every patch stays editable: click its pin to
 * pick it, drag its orange outline (where it copies from) somewhere else, change a Clone's feather,
 * or delete it (Delete); its mode stays as drawn. Esc: drops a picked patch or a drawn outline, else done.
 */
export default function PatchOverlay({ image, frame, patches, mode, onMode, onAdd, onChange, onDelete, onDone }: Props) {
  const layer = useRef<HTMLDivElement>(null);
  const bar = useFloatingBar("patch");
  // The outline being drawn, then (drawn) waiting to be dragged onto its source.
  const [drawn, setDrawn] = useState<Pt[] | null>(null);
  const drawing = useRef(false);
  // A drag: the new outline onto its source, or a picked patch's source moved.
  const [drag, setDrag] = useState<{ from: Pt; now: Pt; what: "new" | number } | null>(null);
  const [picked, setPicked] = useState<number | null>(null);
  // The cursor says what a drag or click does there (as Photoshop's): crosshair to draw, move inside
  // an outline that can be dragged, a hand over a patch to pick, a closed hand while dragging.
  const [cursor, setCursor] = useState<string>("crosshair");
  const [, setTick] = useState(0);
  const pickedPatch = patches.find((p) => p.index === picked)?.patch ?? null;
  // Clone's feather: for new patches, or (moved while one is picked) that patch's, live on the photo
  // as the slider moves, as the masks' Feather does (Chris, 29 Nov); one undo step per drag.
  const [newFeather, setNewFeather] = useState(CLONE_FEATHER);
  const shownMode = pickedPatch?.mode ?? mode;
  const feather = pickedPatch ? (pickedPatch.feather || CLONE_FEATHER) : newFeather;
  const setFeatherLive = (v: number) => {
    if (pickedPatch && picked !== null) onChange(picked, { ...pickedPatch, feather: v }, `patch:${picked}:feather`);
    else setNewFeather(v);
  };

  // Redrawn when the photo moves or resizes (zoom, window).
  useEffect(() => {
    const again = () => setTick((t) => t + 1);
    window.addEventListener("resize", again);
    const ro = image ? new ResizeObserver(again) : null;
    if (image && ro) ro.observe(image);
    return () => {
      window.removeEventListener("resize", again);
      ro?.disconnect();
    };
  }, [image]);
  // A picked patch that's gone (undone, deleted) is no longer picked.
  useEffect(() => {
    if (picked !== null && !patches.some((p) => p.index === picked)) setPicked(null);
  }, [patches, picked]);

  // The whole photo's space in this layer (photoFrame.ts): sized, placed, turned and warped over
  // the picture as shown. The outlines are drawn in it.
  const photoRect = () => place(image, layer.current, frame);
  const toFraction = (clientX: number, clientY: number): Pt | null => photoRect()?.toFraction(clientX, clientY) ?? null;
  const inside = (poly: Pt[], [x, y]: Pt) => {
    let hit = false;
    for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
      const [xi, yi] = poly[i];
      const [xj, yj] = poly[j];
      if (yi > y !== yj > y && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) hit = !hit;
    }
    return hit;
  };
  const moved = (poly: Pt[], [dx, dy]: Pt): Pt[] => poly.map(([x, y]) => [x + dx, y + dy]);
  const centre = (poly: Pt[]): Pt => [poly.reduce((s, p) => s + p[0], 0) / poly.length, poly.reduce((s, p) => s + p[1], 0) / poly.length];

  // Keys: Esc drops what's in hand (then closes), Delete removes the picked patch.
  const live = useRef({ drawn, picked, onDone, onDelete });
  live.current = { drawn, picked, onDone, onDelete };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // Typing in a box: its keys are the box's.
      const tgt = e.target as HTMLElement | null;
      if (tgt && (tgt.tagName === "INPUT" || tgt.tagName === "TEXTAREA" || tgt.tagName === "SELECT" || tgt.isContentEditable)) return;
      const l = live.current;
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopImmediatePropagation();
        if (l.drawn) setDrawn(null);
        else if (l.picked !== null) setPicked(null);
        else l.onDone();
      } else if ((e.key === "Delete" || e.key === "Backspace") && l.picked !== null) {
        e.preventDefault();
        e.stopImmediatePropagation();
        l.onDelete(l.picked);
        setPicked(null);
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);

  const p = photoRect();
  const toPath = (poly: Pt[]) =>
    p ? poly.map(([x, y], i) => `${i ? "L" : "M"}${(x * p.width).toFixed(1)},${(y * p.height).toFixed(1)}`).join(" ") + " Z" : "";
  const dragOffset = (): Pt => (drag ? [drag.now[0] - drag.from[0], drag.now[1] - drag.from[1]] : [0, 0]);
  // While dragging: the area shows what it will take (the picture on screen, shifted by where it
  // copies from, clipped to the area), as Photoshop's Patch does. Exactly the result for Clone; for
  // Heal, its tone match follows when the drag ends and the engine renders it.
  const preview: { area: Pt[]; offset: Pt } | null = !drag
    ? null
    : drag.what === "new"
      ? drawn && { area: drawn, offset: dragOffset() }
      : pickedPatch && { area: pickedPatch.polygon, offset: [pickedPatch.offset[0] + dragOffset()[0], pickedPatch.offset[1] + dragOffset()[1]] };

  return (
    <div
      ref={layer}
      className="remove-layer patch-layer"
      style={{ cursor: drag ? "grabbing" : cursor }}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        const f = toFraction(e.clientX, e.clientY);
        if (!f) return;
        (e.target as Element).setPointerCapture?.(e.pointerId);
        // Inside the drawn outline: drag it onto its source.
        if (drawn && inside(drawn, f)) {
          setDrag({ from: f, now: f, what: "new" });
          return;
        }
        // Inside a picked patch's source outline: move where it copies from.
        if (pickedPatch && picked !== null && inside(moved(pickedPatch.polygon, pickedPatch.offset), f)) {
          setDrag({ from: f, now: f, what: picked });
          return;
        }
        // On a patch (its area): pick it.
        const hit = [...patches].reverse().find((q) => inside(q.patch.polygon, f));
        if (hit && !drawn) {
          setPicked(hit.index);
          return;
        }
        // Else: draw a new outline.
        setPicked(null);
        drawing.current = true;
        setDrawn([f]);
      }}
      onPointerMove={(e) => {
        const f = toFraction(e.clientX, e.clientY);
        if (!f) return;
        if (!drag && !drawing.current) {
          const draggable =
            (drawn && inside(drawn, f)) || (pickedPatch && inside(moved(pickedPatch.polygon, pickedPatch.offset), f));
          const onPatch = !drawn && patches.some((q) => inside(q.patch.polygon, f));
          setCursor(draggable ? "move" : onPatch ? "pointer" : "crosshair");
        }
        if (drag) setDrag({ ...drag, now: f });
        else if (drawing.current) setDrawn((d) => (d ? [...d, f] : [f]));
      }}
      onPointerUp={() => {
        if (drawing.current) {
          drawing.current = false;
          setDrawn((d) => (d && d.length >= MIN_POINTS ? d : null));
          return;
        }
        if (!drag) return;
        const off = dragOffset();
        const far = Math.hypot(off[0], off[1]) > 0.002;
        if (drag.what === "new" && drawn && far) {
          onAdd({ kind: "patch", polygon: drawn, offset: off, mode, ...(mode === "clone" ? { feather: newFeather } : {}) });
          setDrawn(null);
        } else if (typeof drag.what === "number" && pickedPatch && far) {
          onChange(drag.what, { ...pickedPatch, offset: [pickedPatch.offset[0] + off[0], pickedPatch.offset[1] + off[1]] });
        }
        setDrag(null);
      }}
    >
      {p && (
        <div className="photo-space" style={p.style}>
        <svg className="patch-svg" width="100%" height="100%">
          {preview && image && (
            <>
              <defs>
                <clipPath id="patch-preview-clip">
                  <path d={toPath(preview.area)} />
                </clipPath>
              </defs>
              {(() => {
                // The picture as shown (cropped, turned), placed back onto the whole photo, shifted by
                // where it copies from. A keystone isn't a flat turn, so it's placed as the warp is
                // round the area's middle: exact without one, very close with one (the render after
                // the drag is exact either way).
                const src = image.currentSrc || image.src;
                // The shown picture's point the area's middle copies from, and the warp round it.
                const [cx, cy] = centre(preview.area);
                const s0 = apply(invert(p.shownToSpace), (cx + preview.offset[0]) * p.width, (cy + preview.offset[1]) * p.height);
                const [aa, ab, ac, ad, ae, af] = affineAt(p.shownToSpace, s0[0], s0[1]);
                // Drawn at its own pixel size (not a 1 x 1 box scaled up, which a web view may draw blurred).
                const [nw, nh] = [image.naturalWidth || 1, image.naturalHeight || 1];
                const a = [aa / nw, ab / nw, ac / nh, ad / nh, ae, af];
                // The clip on the group (its own space is the photo's); the picture inside it placed and shifted.
                return (
                  <g clipPath="url(#patch-preview-clip)">
                    <image
                      href={src}
                      x={0}
                      y={0}
                      width={nw}
                      height={nh}
                      preserveAspectRatio="none"
                      transform={`translate(${(-preview.offset[0] * p.width).toFixed(2)} ${(-preview.offset[1] * p.height).toFixed(2)}) matrix(${a.map((v) => +v.toFixed(8)).join(" ")})`}
                    />
                  </g>
                );
              })()}
            </>
          )}
          {/* Each patch: its pin; picked, also its area and its source (orange). Unpicked, the outline is
              hidden, so the photo stays clear and only the pins show. */}
          {patches.map(({ index, patch }) => {
            const on = index === picked;
            const offset: Pt = on && drag && drag.what === index ? [patch.offset[0] + dragOffset()[0], patch.offset[1] + dragOffset()[1]] : patch.offset;
            const [cx, cy] = centre(patch.polygon);
            return (
              <g key={index}>
                {on && <path d={toPath(patch.polygon)} className="patch-area patch-area--on" />}
                {on && <path d={toPath(moved(patch.polygon, offset))} className="patch-source" />}
                <circle cx={cx * p.width} cy={cy * p.height} r={on ? 6 : 4.5} className={`patch-pin${on ? " patch-pin--on" : ""}`} />
              </g>
            );
          })}
          {drawn && <path d={toPath(drawn)} className="patch-area patch-area--on" />}
          {drawn && drag?.what === "new" && <path d={toPath(moved(drawn, dragOffset()))} className="patch-source" />}
        </svg>
        </div>
      )}
      <div ref={bar.ref} style={bar.style} className="cropbar removebar" onPointerDown={(e) => e.stopPropagation()}>
        <BarGrip bar={bar} />
        <span className="cropbar__what">
          <Lasso size={13} /> Patch
        </span>
        <span className="removebar__tools removebar__mode" title="Heal: the texture, with the tone and colour from round the area. Clone: an exact copy">
          {(["heal", "clone"] as const).map((m) => (
            <button
              key={m}
              type="button"
              className={(pickedPatch?.mode ?? mode) === m ? "is-on" : undefined}
              // A patch keeps the mode it was drawn with: picked, the switch shows it and can't change it.
              disabled={pickedPatch !== null}
              title={pickedPatch ? "A patch keeps the mode it was drawn with: draw a new one for the other" : undefined}
              onClick={() => onMode(m)}
            >
              {m === "heal" ? "Heal" : "Clone"}
            </button>
          ))}
        </span>
        {shownMode === "clone" && (
          <label className="patchbar__feather" title="How soft the clone's edge is (a share of the patch's size)">
            Feather
            <HSlider
              min={0.005}
              max={0.3}
              step={0.005}
              value={feather}
              reset={CLONE_FEATHER}
              width={90}
              aria-label="Feather"
              onChange={setFeatherLive}
            />
            <span className="patchbar__value">{Math.round(feather * 100)}%</span>
          </label>
        )}
        <span className="removebar__note">
          {drawn
            ? "Drag the outline onto clean texture"
            : pickedPatch
              ? "Drag the orange outline to copy from somewhere else · Delete removes it"
              : "Draw round what to fix"}
        </span>
        {pickedPatch && picked !== null && (
          <button
            type="button"
            onClick={() => {
              onDelete(picked);
              setPicked(null);
            }}
            title="Delete this patch (Delete)"
          >
            <Trash2 size={13} />
          </button>
        )}
        <button type="button" onClick={onDone} title="Done (Esc)">
          Done
        </button>
      </div>
    </div>
  );
}
