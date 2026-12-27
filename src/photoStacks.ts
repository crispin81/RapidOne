import type { PhotoInfo } from "./types.ts";

/**
 * Stacks in the library: a photo and the files made from it beside it, shown as one, the newest on
 * top. Retouch's hand-back (`<name>_retouched.tif`, `_retouched-2` ...; `.jpg` for a JPEG) and
 * Upscale's result (`<name>_upscaled-2x.dng` / `.tif` / `.jpg`, `_upscaled-1.5x`, then `-2` ...).
 */
/** A photo and the TIFFs Retouch handed back for it. */
export interface Stack {
  /** The original (the RAW). */
  parent: string;
  /** The original first, then the handed-back TIFFs, oldest to newest. */
  members: string[];
  /** The newest TIFF: what a collapsed stack shows. */
  top: string;
}

/** `<name>_retouched.tif`, `<name>_retouched-2.tif` ... (`.jpg` for a JPEG original): the name without the ending, and the version. */
const RETOUCHED = /^(.*)_retouched(?:-(\d+))?$/i;
/** What Retouch hands back: a TIFF, or a JPEG for a JPEG original. */
const HANDED_BACK = /\.(tiff?|jpe?g)$/i;
/** What Upscale makes (`upscale.rs`): `<name>_upscaled-2x.dng` (or `.tif` / `.jpg`), `_upscaled-1.5x`, then `-2`, `-3` ... */
const UPSCALED = /^(.*)_upscaled-(?:1\.5|2)x(?:-(\d+))?$/i;
export const stackKey = (path: string) => path.replace(/\\/g, "/").replace(/\.[^./]+$/, "").toLowerCase();

/** A stack member's own place: the name it was made from (without the ending), and its order among the
 *  others (retouched TIFFs by version, then upscales by version). Null for an original. */
function stackChild(p: PhotoInfo): { base: string; order: number } | null {
  const key = stackKey(p.path);
  const r = RETOUCHED.exec(key);
  if (r && HANDED_BACK.test(p.path)) return { base: r[1], order: 1000 + (r[2] ? Number(r[2]) : 1) };
  const u = UPSCALED.exec(key);
  if (u) return { base: u[1], order: 2000 + (u[2] ? Number(u[2]) : 1) };
  return null;
}

/** The stacks in a folder, by member path (every member, the original too, maps to its stack). A file made
 *  from another member (an upscaled retouch, a retouched upscale) joins the original's stack, after its own. */
export function buildStacks(photos: PhotoInfo[]): Map<string, Stack> {
  const originals = new Map<string, PhotoInfo>();
  for (const p of photos) if (!stackChild(p)) originals.set(stackKey(p.path), p);
  // A name made from a made name: back to the original's (at most a few steps).
  const root = (base: string): { key: string; depth: number } => {
    let key = base;
    for (let depth = 0; depth < 8; depth++) {
      if (originals.has(key)) return { key, depth };
      const m = RETOUCHED.exec(key) ?? UPSCALED.exec(key);
      if (!m) break;
      key = m[1];
    }
    return { key: base, depth: 0 };
  };
  const children = new Map<string, { path: string; order: number }[]>();
  for (const p of photos) {
    const c = stackChild(p);
    if (!c) continue;
    const { key, depth } = root(c.base);
    const parent = originals.get(key);
    if (!parent) continue;
    const list = children.get(parent.path) ?? [];
    list.push({ path: p.path, order: c.order + depth * 10000 });
    children.set(parent.path, list);
  }
  const stacks = new Map<string, Stack>();
  for (const [parent, list] of children) {
    list.sort((a, b) => a.order - b.order || a.path.localeCompare(b.path));
    const members = [parent, ...list.map((c) => c.path)];
    const stack = { parent, members, top: members[members.length - 1] };
    for (const m of members) stacks.set(m, stack);
  }
  return stacks;
}

/** When a photo was taken, for putting photos in order. A file made from another (a retouched TIFF has no
 *  capture time of its own) counts as taken when its original was, so it stays in that photo's place. */
export function stackTime(photo: PhotoInfo, stacks: ReadonlyMap<string, Stack>, photosByPath: Record<string, PhotoInfo>): number {
  const parent = stacks.get(photo.path)?.parent;
  return (parent ? photosByPath[parent]?.timestampMs : undefined) ?? photo.timestampMs;
}
