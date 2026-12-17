import type { SliderDef, SliderGroup } from "./adjustments";

/**
 * Astro mode's Stack tab (astro plan, phase 2, first pass): the two ways in,
 * the frames each one takes, and the stacking settings. Screens and state only:
 * nothing is read or stacked yet. The engine comes next.
 *
 * The hand-off (Chris, 26 Nov, revised 30 Nov): Stack only stacks and aligns. It saves one 32-bit float
 * linear TIFF per ticked filter in the shoot's folder (stackRoot), named after it ("M42_Ha.tif",
 * "M42_OIII.tif"; an RGB-only night "M42_stack.tif"; "-2" etc. rather than overwrite), plus a working
 * json at <shoot>/sidecars/M42_stack.json. Stretch is the colour workspace: per-filter stretch, strength
 * and noise reduction, the palette and clean-ups, live on a preview. Moving on to Edit renders once at
 * full size into one 16-bit uncompressed TIFF (M42_stack.tif), which Edit opens as any TIFF, and deletes
 * the per-filter 32-bit files. "Also keep a 32-bit FITS copy" (off at first, remembered) first writes
 * each filter as FITS with ALL the json's details in its header. The json is deleted either way.
 */
export type StackKind = "landscape" | "deep";

/** A frame set's id: "lights", "darks", "flats", "bias", "sky", "ground", or a capture row's own
 *  ("ha", "haDarks", "haoFlats", "seestarSub" …). */
export type FrameKind = string;

/**
 * Deep space: what was captured (Chris, 30 Nov: "a button at top to select the group", Seestar and
 * DwarfLab in the same row). Each choice shows only the frame boxes that setup needs, in rows; a
 * box marked `reuseFrom` can take another row's darks or bias when its tick box is ticked (off by default).
 */
export type CaptureId = "osc" | "ha" | "duo" | "duo2" | "nb" | "lrgb" | "seestar" | "draco" | "skyground" | "sky" | "ground";

export interface CaptureRow {
  label: string;
  sets: FrameSet[];
  /** The row as a whole is optional (star colour frames, SII, Ha on LRGB). */
  optional?: boolean;
}

export interface Capture {
  id: CaptureId;
  label: string;
  /** Who shoots it this way, for the hover text. */
  about: string;
  /** What Stretch will build from it. */
  result: string;
  rows: CaptureRow[];
  /** Folders straight off a smart telescope (no folder rule). */
  device?: boolean;
  pending?: boolean;
  /** Under "Advanced" (Chris, 30 Nov): mono rigs and two-filter dual-band. */
  advanced?: boolean;
}

const set = (id: string, label: string, about: string, extra: Partial<FrameSet> = {}): FrameSet => ({ id, label, about, required: false, ...extra });
const calib = (p: string, of: string, reuse?: { darks: string; bias: string }): FrameSet[] => [
  set(`${p}Darks`, "Darks", `Covered, same exposure, gain and temperature as the ${of} frames`, reuse ? { reuseFrom: reuse.darks } : {}),
  set(`${p}Flats`, "Flats", `Evenly lit, through the ${of} filter at the same focus`),
  set(`${p}Bias`, "Bias", "Covered, the shortest exposure, same gain", reuse ? { reuseFrom: reuse.bias } : {}),
];
const starRow = (what: string): CaptureRow => ({
  label: "Stars (optional)",
  optional: true,
  sets: [set("stars", what, "Short colour frames, only for natural star colour")],
});
const lightsRow: CaptureRow = {
  label: "Lights",
  sets: [
    set("lights", "Lights", "The target frames", { required: true }),
    set("darks", "Darks", "Covered, same exposure, ISO and temperature as the lights"),
    set("flats", "Flats", "An evenly lit view through the same optics and focus"),
    set("bias", "Bias", "Covered, the shortest exposure, same ISO"),
  ],
};
const haRow = (reuse?: { darks: string; bias: string }, optional = false): CaptureRow => ({
  label: optional ? "Ha (optional)" : "Ha",
  optional,
  sets: [set("ha", "Ha", "The Ha frames, shot as their own set", { required: !optional }), ...calib("ha", "Ha", reuse)],
});

