/**
 * Timelapse mode (Chris, 15 Dec 2026, plan "RapidOne Timelapse mode plan"): a folder of frames edited as
 * one sequence in Edit. A few frames are keyframes (edited on purpose); every other frame's edit is
 * ramped between the keyframes either side of it, and Deflicker adds a small exposure correction on
 * top. Our own code: the ramp and deflicker rules come from Chris's RapidTimelapse (AGPL-3.0), rewritten
 * for RapidOne's own edit (Snapshot) rather than RapidRAW's .rrdata.
 *
 * Kept per folder in `sidecars/timelapse.json` (timelapse.rs), never in the frames' own `.rpd` files:
 * writing an edit rewrites a photo's whole `.rpd` (sidecar.rs `write_edit`), which would drop a keyframe
 * mark kept there. The ramped frames' edits are ordinary edits, saved to their `.rpd` like any photo's,
 * so the same folder still opens as it is in photography mode.
 */
import type { SliderDef } from "./adjustments";
import { DEFAULT_CURVES, type Curves } from "./curves.ts";
import { DEFAULT_GRADE, type Grade } from "./grade.ts";
import type { Gradient } from "./gradients";
import type { Snapshot } from "./history";
import { DEFAULT_MIXER, type Mixer } from "./mixer.ts";

/** The sequence's settings, as `sidecars/timelapse.json` holds them. */
export interface TimelapseFile {
  format: "rapidone-timelapse";
  version: 1;
  /** Keyframes, by file name (so the folder can move). */
  keyframes: string[];
  /** The Ramp group's sliders (RAMP_SLIDERS), by their short ids. */
  smoothing: number;
  deflicker: number;
  window: number;
  /** The top switch: Standard, or Holy Grail (not built yet, always "standard" for now). */
  kind: "standard" | "holyGrail";
  /** Which sliders the timeline draws (slider ids). */
  lines?: string[];
  /** Each frame's brightness (log2 of its camera picture's mean luminance), by file name, with the
   *  file's size so a replaced frame is measured again. */
  brightness?: Record<string, { size: number; ev: number }>;
  /** Render (Chris, 16 Dec): 1080p or 4K, always 16:9, and where the video frame sits on the picture
   *  (0..1 of how far it can move across / down; the frame is the biggest 16:9 that fits). */
  video?: VideoSettings;
}

export interface VideoSettings {
  uhd: boolean;
  /** A 9:16 video (Chris, 16 Dec): every other setting the same, 1080×1920 or 2160×3840. */
  portrait: boolean;
  x: number;
  y: number;
  /** Frames a second (Chris, 16 Dec): one of FRAME_RATES. */
  fps: number;
  /** Colour mode: only Rec.709 so far (more later, Chris 16 Dec). */
  colour: "rec709";
  /** Compression, as the fly-through's (Chris, 16 Dec): Standard CRF 18, High CRF 16. */
  quality: "standard" | "high";
}

export const FRAME_RATES = [24, 25, 30, 50, 60] as const;

export const DEFAULT_VIDEO: VideoSettings = { uhd: false, portrait: false, x: 0.5, y: 0.5, fps: 30, colour: "rec709", quality: "standard" };

/** The biggest 16:9 box (9:16 with `portrait`) in a w x h picture, moved by x / y (0..1): as fractions of the picture. */
export function videoBox(w: number, h: number, x: number, y: number, portrait = false): { left: number; top: number; width: number; height: number } {
  const clamp = (v: number) => Math.min(1, Math.max(0, v));
  const [aw, ah] = portrait ? [9, 16] : [16, 9];
  const wide = w * ah >= h * aw;
  const width = wide ? Math.min(1, (h * aw) / ah / w) : 1;
  const height = wide ? 1 : Math.min(1, (w * ah) / aw / h);
  return { left: (1 - width) * clamp(x), top: (1 - height) * clamp(y), width, height };
}

export const TIMELAPSE_FORMAT = "rapidone-timelapse";

