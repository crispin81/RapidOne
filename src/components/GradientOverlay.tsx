import { lazy, Suspense, useEffect, useMemo, useRef, useState, useLayoutEffect } from "react";
import { BoxSelect, Cloud, Contrast, Cuboid, Eye, EyeOff, Minus, Mountain, Paintbrush, Palette, PersonStanding, Pipette, Plus, SunMedium, Trash2, UserRound, X } from "lucide-react";
import { LinearGradientIcon, RadialGradientIcon } from "./GradientIcons";
import { BRUSH_PX_MAX, BRUSH_PX_MIN, BRUSH_SIZE_PX, stepSize, useBracketKeys, useSpacePan } from "../brushKeys";
import HSlider from "./HSlider";
import { BarGrip, useFloatingBar } from "../floatingBar";
import DepthQualityPick from "./DepthQualityPick";
import "../picker.css";
import { listen } from "@tauri-apps/api/event";
import { BRUSH_FEATHER, COLOUR_RANGE, DEPTH_FADE, DEPTH_FAR, DEPTH_NEAR, hasSubject, isRange, LUM_DARK, LUM_BRIGHT, LUM_FADE, newGradient, PEOPLE_PARTS, SUBJECT_FEATHER, type Gradient, type GradientKind, type MaskPart, type Stroke } from "../gradients";
import type { DepthAt, SceneInfo } from "../api";
import { place, type PhotoFrame } from "../photoFrame";
import { ROTATE_CURSORS } from "./CropOverlay";

/** The Depth Scope, in its own chunk: it's only fetched the first time the 3D button is used. */
const DepthScope = lazy(() => import("./DepthScope"));

interface Props {
  /** The displayed photo (uncropped, upright, no keystone while open). */
  image: HTMLImageElement | null;
  /** How the whole upright photo (where the masks live) lands on it, as edited; null: it is the photo. */
  frame?: PhotoFrame | null;
  /** The open photo's path, for the Depth Scope's scene geometry (nothing else uses it). */
  path?: string;
  gradients: Gradient[];
  /** `key` names the change for undo (a drag or a slider counts once). */
  onChange: (gradients: Gradient[], key: string | null) => void;
  /** A mask (any kind, combined or not) as a red overlay over the photo, for the picked mask. */
  maskOverlay?: (mask: Gradient, long?: number) => Promise<string | null>;
  /** The photo's depth as a picture (warm near, cool far), for a depth mask; null without one. */
  depthOverlay?: (mask: Gradient) => Promise<string | null>;
  /** The photo's depth at a fraction of the photo (0..1, 1 = nearest, and the metres it stands
   *  for): the depth bar's Pick. */
  depthAt?: (x: number, y: number) => Promise<DepthAt>;
  /** The photo's colour at a fraction of the photo, as the luminosity and colour masks read it
   *  (OKLab: lightness 0..1, a, b): their Pick. */
  rangeAt?: (x: number, y: number) => Promise<[number, number, number]>;
  /** The object painted round or over (`strokes`), found on the photo: a PNG (base64) over the
   *  whole photo, null if nothing's there. Rejects with a reason (the finder not installed). */
  objectMask?: (strokes: Stroke[]) => Promise<string | null>;
  /** People parts (PEOPLE_PARTS ids) found on the photo: a PNG (base64) over the whole photo. */
  partsMask?: (parts: string[], people?: number[]) => Promise<string | null>;
  /** The people on the photo one by one, left to right: each one's head box (fractions of the
   *  photo), for Person 1, 2, ... on a People or Parts mask. */
  peopleOn?: () => Promise<[number, number, number, number][]>;
  /** The subject of just the people `people` (indices into `peopleOn`): a PNG (base64). */
  peopleSubject?: (people: number[]) => Promise<string | null>;
  /** The photo's camera and distance facts, for the depth bar's metre labels; null without the
   *  scene geometry (Depth Anything's fallback has no metres). */
  sceneInfo?: () => Promise<SceneInfo | null>;
  /** Which mask is picked (-1: none), told to the app: the bottom panel's sliders act on it. */
  onPicked?: (index: number) => void;
  /** Show the picked mask in red (the bottom panel's tick box). */
  showMask: boolean;
  /** Show mask on / off (its switch in the layers panel's header). */
  onShowMask?: () => void;
  /** Where a mask's pin goes: the point deepest inside it (fractions of the photo), null when the
   *  mask is nowhere over half. */
  maskPin?: (mask: Gradient) => Promise<[number, number] | null>;
  /** Close the Masks tool: a click off the photo, or on it with nothing picked (Chris, 8 Dec). */
  onClose?: () => void;
}

/** The masks whose pin goes inside what they mask (Chris, 8 Dec), not in a corner or on a stroke. */
const INSIDE_PIN_KINDS: ReadonlySet<GradientKind> = new Set<GradientKind>(["subject", "depth", "luminosity", "colour", "sky", "parts", "object"]);

/** A short fingerprint of a mask (a frozen picture can be megabytes), to know when its pin is stale. */
function maskKey(g: Gradient): string {
  const s = JSON.stringify(g);
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619);
  return `${s.length}:${(h >>> 0).toString(36)}`;
}


type Pt = { x: number; y: number };
/** What a drag moves: a new gradient, a whole one, or one of its handles. */
type Drag =
  | { what: "new"; start: Pt }
  // A part of the picked mask: painted, or drawn (linear: to its far end; radial: its corner).
  | { what: "paint-part"; part: number; stroke: Stroke }
  | { what: "new-part"; start: Pt }
  | { what: "draw-part"; part: number; start: Pt }
  // A part's own pin and handles: moved, or reshaped as a gradient's are.
  | { what: "part-move"; part: number; start: Pt; orig: Gradient }
  | { what: "part-handle"; part: number; handle: "full" | "zero" | "rx" | "ry" | "rotate" | "feather" | "mid"; start: Pt; orig: Gradient }
  | { what: "paint"; index: number; stroke: Stroke }
  // An object being painted round or over: a new object layer, an object part (Add / Subtract),
  // or the picked object mask found again.
  | { what: "object"; target: "new" | "part" | "again"; stroke: Stroke }
  | { what: "move" | "mid"; start: Pt; orig: Gradient }
  | { what: "draw-radial"; start: Pt; orig: Gradient }
  // A radial (the picked mask, or its picked part when `part` is set) turned by a drag that
  // starts outside its oval (Chris, 16 Dec): it turns by as much as the pointer goes round its centre.
  | { what: "spin"; part: number | null; start: Pt; orig: Gradient }
  | { what: "full" | "zero" | "rx" | "ry" | "rotate" | "feather"; orig: Gradient };

const MIN_PX = 6;
/** How far round the photo (px) the overlay's SVG reaches, for pins and lines off the photo. */
const SVG_MARGIN = 2000;
/** The margin when the photo space is turned or warped (photoFrame.ts). */
const SVG_MARGIN_WARPED = 400;

/** A shape's name and icon in the layers. */
function kindName(g: Gradient): string {
  if (g.kind === "subject") return g.invert ? "Background" : "Subject";
  if (g.kind === "depth") return "Depth";
  if (g.kind === "luminosity") return "Luminosity";
  if (g.kind === "colour") return "Colour";
  if (g.kind === "object") return "Object";
  if (g.kind === "sky") return "Sky";
  if (g.kind === "parts") {
    const names = (g.peopleParts ?? []).map((id) => PEOPLE_PARTS.find((p) => p.id === id)?.label ?? id);
    return names.length ? names.join(", ") : "People parts";
  }
  return g.kind === "brush" ? "Brush" : g.kind === "linear" ? "Linear" : "Radial";
}
function kindIcon(kind: GradientKind) {
  if (kind === "subject") return <UserRound size={12} />;
  if (kind === "depth") return <Mountain size={12} />;
  if (kind === "luminosity") return <SunMedium size={12} />;
  if (kind === "colour") return <Palette size={12} />;
  if (kind === "object") return <BoxSelect size={12} />;
  if (kind === "sky") return <Cloud size={12} />;
  if (kind === "parts") return <PersonStanding size={12} />;
  if (kind === "brush") return <Paintbrush size={12} />;
  return kind === "linear" ? <LinearGradientIcon size={12} /> : <RadialGradientIcon size={12} />;
}

/** The depth a handle across the bar stands for (near on the left, far on the right), 0..1. */
const depthOf = (handles: number) => 1 - handles;

/** The metres a control-depth value stands for, read back through the scene's log scale (the
 *  engine's `Scene3D::metres`). Infinity for the far end, which is where the sky sits. */
function metresOf(control: number, scene: SceneInfo | null): number | null {
  if (!scene) return null;
  if (control <= 0) return Infinity;
  return scene.dNear * Math.pow(scene.dFar / scene.dNear, 1 - Math.min(1, Math.max(0, control)));
}

/** A distance as the depth bar shows it: "1.8 m", "24 m", "∞". */
function metresText(m: number | null): string {
  if (m === null) return "";
  if (!Number.isFinite(m)) return "∞";
  return m < 10 ? `${m.toFixed(1)} m` : `${Math.round(m)} m`;
}

/**
 * The depth range bar: near on the left, far on the right, the band between the two handles.
 * Dragging either end moves that end (it can't cross the other); clicking the bar picks up the
 * nearer end.
 */
function DepthRangeBar({ near, far, onChange }: { near: number; far: number; onChange: (near: number, far: number, key: string | null) => void }) {
  const track = useRef<HTMLDivElement>(null);
  const [drag, setDrag] = useState<"near" | "far" | null>(null);
  const valueAt = (clientX: number): number | null => {
    const r = track.current?.getBoundingClientRect();
    if (!r || r.width <= 0) return null;
    return depthOf(Math.min(1, Math.max(0, (clientX - r.left) / r.width)));
  };
  const toBand = (which: "near" | "far", v: number, key: string | null) =>
    which === "near" ? onChange(Math.max(v, far), far, key) : onChange(near, Math.min(v, near), key);
  return (
    <div
      className="depthbar"
      ref={track}
      title="Depth band: the photo's near part on the left, far on the right. Drag an end to move it"
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        const v = valueAt(e.clientX);
        if (v === null) return;
        const which = Math.abs(v - near) <= Math.abs(v - far) ? "near" : "far";
        setDrag(which);
        (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
        toBand(which, v, null);
      }}
      onPointerMove={(e) => {
        if (!drag) return;
        const v = valueAt(e.clientX);
        if (v !== null) toBand(drag, v, `depth:${drag}`);
      }}
      onPointerUp={() => setDrag(null)}
      onPointerCancel={() => setDrag(null)}
    >
      <div className="depthbar__band" style={{ left: `${(1 - near) * 100}%`, width: `${((near - far) * 100).toFixed(2)}%` }} />
      <div className={`depthbar__handle${drag === "near" ? " is-on" : ""}`} style={{ left: `${(1 - near) * 100}%` }} title="Near" />
      <div className={`depthbar__handle${drag === "far" ? " is-on" : ""}`} style={{ left: `${(1 - far) * 100}%` }} title="Far" />
    </div>
  );
}

/**
 * The luminosity band bar: dark on the left, bright on the right, the band between the two
 * handles (the engine's `far` is its dark end, `near` its bright end). Dragging either end moves
 * that end (it can't cross the other); clicking the bar picks up the nearer end. As the depth bar.
 */
function LuminosityBar({ bright, dark, onChange }: { bright: number; dark: number; onChange: (bright: number, dark: number, key: string | null) => void }) {
  const track = useRef<HTMLDivElement>(null);
  const [drag, setDrag] = useState<"bright" | "dark" | null>(null);
  const valueAt = (clientX: number): number | null => {
    const r = track.current?.getBoundingClientRect();
    if (!r || r.width <= 0) return null;
    return Math.min(1, Math.max(0, (clientX - r.left) / r.width));
  };
  const toBand = (which: "bright" | "dark", v: number, key: string | null) =>
    which === "bright" ? onChange(Math.max(v, dark), dark, key) : onChange(bright, Math.min(v, bright), key);
  return (
    <div
      className="depthbar depthbar--luminosity"
      ref={track}
      title="Brightness band: the photo's darkest tones on the left, brightest on the right. Drag an end to move it"
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        const v = valueAt(e.clientX);
        if (v === null) return;
        const which = Math.abs(v - bright) <= Math.abs(v - dark) ? "bright" : "dark";
        setDrag(which);
        (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
        toBand(which, v, null);
      }}
      onPointerMove={(e) => {
        if (!drag) return;
        const v = valueAt(e.clientX);
        if (v !== null) toBand(drag, v, `luminosity:${drag}`);
      }}
      onPointerUp={() => setDrag(null)}
      onPointerCancel={() => setDrag(null)}
    >
      <div className="depthbar__band" style={{ left: `${dark * 100}%`, width: `${((bright - dark) * 100).toFixed(2)}%` }} />
      <div className={`depthbar__handle${drag === "dark" ? " is-on" : ""}`} style={{ left: `${dark * 100}%` }} title="Dark end" />
      <div className={`depthbar__handle${drag === "bright" ? " is-on" : ""}`} style={{ left: `${bright * 100}%` }} title="Bright end" />
    </div>
  );
}