export const CAPTURES: Capture[] = [
  { id: "osc", label: "Colour", about: "A DSLR, a colour astro camera, or a Seestar without its LP filter", result: "Colour (broadband)", rows: [lightsRow] },
  {
    id: "ha", label: "Colour + Ha", about: "Colour frames plus a separate Ha set (HaRGB): galaxies, or to punch up nebulae",
    result: "Colour + Ha (Ha added to red)", rows: [lightsRow, haRow({ darks: "darks", bias: "bias" })],
  },
  {
    id: "duo", label: "Dual-band", about: "An Ha+OIII filter on a colour camera: Seestar LP, Draco, L-eXtreme style filters",
    result: "HOO (each frame split into Ha and OIII)",
    rows: [{ label: "Ha+OIII", sets: [set("hao", "Ha+OIII", "The dual-band frames", { required: true }), ...calib("hao", "dual-band")] }, starRow("Broadband lights")],
  },
  {
    id: "duo2", label: "Dual-band SHO", advanced: true, about: "Two dual-band filters on a colour camera (Ha+OIII and SII+OIII): the Draco SHO edition",
    result: "SHO (OIII from both sets)",
    rows: [
      { label: "Ha+OIII", sets: [set("hao", "Ha+OIII", "The Ha+OIII frames", { required: true }), ...calib("hao", "Ha+OIII")] },
      { label: "SII+OIII", sets: [set("sio", "SII+OIII", "The SII+OIII frames", { required: true }), ...calib("sio", "SII+OIII", { darks: "haoDarks", bias: "haoBias" })] },
      starRow("Broadband lights"),
    ],
  },
  {
    id: "nb", label: "Mono narrowband", advanced: true, about: "A mono camera and filter wheel: Ha, OIII and SII shot one after another",
    result: "SHO (HOO without SII)",
    rows: [
      haRow(),
      { label: "OIII", sets: [set("oiii", "OIII", "The OIII frames", { required: true }), ...calib("oiii", "OIII", { darks: "haDarks", bias: "haBias" })] },
      { label: "SII (optional)", optional: true, sets: [set("sii", "SII", "The SII frames (without them: HOO)"), ...calib("sii", "SII", { darks: "haDarks", bias: "haBias" })] },
      starRow("RGB lights"),
    ],
  },
  {
    id: "lrgb", label: "Mono LRGB", advanced: true, about: "A mono camera with luminance and red, green and blue filters (optional Ha)",
    result: "LRGB (HaLRGB with Ha)",
    rows: [
      // One row per filter (Chris, 12 Dec: R, G and B each need their own flats; darks and bias can come from
      // L's, as on Mono narrowband), each stacked onto L's grid and named by its filter (<shoot>_Lum, _Red …), so
      // Combine finds and puts them together.
      { label: "Luminance", sets: [set("lum", "Luminance", "The L frames: the detail", { required: true }), ...calib("lum", "L")] },
      { label: "Red", sets: [set("red", "Red", "The R frames", { required: true }), ...calib("red", "red", { darks: "lumDarks", bias: "lumBias" })] },
      { label: "Green", sets: [set("green", "Green", "The G frames", { required: true }), ...calib("green", "green", { darks: "lumDarks", bias: "lumBias" })] },
      { label: "Blue", sets: [set("blue", "Blue", "The B frames", { required: true }), ...calib("blue", "blue", { darks: "lumDarks", bias: "lumBias" })] },
      haRow({ darks: "lumDarks", bias: "lumBias" }, true),
    ],
  },
  {
    id: "seestar", label: "Seestar", device: true, about: "ZWO Seestar S30 / S50: its saved frames, already dark-subtracted",
    result: "From the files: IRCUT = colour, LP = HOO",
    rows: [
      {
        label: "Seestar S30 Pro",
        sets: [
          set("seestarSub", "Session frames", "MyWorks/<target>_sub (needs 'Save individual frames'): FITS frames, already dark-subtracted; JPGs ignored", {
            required: true, folders: true, folderName: /_sub$/i, folderHint: "MyWorks/<target>_sub", instrument: /seestar/i, instrumentHint: "Seestar",
          }),
        ],
      },
    ],
  },
  {
    id: "draco", label: "DwarfLab", device: true,
    about: "DwarfLab Draco / DWARF 3: its session folders, raw frames as the scope saves them (its own stack left out)",
    result: "From the files: Astro = Broadband, Duo-Band / HO = HO, SO = SO; HO and SO sessions together = SHO",
    rows: [
      {
        label: "DwarfLab Draco · DWARF 3",
        sets: [
          set("dracoRaw", "Sessions", "Astronomy/DWARF_RAW_… or Draco_RAW_… session folders: their raw FITS frames. Each session's Broadband | HO | SO switch is set from its files (change it if they're wrong). Sessions of one filter (other nights) stack into one; HO and SO sessions together stack into SHO", {
            required: true, folders: true, folderName: /^(DWARF|Draco)_RAW_/i, folderHint: "Astronomy/DWARF_RAW_<target>_EXP_… (Draco: Draco_RAW_…)", instrument: /draco|dwarf/i, instrumentHint: "Draco or DWARF",
          }),
          set("dracoCali", "Calibration", "Astronomy/CALI_FRAME (optional): the scope's own dark with the same exposure, gain and binning and the nearest temperature (within 5 °C) is taken off the frames. Its flats and bias aren't used", {
            folders: true, folderHint: "Astronomy/CALI_FRAME",
          }),
        ],
      },
    ],
  },
];