export const DEFAULT_TIMELAPSE: TimelapseFile = {
  format: TIMELAPSE_FORMAT,
  version: 1,
  keyframes: [],
  smoothing: 50,
  deflicker: 0,
  window: 15,
  kind: "standard",
};

/** Reads `sidecars/timelapse.json`'s text; anything unreadable is the defaults. */
export function parseTimelapse(text: string | null): TimelapseFile {
  if (!text) return { ...DEFAULT_TIMELAPSE };
  try {
    const v = JSON.parse(text) as Partial<TimelapseFile>;
    if (v.format !== TIMELAPSE_FORMAT) return { ...DEFAULT_TIMELAPSE };
    const num = (x: unknown, d: number, lo: number, hi: number) => (typeof x === "number" && Number.isFinite(x) ? Math.min(hi, Math.max(lo, x)) : d);
    return {
      ...DEFAULT_TIMELAPSE,
      keyframes: Array.isArray(v.keyframes) ? v.keyframes.filter((k): k is string => typeof k === "string") : [],
      smoothing: num(v.smoothing, DEFAULT_TIMELAPSE.smoothing, 0, 100),
      deflicker: num(v.deflicker, DEFAULT_TIMELAPSE.deflicker, 0, 100),
      window: oddWindow(num(v.window, DEFAULT_TIMELAPSE.window, WINDOW_MIN, WINDOW_MAX)),
      kind: "standard",
      ...(Array.isArray(v.lines) ? { lines: v.lines.filter((l): l is string => typeof l === "string") } : {}),
      ...(v.brightness && typeof v.brightness === "object" ? { brightness: v.brightness } : {}),
      ...(v.video && typeof v.video === "object"
        ? {
            video: {
              uhd: v.video.uhd === true,
              portrait: v.video.portrait === true,
              x: num(v.video.x, DEFAULT_VIDEO.x, 0, 1),
              y: num(v.video.y, DEFAULT_VIDEO.y, 0, 1),
              fps: (FRAME_RATES as readonly number[]).includes(v.video.fps as number) ? (v.video.fps as number) : DEFAULT_VIDEO.fps,
              colour: "rec709",
              quality: v.video.quality === "high" ? "high" : "standard",
            },
          }
        : {}),
    };
  } catch {
    return { ...DEFAULT_TIMELAPSE };
  }
}

export function timelapseText(file: TimelapseFile): string {
  return JSON.stringify(file, null, 2) + "\n";
}

const WINDOW_MIN = 3;
const WINDOW_MAX = 61;
function oddWindow(n: number): number {
  const r = Math.round(n);
  return r % 2 === 0 ? r + 1 : r;
}

/**
 * The Ramp group in the bottom panel (timelapse only), laid out as Edit's groups: Shift+A selects it
 * (R is Crop's Shift letter, so the underlined key is the A), then hold S, D or W and use the arrows.
 * Its ids start "ramp:" so they never reach a photo's edit.
 */
export const RAMP_GROUP = "Ramp";
export const RAMP_KEY = "A";
const rs = (id: string, label: string, letter: string, r: Partial<SliderDef>): SliderDef => ({
  id,
  label,
  code: `Key${letter}`,
  modifier: "none",
  min: 0,
  max: 100,
  step: 1,
  coarseStep: 5,
  decimals: 0,
  neutral: 0,
  ...r,
});
export const RAMP_SLIDERS: SliderDef[] = [
  rs("ramp:smoothing", "Smoothing", "S", {
    neutral: DEFAULT_TIMELAPSE.smoothing,
    tooltip: "Smoothing: how the ramp eases in and out of each keyframe (0: a straight line, 100: fully eased)",
  }),
  rs("ramp:deflicker", "Deflicker", "D", {
    neutral: DEFAULT_TIMELAPSE.deflicker,
    tooltip: "Deflicker: how much of each frame's flicker is taken out (0: off). Keyframes are never changed",
  }),
  rs("ramp:window", "Window", "W", {
    min: WINDOW_MIN,
    max: WINDOW_MAX,
    step: 2,
    coarseStep: 10,
    neutral: DEFAULT_TIMELAPSE.window,
    fullName: true,
    tooltip: "Window: how many frames Deflicker averages over (more: only slow changes in light are kept)",
  }),
];

