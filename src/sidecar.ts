import { isRendered, type Adjustments } from "./adjustments.ts";
import type { ProfileId, Spot } from "./api";
import type { Curves } from "./curves";
import type { Grade } from "./grade";
import type { Snapshot } from "./history";
import { hasCreative, normalizeCreative } from "./creative.ts";
import type { Mixer } from "./mixer";
import type { Crop } from "./crop";
import type { Gradient } from "./gradients";
import type { Creative } from "./creative";

/**
 * RapidOne's own sidecar (`.rpd`): plain JSON in a `sidecars` folder next to
 * the photos, one per photo (see `sidecar.rs`). Written as soon as a photo's
 * Lightroom XMP has been read, and on every edit after, so RapidOne takes
 * over; the XMP stays where it is for Lightroom (and, for now, RapidCulling).
 *
 * Only what differs from the photo's defaults is stored: unchanged sliders
 * are left out, and so are untouched curves, Mixer, Grade and profile.
 */

export const SIDECAR_FORMAT = "rapidone-sidecar";
export const SIDECAR_VERSION = 1;
/** Which starting values a slider left out of the edit means (the file's `defaults`): 2 from 29 Nov 2026,
 *  Sharpen 40 on a RAW (`RAW_SHARPEN`); a file without it was saved when every RAW started at Sharpen 0.
 *  3 from 8 Dec 2026: the Legacy vignette sits on the cropped picture (post-crop); an edit saved before
 *  with a vignette keeps it on the whole photo (`VIGNETTE_WHOLE_FRAME`, Chris: old photos stay as they were).
 *  4 from 16 Dec 2026: the Adaptive vignette follows the crop too; an edit saved before with one keeps it on
 *  the whole photo (`ADAPTIVE_WHOLE_FRAME`, Chris 16 Dec: old edits keep their look).
 *  5 from 20 Dec 2026: a photo with no profile chosen starts on Adobe Color where the user has it
 *  (`defaultProfile`); an edit saved before without a profile keeps Shinobi Colour (`OLD_DEFAULT_PROFILE`).
 *  A field of its own, not a new `version`, so older RapidOne still reads these files. */
export const SIDECAR_DEFAULTS = 5;
/** The starting profile before `defaults` 5 (api.ts `DEFAULT_PROFILE`; kept here so this file needs no app code). */
const OLD_DEFAULT_PROFILE: ProfileId = "shinobiColour";

/** A per-photo marker in the edit's sliders (1): the Legacy vignette on the whole uncropped photo, as
 *  before 8 Dec 2026. Set only on edits saved before then that had a vignette; never copied or put in a
 *  preset or look (a new edit's vignette follows the crop). */
export const VIGNETTE_WHOLE_FRAME = "vignetteWholeFrame";
/** The same marker for the Adaptive vignette (1): on the whole uncropped photo, as before 16 Dec 2026. Set
 *  only on edits saved before then that had an Adaptive vignette; never copied or put in a preset or look. */
export const ADAPTIVE_WHOLE_FRAME = "adaptiveWholeFrame";

/** A per-photo marker (1): the profile was picked for this finished picture (TIFF, FITS, JPEG) in astro Edit, and
 *  goes on top of it (Chris, 22 Dec 2026). Without it such a picture renders "As is" whatever profile its edit
 *  holds (one from a preset, or an edit saved before then), so no old edit changes. Never copied or put in a preset. */
export const PROFILE_ON_FINISHED = "profileOnFinished";

export interface SidecarEdit {
  /** Changed sliders only, by id, in Lightroom's numbers. */
  sliders: Partial<Adjustments>;
  profile?: ProfileId;
  mixer?: Mixer;
  curves?: Curves;
  grade?: Grade;
  /** Crop, straighten and quarter turns (not part of presets). */
  crop?: Crop;
  /** Objects removed (their pictures in sidecars/removals), and patches (the Patch tool). */
  removals?: Spot[];
  /** Linear and radial gradients (local adjustments). */
  gradients?: Gradient[];
  /** The Creative tab (Bokeh now); absent until it is used. */
  creative?: Creative;
}

/** Where a photo's look came from: a style (Teach / apply look), a preset, or a Lightroom XMP (that one
 *  is known from `origin`, so never written as a look). */
export interface PhotoLook {
  from: "style" | "preset" | "xmp";
  name: string;
}

export interface SidecarFile {
  format: typeof SIDECAR_FORMAT;
  version: number;
  /** Which starting values the sliders left out mean (`SIDECAR_DEFAULTS`); absent in an older file. */
  defaults?: number;
  /** Where the edit first came from: the photo's Lightroom XMP, or made here. */
  origin: "lightroom-xmp" | "rapidone";
  /** When it was last written (ISO 8601). */
  updated: string;
  /** The look last put on it, a style (Teach / apply look) or a preset, for the thumbnail's icon. */
  look?: PhotoLook;
  edit: SidecarEdit;
  /** Stars (0-5, -1 = rejected) and pick, as in the XMP, for RapidCulling to share. */
  rating?: number;
  pick?: boolean;
  /** Astro's layered TIFF only (TIF layers, 6 Dec): the layer `edit` belongs to, the layers bottom first (`order`), the layers hidden, and
   *  the other layers' edits by name. Never written for any other photo. */
  layers?: { selected: string; order?: string[]; hidden: string[]; edits: Record<string, SidecarEdit> };
}