/**
 * Landscape's setups (Chris, 30 Nov): sky and ground in the same frames on a tripod (stacked twice and
 * joined along the horizon by the sky mask), or, for tracked landscapes, the sky (tracker on) and the
 * ground (tracker off) stacked apart, to merge by hand afterwards.
 */
// No calibration boxes on Landscape for now (Chris, 30 Nov).

export const LAND_CAPTURES: Capture[] = [
  {
    id: "skyground", label: "Sky and ground", about: "Untracked, on a tripod: sky and foreground in the same frames",
    result: "One image: the sky aligned on the stars, the ground kept still, joined along the horizon",
    rows: [{ label: "Frames", sets: [set("frames", "Frames", "Sky and foreground together, shot one after another", { required: true })] }],
  },
  {
    id: "sky", label: "Sky", about: "Tracked landscape: the sky shot on a star tracker (the ground blurs), stacked on the stars",
    result: "The sky, aligned on the stars, to merge with a ground image by hand",
    rows: [{ label: "Sky", sets: [set("sky", "Sky", "The sky frames", { required: true })] }],
  },
  {
    id: "ground", label: "Ground", about: "Tracked landscape: the foreground shot with the tracker off (or at blue hour, or light painted)",
    result: "The ground, stacked without moving, to merge with a sky image by hand",
    rows: [{ label: "Ground", sets: [set("ground", "Ground", "The foreground frames", { required: true })] }],
  },
];

export const captureOf = (s: StackSession): Capture =>
  s.kind === "landscape"
    ? (LAND_CAPTURES.find((c) => c.id === s.landCapture) ?? LAND_CAPTURES[0])
    : (CAPTURES.find((c) => c.id === s.capture) ?? CAPTURES[0]);

/** Whether this box takes another row's frames ("Reuse from …": unticked to start with, Chris 30 Nov). */
export function reuses(s: StackSession, f: FrameSet): boolean {
  return Boolean(f.reuseFrom) && s.reuse[f.id] === true;
}

/** The frame sets on screen for this session. */
export function setsFor(s: StackSession): FrameSet[] {
  return captureOf(s).rows.flatMap((r) => r.sets);
}

export interface FrameSet {
  id: FrameKind;
  label: string;
  /** One line on what to give it. */
  about: string;
  /** Stacking can't start without it. */
  required: boolean;
  /** Takes this set's frames instead, while "Reuse from …" is ticked. */
  reuseFrom?: string;
  /** Folders rather than files (the smart telescopes' groups). */
  folders?: boolean;
  /** A folder's name should match this (else a note says it doesn't look right). Only used when the frames' headers
   * don't name their camera (`instrument`): the headers decide first (Chris, 15 Dec: "if the frames have headers, does
   * the folder name matter?" … "yes that would be a better approach for all"). */
  folderName?: RegExp;
  /** The camera the frames' headers should name (INSTRUME / CREATOR / TELESCOP, as the folder summary reads it). */
  instrument?: RegExp;
  /** That camera, for the note when the headers name another. */
  instrumentHint?: string;
  /** What the folder should be called, for that note. */
  folderHint?: string;
}