/** The Ramp sliders' values as the bottom panel shows them. */
export function rampValues(t: TimelapseFile): Record<string, number> {
  return { "ramp:smoothing": t.smoothing, "ramp:deflicker": t.deflicker, "ramp:window": t.window };
}

/** A Ramp slider moved (or nudged) to `value`: the settings with it. */
export function withRampValue(t: TimelapseFile, id: string, value: number): TimelapseFile {
  const def = RAMP_SLIDERS.find((d) => d.id === id);
  if (!def) return t;
  const v = Math.min(def.max, Math.max(def.min, value));
  if (id === "ramp:smoothing") return { ...t, smoothing: Math.round(v) };
  if (id === "ramp:deflicker") return { ...t, deflicker: Math.round(v) };
  return { ...t, window: oddWindow(v) };
}

/** Frames in order: natural sort by file name (frame_9 before frame_10), as RapidTimelapse did. */
export function naturalCompare(a: string, b: string): number {
  return a.localeCompare(b, undefined, { numeric: true, sensitivity: "base" });
}

// ---------------------------------------------------------------------------------------------------
// The ramp
// ---------------------------------------------------------------------------------------------------

/**
 * Edit sliders taken from the nearer keyframe, never ramped (no sensible "halfway"): the transform
 * sliders, the automatic straighten / lens marks, the vignette's whole-frame marker, and black and white. Everything
 * else in the edit's sliders is ramped.
 */
const CARRIED_SLIDERS = new Set(["rotate", "vertical", "horizontal", "scale", "autoTransform", "lensCorrect", "vignetteWholeFrame", "adaptiveWholeFrame", "profileOnFinished", "bw"]);

/** Mask fields that ramp (position, size, angle, feather and its local sliders); the rest of a mask
 *  (its kind, brush strokes, a found subject, colours) comes from the nearer keyframe. */
const MASK_RAMPED = new Set([
  "full",
  "zero",
  "centre",
  "rx",
  "ry",
  "angle",
  "feather",
  "near",
  "far",
  "fade",
  "range",
  "exposure",
  "temperature",
  "tint",
  "contrast",
  "highlights",
  "shadows",
  "whites",
  "blacks",
  "texture",
  "clarity",
  "dehaze",
  "saturation",
]);

/** Smoothing 0: a straight line; 1: eased in and out of each keyframe (smoothstep). */
export function ease(t: number, smoothing: number): number {
  const c = Math.min(1, Math.max(0, t));
  const s = c * c * (3 - 2 * c);
  return c + (s - c) * Math.min(1, Math.max(0, smoothing));
}

const lerp = (a: number, b: number, t: number) => a + (b - a) * t;
/** Stored values: enough decimals for any slider, no float noise in the `.rpd`. */
const tidy = (v: number) => Math.round(v * 10000) / 10000;

/** Kelvin ramps in mired (1,000,000 / K), so a 3,200 K to 6,500 K change looks even all the way. */
export function lerpKelvin(a: number, b: number, t: number): number {
  if (a <= 0 || b <= 0) return lerp(a, b, t);
  return 1e6 / lerp(1e6 / a, 1e6 / b, t);
}

/** Two values of the same shape, ramped leaf by leaf; where the shapes differ, the nearer one. */
function lerpDeep<T>(a: T, b: T, t: number, nearer: T): T {
  if (typeof a === "number" && typeof b === "number") return tidy(lerp(a, b, t)) as T;
  if (Array.isArray(a) && Array.isArray(b)) {
    if (a.length !== b.length) return clone(nearer);
    return a.map((x, i) => lerpDeep(x, b[i], t, (nearer as unknown[])[i])) as T;
  }
  if (a && b && typeof a === "object" && typeof b === "object") {
    const out: Record<string, unknown> = {};
    const ao = a as Record<string, unknown>;
    const bo = b as Record<string, unknown>;
    const no = nearer as Record<string, unknown>;
    for (const k of new Set([...Object.keys(ao), ...Object.keys(bo)])) {
      if (k in ao && k in bo) out[k] = lerpDeep(ao[k], bo[k], t, no[k] ?? ao[k]);
      else if (k in no) out[k] = clone(no[k]);
    }
    return out as T;
  }
  return clone(nearer);
}