/** A band (`near` its top end, `far` its bottom, 0..1) moved to take in `d`: a Pick's click. Shift
 *  (`widen`): widened to include it, the other end kept. Alt (`edge`): the end nearest it moves to
 *  it. Else the band's width kept, centred on it (moved back inside 0..1 at an end). */
function bandPicked(near: number, far: number, d: number, widen: boolean, edge: boolean): [number, number] {
  if (widen) return [Math.max(near, d), Math.min(far, d)];
  if (edge) return Math.abs(d - near) <= Math.abs(d - far) ? [Math.max(d, far), far] : [near, Math.min(d, near)];
  const width = Math.max(0.005, near - far);
  let n = d + width / 2;
  let f = d - width / 2;
  if (n > 1) {
    n = 1;
    f = 1 - width;
  }
  if (f < 0) {
    f = 0;
    n = width;
  }
  return [n, f];
}

/** An OKLab colour (as the engine reads the photo) as a CSS colour, for a colour mask's swatches. */
function labCss([L, a, b]: [number, number, number]): string {
  const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
  const lin = [4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s, -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s, -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s];
  const enc = (v: number) => Math.round(255 * Math.min(1, Math.max(0, v <= 0.0031308 ? 12.92 * v : 1.055 * Math.pow(v, 1 / 2.4) - 0.055)));
  return `rgb(${enc(lin[0])}, ${enc(lin[1])}, ${enc(lin[2])})`;
}

/** How far apart two picked colours are (OKLab), to find the one an Alt-click takes off. */
const labDistance = (p: [number, number, number], q: [number, number, number]) => Math.hypot(p[0] - q[0], p[1] - q[1], p[2] - q[2]);

/** A gradient's handle dragged to `f` (fractions of a photo `aspect` wide): its new shape. */
function reshaped(g: Gradient, handle: "full" | "zero" | "rx" | "ry" | "rotate" | "feather" | "mid", f: Pt, aspect: number, start: Pt = f): Gradient {
  if (handle === "full") return { ...g, full: [f.x, f.y] };
  if (handle === "zero") return { ...g, zero: [f.x, f.y] };
  if (handle === "mid") {
    // A linear's middle line dragged: the full and zero lines closer together or further
    // apart about it (towards the zero side: wider), the middle and the angle kept.
    const mx = (g.full[0] + g.zero[0]) / 2, my = (g.full[1] + g.zero[1]) / 2;
    const dx = (g.zero[0] - g.full[0]) * aspect, dy = g.zero[1] - g.full[1];
    const len = Math.hypot(dx, dy) || 1;
    const ux = dx / len, uy = dy / len;
    const s = (f.x - start.x) * aspect * ux + (f.y - start.y) * uy;
    const t = Math.max(0.005, len / 2 + s);
    return { ...g, full: [mx - (ux * t) / aspect, my - uy * t], zero: [mx + (ux * t) / aspect, my + uy * t] };
  }
  if (handle === "feather" && g.kind === "linear") {
    // Linear: both lines move together, closer or further from the middle (same angle).
    const mx = (g.full[0] + g.zero[0]) / 2, my = (g.full[1] + g.zero[1]) / 2;
    const dx = (g.zero[0] - g.full[0]) * aspect, dy = g.zero[1] - g.full[1];
    const len = Math.hypot(dx, dy) || 1;
    const ux = dx / len, uy = dy / len;
    const t = Math.max(0.005, Math.abs((f.x - mx) * aspect * ux + (f.y - my) * uy));
    return { ...g, full: [mx - (ux * t) / aspect, my - uy * t], zero: [mx + (ux * t) / aspect, my + uy * t] };
  }
  // Radii and rotation: the pointer in the oval's own (rotated) frame.
  const a = (g.angle * Math.PI) / 180;
  const px = (f.x - g.centre[0]) * aspect, py = f.y - g.centre[1];
  const u = px * Math.cos(a) + py * Math.sin(a);
  const v = -px * Math.sin(a) + py * Math.cos(a);
  if (handle === "rx") return { ...g, rx: Math.max(0.01, Math.abs(u) / aspect) };
  if (handle === "ry") return { ...g, ry: Math.max(0.01, Math.abs(v)) };
  // Radial feather: where the pointer is between the centre (100) and the edge (0).
  if (handle === "feather") return { ...g, feather: Math.round(Math.min(100, Math.max(0, 100 * (1 - Math.hypot(u / (g.rx * aspect), v / g.ry))))) };
  return { ...g, angle: Math.round((Math.atan2(py, px) * 180) / Math.PI) };
}

/** Whether `f` (fractions of a photo `aspect` wide) is outside a radial's oval. */
function outsideOval(g: Gradient, f: Pt, aspect: number): boolean {
  const a = (g.angle * Math.PI) / 180;
  const px = (f.x - g.centre[0]) * aspect, py = f.y - g.centre[1];
  const u = px * Math.cos(a) + py * Math.sin(a);
  const v = -px * Math.sin(a) + py * Math.cos(a);
  return Math.hypot(u / (g.rx * aspect), v / g.ry) > 1;
}

/** A radial turned by a drag from `start` to `f` round its centre (the angle the pointer went
 *  round, added to the one it had), in -180..180 as the rotate handle gives. */
function spun(g: Gradient, start: Pt, f: Pt, aspect: number): Gradient {
  const from = Math.atan2(start.y - g.centre[1], (start.x - g.centre[0]) * aspect);
  const to = Math.atan2(f.y - g.centre[1], (f.x - g.centre[0]) * aspect);
  let angle = Math.round(g.angle + ((to - from) * 180) / Math.PI);
  angle = ((((angle + 180) % 360) + 360) % 360) - 180;
  return { ...g, angle };
}

/** A gradient moved by (dx, dy). */
function moved(g: Gradient, dx: number, dy: number): Gradient {
  return g.kind === "linear"
    ? { ...g, full: [g.full[0] + dx, g.full[1] + dy], zero: [g.zero[0] + dx, g.zero[1] + dy] }
    : { ...g, centre: [g.centre[0] + dx, g.centre[1] + dy] };
}

/**
 * Linear and radial gradients and subject, brush and depth masks (top bar): drag
 * on the photo to draw a gradient (linear: from full effect to none; radial: from
 * the centre out), then set its sliders. Drag the pin to move it, the handles to
 * reshape it. Click a pin to pick it. A subject mask needs no drawing: the
 * photo's subject is found for it (shown in red while it's picked), and each
 * photo it's pasted onto finds its own. So does a depth mask, whose near-far band
 * is set on the bar or picked on the photo. Delete removes the picked one, Esc /
 * Done closes.
 */
