import type { SidecarEdit } from "./sidecar";
import type { Gradient } from "./gradients";
import type { Crop } from "./crop";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { CurvePoint, Curves } from "./curves";
import type { Grade, RangeGrade } from "./grade";
import { MIXER_COLOURS, type Mixer } from "./mixer";
import type { AutoTransform } from "./transform";
import type { FullPreview, PhotoInfo, ScanProgress } from "./types";
import { DEFAULT_CREATIVE, type Bokeh, type Creative, type Light } from "./creative";

/** Astro Stack: a folder of FITS frames summed up from their headers (a Seestar `_sub` folder first). */
export function astroScanFolder(folder: string): Promise<import("./stack").FolderSummary> {
  return invoke("astro_scan_folder", { folder });
}

/** Astro Stack: stack a folder of FITS lights with seiza (Seestar first); progress comes as `astro-stack` events. */
export function astroStack(folder: string, method: string, sigmaLow: number, sigmaHigh: number, keepBest: number): Promise<import("./stack").StackResult> {
  return invoke("astro_stack", { folder, method, sigmaLow, sigmaHigh, keepBest });
}

/** DwarfLab: the session folders' raw frames, each session's line (Broadband | HO | SO; unset = from its files), with
 * CALI_FRAME's matching dark when it's given. HO and SO sessions together come back as one SHO file. */
export function astroStackDwarf(sessions: string[], lines: Record<string, string>, cali: string | null, method: string, sigmaLow: number, sigmaHigh: number, keepBest: number): Promise<import("./stack").StackResult> {
  return invoke("astro_stack_dwarf", { sessions, lines, cali, method, sigmaLow, sigmaHigh, keepBest });
}

/** Stop a running stack. */
/** A manual stack (your own camera): each row's masters built, every row aligned to the first's reference. */
export function astroStackManual(
  root: string,
  rows: { name: string; lights: string; darks: string | null; flats: string | null; bias: string | null; line?: string | null }[],
  method: string,
  sigmaLow: number,
  sigmaHigh: number,
  keepBest: number,
): Promise<import("./stack").StackResult[]> {
  return invoke("astro_stack_manual", { root, rows, method, sigmaLow, sigmaHigh, keepBest });
}

export function astroStackCancel(): Promise<boolean> {
  return invoke("astro_stack_cancel");
}

/** Listen to a running stack's progress lines. */
/** Stretch's preview of a linear picture with all its settings (`stretch.rs`). */
export interface StretchPreview {
  url: string;
  width: number;
  height: number;
  /** 256 bins of red, then green, then blue. */
  histogram: number[];
  /** StarNet's starless copy was used. */
  starless: boolean;
}

/** What Deblur found and did on the last picture it ran on (`stretch.rs`), for Stretch's panel. */
export interface DeblurReport {
  starsFound: number;
  starsMeasured: number;
  starsTightened: number;
  /** The stars' middle width before, px, and how long they are for their width (1: round). */
  width: number;
  elongation: number;
  /** The re-blur check, in units of the stack's noise (about 1 or under: nothing invented). */
  reblur: number;
  engine: string;
  /** Why it couldn't run, when it couldn't. */
  error: string | null;
}

/** What Stretch's engine is doing right now ("" for nothing slow): GraXpert, Deblur, StarNet or HOO / Hubble. */
export function astroStretchStage(): Promise<string> {
  return invoke("astro_stretch_stage");
}

export function astroDeblurReport(): Promise<DeblurReport | null> {
  return invoke("astro_deblur_report");
}

export function astroStretchPreview(path: string, params: ReturnType<typeof import("./stretch").stretchParams>): Promise<StretchPreview> {
  return invoke("astro_stretch_preview", { path, params });
}

/** Stretch's six presets on the picture: a square thumbnail from the centre each, and the Levels each one sets. */
export function astroStretchPresets(
  path: string,
  params: ReturnType<typeof import("./stretch").stretchParams>,
  ids: string[],
  size: number,
): Promise<{ id: string; black: number; midtones: number; url: string }[]> {
  return invoke("astro_stretch_presets", { path, params, ids, size });
}

/** Zoomed in: the part on screen (rect: left, top, right, bottom as fractions) at full resolution, as the final render has it. */
export function astroStretchDetail(path: string, params: ReturnType<typeof import("./stretch").stretchParams>, rect: [number, number, number, number], width: number, height: number): Promise<string> {
  return invoke("astro_stretch_detail", { path, params, rect, width, height });
}

/** The colour stack and its Ha partner beside a file (either may be the one given). */
/** A colour stack's type read from its stars when its header doesn't say (`astro_type_guess`): `pick` only when
 * certain, else null (ask). Null altogether when the header says (or it isn't a colour FITS). */
export interface TypeGuess {
  pick: "ho" | "broadband" | null;
  reason: string;
  starGbSpread: number | null;
  nebulaGbSpread: number | null;
  stars: number;
  corrRb: number;
  frames: number | null;
}
export function astroTypeGuess(path: string): Promise<TypeGuess | null> {
  return invoke("astro_type_guess", { path });
}

export function astroStackPair(path: string): Promise<{ colour: string; ha: string | null; oiii: string | null; sii: string | null; dualBand: boolean; sho?: boolean; seestar?: boolean; soOnly?: boolean; broadband?: boolean }> {
  return invoke("astro_stack_pair", { path });
}

/** The mono narrowband set a stack belongs to (its Ha, OIII and SII stacks from one Stack run), if it's one. */
/** Import and merge: stacks from elsewhere lined up by their stars onto `reference`'s grid (reference first). */
export function astroAlignStacks(reference: string, others: string[]): Promise<string[]> {
  return invoke("astro_align_stacks", { reference, others });
}

/** Other stacks in a stack's folder (FITS / TIFF stacks, not frames), each with a guessed type. */
export function astroFolderStacks(path: string): Promise<{ path: string; kind: string | null }[]> {
  return invoke("astro_folder_stacks", { path });
}

/**
 * Mono R, G and B stacks (and an L stack) put together into one colour stack (Chris, 12 Dec), on one grid already:
 * `<target>_RGB.fits` / `<target>_LRGB.fits` beside `namedAfter` (the R stack as picked). Returns its path.
 */
export function astroCombineRgb(red: string, green: string, blue: string, lum: string | null, namedAfter: string): Promise<string> {
  return invoke("astro_combine_rgb", { red, green, blue, lum, namedAfter });
}

/** Import and merge (Chris, 15 Dec): an HO and an SO stack, lined up, as one SHO file beside `namedAfter`. */
export function astroCombineSho(ho: string, so: string, namedAfter: string): Promise<string> {
  return invoke("astro_combine_sho", { ho, so, namedAfter });
}

/**
 * Broadband + HO (Chris, 17 Dec): an HO (dual-band colour) stack, already on the broadband stack's grid, as its two
 * lines (mono FITS in the cache): Ha the red, OIII 0.65 green + 0.35 blue, as the dual-band method splits it; their
 * stars taken off by StarNet when it's there (`starless`), with each line's bright-end spread WITH stars (Ha, OIII).
 */
export function astroSplitHo(path: string): Promise<{ ha: string; oiii: string; starless: boolean; spread: [number, number]; grain: number }> {
  return invoke("astro_split_ho", { path });
}

/** What a stack is (rgb, ha, oiii, sii; mono l, r, g, b; dual-band ho, so), from its name or header; null: unknown. */
export function astroStackKind(path: string): Promise<string | null> {
  return invoke("astro_stack_kind", { path });
}

export function astroNarrowbandSet(path: string): Promise<{ ha: string; oiii: string; sii: string | null } | null> {
  return invoke("astro_narrowband_set", { path });
}

/** Saves a stack's 32-bit data beside it as `<name>.fits` (unless it's a FITS already, or one is there). */
export function astroKeepFits(path: string): Promise<string> {
  return invoke("astro_keep_fits", { path });
}

/** The move to Edit: the stack rendered through Stretch as one 32-bit, two-layer TIFF (Nebula, Stars); its FITS kept. */
export function astroStretchRender(
  path: string,
  params: ReturnType<typeof import("./stretch").stretchParams>,
): Promise<{ tif: string; fits: string | null }> {
  return invoke("astro_stretch_render", { path, params });
}