function clone<T>(v: T): T {
  return v === undefined ? v : (JSON.parse(JSON.stringify(v)) as T);
}

/** Curves: each channel ramped point by point when both keyframes have as many points on it, otherwise
 *  the nearer keyframe's channel (RapidTimelapse's rule). */
function lerpCurves(a: Curves | undefined, b: Curves | undefined, t: number, nearerIsA: boolean): Curves | undefined {
  if (!a && !b) return undefined;
  const ca = a ?? DEFAULT_CURVES;
  const cb = b ?? DEFAULT_CURVES;
  const out = {} as Curves;
  for (const ch of Object.keys(ca) as (keyof Curves)[]) {
    const pa = ca[ch];
    const pb = cb[ch] ?? pa;
    out[ch] =
      pa.length === pb.length
        ? pa.map((p, i) => ({ x: tidy(lerp(p.x, pb[i].x, t)), y: tidy(lerp(p.y, pb[i].y, t)) }))
        : clone(nearerIsA ? pa : pb);
  }
  return out;
}

/** The same mask on the other keyframe: the one with its id (made with the mask and kept when it's copied
 *  or pasted, as RapidTimelapse matched RapidRAW's mask ids), and of the same kind. A mask made before ids
 *  (none on either side) is matched by its place in the list instead. */
function partnerOf(g: Gradient, i: number, others: Gradient[] | undefined): Gradient | undefined {
  if (!others) return undefined;
  const o = g.id ? others.find((x) => x.id === g.id) : others[i]?.id ? undefined : others[i];
  return o && o.kind === g.kind ? o : undefined;
}

/** One mask (or Add / Subtract part's shape) between its two keyframes: its shape's place, size, angle and
 *  feather and its local sliders ramp; anything else (brush strokes, a found subject, colours) is the
 *  nearer keyframe's. Parts are matched the same way, by id. */
function lerpMask(g: Gradient, o: Gradient, t: number, nearerIsA: boolean): Gradient {
  const ga = nearerIsA ? g : o;
  const gb = nearerIsA ? o : g;
  const out: Record<string, unknown> = clone(g) as unknown as Record<string, unknown>;
  for (const k of MASK_RAMPED) {
    const va = (ga as unknown as Record<string, unknown>)[k];
    const vb = (gb as unknown as Record<string, unknown>)[k];
    if (va === undefined || vb === undefined) continue;
    out[k] = lerpDeep(va, vb, t, out[k]);
  }
  // Turning (Chris, 16 Dec: rotation must track): a radial's angle goes the short way round (an oval looks
  // the same turned half a turn, so 170° to -170° turns 20°, not 340°), and a linear turns about its middle,
  // its two lines staying the same distance apart, rather than its ends sliding in straight lines (which
  // would bunch the lines up halfway through a big turn).
  if (g.kind === "radial" && typeof ga.angle === "number" && typeof gb.angle === "number") {
    out.angle = tidy(ga.angle + shortTurn(gb.angle - ga.angle, 180) * t);
  }
  if (g.kind === "linear" && ga.full && ga.zero && gb.full && gb.zero) {
    const [full, zero] = lerpLine(ga.full, ga.zero, gb.full, gb.zero, t);
    out.full = full;
    out.zero = zero;
  }
  if (g.parts && o.parts) {
    const others = o.parts.map((p) => p.shape);
    out.parts = g.parts.map((p, j) => {
      const q = partnerOf(p.shape, j, others);
      return q && q.kind === p.shape.kind ? { ...clone(p), shape: lerpMask(p.shape, q, t, nearerIsA) } : clone(p);
    });
  }
  return out as unknown as Gradient;
}

/** The shortest turn equal to `d` degrees, for a shape that looks the same every `period` degrees. */
function shortTurn(d: number, period: number): number {
  const r = (((d % period) + period * 1.5) % period) - period / 2;
  return r === -period / 2 ? period / 2 : r;
}