export const STACK_KINDS: { id: StackKind; label: string; about: string; soon?: boolean }[] = [
  // Deep space first (Chris, 30 Nov).
  { id: "deep", label: "deep space", about: "lights, darks, flats, bias" },
  // Landscape is shown greyed out with "(coming soon)" and can't be picked, by mouse or keyboard
  // (Chris, 11 Dec: an exception to astro's "hide, don't grey out" rule). Drop `soon` to turn it on.
  { id: "landscape", label: "landscape astro", about: "tripod shots, sky and ground", soon: true },
];

/** A kind that can't be picked yet falls back to Deep space (a session saved on Landscape before). */
export const openKind = (k: StackKind): StackKind => (STACK_KINDS.find((s) => s.id === k)?.soon ? "deep" : k);


/** The files Stack takes: camera RAWs, TIFFs and FITS. */
export const FRAME_EXTENSIONS = [
  "nef", "nrw", "cr2", "cr3", "arw", "raf", "rw2", "orf", "dng", "pef", "srw", "x3f", "iiq", "3fr", "erf",
  "tif", "tiff", "fit", "fits", "fts",
].flatMap((e) => [e, e.toUpperCase()]);

export type CombineMethod = "average" | "median" | "sigma";

export const COMBINE_METHODS: { id: CombineMethod; label: string; title: string }[] = [
  { id: "average", label: "Average", title: "Average: the plain mean (smoothest, but keeps satellites and planes)" },
  { id: "median", label: "Median", title: "Median: drops trails and hot pixels, a little noisier than Average" },
  { id: "sigma", label: "Sigma", title: "Sigma clipping: averages after throwing out pixels far from the rest (trails, planes, cosmic rays)" },
];

export interface StackSession {
  /** What was shot (the switch at the top of the tab): Deep space to start with (Chris, 30 Nov). */
  kind: StackKind;
  /** Deep space: what was captured (the button row), Colour to start with. */
  capture: CaptureId;
  /** Landscape: sky and ground together, sky alone or ground alone. */
  landCapture: CaptureId;
  /** The last setup used in each group of the Manual | Smart scope switch, to come back to. */
  lastManual?: CaptureId;
  lastSmart?: CaptureId;
  /** The same for Standard | Advanced (Manual setups). */
  lastStandard?: CaptureId;
  lastAdvanced?: CaptureId;
  frames: Partial<Record<FrameKind, string[]>>;
  /** "Reuse from Ha" per OIII / SII darks and bias box: false when unticked (ticked by default). */
  reuse: Partial<Record<string, boolean>>;
  method: CombineMethod;
  /** Frames switch: "best" lets seiza turn away cloudy, trailed or soft frames; "all" (default) keeps every frame it can line up. */
  frameSelect?: "all" | "best";
  /** DwarfLab: each session's line as set on its Broadband | HO | SO switch (by folder); unset = from its files. */
  dwarfLines?: Record<string, DwarfLine>;
  /** Auto-combine multiple stacks (Chris, 15 Dec; ticked by default, so unset = on): a run that makes more than one
   * stack goes straight on to Combine, as if its "Combine N stacks?" had been OK'd, without "on to Stretch". */
  autoCombine?: boolean;
  settings: Record<string, number>;
}

/** A setup whose run makes more than one stack (Colour + Ha, Dual-band with stars, Dual-band SHO, mono sets). */
export function makesSeveralStacks(s: StackSession): boolean {
  const c = captureOf(s);
  return s.kind === "deep" && !c.device && c.rows.length > 1;
}

/** What a DwarfLab session was shot through (Chris, 14 Dec): HO and SO sessions together stack into SHO. */
export type DwarfLine = "broadband" | "ho" | "so";

/** Whether a name has `tag` as a word ("M42_300s60_SO_…"). */
const nameTag = (name: string, tag: string) => name.split(/[_\-. ]/).some((w) => w.toLowerCase() === tag.toLowerCase());

/**
 * A DwarfLab session's line from its frames' FILTER (as the folder summary counts them), else the HO / SO tag in
 * its folder's name; as the Rust side reads it (`dwarf_line_of`).
 */