/** StarNet 2 (downloaded on demand, licence accepted in the app): "ready", "not-installed" or "unsupported". */
export function starnetStatus(): Promise<{ state: string; revision: string | null }> {
  return invoke("starnet_status");
}

/** Downloads StarNet 2 from starnetastro.com and returns its licence text (nothing installed yet). */
export function starnetPrepare(): Promise<string> {
  return invoke("starnet_prepare");
}

export function onStarnetDownload(cb: (have: number, total: number) => void): Promise<UnlistenFn> {
  return listen<[number, number]>("starnet-download", (e) => cb(e.payload[0], e.payload[1]));
}

export function starnetAccept(): Promise<{ state: string; revision: string | null }> {
  return invoke("starnet_accept");
}

export function starnetDecline(): Promise<void> {
  return invoke("starnet_decline");
}

/** RC Astro's tools (`stretch/rcastro.rs`): BlurXTerminator, NoiseXTerminator, StarXTerminator. */
export type RcTool = "bxt" | "nxt" | "sxt";

export interface RcStatus {
  /** "missing": RC Astro's program isn't here; "old": too old; "unlicensed": needs connecting; "owned": bought, not
   * turned on on this computer. */
  state: "ready" | "missing" | "old" | "unlicensed" | "owned" | "error";
  message: string | null;
  /** Where the user gets an activation code. */
  codeUrl: string | null;
}

/** Whether the tool can be used on this computer now. */
export function rcastroStatus(tool: RcTool): Promise<RcStatus> {
  return invoke("rcastro_status", { tool });
}

/** The same, asking RC Astro's server first (is it owned already?). */
export function rcastroCheck(tool: RcTool): Promise<RcStatus> {
  return invoke("rcastro_check", { tool });
}

/** Connects the tool with an activation code (null: owned already, no code needed). */
export function rcastroConnect(tool: RcTool, code: string | null): Promise<RcStatus> {
  return invoke("rcastro_connect", { tool, code });
}

/** RC Astro's program, picked by hand. */
export function rcastroPick(path: string): Promise<void> {
  return invoke("rcastro_pick", { path });
}

/** GraXpert (Stretch's Background and Noise AI): installed and accepted, not yet, or no package here. */
export function graxpertStatus(): Promise<{ state: string; revision: string | null }> {
  return invoke("graxpert_status");
}

/** Downloads GraXpert's release from GitHub and returns its licences' text (nothing installed yet). */
export function graxpertPrepare(): Promise<string> {
  return invoke("graxpert_prepare");
}

export function onGraxpertDownload(cb: (have: number, total: number) => void): Promise<() => void> {
  return listen<[number, number]>("graxpert-download", (e) => cb(e.payload[0], e.payload[1]));
}

export function graxpertAccept(): Promise<{ state: string; revision: string | null }> {
  return invoke("graxpert_accept");
}

export function graxpertDecline(): Promise<void> {
  return invoke("graxpert_decline");
}

/** How far through seiza's refining passes the stack is (0–1), measured on Linux; none elsewhere. */
export function onAstroStackRefine(cb: (f: number) => void): Promise<UnlistenFn> {
  return listen<number>("astro-stack-refine", (e) => cb(e.payload));
}

export function onAstroStackProgress(cb: (p: import("./stack").StackProgress) => void): Promise<UnlistenFn> {
  return listen<import("./stack").StackProgress>("astro-stack", (e) => cb(e.payload));
}

/** Resolves with the paths that failed to decode once the whole scan is done. */
export function scanFolder(folder: string, scan: number): Promise<string[]> {
  return invoke("scan_folder", { folder, scan });
}

export function getFullPreview(path: string): Promise<FullPreview> {
  return invoke("get_full_preview", { path });
}

export function setRatingAndPick(path: string, rating: number, pick: boolean): Promise<void> {
  return invoke("set_rating_and_pick", { path, rating, pick });
}

/** Sets a photo's colour label in its `.rpd` ("" takes it off). */
export function setLabel(path: string, label: string): Promise<void> {
  return invoke("set_label", { path, label });
}

/** The computer's memory ran low (or recovered): memguard.rs has emptied Edit's caches. */
export function onMemoryLow(handler: (m: { low: boolean; availableMb: number; totalMb: number }) => void): Promise<UnlistenFn> {
  return listen<{ low: boolean; availableMb: number; totalMb: number }>("memory-low", (event) => handler(event.payload));
}

export function cancelScan(): Promise<void> {
  return invoke("cancel_scan");
}

export function setRating(path: string, rating: number): Promise<void> {
  return invoke("set_rating", { path, rating });
}

export function onPhotoReady(handler: (photo: PhotoInfo & { scan: number }) => void): Promise<UnlistenFn> {
  return listen<PhotoInfo & { scan: number }>("photo-ready", (event) => handler(event.payload));
}

export function onScanProgress(handler: (progress: ScanProgress) => void): Promise<UnlistenFn> {
  return listen<ScanProgress>("scan-progress", (event) => handler(event.payload));
}

export function autoTransform(path: string): Promise<AutoTransform> {
  return invoke("auto_transform", { path });
}

export interface DevelopedPreview extends FullPreview {
  camera: string;
  decodeMs: number;
  developMs: number;
  /** The exposure (stops) this image was rendered at. */
  exposure: number;
  /** The photo's as-shot white balance in Lightroom's numbers (null without camera matrices). */
  asShotTemperature: number | null;
  asShotTint: number | null;
}

/** RapidOne's own development of the RAW (step 1: superpixel, as-shot WB, camera matrix). */
export function developPreview(path: string): Promise<DevelopedPreview> {
  return invoke("develop_preview", { path });
}

/** Settings the engine renders with. Grows as sliders move into the engine. */
/** Sliders the RAW engine renders from real data (the rest are still quick previews). */
export const ENGINE_SLIDERS = [
  "exposure",
  "contrast",
  "highlights",
  "shadows",
  "whites",
  "blacks",
  "vibrance",
  "saturation",
  "calShadowTint",
  "calRedHue",
  "calRedSat",
  "calGreenHue",
  "calGreenSat",
  "calBlueHue",
  "calBlueSat",
  "paramShadows",
  "paramDarks",
  "paramLights",
  "paramHighlights",
  "paramShadowSplit",
  "paramMidSplit",
  "paramHighSplit",
  "vignette",
  "adaptiveVignette",
  // Texture and Clarity: the Mac's matched versions (definition-port, tools.rs).
  "texture",
  "clarity",
  // Dehaze: the Mac's model refitted on the PC's Dehaze kit (60 photos, +-100);
  // re-check through our own render once the colour engine is finished.
  "dehaze",
  // Sharpen: Lightroom-matched Richardson-Lucy (detail.rs). Noise: AI noise
  // reduction (denoise.rs), a blend towards the cleaned photo.
  "sharpen",
  "noise",
  // Colour noise reduction (colournoise.rs): 25 on a RAW unless set otherwise, as Lightroom.
  "colourNoise",
  "grain",
  // The legacy (Lightroom) vignette's shape (Lightroom's names; its amount is "vignette").
  "vignetteMidpoint",
  "vignetteRoundness",
  "vignetteFeather",
  "vignetteHighlights",
] as const;

/**
 * Profiles (tone curve + colour character), as the engine names them:
 * RapidOne's own Shinobi profiles, and Adobe Color read from Adobe's profiles
 * when they're installed on this computer.
 */
/**
 * A photo's profile: RapidOne's built-in Shinobi ones, a profile the user
 * added (`user:<name>`, from Documents/RapidOne/Profiles), or Adobe Color /
 * Adobe Standard, which use the user's added profiles of those names (a
 * Lightroom edit asks for them by these ids).
 */
export type ProfileId = "shinobiStandard" | "shinobiColour" | "adobeColor" | "adobeStandard" | `user:${string}`;

/** A profile the user added, by name, and the cameras it covers. */
export interface UserProfile {
  name: string;
  kind: "camera" | "look";
  cameras: string[];
}

/**
 * Zoomed-in detail: the part of the photo on screen (`rect`: left, top,
 * right, bottom as fractions of the photo as shown), rendered at full
 * resolution with these settings, at most `width` x `height` (a JPEG data URL).
 */
export function renderDetail(
  path: string,
  settings: RenderSettings,
  rect: [number, number, number, number],
  width: number,
  height: number,
  interactive = false,
): Promise<string> {
  return invoke("render_detail", { path, settings, rect, width, height, interactive });
}