/** A linear mask's two lines (`full`, `zero`) between keyframes: its middle moves, its direction turns the
 *  short way round, and the gap between the lines changes evenly. In the mask's own coordinates
 *  (fractions of the photo's width and height). */
function lerpLine(fa: [number, number], za: [number, number], fb: [number, number], zb: [number, number], t: number): [[number, number], [number, number]] {
  const mid = (f: [number, number], z: [number, number]) => [(f[0] + z[0]) / 2, (f[1] + z[1]) / 2];
  const ma = mid(fa, za);
  const mb = mid(fb, zb);
  const la = Math.hypot(za[0] - fa[0], za[1] - fa[1]);
  const lb = Math.hypot(zb[0] - fb[0], zb[1] - fb[1]);
  const aa = (Math.atan2(za[1] - fa[1], za[0] - fa[0]) * 180) / Math.PI;
  const ab = (Math.atan2(zb[1] - fb[1], zb[0] - fb[0]) * 180) / Math.PI;
  const ang = ((aa + shortTurn(ab - aa, 360) * t) * Math.PI) / 180;
  const m = [lerp(ma[0], mb[0], t), lerp(ma[1], mb[1], t)];
  const half = lerp(la, lb, t) / 2;
  const dx = Math.cos(ang) * half;
  const dy = Math.sin(ang) * half;
  return [
    [tidy(m[0] - dx), tidy(m[1] - dy)],
    [tidy(m[0] + dx), tidy(m[1] + dy)],
  ];
}

/** The nearer keyframe's masks, each ramped towards its partner on the other keyframe (partnerOf). A mask
 *  on only one keyframe is carried as it is. */
function lerpGradients(a: Gradient[] | undefined, b: Gradient[] | undefined, t: number, nearerIsA: boolean): Gradient[] | undefined {
  const near = nearerIsA ? a : b;
  if (!near) return undefined;
  const far = nearerIsA ? b : a;
  return near.map((g, i) => {
    const o = partnerOf(g, i, far);
    return o ? lerpMask(g, o, t, nearerIsA) : clone(g);
  });
}

/** What a slider left out of a keyframe's edit stands for: its neutral (for Kelvin and Tint, that
 *  frame's as-shot white balance, when known). */
export type NeutralOf = (frame: string, sliderId: string) => number | undefined;

/**
 * One in-between frame's edit: a copy of the nearer keyframe's, with every ramped part eased between
 * keyframe `a` and keyframe `b` by `t` (0 at `a`, 1 at `b`, already eased).
 */
export function rampBetween(a: { path: string; snap: Snapshot }, b: { path: string; snap: Snapshot }, t: number, neutralOf: NeutralOf): Snapshot {
  const nearerIsA = t < 0.5;
  const near = nearerIsA ? a.snap : b.snap;
  const out: Snapshot = clone(near);
  const ea = a.snap.edits ?? {};
  const eb = b.snap.edits ?? {};
  const edits: Record<string, number> = {};
  for (const id of new Set([...Object.keys(ea), ...Object.keys(eb)])) {
    if (CARRIED_SLIDERS.has(id)) {
      const v = (nearerIsA ? ea : eb)[id];
      if (v !== undefined) edits[id] = v;
      continue;
    }
    let va = ea[id];
    let vb = eb[id];
    va ??= neutralOf(a.path, id);
    vb ??= neutralOf(b.path, id);
    // A neutral that isn't known (an as-shot white balance not read yet): the value held flat.
    va ??= vb;
    vb ??= va;
    if (va === undefined || vb === undefined) continue;
    edits[id] = tidy(id === "temperature" ? lerpKelvin(va, vb, t) : lerp(va, vb, t));
  }
  out.edits = Object.keys(edits).length > 0 ? edits : undefined;
  out.curves = lerpCurves(a.snap.curves, b.snap.curves, t, nearerIsA);
  out.grade = a.snap.grade || b.snap.grade ? lerpDeep<Grade>(a.snap.grade ?? DEFAULT_GRADE, b.snap.grade ?? DEFAULT_GRADE, t, (nearerIsA ? a.snap.grade : b.snap.grade) ?? DEFAULT_GRADE) : undefined;
  out.mixer = a.snap.mixer || b.snap.mixer ? lerpDeep<Mixer>(a.snap.mixer ?? DEFAULT_MIXER, b.snap.mixer ?? DEFAULT_MIXER, t, (nearerIsA ? a.snap.mixer : b.snap.mixer) ?? DEFAULT_MIXER) : undefined;
  out.gradients = lerpGradients(a.snap.gradients, b.snap.gradients, t, nearerIsA);
  // Profile, crop, removals and patches, Creative: the nearer keyframe's (already in `out`).
  return out;
}