export function dwarfLineOf(folder: string, filters: Record<string, number> | null): DwarfLine {
  const fs = Object.keys(filters ?? {}).map((f) => f.trim().toLowerCase());
  if (fs.includes("so")) return "so";
  if (fs.some((f) => f === "ho" || f.includes("duo") || f.includes("dual"))) return "ho";
  const name = folder.split(/[\\/]/).pop() ?? "";
  if (nameTag(name, "SO")) return "so";
  if (nameTag(name, "HO")) return "ho";
  return "broadband";
}

function d(id: string, label: string, r: Partial<SliderDef> & Pick<SliderDef, "min" | "max" | "neutral">): SliderDef {
  return { id, label, code: "", modifier: "none", step: 1, coarseStep: 5, decimals: 0, ...r };
}

/**
 * Sigma clipping only (Chris, 7 Dec): Average and Median hidden. Low is hidden and fixed at seiza's own
 * default (SIGMA_LOW); the group shows High alone, as "Spread", in multiples of the spread (sigma).
 */
export const SIGMA_LOW = 3;

/**
 * Trails' strength (0..100) as seiza's high clip, in multiples of the frames' spread: 100 → 1.0, 60 → 3.0
 * (seiza's own), 1 → about 6; 0 → nothing thrown out. Settings saved before 9 Dec held the clip itself.
 */
export function sigmaHighOf(settings: Record<string, number>): number {
  const t = settings.trails;
  if (t === undefined) return settings.sigmaHigh ?? 3;
  if (t <= 0) return 1000;
  return Math.max(1, 6 - (5 * t) / 100);
}

const REJECT: SliderGroup = {
  name: "Trails",
  sliders: [
    // 0 is always "unchanged" (Chris, 9 Dec): 0 throws nothing out; up throws out more (the clip tightens
    // from 6 down to 1 times the frames' usual spread). It starts at 60, seiza's own 3.0×.
    d("trails", "Strength", {
      min: -100, max: 100, lowest: 0, neutral: 60, fillFrom: 0,
      fullName: true,
      tooltip: "Trails: how hard satellite and plane trails, and hot pixels, are thrown out (a pixel much brighter than the same spot in the other frames). 0 none; up throws out more. It starts at 60",
    }),
  ],
};

/**
 * Frames (Chris, 7 Dec): a vertical All | Best switch replaces the Keep best slider, whose number was never
 * used (anything under 100 only turned on seiza's own frame selection). The Frames group has no sliders.
 */
const FRAMES: SliderGroup = { name: "Frames", sliders: [] };

/** The settings sliders for each way in, in panel order. */
export const STACK_GROUPS: Record<StackKind, SliderGroup[]> = {
  landscape: [
    FRAMES,
    REJECT,
    {
      name: "Ground",
      sliders: [
        d("horizonFeather", "Feather", {
          min: -100, max: 100, lowest: 0, neutral: 30, fillFrom: 0,
          tooltip: "Feather: how softly the stacked sky meets the ground along the horizon",
        }),
      ],
    },
  ],
  deep: [FRAMES, REJECT],
};

export const STACK_DEFAULTS: Record<string, number> = Object.fromEntries(
  Object.values(STACK_GROUPS)
    .flat()
    .flatMap((g) => g.sliders)
    .map((s) => [s.id, s.neutral]),
);

export const NEW_STACK: StackSession = { kind: "deep", capture: "osc", landCapture: "skyground", frames: {}, reuse: {}, method: "sigma", settings: STACK_DEFAULTS };

/** The file's name, from a path on any platform. */
export function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

/** Every required set has frames, and (deep space) the folder rule holds. `summaries`: the device folders' headers. */
export function readyToStack(s: StackSession, summaries?: Record<string, FolderSummary | string>): boolean {
  if (Object.keys(folderProblems(s, summaries)).length) return false;
  return setsFor(s).every((f) => !f.required || (s.frames[f.id]?.length ?? 0) > 0);
}

/** The folder a file is in (either slash). */
export function folderOf(path: string): string {
  const i = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return i > 0 ? path.slice(0, i) : path;
}