export function editFromSnapshot(s: Snapshot): SidecarEdit {
  return {
    sliders: s.edits ?? {},
    ...(s.profile ? { profile: s.profile } : {}),
    ...(s.mixer ? { mixer: s.mixer } : {}),
    ...(s.curves ? { curves: s.curves } : {}),
    ...(s.grade ? { grade: s.grade } : {}),
    ...(s.crop ? { crop: s.crop } : {}),
    ...(s.removals?.length ? { removals: s.removals } : {}),
    ...(s.gradients?.length ? { gradients: s.gradients } : {}),
    ...(s.creative && hasCreative(s.creative) ? { creative: s.creative } : {}),
  };
}

export function snapshotFromEdit(e: SidecarEdit): Snapshot {
  return {
    edits: Object.keys(e.sliders ?? {}).length > 0 ? e.sliders : undefined,
    profile: e.profile,
    mixer: e.mixer,
    curves: e.curves,
    grade: e.grade,
    crop: e.crop,
    removals: e.removals?.length ? e.removals : undefined,
    gradients: e.gradients?.length ? e.gradients : undefined,
    creative: e.creative ? normalizeCreative(e.creative) : undefined,
  };
}

/** The sidecar file's text. */
export function sidecarText(file: Omit<SidecarFile, "format" | "version" | "updated">): string {
  const full: SidecarFile = { format: SIDECAR_FORMAT, version: SIDECAR_VERSION, defaults: SIDECAR_DEFAULTS, updated: new Date().toISOString(), ...file };
  return JSON.stringify(full, null, 2) + "\n";
}

/** A mask's adjustments (gradients.ts `Gradient`): one with all of them at 0, or hidden, changes nothing. */
const MASK_ADJUSTMENTS = ["exposure", "temperature", "tint", "contrast", "highlights", "shadows", "whites", "blacks", "texture", "clarity", "dehaze", "saturation"];

/** Whether an .rpd's edit changes anything, as `sidecar::has_edit`: a photo opened or reset keeps an empty
 *  one, and sliders at 0, straight-line curves or masks with no adjustment change nothing. */
export function editHasContent(edit: SidecarFile["edit"]): boolean {
  const straight = (c: unknown) =>
    !Array.isArray(c) || c.every((p: { x?: number; y?: number }) => typeof p?.x === "number" && typeof p?.y === "number" && Math.abs(p.x - p.y) < 1e-6);
  return Object.entries(edit ?? {}).some(([key, x]) => {
    if (x === null || x === undefined) return false;
    if (key === "sliders" && typeof x === "object") return Object.values(x).some((v) => typeof v !== "number" || v !== 0);
    if (key === "curves" && typeof x === "object") return Object.values(x).some((c) => !straight(c));
    if (key === "gradients" && Array.isArray(x))
      return x.some((g: Record<string, unknown>) => !g?.hidden && MASK_ADJUSTMENTS.some((k) => typeof g[k] === "number" && g[k] !== 0));
    return Array.isArray(x) ? x.length > 0 : typeof x === "object" ? Object.keys(x).length > 0 : true;
  });
}

/** Reads a sidecar's text; null if it isn't one we understand. `path`: the photo, so an edit saved
 *  before RAWs started at Sharpen 40 keeps the 0 it was made with (`SIDECAR_DEFAULTS`). An empty
 *  edit (a photo only opened, or reset) takes today's starting values. */
export function parseSidecar(text: string | null, path?: string): SidecarFile | null {
  if (!text) return null;
  try {
    const f = JSON.parse(text) as SidecarFile;
    if (f.format !== SIDECAR_FORMAT || typeof f.version !== "number" || f.version > SIDECAR_VERSION || !f.edit) return null;
    const sliders: Partial<Adjustments> = { ...(f.edit.sliders ?? {}) };
    const edit = { ...f.edit, sliders };
    if ((f.defaults ?? 1) < 2 && path !== undefined && !isRendered(path) && sliders.sharpen === undefined && editHasContent(edit)) sliders.sharpen = 0;
    // Saved before the vignette followed the crop: its vignette stays on the whole photo.
    if ((f.defaults ?? 1) < 3 && (sliders.vignette ?? 0) !== 0 && sliders[VIGNETTE_WHOLE_FRAME] === undefined) sliders[VIGNETTE_WHOLE_FRAME] = 1;
    // Saved before the Adaptive vignette followed the crop: it stays on the whole photo too.
    if ((f.defaults ?? 1) < 4 && (sliders.adaptiveVignette ?? 0) !== 0 && sliders[ADAPTIVE_WHOLE_FRAME] === undefined) sliders[ADAPTIVE_WHOLE_FRAME] = 1;
    // Saved before Adobe Color became the starting profile: an edit with no profile chosen keeps Shinobi Colour.
    const withProfile = (f.defaults ?? 1) < 5 && edit.profile === undefined && editHasContent(edit) ? { ...edit, profile: OLD_DEFAULT_PROFILE } : edit;
    return { ...f, edit: withProfile };
  } catch {
    return null;
  }
}
