import { createContext } from "react";

/**
 * The home screen's modes (astro plan, phase 1): Photography is today's app,
 * Astrophotography swaps the top switch to Stack | Stretch | Edit in the
 * Hubble palette, Timelapse opens a folder of frames in Edit with a timeline across the top. Tab / Shift + Tab or a click
 * switches between them on the home screen.
 */
export type HomeMode = "photography" | "astro" | "timelapse";

export const HOME_MODES: { id: HomeMode; label: string; ready: boolean }[] = [
  { id: "photography", label: "photography", ready: true },
  { id: "astro", label: "astrophotography", ready: true },
  // Timelapse (Chris, 15 Dec): a folder of frames in Edit, with the timeline, the Ramp group and Render.
  { id: "timelapse", label: "timelapse", ready: true },
];

export type AstroTab = "stack" | "stretch" | "edit";

export interface HomeModeState {
  homeMode: HomeMode;
  setHomeMode: (m: HomeMode) => void;
  /** Astro's home choices: open that tab of Astro mode. */
  openAstro: (tab: AstroTab) => void;
  /** Astro's "> edit" choices (resume / open folder, as photography's): make Edit the tab they open in,
   *  staying on the home screen until one of them leaves it. */
  chooseEdit: () => void;
  /** Astro's "> edit" folder choice (open working / another folder): the folder picker first, and Edit
   *  only once a folder is chosen. Cancelled, the astro home menu stays (Chris, 16 Dec). */
  editFolder: () => void;
  /**
   * Astro's "> resume" line: back to the last astro session (Chris, 26 Nov). Shown only
   * when there is one; null until Stack saves sessions (phase 2), so hidden for now.
   */
  astroResume?: { name: string; run: () => void } | null;
}

/** Given by App to the home screen's prompt, deep inside the Viewer. */
export const HomeModeContext = createContext<HomeModeState | null>(null);

/**
 * Astro mode's rules for Edit: the parts of photography's Edit it hides (Chris, 26 Nov:
 * "if astro mode then hide this, that and this"). Hidden, never greyed out. Add a part here,
 * then gate it in App with `hidden("…")`.
 */
export type EditPart = "teach" | "peopleMask" | "creative" | "lens" | "copyPaste" | "presets" | "batchDenoise" | "plugins" | "remove" | "streaming";

export const ASTRO_HIDES: Partial<Record<EditPart, string>> = {
  teach: "Teach / apply look (learned styles are for photography)",
  peopleMask: "People mask: the all-photos button and the panel's People Mask group (and Shift+P)",
  creative: "The RAW | Creative switch: RAW panels only",
  lens: "The Lens menu (with Defringe) and automatic lens correction: frames are prepared before stacking",
  copyPaste: "Copy / paste settings (the menu, Ctrl+Shift+C and Ctrl+Shift+V)",
  // presets shown (Chris, 20 Dec): the Presets menu is back in astro Edit.
  batchDenoise: "Batch denoise",
  plugins: "The Plugins button",
  remove: "Remove (the AI eraser): its button, E and Ctrl+E (Chris, 11 Dec). Patch stays",
  streaming: "Streaming: the QR button under the panel switch (Chris, 16 Dec)",
};

/**
 * Timelapse mode's rules for Edit (Chris, 15 Dec: "everything astro Edit hides, plus TIF Layers"; TIF
 * Layers is astro-only already, see ASTRO_ADDS). Its own list, copied from astro's: a part added to
 * astro's later isn't hidden here unless it's added here too.
 */
export const TIMELAPSE_HIDES: Partial<Record<EditPart, string>> = {
  teach: "As astro",
  peopleMask: "As astro",
  creative: "As astro",
  lens: "As astro (open question to Chris: keep automatic lens correction on for RAW frames?)",
  // copyPaste shown (Chris, 16 Dec): masks are copied between keyframes, and keep their id so the ramp moves them.
  // presets shown (Chris, 20 Dec): the Presets menu is back in timelapse Edit.
  batchDenoise: "As astro",
  plugins: "As astro",
  remove: "As astro: Patch stays",
  streaming: "Streaming (the QR button under the panel switch): not for timelapse (Chris, 16 Dec)",
};

const HIDES: Partial<Record<HomeMode, Record<string, string>>> = { astro: ASTRO_HIDES, timelapse: TIMELAPSE_HIDES };

/** Whether this part of Edit is hidden in this home mode (photography hides nothing). */
export function hiddenIn(mode: HomeMode, part: EditPart): boolean {
  const list = HIDES[mode];
  return Boolean(list && part in list);
}

/**
 * The other half of the rules: tools that show only in Astro mode's Edit (none yet). Add one here,
 * then show it in App with `astroOnly("…")`; photography never sees them.
 */
export type AstroTool = "tifLayers" | "aboutPhoto" | "flyThrough" | "finishedProfile";

export const ASTRO_ADDS: Record<AstroTool, string> = {
  tifLayers: "TIF layers: Stretch's layered TIFF (Nebula, Stars screened on top), each layer edited on its own (Chris, 6 Dec)",
  aboutPhoto: "About shows Chris's Pleiades (M45) instead of the portrait (Chris, 10 Dec)",
  flyThrough: "3D Fly-through: the layered TIFF as Edit shows it, made into a parallax video (landscape and portrait MP4) beside Export (Chris, 13 Dec)",
  finishedProfile: "The Profile menu works on a TIFF, FITS or JPEG: it starts on As is, and a profile picked goes on top of the picture (Chris, 22 Dec)",
};

/** Whether this Astro-only tool shows in this home mode. */
export function shownOnlyInAstro(mode: HomeMode, tool: AstroTool): boolean {
  return mode === "astro" && tool in ASTRO_ADDS;
}