/**
 * Deep space's folder rule (Chris, 26 Nov: "deep space files need to be saved in folders,
 * otherwise it doesn't work; that way it keeps things tidy"): each set's frames in one folder
 * of their own. The Manual row's folders (Lights, Darks, Flats, Bias) sit side by side in the
 * shoot's folder, where the stacked, stretched and edited files are saved. The separately
 * captured Ha row's folders sit side by side too, wherever that set lives. A problem per set.
 */
export function folderProblems(s: StackSession, summaries?: Record<string, FolderSummary | string>): Partial<Record<FrameKind, string>> {
  const sets = setsFor(s);
  const rows = captureOf(s).rows;
  const rowOfSet = (id: string) => rows.find((r) => r.sets.some((f) => f.id === id));
  const label = (id: string) => {
    const r = rowOfSet(id);
    const f = r?.sets.find((x) => x.id === id);
    if (!f || !r) return id;
    return r.sets[0].id === id || r === rows[0] ? f.label : `${r.label.replace(" (optional)", "")} ${f.label.toLowerCase()}`;
  };
  const problems: Partial<Record<FrameKind, string>> = {};
  const folders: Partial<Record<FrameKind, string>> = {};
  for (const set of sets) {
    const frames = reuses(s, set) ? [] : (s.frames[set.id] ?? []);
    if (!frames.length) continue;
    if (set.folders) {
      // A smart telescope's group: its own layout, no folder rule. Its frames' headers say which camera took them;
      // only when they don't (or aren't read yet) is the folder's name checked. A folder, or the Lights folder the
      // frames were moved into inside it (M 31_sub/Lights), may match.
      for (const f of frames) {
        const sum = summaries?.[f];
        if (sum === "reading…") continue; // its headers are on their way
        const cam = sum && typeof sum !== "string" ? sum.instrument : null;
        if (set.instrument && cam) {
          if (!set.instrument.test(cam)) {
            problems[set.id] = `${fileName(f)}'s frames say ${cam}, not ${set.instrumentHint ?? "this camera"}`;
            break;
          }
          continue;
        }
        if (set.folderName && !set.folderName.test(fileName(f)) && !set.folderName.test(fileName(folderOf(f)))) {
          problems[set.id] = `${fileName(f)} doesn't look like ${set.folderHint ?? "the right folder"}`;
          break;
        }
      }
      continue;
    }
    const dirs = [...new Set(frames.map(folderOf))];
    if (dirs.length > 1) problems[set.id] = `${label(set.id)} frames must all be in one folder (these come from ${dirs.length})`;
    else folders[set.id] = dirs[0];
  }
  const entries = Object.entries(folders) as [FrameKind, string][];
  for (const [id, dir] of entries) {
    const twin = entries.find(([other, d]) => other !== id && d === dir);
    if (twin) problems[id] = `${label(id)} need a folder of their own (shared with ${label(twin[0])})`;
  }
  // Each row's folders side by side, beside the row's own frames (the first box).
  for (const r of rows) {
    const anchor = r.sets[0].id;
    const home = folders[anchor];
    if (!home || problems[anchor]) continue;
    const parent = folderOf(home);
    if (parent === home) problems[anchor] = `${label(anchor)} must be in a folder of its own`;
    for (const f of r.sets) {
      const dir = folders[f.id];
      if (f.id !== anchor && dir && !problems[f.id] && folderOf(dir) !== parent)
        problems[f.id] = `${label(f.id)} must sit beside ${label(anchor)}, in the same folder`;
    }
  }
  return problems;
}

/**
 * Where the stacked, stretched and edited files go: deep space, the shoot's folder (one up
 * from the Lights folder); landscape, the sky frames' folder's parent when the sets have folders
 * of their own, else the sky frames' folder. Null until there are frames to stack.
 */