/** The profiles the user has added (Documents/RapidOne/Profiles). */
export function userProfiles(): Promise<UserProfile[]> {
  return invoke("user_profiles");
}

/** Adds .dcp / .xmp profile files (copied into their profiles folder): [names added, files skipped with why]. */
export function addUserProfiles(paths: string[]): Promise<[string[], string[]]> {
  return invoke("add_user_profiles", { paths });
}

/** The id a user profile is chosen by: Adobe's two keep the ids Lightroom edits use. */
export function userProfileId(name: string): ProfileId {
  return name === "Adobe Color" ? "adobeColor" : name === "Adobe Standard" ? "adobeStandard" : `user:${name}`;
}

/** The name of a user profile id, or null for a built-in one. */
export function userProfileName(id: ProfileId): string | null {
  if (id === "adobeColor") return "Adobe Color";
  if (id === "adobeStandard") return "Adobe Standard";
  return id.startsWith("user:") ? id.slice(5) : null;
}

/** RapidOne's built-in profiles (and Adobe's two ids, for labels; those come from the user's own profiles). */
export const PROFILES: { id: ProfileId; label: string; hint: string; needsAdobe?: boolean }[] = [
  { id: "shinobiColour", label: "Shinobi Colour", hint: "RapidOne's default: a touch more contrast and colour" },
  { id: "shinobiStandard", label: "Shinobi Standard", hint: "Flatter and more neutral" },
  {
    id: "adobeColor",
    label: "Adobe Color",
    hint: "Adobe Color from your own profiles (cameras you haven't added it for show Shinobi Colour)",
    needsAdobe: true,
  },
  {
    id: "adobeStandard",
    label: "Adobe Standard",
    hint: "Adobe Standard from your own profiles (cameras you haven't added it for show Shinobi Standard)",
    needsAdobe: true,
  },
];

/** The Shinobi profile an Adobe one falls back to when Adobe's aren't installed. */
export function profileOrFallback(profile: ProfileId, adobeAvailable: boolean): ProfileId {
  if (adobeAvailable) return profile;
  return profile === "adobeColor" ? "shinobiColour" : profile === "adobeStandard" ? "shinobiStandard" : profile;
}

/** Whether Adobe's profiles are installed, so Adobe Color can be offered. */
export function adobeColorAvailable(): Promise<boolean> {
  return invoke<boolean>("adobe_color_available");
}

/** The profile an edit without one was made with before 20 Dec 2026 (sidecars from then on carry
 *  `defaults` 5; see `sidecar.ts`), and the starting profile when the user hasn't added Adobe Color. */
export const DEFAULT_PROFILE: ProfileId = "shinobiColour";

/** The starting profile for a photo with none chosen (Chris, 20 Dec 2026): Adobe Color when the user has
 *  added it, else Shinobi Colour. A camera their Adobe Color doesn't cover renders as Shinobi (as an
 *  imported edit asking for Adobe Color does). TIFFs and JPEGs still render as they are. */
export function defaultProfile(adobeAvailable: boolean): ProfileId {
  return adobeAvailable ? "adobeColor" : DEFAULT_PROFILE;
}

/** A tone range for the engine, in Lightroom's numbers: hue 0..360, sat 0..100, lum -100..100. */
interface EngineGradeRange {
  hue: number;
  sat: number;
  lum: number;
}

export type RenderSettings = Record<(typeof ENGINE_SLIDERS)[number], number> & {
  temperature?: number;
  tint?: number;
  profile: ProfileId;
  /** A profile the user added, by name (Documents/RapidOne/Profiles). */
  userProfile?: string;
  /** The Creative tab's tools (Bokeh; Mist and Relight later). */
  creative: Creative;
  /** Per band, red .. magenta: [hue, sat, lum]. */
  mixer: [number, number, number][];
  /** Crop, straighten and quarter turns, applied by the engine last. */
  crop: Crop;
  /** Objects removed, blended into the photo before everything else. */
  removals: Spot[];
  /** Linear and radial gradients (local adjustments). */
  gradients: Gradient[];
  /** Keystone (Transform sliders), warped by the engine before the crop. */
  keystone: { vertical: number; horizontal: number; rotate: number; scale: number };
  /** Point curves in Lightroom's 0..255 units. */
  curveLuma: [number, number][];
  curveRgb: [number, number][];
  curveRed: [number, number][];
  curveGreen: [number, number][];
  curveBlue: [number, number][];
  grade: {
    shadows: EngineGradeRange;
    mids: EngineGradeRange;
    highs: EngineGradeRange;
    global: EngineGradeRange;
    blending: number;
    balance: number;
  };
};

/** A wheel's dot (x, y within the unit circle; right = red, round anticlockwise) as Lightroom's hue and saturation. */
function wheelToHueSat(r: RangeGrade): EngineGradeRange {
  const hue = ((Math.atan2(-r.y, r.x) * 180) / Math.PI + 360) % 360;
  return { hue, sat: Math.min(1, Math.hypot(r.x, r.y)) * 100, lum: r.lum };
}

const curveForEngine = (points: CurvePoint[]): [number, number][] => points.map((p) => [p.x * 255, p.y * 255]);

/**
 * Temperature (Kelvin) and Tint (Lightroom units) are sent only once the
 * photo's as-shot values are known (`withWhiteBalance`); before that the
 * engine renders as shot.
 */
export function engineSettingsFrom(
  values: Record<string, number>,
  withWhiteBalance: boolean,
  profile: ProfileId,
  mixer: Mixer,
  curves: Curves,
  grade: Grade,
  crop: Crop,
  removals: Spot[] = [],
  gradients: Gradient[] = [],
  creative: Creative = DEFAULT_CREATIVE,
  /** Astro mode: its own Shadows (below). */
  astro = false,
): RenderSettings {
  const settings = {
    ...Object.fromEntries(ENGINE_SLIDERS.map((k) => [k, values[k] ?? 0])),
    // Astro's Cast (8 Dec): sent only when set, so every other photo's settings stay exactly as they were.
    ...(values.cast ? { cast: values.cast } : {}),
    // Astro's own Shadows (Chris, 27 Dec): the same slider lifts the nebula and leaves the sky, where photography's
    // finds nothing to lift in a mostly black picture. In the masks too. Sent only in astro mode with Shadows moved.
    ...(astro && (values.shadows || gradients.some((g) => g.shadows)) ? { astroShadows: 1 } : {}),
    // Black and white (the BW button): as Cast, sent only when on.
    ...(values.bw ? { bw: 1 } : {}),
    // A user's own profile: by name, falling back to Shinobi Colour where it
    // doesn't cover the camera. Adobe's two ids go as they are (the engine
    // asks for the user's profiles of those names).
    profile: profile.startsWith("user:") ? "shinobiColour" : profile,
    ...(profile.startsWith("user:") ? { userProfile: profile.slice(5) } : {}),
    creative,
    crop,
    removals,
    gradients,
    keystone: { vertical: values.vertical ?? 0, horizontal: values.horizontal ?? 0, rotate: values.rotate ?? 0, scale: values.scale ?? 100 },
    mixer: MIXER_COLOURS.map((c) => [mixer[c.id].hue, mixer[c.id].sat, mixer[c.id].lum]),
    curveLuma: curveForEngine(curves.luma),
    curveRgb: curveForEngine(curves.rgb),
    curveRed: curveForEngine(curves.r),
    curveGreen: curveForEngine(curves.g),
    curveBlue: curveForEngine(curves.b),
    grade: {
      shadows: wheelToHueSat(grade.shadows),
      mids: wheelToHueSat(grade.mids),
      highs: wheelToHueSat(grade.highs),
      global: wheelToHueSat(grade.global),
      blending: grade.blending,
      balance: grade.balance,
    },
  } as RenderSettings;
  // Lens corrections (Lensfun): this photo's own switch, else "Correct lenses automatically";
  // `lensRev` changes the settings (and the cache key) when a lens choice changes.
  const lensOn = values.lensCorrect ?? (lensPrefs.auto ? 100 : 0);
  (settings as Record<string, unknown>).lensCorrect = lensOn;
  if (lensOn > 0) (settings as Record<string, unknown>).lensRev = lensPrefs.rev;
  // Defringe (Lens menu): Lightroom's Amount and hue range per colour.
  for (const id of DEFRINGE_IDS) (settings as Record<string, unknown>)[id] = values[id] ?? DEFRINGE_NEUTRALS[id];
  // An edit saved before the vignette followed the crop keeps it on the whole photo (sidecar.ts).
  if ((values.vignetteWholeFrame ?? 0) > 0) (settings as Record<string, unknown>).vignetteWholeFrame = 1;
  if ((values.adaptiveWholeFrame ?? 0) > 0) (settings as Record<string, unknown>).adaptiveWholeFrame = 1;
  // A profile picked for a finished picture in astro Edit goes on top of it (sidecar.ts PROFILE_ON_FINISHED).
  if ((values.profileOnFinished ?? 0) > 0) (settings as Record<string, unknown>).profileOnFinished = 1;
  if (withWhiteBalance) {
    settings.temperature = values.temperature;
    settings.tint = values.tint;
  }
  return settings;
}

