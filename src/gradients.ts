import type { SliderDef } from "./adjustments";

/**
 * Linear, radial, subject, brush and depth masks (local adjustments), as the
 * engine takes them (`gradient.rs`). Positions are fractions of the upright,
 * uncropped photo. A subject mask has no position: each photo's own subject
 * is found for it, so it pastes onto other photos as a recipe. So is a depth
 * mask: each photo's own depth map is found for it.
 */
export type GradientKind = "linear" | "radial" | "subject" | "brush" | "depth" | "luminosity" | "colour" | "object" | "parts" | "sky";

/** A Parts mask's people parts (the engine's names, `parts::CLASSES`; "person": the whole person),
 *  as the masks panel lists them. */
export const PEOPLE_PARTS: { id: string; label: string }[] = [
  { id: "person", label: "Whole person" },
  { id: "faceSkin", label: "Face skin" },
  { id: "bodySkin", label: "Body skin" },
  { id: "hair", label: "Hair" },
  { id: "clothes", label: "Clothes" },
  { id: "others", label: "Accessories" },
];

/** Luminosity and colour masks: read from each pixel's own brightness or colour (no shape, no
 *  model), so they paste onto other photos as recipes too. */
export function isRange(kind: GradientKind): kind is "luminosity" | "colour" {
  return kind === "luminosity" || kind === "colour";
}

/** A new luminosity mask's band (0 black .. 1 white, the engine's `near` the bright end and `far`
 *  the dark end): the brightest part, easing over a tenth. */
export const LUM_BRIGHT = 1;
export const LUM_DARK = 0.7;
export const LUM_FADE = 0.1;
/** A new colour mask's Range (0..100). */
export const COLOUR_RANGE = 10;

/** One stroke of a brush mask: its path (fractions of the photo), radius (a fraction of the
 *  photo's width), 0..100 feather, and whether it erases. */
export interface Stroke {
  points: [number, number][];
  size: number;
  feather: number;
  erase: boolean;
}

/** A part of a combined mask: a shape added to the mask, or subtracted from it. */
export interface MaskPart {
  subtract: boolean;
  shape: Gradient;
}

/** Whether a mask has a subject in it (its own shape, or one of its parts). */
export function hasSubject(g: Gradient): boolean {
  return g.kind === "subject" || Boolean(g.parts?.some((p) => p.shape.kind === "subject"));
}

/** Whether a mask needs the photo's depth map (its own shape, or one of its parts). */
export function hasDepth(g: Gradient): boolean {
  // A sky mask is the depth map's sky (the scene geometry's).
  const uses = (k: GradientKind) => k === "depth" || k === "sky";
  return uses(g.kind) || Boolean(g.parts?.some((p) => uses(p.shape.kind)));
}

/** A new depth mask's band: from the nearest part to half way back, easing over a tenth. */
export const DEPTH_NEAR = 1;
export const DEPTH_FAR = 0.5;
export const DEPTH_FADE = 0.1;

/** A new brush's size (radius, a fraction of the photo's width) and feather. */
export const BRUSH_SIZE = 0.03;
export const BRUSH_FEATHER = 50;

/** The photo's subject mask the main panel's Subject sliders work on: its first plain one (the
 *  subject alone, not inverted, nothing added or taken away). -1 if it has none. */
export function mainSubjectIndex(list: readonly Gradient[]): number {
  return list.findIndex((g) => g.kind === "subject" && !g.invert && !(g.parts?.length) && !g.frozen);
}

/** A subject mask's Feather to start with: a soft edge like Lightroom's Select Subject. */
export const SUBJECT_FEATHER = 25;

