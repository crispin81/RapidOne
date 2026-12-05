import type { CSSProperties } from "react";
import { isNoCrop, type Crop } from "./crop";

/**
 * Where the photo's own frame (fractions of the upright, uncropped photo, as every mark is stored:
 * mask strokes, gradients, Remove's shapes, Patch's outlines, Bokeh's strokes) lands on the photo
 * as shown, through the quarter turns, keystone (Vertical, Horizontal, Rotate, Scale) and the
 * crop's straighten and cut. All of them together are one perspective map (a 3x3 matrix), the
 * engine's own geometry (`crop::apply`, `keystone.rs`, `zoom::source_of`) written forwards.
 *
 * The tools (Masks, Remove, Patch, Bokeh's brush) draw their marks in a "photo space": a box the
 * whole photo's shape, about its size on screen, turned and warped onto the picture by CSS
 * (`matrix3d`). So what they paint lines up with the photo as it is shown, rotated, keystoned and
 * cropped, and the marks themselves are stored exactly as before.
 */

/** A 3x3 matrix, row by row. */
export type M3 = number[];

const mul = (a: M3, b: M3): M3 => {
  const o = new Array(9).fill(0);
  for (let i = 0; i < 3; i++) for (let j = 0; j < 3; j++) for (let k = 0; k < 3; k++) o[i * 3 + j] += a[i * 3 + k] * b[k * 3 + j];
  return o;
};
const chain = (...ms: M3[]): M3 => ms.reduce((a, b) => mul(a, b));
export function invert(m: M3): M3 {
  const [a, b, c, d, e, f, g, h, i] = m;
  const A = e * i - f * h, B = -(d * i - f * g), C = d * h - e * g;
  const det = a * A + b * B + c * C;
  if (Math.abs(det) < 1e-12) return [1, 0, 0, 0, 1, 0, 0, 0, 1];
  const r = 1 / det;
  return [A * r, -(b * i - c * h) * r, (b * f - c * e) * r, B * r, (a * i - c * g) * r, -(a * f - c * d) * r, C * r, -(a * h - b * g) * r, (a * e - b * d) * r];
}
export function apply(m: M3, x: number, y: number): [number, number] {
  const w = m[6] * x + m[7] * y + m[8];
  return [(m[0] * x + m[1] * y + m[2]) / w, (m[3] * x + m[4] * y + m[5]) / w];
}
/** The flat (affine) map closest to `m` round the point (x, y), as SVG's matrix(a b c d e f):
 *  exact when `m` has no perspective. */
export function affineAt(m: M3, x: number, y: number): [number, number, number, number, number, number] {
  const e = 1e-4;
  const [px, py] = apply(m, x, y);
  const [ax, ay] = apply(m, x + e, y);
  const [bx, by] = apply(m, x, y + e);
  const [a, b, c, d] = [(ax - px) / e, (ay - py) / e, (bx - px) / e, (by - py) / e];
  return [a, b, c, d, px - a * x - c * y, py - b * x - d * y];
}
const T = (x: number, y: number): M3 => [1, 0, x, 0, 1, y, 0, 0, 1];
const S = (x: number, y: number): M3 => [x, 0, 0, 0, y, 0, 0, 0, 1];
const I: M3 = [1, 0, 0, 0, 1, 0, 0, 0, 1];

export interface Keystone {
  vertical: number;
  horizontal: number;
  rotate: number;
  scale: number;
}

const rad = (d: number) => (d * Math.PI) / 180;
/** keystone.rs: tilt per slider unit (degrees), and the camera's focal length (of the long edge). */
const TILT_DEG_PER_UNIT = 0.4;
const FOCAL = 1;
const keystoneNone = (k: Keystone) => k.vertical === 0 && k.horizontal === 0 && k.rotate === 0 && Math.abs(k.scale - 100) < 1e-3;

/** keystone.rs `forward`: where a point (pixels from the middle) lands, for a long edge of `long`. */
function keystoneForward(k: Keystone, long: number): M3 {
  const p = FOCAL * long;
  const ax = rad(-k.vertical * TILT_DEG_PER_UNIT), ay = rad(-k.horizontal * TILT_DEG_PER_UNIT);
  const rx: M3 = [1, 0, 0, 0, Math.cos(ax), -Math.sin(ax), 0, Math.sin(ax), Math.cos(ax)];
  const ry: M3 = [Math.cos(ay), 0, Math.sin(ay), 0, 1, 0, -Math.sin(ay), 0, Math.cos(ay)];
  const m = mul(rx, ry);
  const project: M3 = [p * m[0], p * m[1], 0, p * m[3], p * m[4], 0, -m[6], -m[7], p];
  const r = rad(k.rotate), s = k.scale / 100;
  return mul(project, [s * Math.cos(r), -s * Math.sin(r), 0, s * Math.sin(r), s * Math.cos(r), 0, 0, 0, 1]);
}