/** Defringe's settings, in the engine's names (camelCase of `RenderSettings`), and Lightroom's defaults. */
export const DEFRINGE_IDS = ["defringePurple", "defringePurpleHueLo", "defringePurpleHueHi", "defringeGreen", "defringeGreenHueLo", "defringeGreenHueHi"] as const;
const DEFRINGE_NEUTRALS: Record<string, number> = { defringePurple: 0, defringePurpleHueLo: 30, defringePurpleHueHi: 70, defringeGreen: 0, defringeGreenHueLo: 40, defringeGreenHueHi: 60 };

/** What a picker read where the photo was clicked (`pick.rs`). */
export interface Picked {
  /** Kelvin and Tint that make the clicked colour neutral (null: it can't be, e.g. black). */
  temperature: number | null;
  tint: number | null;
  /** The fringe's colour ("purple" / "green") and the hue range round it (0..100); null if too grey. */
  fringe: ["purple" | "green", number, number] | null;
}

/** Reads the photo where it was clicked (`x`, `y`: fractions of the photo as shown), with its current settings. */
export function pickColour(path: string, settings: RenderSettings, x: number, y: number): Promise<Picked> {
  return invoke("pick_colour", { path, settings, x, y });
}

/**
 * An object removed from a photo (non-destructive): the model's patch, the
 * part of the photo it covers and the object's area, as fractions of the
 * upright, uncropped photo [left, top, right, bottom].
 */
export interface Removal {
  file: string;
  crop: [number, number, number, number];
  area: [number, number, number, number];
  ev: number;
}

/** A patch (the Patch tool, patch.rs): an area given another's texture (Heal) or an exact copy
 *  (Clone). Kept in the same list as the removals ("kind" tells it apart); fractions of the
 *  upright, uncropped photo; the source is the outline moved by `offset`. */
export interface Patch {
  kind: "patch";
  polygon: [number, number][];
  offset: [number, number];
  mode: "heal" | "clone";
  /** Edge softness, a share of the area's size (left out: the mode's own). */
  feather?: number;
}

/** One entry of a photo's removals list: a removal or a patch. */
export type Spot = Removal | Patch;

export const isPatch = (s: Spot): s is Patch => (s as Patch).kind === "patch";

/** Whether object removal is set up on this computer. */
export function removalAvailable(): Promise<boolean> {
  return invoke("removal_available");
}

/** Where renders run (the Render setting): the GPU if usable, else the CPU (Auto); the GPU, saying
 *  when it falls back (GPU); always the CPU (CPU). */
export type RenderMode = "auto" | "gpu" | "cpu";

/** The Render setting, the GPU found, whether the last render ran on it, and why not if it didn't. */
export interface RenderStatus {
  mode: RenderMode;
  adapter: string | null;
  onGpu: boolean;
  note: string | null;
  /** A graphics API left alone because it crashed, and what's used instead (gpu/check.rs). */
  skipped: string | null;
  /** That was found out just now (this session, or how the last one ended): said on screen, once. */
  skippedNew: boolean;
  /** The graphics card is being tested just now (gpu/check.rs). */
  testing: boolean;
}

export function renderStatus(): Promise<RenderStatus> {
  return invoke("render_status");
}

/** Sets the Render setting; the next render uses it (no restart). `starting`: the saved setting, sent as
 *  the page loads. Otherwise it's the user's choice, and GPU also tries a skipped graphics API again. */
export function setRenderMode(mode: RenderMode, starting = false): Promise<RenderStatus> {
  return invoke("set_render_mode", { mode, starting });
}

export type RemovalMode = "large" | "medium" | "lite";

/** The removers installed - Large (FLUX.2 Klein + SAM 3), Medium (RORem +
 *  SAM 3), Lite (LaMa + MobileSAM + Grounding DINO, any computer) - and the
 *  one in use. */
export interface RemovalModes {
  large: boolean;
  medium: boolean;
  lite: boolean;
  mode: RemovalMode;
  /** GPU (Smarter) is on the graphics card (the Remove bar then shows "GPU OFF"). */
  gpuLoaded?: boolean;
}

export function removalModes(): Promise<RemovalModes> {
  return invoke("removal_modes");
}

/** GPU (Smarter)'s model download (~4.35 GB, ~7.9 GB on a Mac, the first time it's chosen), shared by every view: it
 *  carries on with Remove closed. `paused`: stopped by the user (the next start carries on from
 *  there); `error`: it failed (the message says why and what to do). */
export interface GpuRemoverDownloadState {
  running: boolean;
  done: number;
  total: number;
  /** Checking a finished file's checksum (the bar holds still for a few seconds). */
  checking: boolean;
  paused: boolean;
  error: string | null;
}
let gpuDl: GpuRemoverDownloadState = { running: false, done: 0, total: 0, checking: false, paused: false, error: null };
const gpuDlListeners = new Set<() => void>();
function setGpuDl(next: Partial<GpuRemoverDownloadState>) {
  gpuDl = { ...gpuDl, ...next };
  gpuDlListeners.forEach((f) => f());
}
export function subscribeGpuRemoverDownload(f: () => void): () => void {
  gpuDlListeners.add(f);
  return () => gpuDlListeners.delete(f);
}
export function getGpuRemoverDownload(): GpuRemoverDownloadState {
  return gpuDl;
}
/** Starts the download (carries on from a partial one); true once installed. */
export async function startGpuRemoverDownload(): Promise<boolean> {
  if (gpuDl.running) return false;
  setGpuDl({ running: true, checking: false, paused: false, error: null });
  let unlisten: UnlistenFn | null = null;
  try {
    unlisten = await listen<{ done: number; total: number; checking: boolean }>("gpu-remover-download", (e) =>
      setGpuDl({ done: e.payload.done, total: e.payload.total, checking: e.payload.checking }),
    );
    await invoke("download_gpu_remover");
    setGpuDl({ running: false, checking: false });
    return true;
  } catch (e) {
    const msg = String(e);
    if (msg === "cancelled") setGpuDl({ running: false, checking: false, paused: true });
    else setGpuDl({ running: false, checking: false, error: msg });
    return false;
  } finally {
    unlisten?.();
  }
}
export function cancelGpuRemoverDownload(): Promise<void> {
  return invoke("cancel_gpu_remover_download");
}

/** The Remove bar's CPU | GPU switch ("lite" = CPU, "medium" = GPU; "large" is no longer offered). */
/** Unloads GPU (Smarter) Remove (on switching to Retouch); the next removal loads it again. */
export function freeRemoveGpu(): Promise<void> {
  return invoke("free_remove_gpu");
}

/** The start of a removal's error when the graphics card hasn't room for GPU (Smarter) (gpumax.rs LOW_MEMORY), then "<needed MB> <free MB> <card's MB>". */
export const GPU_MEMORY_LOW = "GPU_MEMORY_LOW ";

/** The graphics card's room as a GPU (Smarter) removal reported it, or null if `e` is another error. */
export function gpuMemoryLow(e: unknown): { needMb: number; freeMb: number; totalMb: number } | null {
  const s = String(e);
  if (!s.startsWith(GPU_MEMORY_LOW)) return null;
  const [needMb, freeMb, totalMb] = s.slice(GPU_MEMORY_LOW.length).trim().split(/\s+/).map(Number);
  return [needMb, freeMb, totalMb].every(Number.isFinite) ? { needMb, freeMb, totalMb } : null;
}