export default function GradientOverlay({ image, frame, path, gradients, onChange, maskOverlay, depthOverlay, depthAt, rangeAt, objectMask, partsMask, peopleOn, peopleSubject, sceneInfo, onPicked, showMask, onShowMask, maskPin, onClose }: Props) {
  const layersBox = useFloatingBar("masks");
  const maskBar = useFloatingBar("masks-bar");
  const layer = useRef<HTMLDivElement>(null);
  const [picked, setPicked] = useState<number>(gradients.length - 1);
  // Each mask's pin inside what it masks (by its fingerprint), found in the background: a moment
  // after it changes, so a slider drag asks once.
  const [pins, setPins] = useState<Record<string, [number, number] | null>>({});
  const asked = useRef(new Set<string>());
  const pinPath = useRef(path);
  useEffect(() => {
    pinPath.current = path;
    asked.current.clear();
    setPins({});
  }, [path]);
  useEffect(() => {
    if (!maskPin) return;
    const t = window.setTimeout(() => {
      for (const g of gradients) {
        if (!INSIDE_PIN_KINDS.has(g.kind)) continue;
        const k = maskKey(g);
        if (asked.current.has(k)) continue;
        asked.current.add(k);
        const from = pinPath.current;
        // An answer for a photo no longer open is dropped.
        maskPin(g).then(
          (at) => from === pinPath.current && setPins((prev) => ({ ...prev, [k]: at })),
          () => from === pinPath.current && setPins((prev) => ({ ...prev, [k]: null })),
        );
      }
    }, 300);
    return () => window.clearTimeout(t);
  }, [gradients, maskPin]);
  // The type picked in the layers panel for a new layer (null: none; the photo then only picks).
  // Subject starts its layer straight away; the others when drawn (or painted).
  const [tool, setTool] = useState<GradientKind | null>(null);
  const drag = useRef<Drag | null>(null);
  const [, redraw] = useState(0);
  const sel = picked >= 0 && picked < gradients.length ? gradients[picked] : null;
  // The app knows which mask is picked: the bottom panel's sliders and tick boxes act on it.
  useEffect(() => {
    onPicked?.(sel ? picked : -1);
  }, [picked, sel, onPicked]);
  useEffect(() => () => onPicked?.(-1), [onPicked]);

  // Re-measure when the window changes size.
  useEffect(() => {
    const on = () => redraw((n) => n + 1);
    window.addEventListener("resize", on);
    return () => window.removeEventListener("resize", on);
  }, []);

  // Zoomed or panned (mouse wheel while drawing): the picture moves under
  // the overlay, so it's drawn again wherever the picture now sits.
  const lastPlace = useRef("");
  useLayoutEffect(() => {
    const r = image?.getBoundingClientRect();
    const key = r ? `${r.left},${r.top},${r.width},${r.height}` : "";
    if (key !== lastPlace.current) {
      lastPlace.current = key;
      redraw((n) => n + 1);
    }
  });
  // The whole photo's space in this layer (photoFrame.ts): sized, placed, turned and warped over the
  // picture as shown (cropped, straightened, keystoned). The masks' shapes are drawn in it, so
  // `left` and `top` are its own (0); `placed` maps it to the layer.
  const rect = () => {
    const placed = place(image, layer.current, frame);
    return placed ? { left: 0, top: 0, width: placed.width, height: placed.height, placed } : null;
  };
  const p = rect();
  const brushFrac = () => {
    const r = rect();
    return r && r.width > 0 ? brushSize / 2 / r.width : 0.01;
  };
  const toFraction = (e: { clientX: number; clientY: number }): Pt | null => {
    const r = rect();
    const f = r?.placed.toFraction(e.clientX, e.clientY);
    return f ? { x: f[0], y: f[1] } : null;
  };
  /** Where a point of the photo (fractions) is on the screen: the inverse of `toFraction`. */
  const clientOf = (a: Pt): Pt | null => {
    const r = rect();
    const l = layer.current?.getBoundingClientRect();
    if (!r || !l) return null;
    // Through the photo's frame (crop, straighten, keystone), so the lock stays level on screen.
    const [x, y] = r.placed.toLayer(a.x, a.y);
    return { x: l.left + x, y: l.top + y };
  };
  /** The pointer as a linear's far end from `anchor` (its other end). Shift held: locked to the
   *  nearest 45° on the screen (level, upright or diagonal), the pointer projected onto that line.
   *  Worked out in screen pixels and turned back into the photo's fractions, so the lock follows
   *  the screen. No Shift (or on a touch screen, which has none): the pointer as it is. */
  const linearEnd = (e: { clientX: number; clientY: number; shiftKey: boolean }, anchor: Pt): Pt | null => {
    if (!e.shiftKey) return toFraction(e);
    const c = clientOf(anchor);
    if (!c) return toFraction(e);
    const dx = e.clientX - c.x, dy = e.clientY - c.y;
    const step = Math.PI / 4;
    const a = Math.round(Math.atan2(dy, dx) / step) * step;
    const ux = Math.cos(a), uy = Math.sin(a);
    const t = dx * ux + dy * uy;
    return toFraction({ clientX: c.x + ux * t, clientY: c.y + uy * t });
  };

  const update = (i: number, g: Gradient, key: string | null) => onChange(gradients.map((o, j) => (j === i ? g : o)), key);
  // A subject mask (Invert puts it on the background, as Lightroom's Select Background).
  const addSubject = () => {
    onChange([...gradients, newGradient("subject", { x: 0.5, y: 0.5 }, { x: 0.5, y: 0.5 })], null);
    setPicked(gradients.length);
  };
  // A depth mask: no shape either, its band set on the bar (or picked on the photo).
  const addDepth = () => {
    onChange([...gradients, newGradient("depth", { x: 0.5, y: 0.5 }, { x: 0.5, y: 0.5 })], null);
    setPicked(gradients.length);
  };
  // A luminosity or colour mask: no shape either, read from the photo's own tones or colours. Both
  // start with Pick (the eyedropper) on (Chris, 8 Dec: luminosity too), a colour mask as it has no
  // colour yet.
  const addRange = (kind: "luminosity" | "colour") => {
    onChange([...gradients, newGradient(kind, { x: 0.5, y: 0.5 }, { x: 0.5, y: 0.5 })], null);
    setPicked(gradients.length);
    pickOnNext.current = true;
  };
  // Pick switched on once the new mask (or part) is picked (picking a layer switches it off).
  const pickOnNext = useRef(false);
  /** Done (or Esc): nothing picked, no new layer waiting; the masks stay open (the Masks button closes them). */
  const finish = () => {
    setTool(null);
    setPartMode(null);
    setPartMenu(null);
    setSelPart(null);
    setPicking(false);
    setPicked(-1);
  };
  /** A type picked for a new layer (picked again: dropped). */
  const startLayer = (kind: GradientKind) => {
    setPartMode(null);
    setPartMenu(null);
    if (kind === "subject") {
      setTool(null);
      addSubject();
      return;
    }
    if (kind === "depth") {
      setTool(null);
      addDepth();
      return;
    }
    if (isRange(kind)) {
      setTool(null);
      addRange(kind);
      return;
    }
    if (kind === "sky" || kind === "parts") {
      // No shape: the sky found for it; people parts picked on the bar.
      setTool(null);
      onChange([...gradients, newGradient(kind, { x: 0.5, y: 0.5 }, { x: 0.5, y: 0.5 })], null);
      setPicked(gradients.length);
      return;
    }
    setTool((t) => (t === kind ? null : kind));
  };

  // The brush: its size (radius, a fraction of the photo's width), feather, and Erase (or Alt held).
  // Screen pixels across, as every brush (CLAUDE.md "Brushes"); strokes store it as the radius over
  // the photo's width, from the size on screen when painted.
  const [brushSize, setBrushSize] = useState(BRUSH_SIZE_PX);
  const [brushFeather, setBrushFeather] = useState(BRUSH_FEATHER);
  const [brushErase, setBrushErase] = useState(false);
  const [cursor, setCursor] = useState<Pt | null>(null);
  /** The pointer is where a drag would turn the picked radial (outside its oval, on the photo), or
   *  one is turning it: Crop's rotate cursor shows, bulging away from the corner the pointer is
   *  nearest, as Crop's does (Chris, 16 Dec: "use same arrows from rotate box"). */
  const [spinCursor, setSpinCursor] = useState<string | null>(null);
  const [altHeld, setAltHeld] = useState(false);
  useEffect(() => {
    const on = (e: KeyboardEvent) => setAltHeld(e.altKey);
    window.addEventListener("keydown", on);
    window.addEventListener("keyup", on);
    return () => {
      window.removeEventListener("keydown", on);
      window.removeEventListener("keyup", on);
    };
  }, []);
  const erasing = brushErase !== altHeld;

  // The picked mask's overlay: where it acts, in red, worked out by the engine for the whole
  // mask (its parts added and subtracted, Feather and Invert), so it's exactly what's applied.
  const [overlay, setOverlay] = useState<string | null>(null);
  const shapeKey = sel
    ? JSON.stringify([sel.kind, sel.full, sel.zero, sel.centre, sel.rx, sel.ry, sel.angle, sel.feather, sel.invert, sel.strokes, sel.parts, sel.frozen?.length, sel.near, sel.far, sel.fade, sel.colours, sel.range, sel.peopleParts])
    : null;
  const selRef = useRef(sel);
  selRef.current = sel;
  // The tiled detail pass (phase 1c) finished for this photo in the background: the depth picture
  // is made again, so what's shown is the sharp map rather than the coarse one.
  const [detailVersion, setDetailVersion] = useState(0);
  useEffect(() => {
    const off = listen<{ path?: string }>("depth-detail", (e) => {
      if (!e.payload?.path || e.payload.path === path) setDetailVersion((v) => v + 1);
    });
    return () => void off.then((f) => f());
  }, [path]);
  // The overlay's size: the photo's long side on screen in device pixels, in 512 px steps (so a
  // zoom asks for a sharper one, but not on every wheel tick), 1024..4096.
  const shownRect = image?.getBoundingClientRect();
  const overlayLong = shownRect
    ? Math.min(4096, Math.max(1024, Math.ceil((Math.max(shownRect.width, shownRect.height) * (window.devicePixelRatio || 1)) / 512) * 512))
    : 1024;
  useEffect(() => {
    if (!shapeKey || !showMask || !maskOverlay || !selRef.current) {
      setOverlay(null);
      return;
    }
    let stale = false;
    const t = window.setTimeout(() => {
      if (!selRef.current) return;
      maskOverlay(selRef.current, overlayLong)
        .then((src) => {
          if (!stale) setOverlay(src);
        })
        .catch(() => {
          if (!stale) setOverlay(null);
        });
    }, 150);
    return () => {
      stale = true;
      window.clearTimeout(t);
    };
  }, [shapeKey, showMask, maskOverlay, detailVersion, overlayLong]);

  // A depth mask: Show depth shows the photo's depth as a picture instead (warm near, cool far) with
  // the band yellow, so its ends can be set against the photo's own shapes; Pick sets the band by
  // clicking the photo.
  const [showDepth, setShowDepth] = useState(false);
  const [depthImage, setDepthImage] = useState<string | null>(null);
  const [picking, setPicking] = useState(false);
  // The photo's scene facts (metres), for the bar's labels: fetched once a depth mask is picked.
  const [scene, setScene] = useState<SceneInfo | null>(null);
  useEffect(() => {
    if (sel?.kind !== "depth" || !sceneInfo) {
      setScene(null);
      return;
    }
    let stale = false;
    sceneInfo()
      .then((s) => {
        if (!stale) setScene(s);
      })
      .catch(() => {
        if (!stale) setScene(null);
      });
    return () => {
      stale = true;
    };
  }, [sel?.kind, picked, sceneInfo]);
  // The distance a Pick click landed on, shown by the pointer for a moment.
  const [pickTip, setPickTip] = useState<{ text: string; x: number; y: number } | null>(null);
  useEffect(() => {
    if (!pickTip) return;
    const t = window.setTimeout(() => setPickTip(null), 1800);
    return () => window.clearTimeout(t);
  }, [pickTip]);
  // The Depth Scope: the photo as a 3D point cloud with this band's planes in it. While it's
  // open, where the pointer is on the photo marks the matching point there (a crosshair), and a
  // point hovered there marks itself on the photo. Both at most once a frame.
  const [scopeOpen, setScopeOpen] = useState(false);
  const [photoHover, setPhotoHover] = useState<{ u: number; v: number } | null>(null);
  const [scopeHover, setScopeHover] = useState<{ u: number; v: number } | null>(null);
  const hoverRaf = useRef(0);
  const hoverWanted = useRef<{ u: number; v: number } | null>(null);
  const hoverShown = useRef<{ u: number; v: number } | null>(null);
  const setPhotoHoverAt = (f: Pt | null) => {
    hoverWanted.current = f ? { u: f.x, v: f.y } : null;
    if (hoverRaf.current) return;
    hoverRaf.current = requestAnimationFrame(() => {
      hoverRaf.current = 0;
      const next = hoverWanted.current;
      const prev = hoverShown.current;
      // Less than a pixel and a half on a big photo: not worth a redraw.
      if (next && prev && Math.abs(next.u - prev.u) < 0.0015 && Math.abs(next.v - prev.v) < 0.0015) return;
      hoverShown.current = next;
      setPhotoHover(next);
    });
  };
  useEffect(() => {
    if (scopeOpen) return;
    hoverShown.current = null;
    setPhotoHover(null);
    setScopeHover(null);
  }, [scopeOpen]);
  useEffect(
    () => () => {
      if (hoverRaf.current) cancelAnimationFrame(hoverRaf.current);
    },
    [],
  );
  const depthShapeKey = sel?.kind === "depth" ? JSON.stringify([sel.near, sel.far, sel.fade, sel.feather, sel.invert]) : null;
  useEffect(() => {
    if (!showDepth || !depthShapeKey || !depthOverlay || !selRef.current || selRef.current.kind !== "depth") {
      setDepthImage(null);
      return;
    }
    let stale = false;
    const t = window.setTimeout(() => {
      const s = selRef.current;
      if (!s || s.kind !== "depth") return;
      depthOverlay(s)
        .then((src) => {
          if (!stale) setDepthImage(src);
        })
        .catch(() => {
          if (!stale) setDepthImage(null);
        });
    }, 150);
    return () => {
      stale = true;
      window.clearTimeout(t);
    };
  }, [depthShapeKey, showDepth, depthOverlay, detailVersion]);
  // A new layer picked: not picking, not showing depth, unless it's a depth mask still picked.
  useEffect(() => {
    if (sel?.kind !== "depth") {
      setShowDepth(false);
      setScopeOpen(false);
    }
  }, [picked, sel?.kind]);
  /** The band moved to include `d` (0..1): Pick's clicks (Shift: widen; Alt: the nearer end). */
  const pickDepth = (d: number, widen: boolean, edge: boolean) => {
    if (!sel || sel.kind !== "depth") return;
    const [near, far] = bandPicked(sel.near ?? DEPTH_NEAR, sel.far ?? DEPTH_FAR, d, widen, edge);
    update(picked, { ...sel, near, far }, "depth:pick");
  };

  // Add / Subtract: the next shape drawn (or the subject) becomes a part of the picked mask.
  const [partMenu, setPartMenu] = useState<"add" | "subtract" | null>(null);
  const [partMode, setPartMode] = useState<{ subtract: boolean; kind: GradientKind } | null>(null);
  // The brush part being painted in this Add / Subtract (one stroke: done on release).
  const brushPart = useRef<number | null>(null);
  // The part picked (its pin clicked, or just drawn): its handles show.
  const [selPart, setSelPart] = useState<number | null>(null);
  // The luminosity or colour shape whose settings the bar shows: the picked part's, if it's one
  // (a part's band and colours are set after it's added), else the picked mask's own.
  const partShape = selPart !== null ? sel?.parts?.[selPart]?.shape : undefined;
  const rangeShape: Gradient | null = partShape ? (isRange(partShape.kind) ? partShape : null) : sel && isRange(sel.kind) ? sel : null;
  const rangeShapeRef = useRef(rangeShape);
  rangeShapeRef.current = rangeShape;
  const updateRange = (g: Gradient, key: string | null) => {
    if (!sel) return;
    if (partShape && selPart !== null) setParts((sel.parts ?? []).map((q, j) => (j === selPart ? { ...q, shape: g } : q)), key);
    else update(picked, g, key);
  };
  // Pick stays on only for a depth mask or a luminosity / colour shape; a new one starts with it on.
  const rangeKind = rangeShape?.kind ?? null;
  useEffect(() => {
    if (pickOnNext.current && rangeKind) {
      pickOnNext.current = false;
      setPicking(true);
      return;
    }
    if (sel?.kind !== "depth") setPicking(false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [picked, selPart, sel?.kind, rangeKind]);
  /** A Pick's click on a luminosity or colour shape: the photo's colour there (`lab`). Luminosity:
   *  its band, as the depth bar's Pick. Colour: that colour alone, Shift adds it, Alt takes off the
   *  picked colour nearest it. */
  const pickRange = (g: Gradient, lab: [number, number, number], widen: boolean, edge: boolean) => {
    if (g.kind === "luminosity") {
      const [near, far] = bandPicked(g.near ?? LUM_BRIGHT, g.far ?? LUM_DARK, Math.min(1, Math.max(0, lab[0])), widen, edge);
      updateRange({ ...g, near, far }, null);
    } else if (g.kind === "colour") {
      const now = g.colours ?? [];
      if (edge) {
        if (!now.length) return;
        let k = 0;
        now.forEach((c, j) => {
          if (labDistance(c, lab) < labDistance(now[k], lab)) k = j;
        });
        updateRange({ ...g, colours: now.filter((_, j) => j !== k) }, null);
      } else {
        updateRange({ ...g, colours: widen ? [...now, lab] : [lab] }, null);
      }
    }
  };
  // A Parts mask (or part) picked: its people parts ticked on the bar, found on the photo.
  const peopleShape: Gradient | null = partShape ? (partShape.kind === "parts" ? partShape : null) : sel?.kind === "parts" ? sel : null;
  const [partsNote, setPartsNote] = useState<string | null>(null);
  /** A people part ticked or unticked: the shape's parts, then found again on the photo (the mask
   *  or part it was ticked on, whatever's picked by the time it's found). */
  const tickPart = (id: string) => {
    if (!peopleShape || !sel) return;
    const now = peopleShape.peopleParts ?? [];
    const next = now.includes(id) ? now.filter((p) => p !== id) : [...now, id];
    const index = picked;
    const part = partShape ? selPart : null;
    const put = (shape: Gradient) => {
      const list = gradientsRef.current;
      const g = list[index];
      if (!g) return;
      const out = part === null ? { ...g, peopleParts: shape.peopleParts, frozen: shape.frozen } : { ...g, parts: (g.parts ?? []).map((q, j) => (j === part ? { ...q, shape: { ...q.shape, peopleParts: shape.peopleParts, frozen: shape.frozen } } : q)) };
      onChange(list.map((o, j) => (j === index ? out : o)), null);
    };
    if (!next.length) {
      put({ ...peopleShape, peopleParts: next, frozen: undefined });
      return;
    }
    if (!partsMask) return;
    put({ ...peopleShape, peopleParts: next });
    setPartsNote("Finding the parts…");
    partsMask(next, peopleShape.people)
      .then((png) => {
        setPartsNote(png ? null : "No people parts found on this photo.");
        put({ ...peopleShape, peopleParts: next, frozen: png ?? undefined });
      })
      .catch((e) => setPartsNote(typeof e === "string" ? e : "The parts couldn't be found."));
  };
  // People one by one (Chris, 8 Dec: "person 1 person 2"): a People or Parts mask (or part) picked
  // shows a number on each person's head and a tick per person on the bar; none ticked: everyone.
  const whoShape: Gradient | null = partShape
    ? partShape.kind === "parts" || partShape.kind === "subject" ? partShape : null
    : sel?.kind === "parts" || sel?.kind === "subject" ? sel : null;
  const [heads, setHeads] = useState<[number, number, number, number][] | null>(null);
  const headsFor = useRef<string | undefined>(undefined);
  useEffect(() => {
    if (!whoShape || !peopleOn || headsFor.current === path) return;
    headsFor.current = path;
    setHeads(null);
    const asked = path;
    peopleOn()
      .then((h) => headsFor.current === asked && setHeads(h))
      .catch(() => headsFor.current === asked && setHeads([]));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [Boolean(whoShape), path, peopleOn]);
  const [whoNote, setWhoNote] = useState<string | null>(null);
  /** Person `k` ticked or unticked (null: everyone again): the shape found again for the people now
   *  ticked (the mask or part it was ticked on, whatever's picked by the time it's found). */
  const tickPerson = (k: number | null) => {
    if (!whoShape || !sel) return;
    const now = whoShape.people ?? [];
    const next = k === null ? [] : now.includes(k) ? now.filter((p) => p !== k) : [...now, k].sort((a, b) => a - b);
    const index = picked;
    const part = partShape ? selPart : null;
    const put = (patch: Partial<Gradient>) => {
      const list = gradientsRef.current;
      const g = list[index];
      if (!g) return;
      const out = part === null ? { ...g, ...patch } : { ...g, parts: (g.parts ?? []).map((q, j) => (j === part ? { ...q, shape: { ...q.shape, ...patch } } : q)) };
      onChange(list.map((o, j) => (j === index ? out : o)), null);
    };
    const find =
      whoShape.kind === "parts"
        ? (whoShape.peopleParts?.length ?? 0) > 0 && partsMask
          ? () => partsMask(whoShape.peopleParts ?? [], next)
          : null
        : next.length && peopleSubject
          ? () => peopleSubject(next)
          : null;
    // A People mask of everyone is the photo's own subject again (it adapts, as before).
    if (!find) {
      put({ people: next, ...(whoShape.kind === "subject" ? { frozen: undefined } : {}) });
      return;
    }
    put({ people: next });
    setWhoNote("Finding them…");
    find()
      .then((png) => {
        setWhoNote(png ? null : "Nobody found on this photo.");
        put({ people: next, frozen: png ?? undefined });
      })
      .catch((e) => setWhoNote(typeof e === "string" ? e : "They couldn't be found."));
  };
  // An object mask: painted round or over, then found. A new object layer, an object part, or the
  // picked object mask (its own shape, not a part) painted again.
  const painting = tool === "object" || partMode?.kind === "object" || (tool === null && !partMode && selPart === null && sel?.kind === "object");
  const [objectNote, setObjectNote] = useState<string | null>(null);
  const gradientsRef = useRef(gradients);
  gradientsRef.current = gradients;
  /** The object painted (`stroke`) found, and put where it was painted for. */
  const findObject = (target: "new" | "part" | "again", stroke: Stroke) => {
    if (!objectMask) return;
    const index = picked;
    const subtract = partMode?.subtract ?? false;
    setObjectNote("Finding the object…");
    objectMask([stroke])
      .then((png) => {
        if (!png) {
          setObjectNote("Nothing found where you painted. Paint round the object, or over it.");
          return;
        }
        setObjectNote(null);
        const now = gradientsRef.current;
        const shape: Gradient = { ...newGradient("object", { x: stroke.points[0][0], y: stroke.points[0][1] }, { x: 0.5, y: 0.5 }), strokes: [stroke], frozen: png };
        if (target === "new") {
          onChange([...now, shape], null);
          setPicked(now.length);
        } else {
          const g = now[index];
          if (!g) return;
          if (target === "part") {
            onChange(now.map((o, j) => (j === index ? { ...g, parts: [...(g.parts ?? []), { subtract, shape }] } : o)), null);
          } else {
            onChange(now.map((o, j) => (j === index ? { ...g, strokes: [stroke], frozen: png } : o)), null);
          }
        }
      })
      .catch((e) => setObjectNote(typeof e === "string" ? e : "The object couldn't be found."));
  };
  // Painting: a new brush layer, the picked brush layer, or a brush + / − shape.
  const brushing = tool === "brush" || (tool === null && !partMode && sel?.kind === "brush") || partMode?.kind === "brush" || painting;
  // Feather on the picked brush mask: its strokes take it too, live (the brush rule, brushKeys.ts).
  const setFeatherLive = (v: number) => {
    setBrushFeather(v);
    if (tool === null && !partMode && sel?.kind === "brush" && sel.strokes?.length) {
      update(picked, { ...sel, strokes: sel.strokes.map((st) => (st.erase ? st : { ...st, feather: v })) }, `gradient:${picked}:brushFeather`);
    }
  };
  // The keys every brush shares: [ ] size, Shift+[ ] feather, Space held pans.
  useBracketKeys(
    brushing,
    (larger) => setBrushSize((v) => stepSize(v, larger, BRUSH_PX_MIN, BRUSH_PX_MAX, Math.round)),
    (softer) => setFeatherLive(Math.min(100, Math.max(0, brushFeather + (softer ? 10 : -10)))),
  );
  const spaceHeld = useSpacePan(true, () => drag.current !== null);
  const removePart = (k: number) => {
    if (!sel) return;
    setSelPart(null);
    setParts((sel.parts ?? []).filter((_, j) => j !== k), null);
  };
  // A part (or the + / − menu) asked for on a mask not yet picked: set once it is.
  const pending = useRef<{ part: number | null; menu: "add" | "subtract" | null }>({ part: null, menu: null });
  useEffect(() => {
    setPartMode(null);
    setPartMenu(pending.current.menu);
    setSelPart(pending.current.part);
    pending.current = { part: null, menu: null };
    brushPart.current = null;
  }, [picked]);
  /** From the layers: mask `i` picked, with its part `part` (null: the mask's own shape) or menu. */
  const pickLayer = (i: number, part: number | null, menu: "add" | "subtract" | null = null) => {
    setTool(null);
    if (i === picked) {
      setSelPart(part);
      setPartMode(null);
      setPartMenu(menu);
      return;
    }
    pending.current = { part, menu };
    setPicked(i);
  };
  const setParts = (parts: MaskPart[], key: string | null) => {
    if (sel) update(picked, { ...sel, parts }, key);
  };
  const choosePart = (kind: GradientKind) => {
    const subtract = partMenu === "subtract";
    setPartMenu(null);
    brushPart.current = null;
    if (!sel) return;
    if (kind === "subject") {
      // The subject: added (or taken away) straight away.
      setParts([...(sel.parts ?? []), { subtract, shape: newGradient("subject", { x: 0.5, y: 0.5 }, { x: 0.5, y: 0.5 }) }], null);
      setPartMode(null);
      return;
    }
    if (kind === "depth") {
      // Its depth band: added (or taken away) straight away, like the subject.
      setParts([...(sel.parts ?? []), { subtract, shape: newGradient("depth", { x: 0.5, y: 0.5 }, { x: 0.5, y: 0.5 }) }], null);
      setPartMode(null);
      return;
    }
    if (kind === "sky" || kind === "parts") {
      // The sky, or people parts (picked, its parts ticked on the bar): added straight away.
      const at = (sel.parts ?? []).length;
      setParts([...(sel.parts ?? []), { subtract, shape: newGradient(kind, { x: 0.5, y: 0.5 }, { x: 0.5, y: 0.5 }) }], null);
      setPartMode(null);
      if (kind === "parts") setSelPart(at);
      return;
    }
    if (isRange(kind)) {
      // A luminosity or colour part: added straight away and picked, its band or colours set on
      // the bar, with Pick (the eyedropper) on.
      const at = (sel.parts ?? []).length;
      setParts([...(sel.parts ?? []), { subtract, shape: newGradient(kind, { x: 0.5, y: 0.5 }, { x: 0.5, y: 0.5 }) }], null);
      setPartMode(null);
      setSelPart(at);
      pickOnNext.current = true;
      return;
    }
    setTool(null);
    setPartMode({ subtract, kind });
  };
  const remove = (i: number) => {
    onChange(gradients.filter((_, j) => j !== i), null);
    setPicked(-1);
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // Typing in a box: its keys are the box's.
      const tgt = e.target as HTMLElement | null;
      if (tgt && (tgt.tagName === "INPUT" || tgt.tagName === "TEXTAREA" || tgt.tagName === "SELECT" || tgt.isContentEditable)) return;
      // The Depth Scope has its own keys while it has focus (Esc closes it, R resets the view).
      if (tgt && tgt.closest(".depthscope")) return;
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopImmediatePropagation();
        if (picking) {
          setPicking(false);
          return;
        }
        if (partMode || partMenu) {
          setPartMode(null);
          setPartMenu(null);
          return;
        }
        finish();
      } else if ((e.key === "Delete" || e.key === "Backspace") && sel) {
        e.preventDefault();
        e.stopImmediatePropagation();
        if (selPart !== null && sel.parts?.[selPart]) removePart(selPart);
        else remove(picked);
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  });

  /** Whether a pointer is over the photo as shown (not the grey round it). */
  const onPhoto = (e: { clientX: number; clientY: number }) => {
    const r = rect();
    const l = layer.current?.getBoundingClientRect();
    if (!r || !l) return true;
    const b = r.placed.shown;
    const x = e.clientX - l.left, y = e.clientY - l.top;
    return x >= b.left && x <= b.left + b.width && y >= b.top && y <= b.top + b.height;
  };
  const onPointerDown = (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    // A click on the grey round the photo closes the Masks tool, as a click off the panel does.
    if (onClose && !onPhoto(e)) {
      onClose();
      return;
    }
    // A depth mask being picked: a click on the photo sets its band (Shift: widen, Alt: one end).
    if (picking && sel?.kind === "depth" && depthAt) {
      const f = toFraction(e);
      if (!f) return;
      const target = sel;
      depthAt(f.x, f.y)
        .then((d) => {
          // The same mask still picked, its band not moved meanwhile by the bar.
          if (selRef.current !== target) return;
          pickDepth(d.control, e.shiftKey, e.altKey);
          // What was clicked, in metres (the sky has none), by the pointer.
          const tip = metresText(d.metres === null || d.sky > 0.5 ? Infinity : d.metres);
          const r = rect();
          if (r && tip) {
            const [x, y] = r.placed.toLayer(f.x, f.y);
            setPickTip({ text: tip, x, y });
          }
        })
        .catch(() => null);
      return;
    }
    // A luminosity or colour shape being picked: a click on the photo reads its colour there.
    if (picking && rangeShape && rangeAt) {
      const f = toFraction(e);
      if (!f) return;
      const target = rangeShape;
      rangeAt(f.x, f.y)
        .then((lab) => {
          // The same shape still picked, not changed meanwhile by the bar.
          if (rangeShapeRef.current !== target) return;
          pickRange(target, lab, e.shiftKey, e.altKey);
        })
        .catch(() => null);
      return;
    }
    // An object painted round or over (found when the stroke's done).
    if (painting) {
      const f = toFraction(e);
      if (!f) return;
      const target = tool === "object" ? "new" : partMode?.kind === "object" ? "part" : "again";
      drag.current = { what: "object", target, stroke: { points: [[f.x, f.y]], size: brushFrac(), feather: 0, erase: false } };
      setObjectNote(null);
      (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
      redraw((n) => n + 1);
      return;
    }
    // A part of the picked mask (Add / Subtract): painted or drawn.
    if (partMode && sel) {
      const f = toFraction(e);
      if (!f) return;
      if (partMode.kind === "brush") {
        const stroke: Stroke = { points: [[f.x, f.y]], size: brushFrac(), feather: brushFeather, erase: erasing };
        const parts = [...(sel.parts ?? [])];
        const at = brushPart.current;
        if (at !== null && parts[at]?.shape.kind === "brush") {
          parts[at] = { ...parts[at], shape: { ...parts[at].shape, strokes: [...(parts[at].shape.strokes ?? []), stroke] } };
          setParts(parts, null);
          drag.current = { what: "paint-part", part: at, stroke };
        } else {
          if (stroke.erase) return;
          parts.push({ subtract: partMode.subtract, shape: { ...newGradient("brush", f, f), strokes: [stroke] } });
          brushPart.current = parts.length - 1;
          setParts(parts, null);
          drag.current = { what: "paint-part", part: parts.length - 1, stroke };
        }
      } else {
        drag.current = { what: "new-part", start: f };
      }
      (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
      return;
    }
    const f = toFraction(e);
    if (!f) return;
    if (tool === "brush" || (tool === null && sel?.kind === "brush")) {
      // Brush picked for a new layer: the stroke starts it. Else a stroke on the picked brush layer.
      const stroke: Stroke = { points: [[f.x, f.y]], size: brushFrac(), feather: brushFeather, erase: erasing };
      const onBrush = tool === null && sel?.kind === "brush";
      if (onBrush) {
        update(picked, { ...sel, strokes: [...(sel.strokes ?? []), stroke] }, null);
        drag.current = { what: "paint", index: picked, stroke };
      } else {
        if (stroke.erase) return; // nothing to erase on a new mask
        const g: Gradient = { ...newGradient("brush", f, f), strokes: [stroke] };
        onChange([...gradients, g], null);
        setPicked(gradients.length);
        setTool(null);
        drag.current = { what: "paint", index: gradients.length, stroke };
      }
      (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
      return;
    }
    drag.current = { what: "new", start: f };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  };
  const startHandle = (e: React.PointerEvent, i: number, what: "move" | "full" | "zero" | "rx" | "ry" | "rotate" | "feather" | "mid") => {
    e.stopPropagation();
    if (e.button !== 0) return;
    setPicked(i);
    const f = toFraction(e);
    if (!f) return;
    drag.current = what === "move" || what === "mid" ? { what, start: f, orig: gradients[i] } : { what, orig: gradients[i] };
    layer.current?.setPointerCapture(e.pointerId);
  };

  const onPointerMove = (e: React.PointerEvent) => {
    const d = drag.current;
    const r = rect();
    const f = toFraction(e);
    if (brushing) setCursor(f);
    if (scopeOpen) setPhotoHoverAt(f);
    if (!d || d.what === "spin") {
      // The rotate cursor: only where a press-and-drag would turn the picked radial (as onPointerDown
      // and the "new" drag below decide it: no new layer or part waiting, on the photo, outside the
      // oval), and all through a turn.
      const target = d?.what === "spin" ? d.orig : selPart !== null ? sel?.parts?.[selPart]?.shape : sel;
      const spin = !!(f && r && target?.kind === "radial" && (d?.what === "spin" || (!tool && !partMode && onPhoto(e) && outsideOval(target, f, r.width / r.height))));
      const c = spin && target ? clientOf({ x: target.centre[0], y: target.centre[1] }) : null;
      const next = c ? ROTATE_CURSORS[e.clientY > c.y ? (e.clientX > c.x ? 1 : 2) : e.clientX > c.x ? 0 : 3] : null;
      if (next !== spinCursor) setSpinCursor(next);
    }
    if (!d || !f || !r) return;
    if (d.what === "spin") {
      const shape = spun(d.orig, d.start, f, r.width / r.height);
      if (d.part === null) {
        update(picked, shape, `gradient:${picked}:rotate`);
        return;
      }
      if (!sel) return;
      const parts = [...(sel.parts ?? [])];
      const part = parts[d.part];
      if (!part) return;
      parts[d.part] = { ...part, shape };
      setParts(parts, `gradient:${picked}:part:${d.part}:rotate`);
      return;
    }
    if (d.what === "part-move" || d.what === "part-handle") {
      if (!sel) return;
      const parts = [...(sel.parts ?? [])];
      const part = parts[d.part];
      if (!part) return;
      // A linear part's end dragged: Shift locks it to 45° steps from its other end.
      const end =
        d.what === "part-handle" && d.orig.kind === "linear" && (d.handle === "full" || d.handle === "zero")
          ? linearEnd(e, d.handle === "full" ? { x: d.orig.zero[0], y: d.orig.zero[1] } : { x: d.orig.full[0], y: d.orig.full[1] }) ?? f
          : f;
      const shape = d.what === "part-move" ? moved(d.orig, f.x - d.start.x, f.y - d.start.y) : reshaped(d.orig, d.handle, end, r.width / r.height, d.start);
      parts[d.part] = { ...part, shape };
      setParts(parts, `gradient:${picked}:part:${d.part}:${d.what === "part-move" ? "move" : d.handle}`);
      return;
    }
    if (d.what === "paint-part" || d.what === "new-part" || d.what === "draw-part") {
      if (!sel || !partMode) return;
      const parts = [...(sel.parts ?? [])];
      if (d.what === "paint-part") {
        const last = d.stroke.points[d.stroke.points.length - 1];
        if (Math.hypot((f.x - last[0]) * r.width, (f.y - last[1]) * r.height) < 2) return;
        d.stroke = { ...d.stroke, points: [...d.stroke.points, [f.x, f.y]] };
        const part = parts[d.part];
        if (!part) return;
        const strokes = [...(part.shape.strokes ?? [])];
        strokes[strokes.length - 1] = d.stroke;
        parts[d.part] = { ...part, shape: { ...part.shape, strokes } };
        setParts(parts, `gradient:${picked}:part-paint`);
        return;
      }
      if (d.what === "new-part") {
        if (Math.hypot((f.x - d.start.x) * r.width, (f.y - d.start.y) * r.height) < MIN_PX) return;
        const end = partMode.kind === "linear" ? linearEnd(e, d.start) ?? f : f;
        parts.push({ subtract: partMode.subtract, shape: newGradient(partMode.kind, d.start, end) });
        setParts(parts, null);
        setSelPart(parts.length - 1);
        drag.current = { what: "draw-part", part: parts.length - 1, start: d.start };
        return;
      }
      const part = parts[d.part];
      if (!part) return;
      const s = part.shape;
      parts[d.part] = {
        ...part,
        shape:
          s.kind === "linear"
            ? (() => {
                const end = linearEnd(e, d.start) ?? f;
                return { ...s, zero: [end.x, end.y] as [number, number] };
              })()
            : { ...s, rx: Math.max(0.01, Math.abs(f.x - d.start.x)), ry: Math.max(0.01, Math.abs(f.y - d.start.y)) },
      };
      setParts(parts, `gradient:${picked}:part-draw`);
      return;
    }
    if (d.what === "object") {
      const last = d.stroke.points[d.stroke.points.length - 1];
      if (Math.hypot((f.x - last[0]) * r.width, (f.y - last[1]) * r.height) < 2) return;
      d.stroke = { ...d.stroke, points: [...d.stroke.points, [f.x, f.y]] };
      redraw((n) => n + 1);
      return;
    }
    if (d.what === "paint") {
      // The stroke grows as the pointer moves (points at least ~2 px apart), one undo step per stroke.
      const last = d.stroke.points[d.stroke.points.length - 1];
      if (Math.hypot((f.x - last[0]) * r.width, (f.y - last[1]) * r.height) < 2) return;
      d.stroke = { ...d.stroke, points: [...d.stroke.points, [f.x, f.y]] };
      const g = gradients[d.index];
      if (!g) return;
      const strokes = [...(g.strokes ?? [])];
      strokes[strokes.length - 1] = d.stroke;
      update(d.index, { ...g, strokes }, `gradient:${d.index}:paint`);
      return;
    }
    const aspect = r.width / r.height;
    if (d.what === "new") {
      const px = Math.hypot((f.x - d.start.x) * r.width, (f.y - d.start.y) * r.height);
      if (px < MIN_PX) return;
      if (!tool) {
        // No new layer waiting: a drag that starts outside the picked radial (or the picked radial
        // part) turns it, as its rotate handle does. A plain click still lets it go (onPointerUp).
        const target = selPart !== null ? sel?.parts?.[selPart]?.shape : sel;
        if (target?.kind === "radial" && outsideOval(target, d.start, aspect)) {
          drag.current = { what: "spin", part: selPart, start: d.start, orig: target };
          const shape = spun(target, d.start, f, aspect);
          if (selPart === null) update(picked, shape, `gradient:${picked}:rotate`);
          else if (sel) {
            const parts = [...(sel.parts ?? [])];
            parts[selPart] = { ...parts[selPart], shape };
            setParts(parts, `gradient:${picked}:part:${selPart}:rotate`);
          }
        }
        return;
      }
      const g = newGradient(tool, d.start, tool === "linear" ? linearEnd(e, d.start) ?? f : f);
      setTool(null);
      onChange([...gradients, g], null);
      const i = gradients.length;
      setPicked(i);
      // Carry on dragging the new one's far handle.
      drag.current = tool === "linear" ? { what: "zero", orig: g } : { what: "draw-radial", start: d.start, orig: g };
      return;
    }
    const i = picked;
    const g = d.orig;
    const key = `gradient:${i}:${d.what}`;
    if (d.what === "move") {
      const dx = f.x - d.start.x, dy = f.y - d.start.y;
      update(i, g.kind === "linear"
        ? { ...g, full: [g.full[0] + dx, g.full[1] + dy], zero: [g.zero[0] + dx, g.zero[1] + dy] }
        : { ...g, centre: [g.centre[0] + dx, g.centre[1] + dy] }, key);
    } else if (d.what === "full") {
      // Shift: locked to 45° steps from the other end (a linear's; a radial has no full end).
      const end = g.kind === "linear" ? linearEnd(e, { x: g.zero[0], y: g.zero[1] }) ?? f : f;
      update(i, { ...g, full: [end.x, end.y] }, key);
    } else if (d.what === "zero") {
      const end = g.kind === "linear" ? linearEnd(e, { x: g.full[0], y: g.full[1] }) ?? f : f;
      update(i, { ...g, zero: [end.x, end.y] }, key);
    } else if (d.what === "feather") {
      update(i, reshaped(g, "feather", f, aspect), key);
    } else if (d.what === "mid") {
      update(i, reshaped(g, "mid", f, aspect, d.start), key);
    } else if (d.what === "draw-radial") {
      // Drawing a radial: the drag's corner sets both radii (an upright oval).
      update(i, { ...g, rx: Math.max(0.01, Math.abs(f.x - d.start.x)), ry: Math.max(0.01, Math.abs(f.y - d.start.y)) }, key);
    } else {
      // Radii and rotation: the pointer in the oval's own (rotated) frame.
      const a = (g.angle * Math.PI) / 180;
      const px = (f.x - g.centre[0]) * aspect, py = f.y - g.centre[1];
      const u = px * Math.cos(a) + py * Math.sin(a);
      const v = -px * Math.sin(a) + py * Math.cos(a);
      if (d.what === "rx") update(i, { ...g, rx: Math.max(0.01, Math.abs(u) / aspect) }, key);
      else if (d.what === "ry") update(i, { ...g, ry: Math.max(0.01, Math.abs(v)) }, key);
      else update(i, { ...g, angle: Math.round((Math.atan2(py, px) * 180) / Math.PI) }, key);
    }
  };
  const onPointerUp = () => {
    // A part is done when the mouse is let go (a brush part after its stroke), so + / − can be
    // clicked straight away for the next.
    const w = drag.current?.what;
    const d0 = drag.current;
    if (d0?.what === "object") {
      drag.current = null;
      if (d0.target === "new") setTool(null);
      if (d0.target === "part") setPartMode(null);
      findObject(d0.target, d0.stroke);
      redraw((n) => n + 1);
      return;
    }
    if (w === "new") {
      // A click on the photo, not a drag: the picked part let go, else the picked mask (the
      // other pins come back); with nothing picked, the Masks tool closes (Chris, 8 Dec).
      if (selPart !== null) setSelPart(null);
      else if (sel) setPicked(-1);
      // (Not while a new layer's type waits for its first drag.)
      else if (!tool) onClose?.();
    }
    if (w === "draw-part" || w === "paint-part") {
      setPartMode(null);
      brushPart.current = null;
    }
    drag.current = null;
  };

  // `side` tells a pair apart (an oval's two rx and two ry handles), so each keeps its own element.
  const handle = (x: number, y: number, i: number, what: "move" | "full" | "zero" | "rx" | "ry" | "rotate" | "feather" | "mid", cls = "", side = "") =>
    what === "feather" ? (
      <circle key={`${i}-${what}`} className={`gradient-handle gradient-handle--feather ${cls}`} cx={x} cy={y} r={5} onPointerDown={(e) => startHandle(e, i, what)} />
    ) : (
    <rect
      key={`${i}-${what}${side}`}
      className={`gradient-handle ${cls}`}
      x={x - 5}
      y={y - 5}
      width={10}
      height={10}
      onPointerDown={(e) => startHandle(e, i, what)}
    />
  );
  /** A linear's middle handle (a diamond on the middle line, beside the pin): drags the full and
   *  zero lines apart or together. */
  const midHandle = (mx: number, my: number, fx: number, fy: number, zx: number, zy: number, down: (e: React.PointerEvent) => void) => {
    const len = Math.hypot(zx - fx, zy - fy) || 1;
    const x = mx - ((zy - fy) / len) * 34, y = my + ((zx - fx) / len) * 34;
    return (
      <rect key="mid" className="gradient-handle gradient-handle--mid" x={x - 5} y={y - 5} width={10} height={10} transform={`rotate(45 ${x} ${y})`} onPointerDown={down} />
    );
  };
  /** Where a radial's feather handle sits (pixels): on its inner oval, at a diagonal. */
  const featherAt = (g: Gradient, W: number, H: number): [number, number] => {
    const cx = g.centre[0] * W, cy = g.centre[1] * H;
    const inner = Math.max(0.02, 1 - g.feather / 100);
    const a = (g.angle * Math.PI) / 180;
    const u = g.rx * W * inner * Math.SQRT1_2, v = -g.ry * H * inner * Math.SQRT1_2;
    return [cx + u * Math.cos(a) - v * Math.sin(a), cy + u * Math.sin(a) + v * Math.cos(a)];
  };

  /** A pin by a bottom corner of the photo as shown (dx from the left edge, or from the right when
   *  negative; dy up from the bottom), in the photo space's pixels: on the picture even when it's
   *  cropped or turned. */
  // The masks' pins inside what they mask, in the layer's units (null: not known yet, or nothing
  // masked, and the pin stays where it was); one on top of another moves aside.
  const pw = p?.width ?? 0, ph = p?.height ?? 0;
  const keys = useMemo(() => gradients.map((g) => (INSIDE_PIN_KINDS.has(g.kind) ? maskKey(g) : null)), [gradients]);
  const insidePins = useMemo(() => {
    const taken: [number, number][] = [];
    return keys.map((k) => {
      const at = k ? pins[k] : null;
      if (!at || !pw) return null;
      let [x, y] = [at[0] * pw, at[1] * ph];
      for (let n = 0; n < 20 && taken.some(([tx, ty]) => Math.hypot(tx - x, ty - y) < 20); n++) x += 22;
      taken.push([x, y]);
      return [x, y] as [number, number];
    });
  }, [keys, pins, pw, ph]);
  const pinAt = (dx: number, dy: number): [number, number] => {
    if (!p) return [0, 0];
    const b = p.placed.shown;
    return p.placed.toSpace(dx >= 0 ? b.left + dx : b.left + b.width + dx, b.top + b.height + dy);
  };
  /** The gradient's lines (picked: with its handles), in the photo's pixels. */
  const shape = (g: Gradient, i: number) => {
    if (!p) return null;
    const on = i === picked;
    const W = p.width, H = p.height;
    if (g.kind === "brush" || g.kind === "object") {
      const stroke0 = g.strokes?.[0]?.points[0] ?? [0.5, 0.5];
      // An object's pin on the object found (its strokes can be a ring round it).
      const first: [number, number] = insidePins[i] ? [insidePins[i]![0] / W, insidePins[i]![1] / H] : [stroke0[0], stroke0[1]];
      // The picked brush mask shows where it's painted (red), as Lightroom's overlay; erasing in grey.
      return (
        <g key={i} className={on ? "gradient-shape gradient-shape--on" : "gradient-shape"}>
          <circle
            className="gradient-pin"
            cx={first[0] * W}
            cy={first[1] * H}
            r={6}
            onPointerDown={(e) => {
              e.stopPropagation();
              setPicked(i);
            }}
          />
        </g>
      );
    }
    if (g.kind === "depth" || isRange(g.kind) || g.kind === "sky" || g.kind === "parts") {
      // A depth, luminosity or colour mask has no shape to draw either: a pin along the bottom left
      // for each (D, L, C), to pick it (the subject's pins are along the bottom right, the layers
      // top right, the zoom top left).
      const n = gradients.slice(0, i).filter((o) => o.kind === "depth" || isRange(o.kind) || o.kind === "sky" || o.kind === "parts").length;
      const [x, y] = insidePins[i] ?? pinAt(18 + n * 26, -18);
      return (
        <g key={i} className={on ? "gradient-shape gradient-shape--on" : "gradient-shape"}>
          <circle
            className="gradient-pin gradient-pin--depth"
            cx={x}
            cy={y}
            r={9}
            onPointerDown={(e) => {
              e.stopPropagation();
              setPicked(i);
            }}
          />
          <text className="gradient-pin__label" x={x} y={y + 4} textAnchor="middle">
            {g.kind === "luminosity" ? "L" : g.kind === "colour" ? "C" : g.kind === "sky" ? "☁" : g.kind === "parts" ? "P" : "D"}
          </text>
        </g>
      );
    }
    if (g.kind === "subject") {
      // No shape: a pin along the bottom right of the photo for each subject mask, to pick it
      // (S: on the subject, B: inverted, on the background). The zoom buttons are top left, the layers top right.
      const n = gradients.slice(0, i).filter((o) => o.kind === "subject").length;
      const [x, y] = insidePins[i] ?? pinAt(-18 - n * 26, -18);
      return (
        <g key={i} className={on ? "gradient-shape gradient-shape--on" : "gradient-shape"}>
          <circle
            className="gradient-pin gradient-pin--subject"
            cx={x}
            cy={y}
            r={9}
            onPointerDown={(e) => {
              e.stopPropagation();
              setPicked(i);
            }}
          />
          <text className="gradient-pin__label" x={x} y={y + 4} textAnchor="middle">
            {g.invert ? "B" : "S"}
          </text>
        </g>
      );
    }
    if (g.kind === "linear") {
      const [fx, fy, zx, zy] = [g.full[0] * W, g.full[1] * H, g.zero[0] * W, g.zero[1] * H];
      const len = Math.hypot(zx - fx, zy - fy) || 1;
      // Perpendicular, long enough to cross the photo.
      const nx = (-(zy - fy) / len) * (W + H), ny = ((zx - fx) / len) * (W + H);
      const line = (x: number, y: number, cls: string) => <line className={cls} x1={x - nx} y1={y - ny} x2={x + nx} y2={y + ny} />;
      // Dragging the middle line spreads the full and zero lines apart, or closer.
      const mx = (fx + zx) / 2, my = (fy + zy) / 2;
      return (
        <g key={i} className={on ? "gradient-shape gradient-shape--on" : "gradient-shape"}>
          {on && line(fx, fy, "gradient-line")}
          {on && line(mx, my, "gradient-line gradient-line--mid")}
          {on && (
            <line className="gradient-midhit" x1={mx - nx} y1={my - ny} x2={mx + nx} y2={my + ny} onPointerDown={(e) => startHandle(e, i, "mid")} />
          )}
          {on && line(zx, zy, "gradient-line")}
          {on && handle(fx, fy, i, "full")}
          {on && handle(zx, zy, i, "zero")}
          {on && midHandle(mx, my, fx, fy, zx, zy, (e) => startHandle(e, i, "mid"))}
          <circle className="gradient-pin" cx={mx} cy={my} r={6} onPointerDown={(e) => startHandle(e, i, "move")} />
        </g>
      );
    }
    const cx = g.centre[0] * W, cy = g.centre[1] * H, rx = g.rx * W, ry = g.ry * H;
    const inner = 1 - g.feather / 100;
    const a = (g.angle * Math.PI) / 180;
    const at = (u: number, v: number): [number, number] => [cx + u * Math.cos(a) - v * Math.sin(a), cy + u * Math.sin(a) + v * Math.cos(a)];
    return (
      <g key={i} className={on ? "gradient-shape gradient-shape--on" : "gradient-shape"}>
        {on && <ellipse className="gradient-line" cx={cx} cy={cy} rx={rx} ry={ry} transform={`rotate(${g.angle} ${cx} ${cy})`} />}
        {on && inner > 0.02 && (
          <ellipse className="gradient-line gradient-line--mid" cx={cx} cy={cy} rx={rx * inner} ry={ry * inner} transform={`rotate(${g.angle} ${cx} ${cy})`} />
        )}
        {on && handle(...at(rx, 0), i, "rx", "", "+")}
        {on && handle(...at(-rx, 0), i, "rx", "", "-")}
        {on && handle(...at(0, ry), i, "ry", "", "+")}
        {on && handle(...at(0, -ry), i, "ry", "", "-")}
        {on && handle(...at(rx + 18, 0), i, "rotate", "gradient-handle--rotate")}
        {on && handle(...featherAt(g, W, H), i, "feather")}
        <circle className="gradient-pin" cx={cx} cy={cy} r={6} onPointerDown={(e) => startHandle(e, i, "move")} />
      </g>
    );
  };

  // What's shown over the photo: the picked mask in red, or a depth mask's own depth picture.
  const shownOverlay = sel?.kind === "depth" && showDepth ? depthImage : overlay;

  return (
    <div
      className={`remove-layer gradient-layer${brushing ? " gradient-layer--brush" : ""}${picking && (rangeShape || sel?.kind === "depth") ? " gradient-layer--pick" : ""}`}
      style={spaceHeld ? { cursor: "grab", pointerEvents: "none" } : spinCursor && !brushing ? { cursor: spinCursor } : undefined}
      ref={layer}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerLeave={() => {
        setCursor(null);
        if (spinCursor && drag.current?.what !== "spin") setSpinCursor(null);
        if (scopeOpen) setPhotoHoverAt(null);
      }}
    >
      {p && (
        // The photo space (photoFrame.ts): the overlay and the shapes over the photo as shown.
        <div className="photo-space" style={p.placed.style}>
      {shownOverlay && (
        <img className="gradient-subject" src={shownOverlay} alt="" draggable={false} style={{ left: 0, top: 0, width: p.width, height: p.height, clipPath: p.placed.clip }} />
      )}
      {(() => {
        // A margin round the photo (same coordinates inside): pins and lines off the photo are in the
        // SVG's own box, as WebKitGTK only repaints that box and left copies behind when they moved.
        // Smaller when the photo space is turned or warped: a keystone's perspective runs away far
        // out from the photo, and the lines needn't reach that far.
        const m = p.placed.warped ? SVG_MARGIN_WARPED : SVG_MARGIN;
        return (
        <svg
          className="gradient-svg"
          style={{ left: -m, top: -m, width: p.width + 2 * m, height: p.height + 2 * m }}
          viewBox={`${-m} ${-m} ${p.width + 2 * m} ${p.height + 2 * m}`}
        >
          {/* A mask picked: only its pins (the others come back when it's let go). */}
          {gradients.map((g, i) => (sel && i !== picked ? null : shape(g, i)))}
          {/* People one by one: a number over each person's head while a People or Parts mask is
              picked (lit: in the mask); a click ticks them, as the bar's numbers do. */}
          {whoShape &&
            heads &&
            heads.length > 1 &&
            heads.map((b, k) => {
              const on = whoShape.people?.includes(k) ?? false;
              const [x, y] = [((b[0] + b[2]) / 2) * p.width, Math.max(12, b[1] * p.height - 14)];
              return (
                <g key={`who${k}`} className={on ? "gradient-person gradient-person--on" : "gradient-person"} style={{ pointerEvents: "auto", cursor: "pointer" }}
                  onPointerDown={(e) => {
                    e.stopPropagation();
                    tickPerson(k);
                  }}
                >
                  <circle cx={x} cy={y} r={11} />
                  <text x={x} y={y + 4} textAnchor="middle">
                    {k + 1}
                  </text>
                </g>
              );
            })}
          {/* The picked mask's linear and radial parts, dashed (cyan added, orange taken away). */}
          {/* The stroke being painted, in red (grey erasing) at the brush's size, until it's let go: the
              engine's exact overlay is worked out only once the brush stops, so it showed nothing meanwhile. */}
          {(() => {
            const d = drag.current;
            if (!d || (d.what !== "paint" && d.what !== "paint-part" && d.what !== "object")) return null;
            const pts = d.stroke.points;
            const width = d.stroke.size * 2 * p.width;
            return (
              <path
                className={`gradient-live-stroke${d.stroke.erase ? " gradient-live-stroke--erase" : ""}`}
                d={pts.map(([x, y], k) => `${k ? "L" : "M"}${(x * p.width).toFixed(1)},${(y * p.height).toFixed(1)}`).join(" ") + (pts.length === 1 ? " l0.01,0" : "")}
                strokeWidth={width}
              />
            );
          })()}
          {sel?.parts?.map((pt, k) => {
            const s = pt.shape;
            const W = p.width, H = p.height;
            const cls = `gradient-part${pt.subtract ? " gradient-part--subtract" : ""}`;
            const on = selPart === k;
            // A part picked: only its pins.
            if (selPart !== null && !on) return null;
            // A part's pin picks it (and drags it); its handles, once picked, reshape it.
            const startPart = (e: React.PointerEvent, what: "move" | "full" | "zero" | "rx" | "ry" | "rotate" | "feather" | "mid") => {
              e.stopPropagation();
              if (e.button !== 0) return;
              const f = toFraction(e);
              if (!f) return;
              setSelPart(k);
              drag.current = what === "move" ? { what: "part-move", part: k, start: f, orig: s } : { what: "part-handle", part: k, handle: what, start: f, orig: s };
              layer.current?.setPointerCapture(e.pointerId);
            };
            const partHandle = (x: number, y: number, what: "full" | "zero" | "rx" | "ry" | "rotate" | "feather" | "mid", extra = "", side = "") =>
              what === "feather" ? (
                <circle key={what} className="gradient-handle gradient-handle--part gradient-handle--feather" cx={x} cy={y} r={5} onPointerDown={(e) => startPart(e, what)} />
              ) : (
              // Keyed by which handle it is (and its side), not where: keyed by position, every move swapped
              // it for a new square and WebKitGTK left the old ones painted (a trail on a part's handles).
              <rect key={what + side} className={`gradient-handle gradient-handle--part ${extra}`} x={x - 5} y={y - 5} width={10} height={10} onPointerDown={(e) => startPart(e, what)} />
            );
            if (s.kind === "linear") {
              const [fx, fy, zx, zy] = [s.full[0] * W, s.full[1] * H, s.zero[0] * W, s.zero[1] * H];
              const len = Math.hypot(zx - fx, zy - fy) || 1;
              const nx = (-(zy - fy) / len) * (W + H), ny = ((zx - fx) / len) * (W + H);
              const mx = (fx + zx) / 2, my = (fy + zy) / 2;
              return (
                <g key={k}>
                  {on && <line className={cls} x1={fx - nx} y1={fy - ny} x2={fx + nx} y2={fy + ny} />}
                  <line className={cls} x1={mx - nx} y1={my - ny} x2={mx + nx} y2={my + ny} />
                  {on && <line className="gradient-midhit" x1={mx - nx} y1={my - ny} x2={mx + nx} y2={my + ny} onPointerDown={(e) => startPart(e, "mid")} />}
                  {on && <line className={cls} x1={zx - nx} y1={zy - ny} x2={zx + nx} y2={zy + ny} />}
                  {on && partHandle(fx, fy, "full")}
                  {on && partHandle(zx, zy, "zero")}
                  {on && midHandle(mx, my, fx, fy, zx, zy, (e) => startPart(e, "mid"))}
                  <circle className={`gradient-pin gradient-pin--part${pt.subtract ? " gradient-pin--subtract" : ""}${on ? " is-on" : ""}`} cx={mx} cy={my} r={5} onPointerDown={(e) => startPart(e, "move")} />
                </g>
              );
            }
            if (s.kind === "radial") {
              const cx = s.centre[0] * W, cy = s.centre[1] * H, rx = s.rx * W, ry = s.ry * H;
              const a = (s.angle * Math.PI) / 180;
              const at = (u: number, v: number): [number, number] => [cx + u * Math.cos(a) - v * Math.sin(a), cy + u * Math.sin(a) + v * Math.cos(a)];
              return (
                <g key={k}>
                  <ellipse className={cls} cx={cx} cy={cy} rx={rx} ry={ry} transform={`rotate(${s.angle} ${cx} ${cy})`} />
                  {on && partHandle(...at(rx, 0), "rx", "", "+")}
                  {on && partHandle(...at(-rx, 0), "rx", "", "-")}
                  {on && partHandle(...at(0, ry), "ry", "", "+")}
                  {on && partHandle(...at(0, -ry), "ry", "", "-")}
                  {on && 1 - s.feather / 100 > 0.02 && (
                    <ellipse className={cls} cx={cx} cy={cy} rx={rx * (1 - s.feather / 100)} ry={ry * (1 - s.feather / 100)} transform={`rotate(${s.angle} ${cx} ${cy})`} />
                  )}
                  {on && partHandle(...at(rx + 18, 0), "rotate", "gradient-handle--rotate")}
                  {on && partHandle(...featherAt(s, W, H), "feather")}
                  <circle className={`gradient-pin gradient-pin--part${pt.subtract ? " gradient-pin--subtract" : ""}${on ? " is-on" : ""}`} cx={cx} cy={cy} r={5} onPointerDown={(e) => startPart(e, "move")} />
                </g>
              );
            }
            return null;
          })}
          {brushing && cursor && !spaceHeld && (
            <g className={`gradient-cursor${erasing ? " gradient-cursor--erase" : ""}`}>
              <circle cx={cursor.x * p.width} cy={cursor.y * p.height} r={brushSize / 2} />
              <circle cx={cursor.x * p.width} cy={cursor.y * p.height} r={(brushSize / 2) * (1 - brushFeather / 100)} className="gradient-cursor__inner" />
            </g>
          )}
          {/* A point hovered in the Depth Scope, marked where it is on the photo. */}
          {scopeOpen && scopeHover && (
            <g className="scope-hover" transform={`translate(${(scopeHover.u * p.width).toFixed(1)} ${(scopeHover.v * p.height).toFixed(1)})`}>
              <circle r={8} />
              <line x1={-14} y1={0} x2={14} y2={0} />
              <line x1={0} y1={-14} x2={0} y2={14} />
            </g>
          )}
        </svg>
        );
      })()}
        </div>
      )}
      {p && pickTip && (
        <div className="depth-tip" style={{ left: pickTip.x, top: pickTip.y }}>
          {pickTip.text}
        </div>
      )}
      {/* The layers: each mask, its own shape and the shapes added (+) or taken away (−). */}
      {(
        <div ref={layersBox.ref} style={spaceHeld ? { ...layersBox.style, pointerEvents: "auto" } : layersBox.style} className="masklayers masklayers--masks" onPointerDown={(e) => e.stopPropagation()}>
          <div className="masklayers__title">
            <span className="masklayers__name">
              <BarGrip bar={layersBox} />
              Masks
            </span>
            {onShowMask && (
              <label className="masklayers__show" title="Show the picked mask in red over the photo">
                <input type="checkbox" checked={showMask} onChange={onShowMask} disabled={!sel} />
                Show mask
              </label>
            )}
          </div>
          {/* A new layer: its type (Subject at once; the others drawn on the photo). */}
          <div className="masklayers__new">
            <button type="button" onClick={() => startLayer("subject")} title="New subject layer: the photo's main subject, found for you (pasted onto other photos, each finds its own, until it has + / − shapes)">
              <UserRound size={14} />
            </button>
            <button type="button" onClick={() => startLayer("depth")} title="New depth layer: everything between a near and a far distance, found for you (Pick on the bar calibrates it)">
              <Mountain size={14} />
            </button>
            <button type="button" onClick={() => startLayer("luminosity")} title="New luminosity layer: everything between a dark and a bright tone (Pick a tone on the photo, or drag the band's ends)">
              <SunMedium size={14} />
            </button>
            <button type="button" onClick={() => startLayer("colour")} title="New colour layer: everything near a colour you click on the photo (Shift-click: add a colour; Alt-click: take one off)">
              <Palette size={14} />
            </button>
            <button type="button" onClick={() => startLayer("parts")} title="New people parts layer: face skin, body skin, hair, clothes or the whole person, found for you (tick them on the bar)">
              <PersonStanding size={14} />
            </button>
            <button type="button" onClick={() => startLayer("sky")} title="New sky layer: the sky, found for you (pasted onto other photos, each finds its own)">
              <Cloud size={14} />
            </button>
            <button type="button" className={tool === "object" ? "is-on" : undefined} onClick={() => startLayer("object")} title="New object layer: paint round an object, or right over it, and it's found for you">
              <BoxSelect size={14} />
            </button>
            <button type="button" className={tool === "brush" ? "is-on" : undefined} onClick={() => startLayer("brush")} title="New brush layer: paint on the photo (Alt: erase)">
              <Paintbrush size={14} />
            </button>
            <button type="button" className={tool === "linear" ? "is-on" : undefined} onClick={() => startLayer("linear")} title="New linear layer: drag on the photo from full effect to none (hold Shift to keep it level, upright or at 45°)">
              <LinearGradientIcon size={14} />
            </button>
            <button type="button" className={tool === "radial" ? "is-on" : undefined} onClick={() => startLayer("radial")} title="New radial layer: drag on the photo from the centre out">
              <RadialGradientIcon size={14} />
            </button>
          </div>
          {gradients.map((g, i) => {
            const on = i === picked;
            return (
              <div key={i} className={`masklayers__mask${on ? " is-on" : ""}`}>
                <div className="masklayers__row masklayers__row--mask" onClick={() => pickLayer(i, null)}>
                  <button
                    type="button"
                    className={g.hidden ? "masklayers__eye is-off" : "masklayers__eye"}
                    title={g.hidden ? "Show this mask's effect" : "Hide this mask's effect"}
                    onClick={(e) => {
                      e.stopPropagation();
                      update(i, { ...g, hidden: !g.hidden }, null);
                    }}
                  >
                    {g.hidden ? <EyeOff size={12} /> : <Eye size={12} />}
                  </button>
                  <span className={g.hidden ? "masklayers__name is-off" : "masklayers__name"}>Mask {i + 1}</span>
                  <button
                    type="button"
                    className={on && (partMenu === "add" || (partMode && !partMode.subtract)) ? "is-on" : undefined}
                    title="Add another shape to this mask"
                    onClick={(e) => {
                      e.stopPropagation();
                      pickLayer(i, null, on && partMenu === "add" ? null : "add");
                    }}
                  >
                    <Plus size={12} />
                  </button>
                  <button
                    type="button"
                    className={on && (partMenu === "subtract" || partMode?.subtract) ? "is-on" : undefined}
                    title="Take a shape away from this mask"
                    onClick={(e) => {
                      e.stopPropagation();
                      pickLayer(i, null, on && partMenu === "subtract" ? null : "subtract");
                    }}
                  >
                    <Minus size={12} />
                  </button>
                  <button
                    type="button"
                    className={g.invert ? "is-on" : undefined}
                    title={g.invert ? "Inverted: the effect everywhere but the mask (click: back)" : "Invert the mask: the effect everywhere but where it is"}
                    onClick={(e) => {
                      e.stopPropagation();
                      update(i, { ...g, invert: !g.invert }, null);
                    }}
                  >
                    <Contrast size={12} />
                  </button>
                  <button
                    type="button"
                    className="masklayers__x"
                    title="Delete this mask"
                    onClick={(e) => {
                      e.stopPropagation();
                      remove(i);
                    }}
                  >
                    <X size={12} />
                  </button>
                </div>
                {on && partMenu && (
                  <div className="masklayers__kinds">
                    {!hasSubject(g) && (
                      <button type="button" onClick={() => choosePart("subject")}>
                        <UserRound size={12} /> Subject
                      </button>
                    )}
                    {!(g.kind === "depth" || g.parts?.some((p) => p.shape.kind === "depth")) && (
                      <button type="button" onClick={() => choosePart("depth")}>
                        <Mountain size={12} /> Depth
                      </button>
                    )}
                    <button type="button" onClick={() => choosePart("parts")}>
                      <PersonStanding size={12} /> People parts
                    </button>
                    {!(g.kind === "sky" || g.parts?.some((p) => p.shape.kind === "sky")) && (
                      <button type="button" onClick={() => choosePart("sky")}>
                        <Cloud size={12} /> Sky
                      </button>
                    )}
                    <button type="button" onClick={() => choosePart("object")}>
                      <BoxSelect size={12} /> Object
                    </button>
                    <button type="button" onClick={() => choosePart("luminosity")}>
                      <SunMedium size={12} /> Luminosity
                    </button>
                    <button type="button" onClick={() => choosePart("colour")}>
                      <Palette size={12} /> Colour
                    </button>
                    <button type="button" onClick={() => choosePart("brush")}>
                      <Paintbrush size={12} /> Brush
                    </button>
                    <button type="button" onClick={() => choosePart("linear")}>
                      <LinearGradientIcon size={12} /> Linear
                    </button>
                    <button type="button" onClick={() => choosePart("radial")}>
                      <RadialGradientIcon size={12} /> Radial
                    </button>
                  </div>
                )}
                <div
                  className={`masklayers__row masklayers__row--part${on && selPart === null ? " is-on" : ""}`}
                  onClick={() => pickLayer(i, null)}
                >
                  {kindIcon(g.kind)} {kindName(g)}
                </div>
                {g.parts?.map((pt, k) => (
                  <div
                    key={k}
                    className={`masklayers__row masklayers__row--part${pt.subtract ? " masklayers__row--subtract" : ""}${on && selPart === k ? " is-on" : ""}`}
                    onClick={() => pickLayer(i, k)}
                    title="Pick this shape (Delete: take it off)"
                  >
                    <span className="masklayers__sign">{pt.subtract ? "−" : "+"}</span>
                    {kindIcon(pt.shape.kind)} {kindName(pt.shape)}
                    {on && (
                      <button
                        type="button"
                        className={`masklayers__inv${pt.shape.invert ? " is-on" : ""}`}
                        title={pt.shape.invert ? "This shape inverted (click: back)" : "Invert this shape"}
                        onClick={(e) => {
                          e.stopPropagation();
                          setParts((g.parts ?? []).map((q, j) => (j === k ? { ...q, shape: { ...q.shape, invert: !q.shape.invert } } : q)), null);
                        }}
                      >
                        <Contrast size={11} />
                      </button>
                    )}
                    {on && (
                      <button
                        type="button"
                        className="masklayers__x"
                        title="Take this shape off the mask"
                        onClick={(e) => {
                          e.stopPropagation();
                          removePart(k);
                        }}
                      >
                        <X size={11} />
                      </button>
                    )}
                  </div>
                ))}
              </div>
            );
          })}
        </div>
      )}
      {/* The Depth Scope: the photo as a 3D point cloud, with this depth mask's near and far
          planes. Its own chunk (lazy), so the main bundle doesn't grow. */}
      {scopeOpen && sel?.kind === "depth" && path && (
        <Suspense fallback={null}>
          <DepthScope
            path={path}
            depthColours
            planes={{
              near: sel.near ?? DEPTH_NEAR,
              far: sel.far ?? DEPTH_FAR,
              fadeNear: sel.fade ?? DEPTH_FADE,
              fadeFar: sel.fade ?? DEPTH_FADE,
            }}
            onPlanesChange={(p, key) => update(picked, { ...sel, near: p.near, far: p.far, fade: p.fadeNear ?? sel.fade }, key)}
            onPick={(control, mods) => pickDepth(control, mods.widen, mods.edge)}
            hoverUV={photoHover}
            onHoverUV={setScopeHover}
            onClose={() => setScopeOpen(false)}
          />
        </Suspense>
      )}
      {/* The bar: only with something in it (brush settings, a new layer's hint, the picked layer's). */}
      {(brushing || tool || sel) && (
      <div ref={maskBar.ref} style={spaceHeld ? { ...maskBar.style, pointerEvents: "auto" } : maskBar.style} className="cropbar removebar gradientbar" onPointerDown={(e) => e.stopPropagation()}>
        <BarGrip bar={maskBar} />
        {brushing && (
          <>
            <label className="gradientbar__slider" title="Brush size ( [ smaller, ] larger )">
              <span>Size</span>
              <HSlider min={BRUSH_PX_MIN} max={BRUSH_PX_MAX} step={1} value={brushSize} reset={BRUSH_SIZE_PX} onChange={(v) => setBrushSize(Math.round(v))} aria-label="Brush size" />
              <span className="gradientbar__value">{brushSize}</span>
            </label>
{!painting && (
              <>
            <label className="gradientbar__slider" title="Brush feather: how soft its edge is, also on the strokes painted ( Shift+[ harder, Shift+] softer )">
              <span>Feather</span>
              <HSlider min={0} max={100} step={1} value={brushFeather} reset={BRUSH_FEATHER} onChange={setFeatherLive} aria-label="Brush feather" />
              <span className="gradientbar__value">{brushFeather}</span>
            </label>
            <label className="check" title="Erase from the brush mask (or hold Alt while painting)">
              <input type="checkbox" checked={brushErase} onChange={() => setBrushErase((v) => !v)} />
              Erase
            </label>
              </>
            )}
          </>
        )}
        {objectNote && <span className="removebar__keys">{objectNote}</span>}
        {tool ? (
          <span className="removebar__keys">
            {tool === "object" ? "New object layer: paint round an object, or right over it" : tool === "brush" ? "New brush layer: paint on the photo (Alt: erase)" : tool === "linear" ? "New linear layer: drag from full effect to none (Shift: keep it straight)" : "New radial layer: drag from the centre out"}
          </span>
        ) : sel ? (
          <>
            {sel.kind === "depth" && (
              <>
                <button
                  type="button"
                  className={picking ? "is-on" : undefined}
                  onClick={() => setPicking((v) => !v)}
                  title="Pick: click the photo to put the band at that depth, its width kept (Shift-click: widen it to include the click; Alt-click: move the end nearer the click; Esc: done)"
                >
                  <Pipette size={13} /> Pick
                </button>
                <button
                  type="button"
                  className={scopeOpen ? "is-on" : undefined}
                  onClick={() => setScopeOpen((v) => !v)}
                  disabled={!path}
                  title="Depth Scope: the photo as a 3D point cloud, with this band's near and far planes in it (drag a plane or its label to move it; click a point to Pick there)"
                >
                  <Cuboid size={13} /> 3D
                </button>
                <label className="check" title="Show the photo's depth as a picture over it: warm where it's near, cool where it's far, the band yellow">
                  <input type="checkbox" checked={showDepth} onChange={() => setShowDepth((v) => !v)} />
                  Show depth
                </label>
                <DepthQualityPick />
                <label className="gradientbar__slider gradientbar__slider--depth" title="The band: near on the left, far on the right (1 nearest, 0 farthest). Drag either end">
                  <span>Near</span>
                  <DepthRangeBar
                    near={sel.near ?? DEPTH_NEAR}
                    far={sel.far ?? DEPTH_FAR}
                    onChange={(n, f, key) => update(picked, { ...sel, near: n, far: f }, key)}
                  />
                  <span>Far</span>
                  {/* The band in metres (the far end is where the sky sits): the same numbers in
                      the units a lens works in. */}
                  {scene && (
                    <span className="gradientbar__value depthbar__metres" title="The band's distances in metres: the near end and the far end (the sky is at infinity)">
                      {metresText(metresOf(sel.near ?? DEPTH_NEAR, scene))} – {metresText(metresOf(sel.far ?? DEPTH_FAR, scene))}
                    </span>
                  )}
                </label>
                <label className="gradientbar__slider" title="Fade: how gradually the band eases off beyond Near and Far (double-click: back to the start)">
                  <span>Fade</span>
                  <HSlider
                    min={0}
                    max={100}
                    step={1}
                    value={Math.round((sel.fade ?? DEPTH_FADE) * 100)}
                    reset={Math.round(DEPTH_FADE * 100)}
                    onChange={(v) => update(picked, { ...sel, fade: v / 100 }, `gradient:${picked}:fade`)}
                    aria-label="Fade"
                  />
                  <span className="gradientbar__value">{Math.round((sel.fade ?? DEPTH_FADE) * 100)}</span>
                </label>
                <label className="gradientbar__slider" title="Feather: how soft the band's edge is beyond its Fade (double-click: none)">
                  <span>Feather</span>
                  <HSlider
                    min={0}
                    max={100}
                    step={1}
                    value={sel.feather}
                    reset={0}
                    onChange={(v) => update(picked, { ...sel, feather: v }, `gradient:${picked}:feather`)}
                    aria-label="Feather"
                  />
                  <span className="gradientbar__value">{Math.round(sel.feather)}</span>
                </label>
              </>
            )}
            {rangeShape && (
              <>
                <button
                  type="button"
                  className={picking ? "is-on" : undefined}
                  onClick={() => setPicking((v) => !v)}
                  disabled={!rangeAt}
                  title={
                    rangeShape.kind === "luminosity"
                      ? "Pick: click the photo to put the band at that tone, its width kept (Shift-click: widen it to include the click; Alt-click: move the end nearer the click; Esc: done)"
                      : "Pick: click the photo to pick that colour (Shift-click: add another colour; Alt-click: take off the picked colour nearest the click; Esc: done)"
                  }
                >
                  <Pipette size={13} /> Pick
                </button>
                {rangeShape.kind === "luminosity" ? (
                  <>
                    <label className="gradientbar__slider gradientbar__slider--depth" title="The band: dark tones on the left, bright on the right. Drag either end">
                      <span>Dark</span>
                      <LuminosityBar
                        bright={rangeShape.near ?? LUM_BRIGHT}
                        dark={rangeShape.far ?? LUM_DARK}
                        onChange={(b, d, key) => updateRange({ ...rangeShape, near: b, far: d }, key)}
                      />
                      <span>Bright</span>
                      <span className="gradientbar__value">
                        {Math.round((rangeShape.far ?? LUM_DARK) * 100)}–{Math.round((rangeShape.near ?? LUM_BRIGHT) * 100)}
                      </span>
                    </label>
                    <label className="gradientbar__slider" title="Fade: how gradually the band eases off beyond its ends (double-click: back to the start)">
                      <span>Fade</span>
                      <HSlider
                        min={0}
                        max={100}
                        step={1}
                        value={Math.round((rangeShape.fade ?? LUM_FADE) * 100)}
                        reset={Math.round(LUM_FADE * 100)}
                        onChange={(v) => updateRange({ ...rangeShape, fade: v / 100 }, `gradient:${picked}:${selPart ?? "own"}:fade`)}
                        aria-label="Fade"
                      />
                      <span className="gradientbar__value">{Math.round((rangeShape.fade ?? LUM_FADE) * 100)}</span>
                    </label>
                  </>
                ) : (
                  <>
                    <span className="gradientbar__swatches" title="The colours picked (click one to take it off)">
                      {(rangeShape.colours ?? []).length === 0 && <span className="removebar__keys">Click a colour on the photo</span>}
                      {(rangeShape.colours ?? []).map((c, k) => (
                        <button
                          key={k}
                          type="button"
                          className="gradientbar__swatch"
                          style={{ background: labCss(c) }}
                          title="Take this colour off"
                          onClick={() => updateRange({ ...rangeShape, colours: (rangeShape.colours ?? []).filter((_, j) => j !== k) }, null)}
                        />
                      ))}
                    </span>
                    <label className="gradientbar__slider" title="Range: how close a colour has to be to a picked one to be in the mask (double-click: back to the start)">
                      <span>Range</span>
                      <HSlider
                        min={0}
                        max={100}
                        step={1}
                        value={Math.round(rangeShape.range ?? COLOUR_RANGE)}
                        reset={COLOUR_RANGE}
                        onChange={(v) => updateRange({ ...rangeShape, range: v }, `gradient:${picked}:${selPart ?? "own"}:range`)}
                        aria-label="Range"
                      />
                      <span className="gradientbar__value">{Math.round(rangeShape.range ?? COLOUR_RANGE)}</span>
                    </label>
                  </>
                )}
              </>
            )}
            {peopleShape && (
              <>
                {PEOPLE_PARTS.map((pp) => (
                  <label key={pp.id} className="check" title={`Include ${pp.label.toLowerCase()} in the mask`}>
                    <input type="checkbox" checked={(peopleShape.peopleParts ?? []).includes(pp.id)} onChange={() => tickPart(pp.id)} disabled={!partsMask} />
                    {pp.label}
                  </label>
                ))}
                {partsNote && <span className="removebar__keys">{partsNote}</span>}
              </>
            )}
            {whoShape && heads && heads.length > 1 && (
              <span className="gradientbar__people" title="Which people: tick one or more (the numbers are on their heads); All: everyone">
                <span>People</span>
                <button type="button" className={(whoShape.people?.length ?? 0) === 0 ? "is-on" : undefined} onClick={() => tickPerson(null)}>
                  All
                </button>
                {heads.map((_, k) => (
                  <button key={k} type="button" className={whoShape.people?.includes(k) ? "is-on" : undefined} onClick={() => tickPerson(k)} title={`Person ${k + 1}`}>
                    {k + 1}
                  </button>
                ))}
                {whoNote && <span className="removebar__keys">{whoNote}</span>}
              </span>
            )}
            {(sel.kind === "sky" || sel.kind === "parts") && selPart === null && (
              <label className="gradientbar__slider" title="Feather: how soft the mask's edge is (double-click: none)">
                <span>Feather</span>
                <HSlider
                  min={0}
                  max={100}
                  step={1}
                  value={sel.feather}
                  reset={0}
                  onChange={(v) => update(picked, { ...sel, feather: v }, `gradient:${picked}:feather`)}
                  aria-label="Feather"
                />
                <span className="gradientbar__value">{Math.round(sel.feather)}</span>
              </label>
            )}
            {sel.kind === "object" && selPart === null && (
              <>
                <label className="gradientbar__slider" title="Feather: how soft the object's edge is (double-click: none)">
                  <span>Feather</span>
                  <HSlider
                    min={0}
                    max={100}
                    step={1}
                    value={sel.feather}
                    reset={0}
                    onChange={(v) => update(picked, { ...sel, feather: v }, `gradient:${picked}:feather`)}
                    aria-label="Feather"
                  />
                  <span className="gradientbar__value">{Math.round(sel.feather)}</span>
                </label>
                <span className="removebar__keys">Paint again to find a different object</span>
              </>
            )}
            {sel.kind === "subject" && (
              <>
                <label className="gradientbar__slider" title="Feather: how soft the mask's edge is (0: the model's own edge; double-click: back to the start)">
                  <span>Feather</span>
                  <HSlider
                    min={0}
                    max={100}
                    step={1}
                    value={sel.feather}
                    reset={SUBJECT_FEATHER}
                    onChange={(v) => update(picked, { ...sel, feather: v }, `gradient:${picked}:feather`)}
                    aria-label="Feather"
                  />
                  <span className="gradientbar__value">{Math.round(sel.feather)}</span>
                </label>
              </>
            )}
            {sel.kind === "radial" && (
              <>
                <label className="gradientbar__slider" title="Feather: how soft its edge is">
                  <span>Feather</span>
                  <HSlider min={0} max={100} step={1} value={sel.feather} reset={50}
                    onChange={(v) => update(picked, { ...sel, feather: v }, `gradient:${picked}:feather`)} aria-label="Feather" />
                  <span className="gradientbar__value">{Math.round(sel.feather)}</span>
                </label>
              </>
            )}
            {partMode && (
              <span className="removebar__keys">
                {partMode.subtract ? "Subtracting" : "Adding"}:{" "}
                {partMode.kind === "object" ? "paint round an object, or right over it" : partMode.kind === "brush" ? "paint on the photo" : partMode.kind === "linear" ? "drag from full to none (Shift: keep it straight)" : "drag from the centre out"}
              </span>
            )}
            <button
              type="button"
              onClick={() => (selPart !== null && sel.parts?.[selPart] ? removePart(selPart) : remove(picked))}
              title={selPart !== null && sel.parts?.[selPart] ? "Take the picked part off this mask (Delete)" : "Delete this mask (Delete)"}
            >
              <Trash2 size={13} />
            </button>
          </>
        ) : null}
      </div>
      )}
    </div>
  );
}