/** The tools' frame: the map from the photo's own fractions to the shown picture's fractions, and
 *  the whole photo's shape (width / height, upright as developed). */
export interface PhotoFrame {
  toShown: M3;
  aspect: number;
}

/**
 * The frame for a photo shown with this crop and keystone, `shownAspect` being the shown
 * (cropped) picture's width / height. Null when nothing moves the photo (no crop, no keystone):
 * the tools then measure the picture itself, as they always have.
 */
export function photoFrame(crop: Crop, keystone: Keystone, shownAspect: number): PhotoFrame | null {
  const ks = keystoneNone(keystone);
  if (isNoCrop(crop) && ks) return null;
  const clamp = (v: number) => Math.min(1, Math.max(0, v));
  const [x0, y0, x1, y1] = [clamp(crop.x0), clamp(crop.y0), clamp(crop.x1), clamp(crop.y1)];
  const cw = Math.max(1e-6, x1 - x0), ch = Math.max(1e-6, y1 - y0);
  const q = ((Math.round(crop.quarter) % 4) + 4) % 4;
  // The turned photo's sides (height 1), from the shown picture's shape and the crop's share of it.
  const wq = (shownAspect * ch) / cw, hq = 1;
  const [w, h] = q % 2 === 1 ? [hq, wq] : [wq, hq];
  const [sw, sh] = [cw * wq, ch * hq];
  // Shown pixels back to the turned, keystoned canvas (zoom::source_of): the cut, then the straighten.
  const cutFree = crop.angle === 0 && x0 <= 0 && y0 <= 0 && x1 >= 1 && y1 >= 1;
  const t = rad(-crop.angle);
  const [s, c] = [Math.sin(t), Math.cos(t)];
  const straighten = cutFree ? I : chain(T(wq / 2, hq / 2), [c, -s, 0, s, c, 0, 0, 0, 1], T(x0 * wq - wq / 2, y0 * hq - hq / 2));
  // Then the keystone undone, about the canvas's middle.
  const undoKeystone = ks ? I : chain(T(wq / 2, hq / 2), invert(keystoneForward(keystone, Math.max(wq, hq))), T(-wq / 2, -hq / 2));
  // Then the quarter turns undone (image::imageops::rotate90 / 180 / 270, clockwise).
  const unturn: M3 = q === 1 ? [0, 1, 0, -1, 0, h, 0, 0, 1] : q === 2 ? [-1, 0, w, 0, -1, h, 0, 0, 1] : q === 3 ? [0, -1, w, 1, 0, 0, 0, 0, 1] : I;
  const fromShown = chain(S(1 / w, 1 / h), unturn, undoKeystone, straighten, S(sw, sh));
  return { toShown: invert(fromShown), aspect: w / h };
}

/** The tools' photo space, placed over a layer. */
export interface Placed {
  /** The photo space's size (CSS px): the whole photo, about its size on screen. */
  width: number;
  height: number;
  /** The style for the photo space's box: absolutely placed in the layer (turned, warped). */
  style: CSSProperties;
  /** The shown picture's outline in photo-space pixels, as a CSS clip-path: what's cropped away
   *  isn't painted over. Undefined when the whole photo is shown. */
  clip: string | undefined;
  /** A pointer (client px) as fractions of the photo (not clamped). */
  toFraction: (clientX: number, clientY: number) => [number, number] | null;
  /** A point of the photo (fractions) in the layer's pixels. */
  toLayer: (u: number, v: number) => [number, number];
  /** A point of the layer (px) in photo-space pixels. */
  toSpace: (x: number, y: number) => [number, number];
  /** The shown picture's fractions to photo-space pixels (Patch's preview places the picture with it). */
  shownToSpace: M3;
  /** The whole photo's size in the picture's own pixels (Remove paints its brush mask at it). */
  natural: [number, number];
  /** True when the photo space is turned or warped (not just placed and sized). */
  warped: boolean;
  /** The shown picture's box in the layer's pixels. */
  shown: { left: number; top: number; width: number; height: number };
}