/** Try anyway: the next GPU (Smarter) removal goes ahead without the graphics memory check. */
export function gpuRemoveTryAnyway(): Promise<void> {
  return invoke("gpu_remove_try_anyway");
}

export function setRemovalMode(mode: RemovalMode): Promise<void> {
  return invoke("set_removal_mode", { mode });
}

/** Removes what's in `area` from the photo (`what` optionally names it, `outline` is SAM 3's shape); the removal to add to its edit. */
export function removeObject(path: string, area: [number, number, number, number], what: string, outline?: string, seed = 0): Promise<Removal> {
  return invoke("remove_object", { path, area, what, outline: outline ?? null, seed });
}

/** An object SAM 3 found: its area, outline file (for removeObject), confidence and a picture of the outline to lay over the photo. */
export interface Outline {
  area: [number, number, number, number];
  outline: string;
  score: number;
  overlay: string;
}

/** Brush: removes the painted shape (a white-on-black PNG data URL covering the whole uncropped photo). */
export function removePainted(path: string, painted: string, what: string, seed = 0): Promise<Removal> {
  return invoke("remove_painted", { path, painted, what, seed });
}

/** Cleans a neighbouring photo's noise ahead of time (it has Noise on), so stepping to it is instant. */
export function prepareNoise(path: string): Promise<void> {
  return invoke("prepare_noise", { path });
}

/** A shoot organised by Cull: its `rated` folder (Edit opens that instead), or null. */
/** The shoot's views once Organise has sorted it (All = its own folder, Rated, Unrated), or null. */
export function folderViews(folder: string): Promise<import("./components/ViewSwitch").FolderViews | null> {
  return invoke("folder_views", { folder });
}

export function ratedSubfolder(folder: string): Promise<string | null> {
  return invoke("rated_subfolder", { folder });
}

/** The stars, pick and colour label of these photos as their sidecars now say (after rating in Cull), as [path, rating, pick, label]. */
export function readFlags(paths: string[]): Promise<[string, number, boolean, string][]> {
  return invoke("read_flags", { paths });
}

/** Loads the noise model in the background (Edit opening), so the first photo with Noise on doesn't wait. */
export function warmDenoise(): Promise<void> {
  return invoke("warm_denoise");
}

/** Loads Lite's Remove models in the background (nothing happens unless Lite is the remover in use). */
export function warmLite(): Promise<void> {
  return invoke("warm_lite");
}

/** Whether objects can be found by words (SAM 3 is set up). */
export function canFindObjects(): Promise<boolean> {
  return invoke("can_find_objects");
}

/** The Remove tool opened or closed: its AI models load with it and leave the GPU shortly after it closes. */
export function removalHold(open: boolean): Promise<void> {
  return invoke("removal_hold", { open });
}

/** The Creative panels opened or closed: the depth models leave the graphics card 20 s after they close. */
export function creativeGpuHold(open: boolean): Promise<void> {
  return invoke("creative_hold", { open });
}

/** Remove opened on this photo: SAM 3 analyses it in the background, so boxes outline quickly. */
export function prepareFind(path: string): Promise<void> {
  return invoke("prepare_find", { path });
}

/** SAM 3: every object in the photo matching `words`, most confident first;
 *  or, with `area` and no words, the object in that box. */
export function findObjects(path: string, words: string, area?: [number, number, number, number]): Promise<Outline[]> {
  return invoke("find_objects", { path, words, area: area ?? null });
}

/** Develops a photo into the engine's cache ahead of time (a neighbour of the one on screen). */
/** Tells the engine which photo the viewer has open, so work queued for photos already left gives up. */
export function setOpenPhoto(path: string): Promise<void> {
  return invoke("set_open_photo", { path });
}

export function prefetchScene(path: string): Promise<void> {
  return invoke("prefetch_scene", { path });
}

/** The photo's RapidOne sidecar (.rpd) text, or null if it has none yet. */
export function readSidecar(path: string): Promise<string | null> {
  return invoke("read_sidecar", { path });
}

/** A photo's lens: the name in its EXIF, and the database's match for it (id, name). */
export interface LensInfo {
  exif: string | null;
  detected: [number, string] | null;
  /** The lens chosen by hand for this EXIF name, if one was. */
  chosen: [number, string] | null;
}

/** The photo's lens: its EXIF name, the database's match and any lens chosen for that name. */
export function lensInfo(path: string): Promise<[LensInfo, string | null]> {
  return invoke("lens_info", { path, lensId: 0 });
}

/** App-wide lens settings, set by the app: "Correct lenses automatically", and a number
 *  bumped when a lens choice or the profiles change (so renders aren't taken from the cache). */
export const lensPrefs = { auto: false, rev: 0 };

/** Chooses a lens (0: none) for every photo whose EXIF names `exif`. */
export function lensChoose(exif: string, lensId: number): Promise<void> {
  return invoke("lens_choose", { exif, lensId });
}

/** Each photo's EXIF lens name ("" if none), from its metadata. */
export function lensNames(paths: string[]): Promise<string[]> {
  return invoke("lens_names", { paths });
}

/** The user's own lens profiles (Lensfun .xml): [lenses added, problems]. */
export function lensAddProfiles(paths: string[]): Promise<[string[], string[]]> {
  return invoke("lens_add_profiles", { paths });
}

/** The lens database in use: [Lensfun commit, its date (ISO), lenses]. */
export function lensDbVersion(): Promise<[string, string, number]> {
  return invoke("lens_db_version");
}

/** Saves a newer lens database (Lensfun's files: [name, text]); returns the lenses it has. */
export function lensDbSave(files: [string, string][], sha: string, date: string): Promise<number> {
  return invoke("lens_db_save", { files, sha, date });
}

/** Lenses in the database matching every word typed: [id, name]. */
export function lensSearch(query: string): Promise<[number, string][]> {
  return invoke("lens_search", { query });
}

/** Writes the photo's RapidOne sidecar (.rpd). */
export function writeSidecar(path: string, contents: string): Promise<void> {
  return invoke("write_sidecar", { path, contents });
}

/** Finds the photo's subject mask in the background (for the subject-aware vignette). */
/** A mask (any kind, combined or not) as a red overlay over the whole frame (PNG data URL); null without what it needs. */
export function maskOverlay(path: string, mask: import("./gradients").Gradient, long?: number, settings?: RenderSettings | null): Promise<string | null> {
  // `long`: the overlay's long side in pixels, as big as the photo is on screen (1024..4096).
  // `settings`: the photo's, for the exposure a luminosity or colour mask reads its colours at.
  return invoke("mask_overlay", { path, mask, long: long ? Math.round(long) : null, settings: settings ?? null });
}

/** Where a mask's pin goes: the point deepest inside what it masks (fractions of the photo), null
 *  when it's nowhere over half. `settings`: as `maskOverlay`'s. */
export function maskPin(path: string, mask: import("./gradients").Gradient, settings?: RenderSettings | null): Promise<[number, number] | null> {
  return invoke("mask_pin", { path, mask, settings: settings ?? null });
}

/** An Object mask's object: what was painted round or over (`strokes`, as a brush mask's), found
 *  on the photo; a PNG (base64) over the whole upright uncropped photo, or null if nothing's there. */
export function objectMask(path: string, strokes: import("./gradients").Stroke[]): Promise<string | null> {
  return invoke("object_mask", { path, strokes });
}

/** A Parts mask's people parts (`parts`: PEOPLE_PARTS ids) found on the photo: a PNG (base64) over
 *  the whole upright uncropped photo. Rejects with a reason (the parts model not installed). */
export function partsMask(path: string, parts: string[], people?: number[]): Promise<string | null> {
  // `people`: just these people (`peopleOn`'s order); none or empty: everyone.
  return invoke("parts_mask", { path, parts, people: people?.length ? people : null });
}

/** The people on the photo, left to right: each one's head box [x0, y0, x1, y1], fractions of the
 *  upright uncropped photo (Person 1 is the first). Empty without a subject or the parts model. */
export function peopleOn(path: string): Promise<[number, number, number, number][]> {
  return invoke("people_on", { path });
}

/** The photo's subject mask of just the people `people` (PNG, base64), for a People mask with some
 *  people picked; null without a subject. */
export function peopleSubject(path: string, people: number[]): Promise<string | null> {
  return invoke("people_subject", { path, people });
}