/**
 * The whole sequence's ramp: for every frame that isn't a keyframe, its edit. Frames before the first
 * keyframe and after the last copy that keyframe flat. Fewer than two keyframes: nothing (the timeline
 * says so). Deflicker's exposure offsets (stops, one per frame) are added on top.
 */
export function rampSequence(
  frames: string[],
  keyframes: Set<string>,
  snapOf: (path: string) => Snapshot,
  smoothing: number,
  neutralOf: NeutralOf,
  offsets?: (number | null)[],
): Map<string, Snapshot> {
  const keys = frames.map((f, i) => (keyframes.has(f) ? i : -1)).filter((i) => i >= 0);
  const out = new Map<string, Snapshot>();
  if (keys.length < 2) return out;
  let k = 0;
  for (let i = 0; i < frames.length; i++) {
    if (keyframes.has(frames[i])) continue;
    while (k < keys.length - 1 && keys[k + 1] < i) k++;
    let snap: Snapshot;
    if (i < keys[0]) snap = clone(snapOf(frames[keys[0]]));
    else if (i > keys[keys.length - 1]) snap = clone(snapOf(frames[keys[keys.length - 1]]));
    else {
      const ia = keys[k];
      const ib = keys[k + 1];
      const t = ease((i - ia) / (ib - ia), smoothing / 100);
      snap = rampBetween({ path: frames[ia], snap: snapOf(frames[ia]) }, { path: frames[ib], snap: snapOf(frames[ib]) }, t, neutralOf);
    }
    const off = offsets?.[i];
    if (off) {
      const e = { ...(snap.edits ?? {}) };
      e.exposure = tidy(Math.min(5, Math.max(-5, (e.exposure ?? 0) + off)));
      snap.edits = e;
    }
    out.set(frames[i], snap);
  }
  return out;
}

// ---------------------------------------------------------------------------------------------------
// Deflicker
// ---------------------------------------------------------------------------------------------------

/** Most a frame is corrected by (stops), as RapidTimelapse. */
export const DEFLICKER_CAP = 2;

/** Each frame's target: the rolling average of the measured brightness over `window` frames centred
 *  on it (frames not measured yet left out). */
export function deflickerTarget(brightness: (number | null)[], window: number): (number | null)[] {
  const half = Math.floor(window / 2);
  return brightness.map((_, i) => {
    let sum = 0;
    let n = 0;
    for (let j = Math.max(0, i - half); j <= Math.min(brightness.length - 1, i + half); j++) {
      const b = brightness[j];
      if (b == null) continue;
      sum += b;
      n++;
    }
    return n > 0 ? sum / n : null;
  });
}

/**
 * Deflicker's exposure correction per frame (stops): the step from its own brightness onto the
 * target, times the strength (0..1), at most ±DEFLICKER_CAP. Keyframes (and frames not measured) get none.
 */
export function deflickerOffsets(brightness: (number | null)[], window: number, strength: number, isKey: (i: number) => boolean): (number | null)[] {
  if (strength <= 0) return brightness.map(() => null);
  const target = deflickerTarget(brightness, window);
  return brightness.map((b, i) => {
    const t = target[i];
    if (b == null || t == null || isKey(i)) return null;
    return Math.min(DEFLICKER_CAP, Math.max(-DEFLICKER_CAP, t - b)) * Math.min(1, strength);
  });
}