export interface Gradient {
  kind: GradientKind;
  /** Made when the mask is made and kept when it's copied or pasted (Chris, 16 Dec, for timelapse: as
   *  RapidTimelapse, a mask copied from one keyframe to the next is known as the same mask there, so the
   *  ramp moves it between them). Masks made before then have none. The engine ignores it. */
  id?: string;
  /** Linear: full effect at `full`, none at `zero`. */
  full: [number, number];
  zero: [number, number];
  /** Its effect switched off (the layer's eye), the mask kept. */
  hidden?: boolean;
  /** Radial: centre, radii (fractions of the width / height), degrees clockwise, 0..100 feather, effect outside.
   *  Subject: `feather` softens the mask's edge, `invert` puts the effect on the background. */
  centre: [number, number];
  rx: number;
  ry: number;
  angle: number;
  feather: number;
  invert: boolean;
  /** Brush: the strokes painted, in order. */
  strokes?: Stroke[];
  /** Other shapes added to or subtracted from this one (a combined mask, as Lightroom's Add / Subtract). */
  parts?: MaskPart[];
  /** Subject: the subject mask as found on the photo it was copied from (PNG, base64), used as it is:
   *  a combined mask with a subject in it is pasted as a fixed shape, not found again per photo. */
  frozen?: string;
  /** Depth: the band's near and far ends, 0..1 (1 = nearest, 0 = farthest), and how far either side
   *  it eases off (`fade`). Old edits without them are 1, 0.5 and 0.1, as the engine defaults. */
  near?: number;
  far?: number;
  fade?: number;
  /** Colour: the colours picked (OKLab, as the engine reads the photo: `range_at`), and how far
   *  from them a colour can be and still be in the mask (0..100). */
  colours?: [number, number, number][];
  range?: number;
  /** Parts: which people parts (`PEOPLE_PARTS` ids); found on the photo into `frozen`. */
  peopleParts?: string[];
  /** Parts and Subject: which people it's on (0 = the leftmost, shown as Person 1); none or empty:
   *  everyone. With some, the shape is found for them alone into `frozen`. */
  people?: number[];
  /** Stops. */
  exposure: number;
  /** -100..100 each. */
  temperature: number;
  tint: number;
  contrast: number;
  highlights: number;
  shadows: number;
  /** -100..100 each, as the global sliders. */
  whites: number;
  blacks: number;
  texture: number;
  clarity: number;
  dehaze: number;
  saturation: number;
}

/** A new gradient drawn from `a` to `b` (fractions of the photo), no adjustment yet. */
/** A new mask's id: random, unique enough for the masks of one folder. */
export function newMaskId(): string {
  return Math.random().toString(36).slice(2, 10) + Date.now().toString(36).slice(-4);
}

export function newGradient(kind: GradientKind, a: { x: number; y: number }, b: { x: number; y: number }): Gradient {
  const base: Gradient = {
    id: newMaskId(),
    kind,
    full: [a.x, a.y],
    zero: [b.x, b.y],
    centre: [a.x, a.y],
    rx: 0.01,
    ry: 0.01,
    angle: 0,
    feather: 50,
    invert: false,
    near: DEPTH_NEAR,
    far: DEPTH_FAR,
    fade: DEPTH_FADE,
    exposure: 0,
    temperature: 0,
    tint: 0,
    contrast: 0,
    highlights: 0,
    shadows: 0,
    whites: 0,
    blacks: 0,
    texture: 0,
    clarity: 0,
    dehaze: 0,
    saturation: 0,
  };
  if (kind === "subject") base.feather = SUBJECT_FEATHER;
  // A depth mask's edge is its fade; Feather then softens it further, so it starts at none.
  if (kind === "depth") base.feather = 0;
  // A luminosity mask's band: the depth mask's, on brightness (bright end `near`, dark end `far`).
  if (kind === "luminosity") {
    base.feather = 0;
    base.near = LUM_BRIGHT;
    base.far = LUM_DARK;
    base.fade = LUM_FADE;
  }
  // An object mask: found where it's painted (`strokes`), kept as found (`frozen`); Feather softens it.
  if (kind === "object") base.feather = 0;
  if (kind === "parts") {
    base.feather = 0;
    base.peopleParts = [];
  }
  if (kind === "sky") base.feather = 0;
  if (kind === "colour") {
    base.feather = 0;
    base.colours = [];
    base.range = COLOUR_RANGE;
  }
  if (kind === "radial") {
    base.rx = Math.max(0.01, Math.abs(b.x - a.x));
    base.ry = Math.max(0.01, Math.abs(b.y - a.y));
  }
  return base;
}

/**
 * The bottom panel's sliders a mask uses while a mask tool is open: the same sliders, set
 * on the picked mask (from 0) instead of the photo. Temperature and Tint are -100..100 there
 * (warmer / cooler, magenta / green), not Kelvin. The others are greyed out.
 */
export const MASK_SLIDER_IDS = ["exposure", "temperature", "tint", "contrast", "highlights", "shadows", "whites", "blacks", "texture", "clarity", "dehaze", "saturation"] as const;
export type MaskSliderId = (typeof MASK_SLIDER_IDS)[number];

export function isMaskSlider(id: string): id is MaskSliderId {
  return (MASK_SLIDER_IDS as readonly string[]).includes(id);
}

/** A bottom-panel slider as a mask uses it, or null if masks don't have it. */
export function maskSliderDef(def: SliderDef): SliderDef | null {
  if (!isMaskSlider(def.id)) return null;
  if (def.id === "exposure") return { ...def, min: -4, max: 4, neutral: 0 };
  if (def.id === "temperature" || def.id === "tint") {
    return { ...def, label: def.id === "temperature" ? "Temp" : def.label, tooltip: undefined, min: -100, max: 100, step: 1, coarseStep: 5, decimals: 0, neutral: 0, scale: undefined };
  }
  return { ...def, neutral: 0 };
}