/** The photo's colour at a position (fractions of the upright, uncropped photo) as the luminosity
 *  and colour masks read it: OKLab (lightness 0..1, a, b), at the photo's exposure (`settings`). */
export function rangeAt(path: string, x: number, y: number, settings?: RenderSettings | null): Promise<[number, number, number]> {
  return invoke("range_at", { path, x, y, settings: settings ?? null });
}

/** The photo's subject mask as a PNG (base64), to freeze into a combined mask when it's copied. */
export function subjectSnapshot(path: string): Promise<string | null> {
  return invoke("subject_snapshot", { path });
}

/** Finds a photo's depth map ahead of time (kept in the folder's cache), without disturbing the photos being edited. */
export function findDepth(path: string): Promise<boolean> {
  return invoke("find_depth", { path });
}

/** Where a clicked point sits: the control depth (0..1, 1 = nearest), the metres it stands for
 *  (null for sky or without the scene geometry) and how much of it is sky. */
export interface DepthAt {
  control: number;
  metres: number | null;
  sky: number;
}

/** The photo's depth at a position, each a fraction of the upright, uncropped photo, in the depth
 *  bar's units (0..1, 1 = nearest) and in metres. */
export function depthAt(path: string, x: number, y: number): Promise<DepthAt> {
  return invoke("depth_at", { path, x, y });
}

/** The photo's camera and distance facts: field of view (EXIF preferred, MoGe's kept as a check),
 *  focal lengths in pixels, the robust near/far anchors the control depth runs between (metres),
 *  the developed picture's size, and the lens's own focal length and f-number when its EXIF has
 *  them (the Depth Scope's readout). */
export interface SceneInfo {
  fovXDeg: number;
  fovMogeDeg: number;
  fovExifDeg: number | null;
  focal35mm: number | null;
  focalPx: number;
  focalPxExif: number | null;
  dNear: number;
  dFar: number;
  width: number;
  height: number;
  focalLengthMm: number | null;
  fNumber: number | null;
  model: string;
  ep: string;
}

/** The photo's scene geometry (null while it isn't there or the models aren't installed). */
export function sceneInfo(path: string): Promise<SceneInfo | null> {
  return invoke("scene_info", { path });
}

/** The lens facts the Bokeh panel shows (null when the photo names no lens). */
export interface BokehLens {
  lens: string | null;
  focalMm: number | null;
  fNumber: number | null;
  focal35mm: number | null;
  sensorWidthMm: number | null;
  focusDistanceM: number | null;
  focusSource: "exif" | "click";
  dNear: number | null;
  dFar: number | null;
}

export function bokehLens(path: string): Promise<BokehLens | null> {
  return invoke("bokeh_lens", { path });
}

/** Where a click on the photo lands for Bokeh: upright-uncropped fractions and the depth there. */
export interface BokehFocus {
  u: number;
  v: number;
  control: number;
  metres: number;
  sky: number;
}

export function bokehFocus(path: string, settings: RenderSettings, x: number, y: number, auto = false): Promise<BokehFocus> {
  return invoke("bokeh_focus", { path, settings, x, y, auto });
}

/** The photo's pixel nearest a control depth, for the Depth Scope's focus plane. */
export function bokehFocusNearest(path: string, control: number): Promise<BokehFocus> {
  return invoke("bokeh_focus_nearest", { path, control });
}

/** The Depth picture in the Depth Scope's colours while dragging: the focus yellow, the rest
 *  dimmed, as a translucent PNG data URL. */
export function bokehTint(path: string, near: number, far: number): Promise<string | null> {
  return invoke("bokeh_tint", { path, near, far });
}

/** Where points of the photo's own frame (fractions, upright and uncropped) land on the photo as
 *  shown (fractions), through the crop, straighten, keystone and quarter turns. */
export function frameToShown(path: string, settings: RenderSettings, points: [number, number][]): Promise<[number, number][]> {
  return invoke("frame_to_shown", { path, settings, points });
}

/** Match the light: a sun fitted to the photo's own shading (Relight); null without normals or
 *  metric depth. */
export function relightMatch(path: string): Promise<Light | null> {
  return invoke("relight_match", { path });
}

/** The f-number's own sharp zone in control depth, before Focus range, for a focus there; null in
 *  Manual or without metric depth. */
export function bokehZone(path: string, bokeh: Bokeh, focus: number): Promise<{ near: number; far: number } | null> {
  return invoke("bokeh_zone", { path, bokeh, focus });
}

/** The photo's scene as a point cloud (base64 of "R1PT", a u16 version (2), a u32 count, then 13
 *  bytes a point: x, y, z as half floats, r, g, b, and u, v as u16), for the Depth Scope; null
 *  without the scene geometry. */
export function scenePoints(path: string, maxPoints?: number): Promise<string | null> {
  return invoke("scene_points", { path, maxPoints });
}

/** The Depth quality setting, and whether the optional High quality depth model is here. */
export interface DepthQualityInfo {
  /** "standard": MoGe-2 alone; "high": with Depth Anything 3 Mono-Large's detail fitted to it. */
  quality: "standard" | "high";
  /** Whether the High quality model has been downloaded (or is already on this computer). */
  hqInstalled: boolean;
  /** Its download's size, for the offer ("656 MB"). */
  hqSize: string;
  hqName: string;
  /** Whether it could run here at all (ONNX Runtime is there). */
  hqAvailable: boolean;
}

/** The Depth quality setting now, and the High quality model's state. */
export function depthQuality(): Promise<DepthQualityInfo> {
  return invoke("depth_quality");
}

/** Sets the Depth quality setting (photos made at the other one are made again). */
export function setDepthQuality(quality: "standard" | "high"): Promise<void> {
  return invoke("set_depth_quality", { quality });
}

/** Downloads the High quality depth model into the app's own models folder: progress arrives as
 *  `depth-download` ({ done, total } bytes, and `finished` at the end). */
export function downloadHqDepth(): Promise<boolean> {
  return invoke("download_hq_depth");
}

/** The photo's depth as a picture (PNG data URL: warm near, cool far), the depth mask's band in white. */
export function depthOverlay(path: string, mask: import("./gradients").Gradient | null): Promise<string | null> {
  return invoke("depth_overlay", { path, mask });
}

/** A photo rendered with these settings: its fit-to-screen picture and thumbnail (data URL), without disturbing the photos being edited. */
export function refreshPhoto(path: string, settings: RenderSettings): Promise<{ preview: DevelopedPreview; thumb: string }> {
  return invoke("refresh_photo", { path, settings });
}

/** Keeps a picture in the folder's cache under the app's settings key for it. */
export function cachePreview(path: string, key: string, preview: DevelopedPreview): Promise<void> {
  return invoke("cache_preview", { path, key, preview });
}

/** Finds a photo's subject mask ahead of time (kept in the folder's cache), without disturbing the photos being edited. */
export function findSubject(path: string): Promise<boolean> {
  return invoke("find_subject", { path });
}

export function prepareSubject(path: string): Promise<boolean> {
  return invoke("prepare_subject", { path });
}

/** Re-renders a developed photo from the engine's cached scene data. */
export function renderPreview(path: string, settings: RenderSettings, cacheKey?: string, interactive = false, shownLong?: number, background = false): Promise<DevelopedPreview> {
  return invoke("render_preview", { path, settings, cacheKey: cacheKey ?? null, interactive, shownLong: shownLong ?? null, background });
}

/**
 * The photo as graded in Edit, full size and 16-bit, for Retouch: a TIFF in the
 * folder's sidecars/handoff/ (its path). Rendered again only when `key` (the
 * grade) has changed.
 */
export function renderHandoff(path: string, settings: RenderSettings, key: string): Promise<string> {
  return invoke("render_handoff", { path, settings, key });
}

/** Adds one photo (such as the TIFF Retouch handed back) to the library: its thumbnail, stars and capture time. */
export function addPhoto(path: string): Promise<PhotoInfo> {
  return invoke("add_photo", { path });
}

/** Closes the window once everything is saved (quit.rs: on Linux, WebKit's web process is stopped first). */
export function closeApp(): Promise<void> {
  return invoke("close_app");
}

/** Clears the hand-off TIFFs (a cache for Retouch) of these folders' shoots; returns the bytes freed. */
export function clearHandoffs(folders: string[]): Promise<number> {
  return invoke("clear_handoffs", { folders });
}