const css3d = (m: M3) => {
  const n = m.map((v) => v / m[8]);
  return `matrix3d(${[n[0], n[3], 0, n[6], n[1], n[4], 0, n[7], 0, 0, 1, 0, n[2], n[5], 0, 1].map((v) => +v.toFixed(9)).join(",")})`;
};

/**
 * The photo space for a shown picture whose box is (ox, oy, rw x rh) in some container's pixels:
 * its style there, and the maps both ways. `nat` is the picture's own pixel size.
 */
export function placeBox(ox: number, oy: number, rw: number, rh: number, nat: [number, number], frame: PhotoFrame | null | undefined) {
  // Container pixels from the photo's fractions.
  const fromFrac = chain(T(ox, oy), S(rw, rh), frame ? frame.toShown : I);
  // The photo space's size: its area on screen, in the photo's shape (one photo-space pixel about one
  // screen pixel, so brush sizes in screen pixels still hold).
  let W = rw, H = rh;
  if (frame) {
    const e = 1e-3;
    const [ax, ay] = apply(fromFrac, 0.5, 0.5);
    const [bx, by] = apply(fromFrac, 0.5 + e, 0.5);
    const [cx, cy] = apply(fromFrac, 0.5, 0.5 + e);
    const area = Math.abs((bx - ax) * (cy - ay) - (cx - ax) * (by - ay)) / (e * e);
    W = Math.sqrt(area * frame.aspect);
    H = Math.sqrt(area / frame.aspect);
  }
  let L = mul(fromFrac, S(1 / W, 1 / H));
  L = L.map((v) => v / L[8]);
  const warped = Math.abs(L[1]) > 1e-6 || Math.abs(L[3]) > 1e-6 || Math.abs(L[6]) > 1e-9 || Math.abs(L[7]) > 1e-9;
  if (!warped) {
    // Only placed and sized (a plain crop): the box itself, no transform.
    W *= L[0];
    H *= L[4];
    L = [1, 0, L[2], 0, 1, L[5], 0, 0, 1];
  }
  const inv = invert(L);
  const style: CSSProperties = warped
    ? { position: "absolute", left: 0, top: 0, width: W, height: H, transform: css3d(L), transformOrigin: "0 0", pointerEvents: "none" }
    : { position: "absolute", left: L[2], top: L[5], width: W, height: H, pointerEvents: "none" };
  const clip = frame
    ? `polygon(${[
        [ox, oy],
        [ox + rw, oy],
        [ox + rw, oy + rh],
        [ox, oy + rh],
      ]
        .map(([x, y]) => apply(inv, x, y))
        .map(([x, y]) => `${x.toFixed(2)}px ${y.toFixed(2)}px`)
        .join(", ")})`
    : undefined;
  return {
    width: W,
    height: H,
    style,
    clip,
    L,
    inv,
    shownToSpace: chain(S(W, H), frame ? invert(frame.toShown) : I),
    // The picture's pixels per photo-space pixel, times the photo space's size.
    natural: [Math.max(1, Math.round((W * nat[0]) / rw)), Math.max(1, Math.round((H * nat[1]) / rh))] as [number, number],
    warped,
  };
}

/**
 * The photo space for `image` (the picture on screen, its box the shown photo) in `layer`.
 * Without a frame it is the picture's own box, exactly as the tools measured it before.
 */
export function place(image: HTMLImageElement | null, layer: HTMLElement | null, frame: PhotoFrame | null | undefined): Placed | null {
  if (!image || !layer) return null;
  const r = image.getBoundingClientRect();
  const l = layer.getBoundingClientRect();
  if (r.width < 1 || r.height < 1) return null;
  const b = placeBox(r.left - l.left, r.top - l.top, r.width, r.height, [image.naturalWidth || r.width, image.naturalHeight || r.height], frame);
  const { L, inv, width: W, height: H } = b;
  return {
    width: W,
    height: H,
    style: b.style,
    clip: b.clip,
    toFraction: (clientX, clientY) => {
      const lr = layer.getBoundingClientRect();
      const [x, y] = apply(inv, clientX - lr.left, clientY - lr.top);
      return Number.isFinite(x) && Number.isFinite(y) ? [x / W, y / H] : null;
    },
    toLayer: (u, v) => apply(L, u * W, v * H),
    toSpace: (x, y) => apply(inv, x, y),
    shownToSpace: b.shownToSpace,
    natural: b.natural,
    warped: b.warped,
    shown: { left: r.left - l.left, top: r.top - l.top, width: r.width, height: r.height },
  };
}