export function stackRoot(s: StackSession): string | null {
  {
    const c = captureOf(s);
    const got = s.frames[c.rows[0].sets[0].id]?.[0];
    if (!got) return null;
    // A smart telescope's stack goes in its own folder (the Seestar's _sub, the Draco session).
    // Frames moved into a "Lights" folder: the shoot's folder above it (as the Rust side saves).
    if (c.device) {
      const session = (f: string) => (/[\\/]lights$/i.test(f) ? folderOf(f) : f);
      // Several DwarfLab sessions (other nights) stack into one, saved in the folder they share (as the Rust side).
      const all = [...new Set((s.frames[c.rows[0].sets[0].id] ?? []).map(session))];
      if (c.id !== "draco" || all.length < 2) return session(got);
      let common = folderOf(all[0]).split(/[\\/]/);
      for (const f of all.slice(1)) {
        const h = f.split(/[\\/]/);
        let n = 0;
        while (n < common.length && n < h.length && common[n] === h[n]) n++;
        common = common.slice(0, n);
      }
      const sep = got.includes("\\") && !got.includes("/") ? "\\" : "/";
      return common.join(sep) || folderOf(session(got));
    }
    // Otherwise the shoot's folder: where each row's folders sit (one up from its frames), and with
    // several rows (Ha/, OIII/ …) the folder they all share.
    const homes = c.rows
      .map((r) => s.frames[r.sets[0].id]?.[0])
      .filter((f): f is string => Boolean(f))
      .map((f) => folderOf(folderOf(f)).split(/[\\/]/));
    let common = homes[0];
    for (const h of homes.slice(1)) {
      let n = 0;
      while (n < common.length && n < h.length && common[n] === h[n]) n++;
      common = common.slice(0, n);
    }
    const sep = got.includes("\\") && !got.includes("/") ? "\\" : "/";
    return common.join(sep) || folderOf(folderOf(got));
  }
}

/** A folder of frames as the Rust side reads it (headers only): `astro_scan_folder`. */
export interface FolderSummary {
  frames: number;
  skipped: number;
  unreadable: string[];
  stacks: string[];
  scanned: string;
  filters: Record<string, number>;
  exposures: Record<string, number>;
  totalSeconds: number;
  width: number | null;
  height: number | null;
  bayer: string | null;
  object: string | null;
  instrument: string | null;
  firstDate: string | null;
  lastDate: string | null;
  gain: number | null;
  temperatureRange: [number, number] | null;
}

/** One short line for a folder: "214 frames · 10 s · LP 120, IRCUT 94 · 35m 40s · 1080×1920 · GRBG". */
export function summaryLine(s: FolderSummary): string {
  if (!s.frames) return s.unreadable.length ? `no readable frames (${s.unreadable.length} unreadable)` : "no FITS or camera RAW frames in this folder";
  const exp = Object.keys(s.exposures).map((e) => `${e} s`).join(" / ");
  const filt = Object.entries(s.filters).map(([f, n]) => `${f || "no filter tag"} ${n}`).join(", ");
  const total = s.totalSeconds >= 3600 ? `${Math.floor(s.totalSeconds / 3600)}h ${Math.round((s.totalSeconds % 3600) / 60)}m` : `${Math.floor(s.totalSeconds / 60)}m ${Math.round(s.totalSeconds % 60)}s`;
  return [
    `${s.frames} frame${s.frames === 1 ? "" : "s"}`,
    exp,
    filt,
    s.totalSeconds ? total : "",
    s.width && s.height ? `${s.width}×${s.height}` : "",
    s.bayer ?? "",
    s.unreadable.length ? `${s.unreadable.length} unreadable` : "",
    s.stacks.length ? `its own stack left out` : "",
    s.instrument ?? "",
  ].filter(Boolean).join(" · ");
}

/** A finished stack (`astro_stack`): the 32-bit TIFF, seiza's report and a small preview. */
export interface StackResult {
  tif: string;
  report: string;
  accepted: number;
  rejected: number;
  seconds: number;
  previewBase64: string | null;
  width: number;
  height: number;
}

/** One line of stacking progress (`astro-stack` event). */
export interface StackProgress {
  /** "reading": seiza scoring the frames before its first line (how many it has read so far, in `text`). */
  kind: "accepted" | "rejected" | "reference" | "info" | "reading";
  file: string | null;
  text: string;
  accepted: number;
  rejected: number;
  total: number;
  /** A small stretched JPEG of the frame (data: URL) for the tunnel animation, when there was time. */
  thumb: string | null;
  /** The live preview (frames so far, lined up and averaged on the Rust side) after this frame, as a data: URL. */
  stack?: string | null;
  /** Where this frame landed on the preview: its 4 corners as fractions, clockwise from top left. */
  landed?: [number, number][] | null;
  /** This frame's stars that matched the reference, as fractions of the frame. */
  matched?: [number, number][] | null;
}