/** Photos in an organised shoot's `rated` folder moved to its `unrated` folder (with .xmp, JPEG, .rpd). Returns those moved. */
export function moveToUnrated(paths: string[]): Promise<string[]> {
  return invoke("move_to_unrated", { paths });
}

/** Moves photos (with their .xmp and .rpd) to `sidecars/trash` in their folder; nothing is deleted. Returns the photos moved. */
/** A photo sent to the trash folder: where it was, and where it is now (for Undo). */
export interface Trashed {
  path: string;
  trashed: string;
}

export function trashPhotos(paths: string[]): Promise<Trashed[]> {
  return invoke("trash_photos", { paths });
}

/** Puts photos back from the trash folder (Undo after a delete); the photos put back. */
export function restorePhotos(items: Trashed[]): Promise<string[]> {
  return invoke("restore_photos", { items });
}

/** How exported files are named: the photo's own name, or a name and a number in capture-time order. */
export interface ExportNamingArgs {
  mode: "original" | "sequence";
  base?: string;
  start?: number;
  digits?: number;
}

/** One planned export file, in export (capture-time) order. */
export interface PlannedExport {
  path: string;
  out: string;
  /** The output is already there (an earlier export, or something else). */
  exists: boolean;
}

/** Where each photo's export goes, and which of those files already exist. */
export function exportPlan(
  sources: { path: string; timestampMs: number }[],
  naming: ExportNamingArgs,
  folder: string | null,
  format: "jpeg" | "tiff",
): Promise<PlannedExport[]> {
  return invoke("export_plan", { sources, naming, folder, format });
}

/**
 * Renders one photo at full size with these settings (RapidOne's own engine,
 * so the colours are the viewer's) and writes it to `out`. `longEdge` scales
 * it down (never up). Returns the file written.
 */
export function exportPhoto(
  path: string,
  settings: RenderSettings,
  out: string,
  format: "jpeg" | "tiff",
  longEdge: number | null,
  /** Astro's layered TIFF with its TIF layers edited: each layer's own edit (layers left out otherwise). */
  layers: LayerRender[] | null = null,
): Promise<string> {
  return invoke("export_photo", { path, settings, out, format, longEdge, ...(layers ? { layers } : {}) });
}

/** A layer of astro's layered TIFF (layertiff.rs): its name and how it goes onto the ones below. */
export interface TifLayer {
  name: string;
  blend: string;
}

/** One layer as Edit renders it: its own edit, its eye, its blend. */
export interface LayerRender {
  name: string;
  settings: RenderSettings;
  visible: boolean;
  blend: string;
}

/** The photo's TIF layers (bottom first), or null when it isn't Stretch's layered TIFF. */
export function astroTifLayers(path: string): Promise<TifLayer[] | null> {
  return invoke("astro_tif_layers", { path });
}

/** The key Edit's per-photo state keeps one layer's edit under (no real file has a NUL in its path). */
export function tifLayerPath(file: string, name: string): string {
  return `${file}\u0000layer:${name}`;
}

/** Whether a key is one layer's (`tifLayerPath`), not a photo. */
export function isTifLayerPath(path: string): boolean {
  return path.includes("\u0000layer:");
}

/** Edit's picture of a layered TIFF: each layer rendered with its own edit, put together (render_layers). */
export function renderLayers(path: string, layers: LayerRender[], interactive = false, shownLong?: number): Promise<DevelopedPreview> {
  return invoke("render_layers", { path, layers, interactive, shownLong: shownLong ?? null });
}

/** Zoomed-in detail of a layered TIFF at full resolution, each layer with its own edit (render_layers_detail). */
export function renderLayersDetail(
  path: string,
  layers: LayerRender[],
  rect: [number, number, number, number],
  width: number,
  height: number,
  interactive = false,
): Promise<string> {
  return invoke("render_layers_detail", { path, layers, rect, width, height, interactive });
}

/** An Auto Style style (a model learned from the photographer's edits). */
export interface AutoStyle {
  name: string;
  path: string;
  /** Edited photos and shoots it learned from (0: an older style that can't be added to). */
  photos: number;
  shoots: number;
}

/** The installed Auto Style styles. */
export function autoStyleList(): Promise<AutoStyle[]> {
  return invoke("auto_style_list");
}

/** Copies a style's file into a folder (a backup, or to take it to another computer); the copy's path. */
export function autoStyleExport(style: string, folder: string): Promise<string> {
  return invoke("auto_style_export", { style, folder });
}

/** Imports style files: the styles brought in (a name already taken gets " (imported)"), and the files that weren't styles. */
export function autoStyleImport(files: string[]): Promise<[AutoStyle[], string[]]> {
  return invoke("auto_style_import", { files });
}

/** A style's look (every setting its edits share): from an .xmp as preset settings, or a RapidOne edit
 *  (.rpd form, from a style trained mostly on RapidOne edits); both null without one. */
export function autoStyleLook(style: string): Promise<{ lightroom: LightroomSettings | null; rapidone: SidecarEdit | null }> {
  return invoke("auto_style_look", { style });
}

/** Auto Style for one photo: its white balance (Kelvin, tint) and exposure as the style would set them. */
/** A photo's ISO and aperture (f-number); either can be missing. */
export function shotDetails(path: string): Promise<{ iso: number | null; aperture: number | null }> {
  return invoke("shot_details", { path });
}

/** The computer's core count (the webview's navigator.hardwareConcurrency can be capped). */
/** How many photos Export does at once on this computer (its cores and free memory, `export::workers_for`). */
export function exportWorkers(): Promise<number> {
  return invoke("export_workers");
}

export function coreCount(): Promise<number> {
  return invoke("core_count");
}

/** A style's settings for one photo; contrast null for a style trained before it learned Contrast. */
export function autoStylePhoto(style: string, path: string): Promise<{ temperature: number; tint: number; exposure: number; contrast: number | null }> {
  return invoke("auto_style_photo", { style, path });
}

/**
 * Train Style: a new style called `name` from folders of edited RAWs (only
 * RAWs with a Lightroom .xmp edit count), or with `style` (Increase training)
 * the folders added to that style and it retrained on everything.
 */
export function autoStyleTrain(name: string, folders: string[], style?: string): Promise<AutoStyle> {
  return invoke("auto_style_train", { name, folders, style: style ?? null });
}

export interface StyleProgress {
  stage: "reading" | "checking" | "training";
  done: number;
  total: number;
}

export function onStyleProgress(handler: (p: StyleProgress) => void): Promise<UnlistenFn> {
  return listen<StyleProgress>("style-progress", (event) => handler(event.payload));
}

/** A photo's last engine picture from the folder's cache (sidecars/cache), with the settings key it was rendered with. */
/** Photos whose edits were reset: their thumbnails back to the camera's picture ([path, thumbnail]). */
export function cameraThumbs(paths: string[]): Promise<[string, string][]> {
  return invoke("camera_thumbs", { paths });
}

/** Just the kept picture's settings key and the as-shot white balance it read (no picture, nothing touched). */
export function cachedPreviewKey(path: string): Promise<[string, number | null, number | null] | null> {
  return invoke("cached_preview_key", { path });
}

export function cachedPreview(path: string): Promise<{ key: string; preview: DevelopedPreview } | null> {
  return invoke("cached_preview", { path });
}

/**
 * Lightroom develop settings (from a preset or a photo's sidecar), in
 * RapidOne's terms - only what the XMP sets. Our sliders take Lightroom's
 * numbers as they are.
 */
export interface LightroomSettings {
  name: string | null;
  /** Slider id -> value. */
  sliders: Record<string, number>;
  whiteBalance: "asShot" | "custom" | null;
  temperature: number | null;
  tint: number | null;
  profile: ProfileId | null;
  /** Band -> hue / sat / lum. */
  mixer: Partial<Record<string, Partial<Record<"hue" | "sat" | "lum", number>>>>;
  /** Point curves, Lightroom's 0..255: rgb, r, g, b. */
  /** Lightroom's are rgb / r / g / b; RapidOne's own presets add luma. */
  curves: Partial<Record<"luma" | "rgb" | "r" | "g" | "b", [number, number][]>>;
  /** shadows / mids / highs / global -> hue (0..360), sat (0..100), lum; "" -> blending, balance. */
  grade: Partial<Record<string, Partial<Record<string, number>>>>;
  /** Lightroom settings present that RapidOne doesn't apply yet. */
  skipped: string[];
  /** The photo's own crop (a photo's Lightroom edit only), in RapidOne's terms. */
  crop?: Crop | null;
  /** Its Linear and Radial gradients (a photo's Lightroom edit only). */
  gradients?: Gradient[];
  /** RapidOne's own presets saved from 22 Dec 2026 (preset.ts `presetFromPhoto`): the sliders its photo had at
   *  their starting value, put back to the starting value of the photo it goes on. Absent: they're left alone. */
  atDefault?: string[];
  /** The same presets: the photo's own lens correction switch (0 / 100), when it was set. */
  lensCorrect?: number;
}

/** RapidOne's own presets (JSON each), from the app's presets folder. */
export function listPresets(): Promise<string[]> {
  return invoke("list_presets");
}

/** Saves a RapidOne preset under its name (the same name replaces it). */
export function savePreset(name: string, contents: string): Promise<void> {
  return invoke("save_preset", { name, contents });
}

/** Copies every preset into a folder (a backup); how many. */
export function exportPresets(folder: string): Promise<number> {
  return invoke("export_presets", { folder });
}

/** A text file's contents (a RapidOne preset being imported). */
export function readTextFile(path: string): Promise<string> {
  return invoke("read_text_file", { path });
}

export function deletePreset(name: string): Promise<void> {
  return invoke("delete_preset", { name });
}

/** Reads a Lightroom preset (.xmp). */
export function readLightroomPreset(path: string): Promise<LightroomSettings> {
  return invoke("read_lightroom_preset", { path });
}

/** A photo's own Lightroom edit from its XMP sidecar, or null if it has none. */
export function readLightroomEdit(path: string): Promise<LightroomSettings | null> {
  return invoke("read_lightroom_edit", { path });
}

/** The parametric (region) curve as the engine applies it, sampled evenly over 0..1, for drawing. */
export function parametricCurvePoints(amounts: [number, number, number, number], splits: [number, number, number]): Promise<number[]> {
  return invoke("parametric_curve_points", { amounts, splits });
}

/** RapidOne Streaming (remote.rs): what the QR pop-up shows. */
export interface TabletLinkInfo {
  running: boolean;
  /** `http://192.168.1.20:7341`, to type. */
  address: string;
  /** The address with the session key, for the QR code. */
  link: string;
  /** Six digits. */
  code: string;
  qrSvg: string;
  /** A browser is connected (it asked for something in the last 30 s). */
  connected: boolean;
  /** The connected device's address. */
  device: string;
  adapter: string;
  /** Linux with a firewall on: the command that lets the home network in (empty otherwise). */
  firewall?: string;
}

export function tabletStart(): Promise<TabletLinkInfo> {
  return invoke("remote_start");
}

export function tabletStop(): Promise<void> {
  return invoke("remote_stop");
}

export function tabletStatus(): Promise<TabletLinkInfo> {
  return invoke("remote_status");
}

/** The folder and photo open in Edit and the photo's engine settings, for RapidOne Streaming. */
export function tabletSetPhoto(folder: string | null, path: string | null, settings: unknown): Promise<void> {
  return invoke("remote_set_photo", { folder, path, settings });
}

/** Upscale (the photo menu's 1.5x / 2x, `upscale.rs`): whether its model (RealPLKSR, MIT) is here,
 *  and the size of the one-time download if not. */
export interface UpscalerStatus {
  installed: boolean;
  download_bytes: number;
}
export function upscalerStatus(): Promise<UpscalerStatus> {
  return invoke("upscaler_status");
}
/** Downloads the upscaler's model; `onProgress` gets bytes done / total. Rejects with "cancelled" if stopped. */
export async function downloadUpscaler(onProgress: (done: number, total: number, checking: boolean) => void): Promise<void> {
  const unlisten = await listen<{ done: number; total: number; checking: boolean }>("upscaler-download", (e) => onProgress(e.payload.done, e.payload.total, e.payload.checking));
  try {
    await invoke("download_upscaler");
  } finally {
    unlisten();
  }
}
export function cancelUpscalerDownload(): Promise<void> {
  return invoke("cancel_upscaler_download");
}
export type UpscaleFactor = "1.5" | "2";
/** What one Upscale made. */
export interface UpscaleMade {
  path: string;
  width: number;
  height: number;
  seconds: number;
  device: string;
}
/** Upscales `path` (its original, before edits) into a new file beside it, the edit copied across.
 *  `taken`: paths the library has (never written over). Rejects with "cancelled" if stopped. */
export async function upscalePhoto(path: string, factor: UpscaleFactor, taken: string[], onProgress: (p: number, what: string) => void): Promise<UpscaleMade> {
  const unlisten = await listen<{ path: string; progress: number; what: string }>("upscale-progress", (e) => {
    if (e.payload.path === path) onProgress(e.payload.progress, e.payload.what);
  });
  try {
    return await invoke("upscale_photo", { path, factor, taken });
  } finally {
    unlisten();
  }
}
export function cancelUpscale(): Promise<void> {
  return invoke("cancel_upscale");
}
export function releaseUpscaler(): Promise<void> {
  return invoke("release_upscaler");
}

// ---------------------------------------------------------------------------------------------
// Astro Edit's 3D Fly-through (flythrough.rs, Chris 13 Dec): the layered TIFF as a parallax video.
// ---------------------------------------------------------------------------------------------

export interface CubeLook {
  tilt: number;
  zoom: number;
  outline: boolean;
}

export interface FlyThroughOptions {
  landscape: boolean;
  portrait: boolean;
  /** Landscape at 3840×2160 instead of 1920×1080. */
  uhd: boolean;
  /** Seconds of fly-through, 8–60. */
  duration: number;
  /** Depth factor (1 = as designed, 0 = flat). */
  depth: number;
  /** Push in factor (1 = as designed, 0 = no zoom). */
  push: number;
  /** Fractions of the picture's width and height, or null. */
  focus: [number, number] | null;
  /** The fly-through zooms back out after the zoom in, still panning. */
  zoomOut: boolean;
  reveal: boolean;
  quality: "standard" | "high";
  /** The Cube effect's settings (flythrough/cube.rs), or null for the fly-through itself. */
  cube: CubeLook | null;
  /** All 3 in one video: the Cube effect that follows this fly-through, before the reveal, or null. */
  thenCube: { duration: number; depth: number; look: CubeLook } | null;
}

export interface FlyThroughPrepared {
  key: string;
  width: number;
  height: number;
  stars: number;
  /** Edit's picture, small (a JPEG data URL). */
  still: string;
}

export interface FlyThroughFrame {
  image: string;
  /** The most magnification over the clip (output px per picture px). */
  magnification: number;
  /** Over about 3x: the video gets soft. */
  soft: boolean;
  /** The part of the picture this frame shows (left, top, right, bottom), as fractions. */
  view: [number, number, number, number];
}

/** Renders Edit's picture (and its Nebula, and its stars) at full size once, for the dialog's preview and render. */
export function flythroughPrepare(path: string, layers: LayerRender[]): Promise<FlyThroughPrepared> {
  return invoke("flythrough_prepare", { path, layers });
}

export function flythroughPreview(key: string, output: "landscape" | "portrait", options: FlyThroughOptions, t: number): Promise<FlyThroughFrame> {
  return invoke("flythrough_preview", { key, output, options, t });
}

/** Renders the chosen videos next to the TIFF; resolves with the files written. Progress: "flythrough-progress". */
/** `saveTo`: the file the save dialog picked (one video); null saves next to the TIFF. */
export function flythroughRender(key: string, path: string, options: FlyThroughOptions, label: string | null, saveTo: string | null = null): Promise<string[]> {
  return invoke("flythrough_render", { key, path, options, label, saveTo });
}

/** The dialog closed: the engine lets its full-size pictures go. */
export function flythroughRelease(): Promise<void> {
  return invoke("flythrough_release");
}

export function flythroughCancel(): Promise<void> {
  return invoke("flythrough_cancel");
}

/** Whether ffmpeg (the video encoder) was found. */
export function flythroughFfmpeg(): Promise<boolean> {
  return invoke("flythrough_ffmpeg");
}

export function onFlythroughProgress(cb: (p: { fraction: number; message: string }) => void): Promise<UnlistenFn> {
  return listen<{ fraction: number; message: string }>("flythrough-progress", (e) => cb(e.payload));
}
