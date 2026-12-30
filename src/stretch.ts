import type { SliderDef, SliderGroup } from "./adjustments";

/**
 * Astro mode's Stretch tab: the settings that take a linear (stacked) image to
 * one you can see. Framework only (astro plan, first pass of Stretch): the
 * sliders, their neutral values and the transfer curve they make, with no image
 * behind them yet. The engine side comes once Stack gives Stretch a picture.
 *
 * For now only levels (black and white points, then a midtones transfer): a holding
 * screen while Stack comes first. The hyperbolic (arcsinh) stretch below has no sliders
 * yet; it stays neutral until they come back.
 */
export type StretchSettings = Record<string, number>;

/** A Stretch slider: keyed as Edit's are (its letter, held with ↑/↓ inside its selected group). */
function d(id: string, label: string, code: string, r: Partial<SliderDef> & Pick<SliderDef, "min" | "max" | "neutral">): SliderDef {
  return { id, label, code, modifier: "none", step: 1, coarseStep: 5, decimals: 0, ...r };
}

// Stretch's slider groups, in AstroWizard's order (Chris, 6 Dec): Combine (the Ha sliders; hidden with a
// single stack), Background, Colour, Deblur, Noise, Stretch (Levels), Stars, Polish (later).
// Each slider has its letter, held with ↑/↓ inside its selected group, as in Edit.
export const STRETCH_GROUPS: SliderGroup[] = [
  {
    // Shown as "Grad remove" (Chris, 9 Dec); its key G.
    name: "Grad remove",
    sliders: [
      // Shown as an On | Off switch (Chris, 9 Dec: GraXpert has no strength): 100 on, 0 off. Off to start and
      // after a reset (Chris, 9 Dec: reset turns GraXpert and StarNet off).
      d("gradient", "Gradient", "KeyG", {
        min: 0, max: 100, neutral: 0, step: 1, coarseStep: 10,
        tooltip: "Gradient removal: how much of the sky's glow (light pollution, moonlight) to take off. 0: none. With GraXpert, its AI model of the glow (background extraction, GraXpert AI)",
      }),
      // Hidden (Chris, 9 Dec): GraXpert's own smoothing, left at 0 (GraXpert's help gives no default).
      d("bgSmoothing", "Smoothing", "KeyM", {
        min: 0, max: 100, neutral: 0, step: 1, coarseStep: 10,
        tooltip: "GraXpert's background model, smoothed: higher evens out more of the model's small bumps (background model smoothing)",
      }),
    ],
  },
  {
    name: "Colour",
    sliders: [
      d("warmth", "Warmth", "KeyW", {
        min: -50, max: 50, neutral: 0, step: 1, coarseStep: 5,
        tooltip: "Warmer (up) or cooler, after the colour balance (colour temperature)",
      }),
      d("tint", "Tint", "KeyT", {
        min: -50, max: 50, neutral: 0, step: 1, coarseStep: 5,
        tooltip: "Magenta (up) or green, after the colour balance (green–magenta tint)",
      }),
      // Dual-band only (Chris, 9 Dec): OIII lifted above the sky, 1.0–2.0×; 1.6 brings out the Pacman's blue core.
      // 0 is always "unchanged" (Chris, 9 Dec): 0 no lift (×1.0), up to ×2.0 at 100; it starts at 60 (×1.6).
      // Ha's own lift above the sky (Chris, 9 Dec), as OIII's: 0 as recorded (×1.0), up to ×2.0 at 100, and down
      // to ×0.5 at -100 like OIII (Chris, 10 Dec: "make it consistent").
      // Its key A (Chris, 10 Dec: H is now the HO switch's).
      d("haLift", "Ha", "KeyA", {
        min: -100, max: 100, neutral: 0, fillFrom: 0, step: 1, coarseStep: 10,
        tooltip: "Ha strength (dual-band): 0 as recorded (×1.0); up lifts Ha above the sky (to ×2.0), down less (to ×0.5). Stronger red (HOO) or gold (Hubble) in the nebula up, more room for the OIII blue down; the sky stays as it is (Hα emission scaling above the background)",
      }),
      // HOO / Hubble's colour (Chris, 9 Dec: OIII too grey to select in Edit): 0 the settled colour, up richer.
      d("hooVivid", "Vivid", "KeyV", {
        min: -100, max: 100, neutral: 0, step: 1, coarseStep: 10,
        tooltip: "Vivid (dual-band): 0 the standard colour; up richer (to about 2.5x), so the OIII teal or blue stands out and Edit can select it; down softer. Only the colour's strength changes, not which parts are Ha or OIII; the sky stays neutral (chroma boost)",
      }),
      // Starts at 0 = ×1.0 for every camera (Chris, 10 Dec; was 60 = ×1.6, tuned on the Seestar's faint OIII:
      // a Draco's came out too strong), and goes both ways: down to ×0.5, up to ×2.0.
      d("oiiiLift", "OIII", "KeyI", {
        min: -100, max: 100, neutral: 0, fillFrom: 0, step: 1, coarseStep: 10,
        tooltip: "OIII strength (dual-band): 0 as recorded (×1.0); up lifts OIII above the sky (to ×2.0), down less (to ×0.5). A Seestar's faint OIII usually wants it up (about +60, ×1.6); the sky stays neutral ([O III] emission scaling above the background)",
      }),
    ],
  },
  {
    name: "Combine",
    sliders: [
      // In Colour beside Broadband (Chris, 10 Dec: one Colour group), named Ha, key A (S is the SHO switch's).
      d("haStrength", "Ha", "KeyA", {
        min: -100, max: 100, lowest: 0, neutral: 50, fillFrom: 0, step: 1, coarseStep: 10,
        tooltip: "Ha into red (a broadband stack with its Ha stack): how much, as a layer's opacity. 0 none (Hα blend into red, layer opacity)",
      }),
      d("haProtect", "Protect stars", "KeyP", {
        min: -100, max: 100, lowest: 0, neutral: 70, fillFrom: 0, step: 1, coarseStep: 10,
        tooltip: "Keeps Ha off the stars (a star mask), so they keep their colour instead of turning pink. 0 none (star mask)",
      }),
      d("haDetail", "Detail", "KeyD", {
        min: -100, max: 100, lowest: 0, neutral: 0, step: 1, coarseStep: 10,
        tooltip: "Ha's structure as brightness too (as an Ha luminance layer): sharper, brighter nebula (Hα luminance layer)",
      }),
      d("haBlue", "Blue lift", "KeyB", {
        min: -100, max: 100, lowest: 0, neutral: 0, step: 1, coarseStep: 10,
        tooltip: "Pink Ha areas toward magenta-white rather than deep red (Hα blue-channel lift)",
      }),
      d("fixMagenta", "Magenta fix", "KeyM", {
        min: -100, max: 100, lowest: 0, neutral: 0, step: 1, coarseStep: 10,
        tooltip: "Fix magenta stars: star cores' magenta pulled back toward their natural colour (magenta star correction)",
      }),
      // A strength like the rest (Chris, 9 Dec): 0 no limit; up keeps Ha off more of the brightest parts.
      d("haCores", "Cores", "KeyO", {
        min: -100, max: 100, lowest: 0, neutral: 0, step: 1, coarseStep: 10,
        tooltip: "Keep Ha off the brightest parts (bright stars, cores): 0 off; up keeps it off more of them; feathered (highlight protection, Blend If)",
      }),
    ],
  },
  {
    // Our own star tightening (Chris, 8 Dec; the Rust side's deblur.rs), from 9 Dec on the separated stars
    // layer, after Noise and Stars (it needs StarNet). Stars only for now (Chris, 8 Dec): the Rust side can sharpen the nebula too
    // (`deblurNebula`), but on his Iris stack that changed nothing you could see. 0: off.
    name: "Deblur",
    sliders: [
      d("deblurStars", "Stars", "KeyS", {
        min: -100, max: 100, lowest: 0, neutral: 0, step: 1, coarseStep: 10,
        tooltip: "Tightens the stars: each one is measured and squeezed towards a small round star (drawn-out stars come out round too), its light kept. Works on the separated stars, after Noise and Stars, so it needs StarNet. 0: off (star deconvolution: Moffat PSF fitted per star, effective PSF)",
      }),
      // BlurXTerminator's (RC on, Chris 25 Dec), in place of ours. Its own values, so going back finds ours as left.
      d("rcBlurStars", "Stars", "KeyS", {
        min: -100, max: 100, lowest: 0, neutral: 0, step: 1, coarseStep: 10,
        tooltip: "BlurXTerminator: how much the stars are sharpened. 0: not at all (Sharpen Stars, 0 to 0.7)",
      }),
      d("rcBlurHalos", "Halos", "KeyH", {
        min: -100, max: 100, neutral: 0, step: 1, coarseStep: 10,
        tooltip: "BlurXTerminator: the glow round the stars. 0 as it is; up bigger, down smaller (Adjust Star Halos, -0.5 to 0.5)",
      }),
      d("rcBlurNebula", "Nebula", "KeyN", {
        min: -100, max: 100, lowest: 0, neutral: 0, step: 1, coarseStep: 10,
        tooltip: "BlurXTerminator: how much everything but the stars is sharpened (nebula, galaxies). 0: not at all (Sharpen Nonstellar, 0 to 1)",
      }),
    ],
  },
  {
    name: "Noise",
    sliders: [
      d("denoise", "Reduce", "KeyR", {
        min: -100, max: 100, lowest: 0, neutral: 0, step: 1, coarseStep: 10,
        tooltip: "Noise reduction before the stretch (our simple method): smooths the background's grain, keeps stars and detail (noise reduction)",
      }),
      d("noiseStrength", "Strength", "KeyS", {
        min: -100, max: 100, lowest: 0, neutral: 0, step: 1, coarseStep: 10,
        tooltip: "GraXpert's AI denoising: how strongly the noise is taken out (0: off) (AI denoising, GraXpert)",
      }),
      d("rcNoiseStrength", "Strength", "KeyS", {
        min: -100, max: 100, lowest: 0, neutral: 0, step: 1, coarseStep: 10,
        tooltip: "NoiseXTerminator: how strongly the noise is taken out. 0: off (Denoise, 0 to 1)",
      }),
    ],
  },
  {
    name: "Stretch",
    sliders: [
      // All three 0..100 with the preset's standard at 50 (Chris, 7 Dec: "standard in the middle").
      d("blacks", "Blacks", "KeyB", {
        min: -100, max: 100, neutral: 0, step: 1, coarseStep: 10, decimals: 0,
        tooltip: "Blacks: 0 the preset's standard; down darker, up lifts them (black point, shadow clipping)",
      }),
      d("mids", "Mids", "KeyM", {
        min: -100, max: 100, neutral: 0, step: 1, coarseStep: 10, decimals: 0,
        tooltip: "Mids: how bright the picture is overall. 0 the preset's standard; up brighter, down darker (midtones transfer function, MTF)",
      }),
      d("whites", "Whites", "KeyW", {
        min: -100, max: 100, neutral: 0, step: 1, coarseStep: 10, decimals: 0,
        tooltip: "Whites: the brightest parts. 0 the preset's standard; up brightens them (easing into white, so bright cores keep their detail), down darker (white point, highlight clipping)",
      }),
    ],
  },
  {
    name: "Stars",
    sliders: [
      // Brightness, as the stars' first slider is called elsewhere (Chris, 7 Dec), so Size can have S.
      // Two-way, 0 in the middle = the stars as they were (Chris, 9 Dec): up brighter (to 1.5×), down dimmer.
      d("starBrightness", "Brightness", "KeyB", {
        min: -100, max: 100, neutral: 0, step: 1, coarseStep: 10,
        tooltip: "Stars' brightness: 0 as they were; up brighter (to 1.5×), down dimmer (-100: starless) (star layer intensity)",
      }),
      d("starColour", "Colour", "KeyC", {
        min: -100, max: 100, neutral: 0, step: 1, coarseStep: 10,
        tooltip: "The stars' colour: more (up) or less saturated as they go back (star saturation)",
      }),
      // Like Edit's Noise (Chris, 9 Dec): 0 in the middle; stars can't be made bigger or more numerous, so
      // above 0 is blocked (hatched); below 0 shrinks them / takes out the faintest. New ids, so values saved
      // on the earlier scales aren't read the wrong way.
      d("starSizeCut", "Size", "KeyS", {
        min: -100, max: 100, highest: 0, neutral: 0, step: 1, coarseStep: 10,
        tooltip: "Star size: 0 as they are; down makes every star smaller (the nebula behind is already filled in). They can't be made bigger (star reduction)",
      }),
      d("starAmountCut", "Amount", "KeyA", {
        min: -100, max: 100, highest: 0, neutral: 0, step: 1, coarseStep: 10,
        tooltip: "How many stars: 0 all of them; down takes out the faintest first (the nebula behind is already filled in). None can be added (faint-star removal)",
      }),
      d("nebula", "Nebula", "KeyN", {
        min: -100, max: 100, lowest: 0, neutral: 0, step: 1, coarseStep: 10,
        tooltip: "Push the starless picture (the nebula, galaxy) brighter and richer, without touching the stars (starless boost, luminance and saturation)",
      }),
    ],
  },
];

/**
 * Combine for mono narrowband (Chris, 8 Dec): one Strength per channel, shown in the Combine group in place of
 * Add Ha's sliders when Stretch has a narrowband set (Ha + OIII, optional SII). Letters: Ha's a (H is HOO's),
 * OIII's O, SII's I (S is SHO's).
 */
export const NB_SLIDERS: SliderDef[] = [
  // Slider rule (Chris, 9 Dec): 0 unchanged; down puts in less, up lifts the line's recorded signal above its
  // own sky (Chris, 9 Dec: "SII, OIII and Ha sliders where relevant"; nothing invented, the sky kept). Ids kept
  // from the cut-only sliders: their saved values (0..-100) mean the same.
  d("nbHaCut", "Ha", "KeyA", {
    min: -100, max: 100, neutral: 0, step: 1, coarseStep: 10,
    tooltip: "Ha's strength: 0 as recorded; up lifts its large-scale signal above its sky (to 1.5×, the usual range; fine grain and the area round bright stars stay as recorded), down puts in less (-100 leaves it out) (Hα channel weight above the background)",
  }),
  d("nbOiiiCut", "OIII", "KeyO", {
    min: -100, max: 100, neutral: 0, step: 1, coarseStep: 10,
    tooltip: "OIII's strength: 0 as recorded; up lifts its large-scale signal above its sky (to 1.5×, the usual range; fine grain and the area round bright stars stay as recorded), down puts in less (-100 leaves it out) ([O III] channel weight above the background)",
  }),
  d("nbSiiCut", "SII", "KeyI", {
    min: -100, max: 100, neutral: 0, step: 1, coarseStep: 10,
    tooltip: "SII's strength: 0 as recorded; up lifts its large-scale signal above its sky (to 1.5×, the usual range; fine grain and the area round bright stars stay as recorded), down puts in less (-100 leaves it out) ([S II] channel weight above the background)",
  }),
  d("nbVividAdj", "Vivid", "KeyV", {
    min: -100, max: 100, neutral: 0, step: 1, coarseStep: 10,
    tooltip: "Hubble gold's colour strength: 0 as it is; up richer, down softer (colour saturation)",
  }),
];

/**
 * Add lines (Chris, 9 Dec): OIII and SII stacks added into a broadband one without a full Ha + OIII set, shown
 * in Combine beside Add Ha's sliders when found. OIII's I and SII's U (Add Ha's sliders and buttons have O, S).
 */
export const LINE_SLIDERS: SliderDef[] = [
  d("lineOiii", "OIII", "KeyI", {
    min: -100, max: 100, neutral: 0, step: 1, coarseStep: 10,
    tooltip: "OIII into green and blue, above its sky only: 0 the standard amount; up more, down less (-100 leaves it out) ([O III] continuum-free line addition)",
  }),
  d("lineSii", "SII", "KeyU", {
    min: -100, max: 100, neutral: 0, step: 1, coarseStep: 10,
    tooltip: "SII into red, above its sky only: 0 the standard amount (half Ha's: it's deep red like Ha, so it mostly adds detail); up more, down less (-100 leaves it out) ([S II] continuum-free line addition)",
  }),
];

export const STRETCH_SLIDERS: SliderDef[] = [...STRETCH_GROUPS.flatMap((g) => g.sliders), ...NB_SLIDERS, ...LINE_SLIDERS];

export const STRETCH_NEUTRALS: StretchSettings = Object.fromEntries(STRETCH_SLIDERS.map((s) => [s.id, s.neutral]));

/** Midtones transfer function: m = 0.5 leaves x as it is, lower m brightens. */
export function mtf(m: number, x: number): number {
  if (x <= 0) return 0;
  if (x >= 1) return 1;
  return ((m - 1) * x) / ((2 * m - 1) * x - m);
}

/**
 * The hyperbolic stretch, normalised to 0..1: arcsinh centred on `sp` (Focus), with a
 * straight-line run above `hp` (Protect) so the brightest part keeps its contrast.
 */
function hyperbolic(D: number, sp: number, hp: number): (x: number) => number {
  if (D <= 0) return (x) => x;
  const b = Math.expm1(D); // Stretch 0..10 spread over a usable arcsinh range
  const raw = (x: number) => Math.asinh(b * (x - sp)) + Math.asinh(b * sp);
  const slope = (x: number) => b / Math.sqrt(1 + (b * (x - sp)) ** 2);
  const atHp = raw(hp);
  const top = hp < 1 ? atHp + slope(hp) * (1 - hp) : raw(1);
  return (x) => (x <= hp ? raw(x) : atHp + slope(hp) * (x - hp)) / top;
}

/** The whole curve as a function of a linear value 0..1. */
export function stretchCurve(s: StretchSettings): (x: number) => number {
  const v = (id: string) => s[id] ?? STRETCH_NEUTRALS[id];
  const sp = v("stretchFocus") / 100;
  const hp = 1 - (v("stretchProtect") / 100) * (1 - sp);
  const hyp = hyperbolic(v("stretchAmount"), sp, hp);
  const lo = (50 + v("blacks") / 2) / 100;
  const hi = Math.max(lo + 0.001, (50 + v("whites") / 2) / 100);
  const m = 50 + v("mids") / 2;
  return (x) => {
    const y = hyp(Math.min(1, Math.max(0, x)));
    return mtf(m, Math.min(1, Math.max(0, (y - lo) / (hi - lo))));
  };
}

/** Whether any setting is away from neutral (the curve does something). */
export function stretchChanged(s: StretchSettings): boolean {
  return STRETCH_SLIDERS.some((d) => Math.abs((s[d.id] ?? d.neutral) - d.neutral) > 1e-9);
}

/** Stretch's on/off and either/or choices (the sliders are in `StretchSettings`). */
export interface StretchChoices {
  /** Colour balance: neutral background, white balanced on the stars. Not read any more (Chris, 17 Dec): Broadband
   * always balances (its Natural | Vivid look); kept so saved settings still load. */
  balance: boolean;
  /** Broadband's look (Chris, 17 Dec): Natural (false, to start) or Vivid (true), both auto balanced. */
  vivid?: boolean;
  /** "natural" (as shot), or a dual-band colour stack (Ha from red, OIII from green and blue) as "hoo"
   * (Ha red, OIII teal) or "hubble" (Ha gold, OIII blue). */
  palette: "natural" | "hoo" | "hubble";
  /** HO's look (Chris, 22 Dec): "hoo", Hubble HOO (unset too), or "gold", Gold look (the gold and blue made from Ha
   * and OIII only). Its own field: `palette` "hubble" was only the default, saved in stacks that show as HOO. */
  hoLook?: "hoo" | "gold";
  /** How the stars go back: "exact" (screen) or "soft" (gentler over bright nebula). */
  blend: "exact" | "soft";
  /** Add Ha on (with an Ha stack found beside the colour one, or chosen), Classic or Lighten. */
  addHa: boolean;
  haMode: "classic" | "lighten";
  /** The Ha stack chosen by hand (null: the one found beside the colour stack). */
  haPath: string | null;
  /** Blend If on Ha's own brightness, 0..100 (a feathered range). */
  haLow: number;
  haHigh: number;
  /** GraXpert's AI for Background and Noise (Chris, 7 Dec), each in place of our own slider when on. */
  bgAi: boolean;
  noiseAi: boolean;
  /** Separate stars (was Remove stars) in the preview (StarNet 2), off until wanted; the move to Edit always runs it. */
  removeStars: boolean;
  /** Stars hidden by the eye on Brightness (Chris, 9 Dec): the starless picture, the slider's value kept. */
  starsHidden?: boolean;
  /** The Levels sliders follow the picked preset (until one is moved by hand). */
  levelsAuto: boolean;
  /** StarNet's mode (Chris, 8 Dec): Speed (1x, the default) or Accuracy (its 2x upsampling). */
  starnetAccuracy?: boolean;
  /** Mono narrowband's palette (Chris, 8 Dec); unset: the default rule (`nbPaletteOf`). */
  nbPalette?: "sho" | "hoo" | null;
  /** Remove green (SCNR) after the stretch, mono narrowband only; on unless turned off (the plan: on by default for SHO). */
  nbGreen?: boolean;
  /** Dynamic (true) or Strict (false) palette for mono narrowband (Chris, 8 Dec); unset: `nbBlendOf`'s default. */
  nbBlend?: boolean | null;
  /** Hubble colours (gold and teal) for Strict SHO, in place of Remove green; on unless turned off (Chris, 8 Dec). */
  nbHubble?: boolean;
  /** Stacks brought in by hand (Import and merge), kept with the stack's Stretch settings. */
  nbFiles?: NarrowbandSet | null;
  /** With a broadband stack (Chris, 9 Dec): Natural (the lines added into the broadband colours) instead of
   * the palette, which is the default. */
  nbNatural?: boolean;
  /** A palette with a broadband stack: the broadband stack's stars (the default) or the lines' own. */
  nbRgbStars?: boolean;
  /** Starlight out: each added line less the plain starlight its filter lets through (measured on the stars). */
  starlightOut?: boolean;
  /**
   * Colour off (Chris, 9 Dec: Off | Broadband | Dual-band): no colour step at all (no Auto balance, Warmth,
   * Tint or HOO / Hubble), so nothing needs StarNet before Separate stars is pressed. The palette picked is
   * kept for when it's turned on again. A dual-band stack opens with it off, Hubble remembered.
   */
  colourOff?: boolean;
  /**
   * What the stack is (Chris, 10 Dec: "stick to HO, SHO, Broadband"): set from the stack when it opens (a
   * dual-band filter's FITS, or a mono set with or without SII), changed by hand. Unset: worked out
   * (`colourTypeOf`). A single colour file as SHO is one already mapped (SII red, Ha green, OIII blue).
   */
  colourType?: ColourType;
  /** RC Astro's tool in place of ours, per group (Chris, 25 Dec); off to start, off again goes back to ours. */
  rcNoise?: boolean;
  rcStars?: boolean;
  rcDeblur?: boolean;
  /** Quarter turns clockwise, 0..3 (the top bar's rotate buttons, Chris 22 Dec), as Edit's crop `quarter`; unset: 0. */
  quarter?: number;
}

export type ColourType = "broadband" | "ho" | "sho";

/** What the stack is: as picked, else from the stack (a mono set: SHO with SII, HO without; a dual-band
 * filter's stack HO; anything else broadband). */
export function colourTypeOf(c: StretchChoices, nb: NarrowbandSet | null, dualBand: boolean, shoFile = false, broadband = false): ColourType {
  // A Dwarf SHO file (its HO and SO images in one FITS) opens as SHO.
  const auto: ColourType = nb ? (nb.sii ? "sho" : "ho") : shoFile ? "sho" : dualBand ? "ho" : "broadband";
  const t = c.colourType ?? auto;
  // Only what the data can be (`colourTypesFor`); anything else falls back to what the data is.
  return colourTypesFor(nb, dualBand, shoFile, false, broadband).includes(t) ? t : auto;
}

/** The types this stack can be shown as (hidden, never greyed: astro). */
export function colourTypesFor(nb: NarrowbandSet | null, dualBand = false, shoFile = false, soOnly = false, broadband = false): ColourType[] {
  // An SO (SII + OIII) stack alone (Chris, 15 Dec: "broadband shouldn't be an option if it's not broadband"): none
  // of the types is what it is, so only Colour Off; Import and merge with its HO stack makes it SHO.
  if (soOnly && !nb) return [];
  // Only what the data is (Chris, 10 Dec: "Broad and HO aren't set up to handle SHO data"): known SHO data offers
  // SHO only, known HO data HO only (each with Broadband as well when a set has its broadband stack: Natural).
  // A plain colour file can't be told apart (a broadband stack, or one mapped elsewhere): all three, picked by hand.
  if (nb) return [nb.sii ? ("sho" as const) : ("ho" as const), ...(nb.rgb ? ["broadband" as const] : [])];
  if (shoFile) return ["sho"];
  if (dualBand) return ["ho"];
  // Broadband for certain (Chris, 17 Dec: every broadband job, `broadband_filter`): a UV/IR-cut FILTER, a Dwarf's
  // Astro, Combine's RGB / LRGB, or a Manual Colour row / DwarfLab Broadband session as picked in Stack.
  if (broadband) return ["broadband"];
  return ["sho", "ho", "broadband"];
}

/** A mono narrowband set: one stack per filter (SII optional), from one Stack run or brought in by hand. */
export interface NarrowbandSet {
  ha: string;
  oiii: string;
  sii: string | null;
  /** Brought in by hand: lined up by their stars first. */
  imported?: boolean;
  /** The broadband (colour) stack of the same run, when there's one. */
  rgb?: string | null;
  /**
   * Broadband + HO (Chris, 17 Dec): the Ha and OIII are the two lines of this HO (dual-band colour) stack, split
   * (`astroSplitHo`), going into the broadband stack (`rgb`) with their starlight out.
   */
  fromHo?: string | null;
  /** Broadband + HO: the split lines have no stars (StarNet), and each one's bright-end spread with them (Ha, OIII). */
  starless?: boolean;
  lineSpread?: number[];
  /** Broadband + HO: the HO's grain size in full-size px (1 at its own scale; more when enlarged onto the broadband). */
  grain?: number;
}

/**
 * The palette a narrowband set uses: the one picked, else the default (one rule, so it can change later):
 * SHO (Hubble) with SII, HOO without; SHO needs SII, so without one it's always HOO.
 */
/** Dynamic or Strict: as picked, else Dynamic for SHO and Strict for HOO (whose Dynamic turns the red cloud orange). */
export function nbBlendOf(c: StretchChoices, set: NarrowbandSet): boolean {
  return c.nbBlend ?? nbPaletteOf(c, set) === "sho";
}

/** Strict SHO: where Hubble colours (and its Vivid slider) stand in for Remove green. */
export function nbStrictSho(c: StretchChoices, set: NarrowbandSet): boolean {
  return nbPaletteOf(c, set) === "sho" && !nbBlendOf(c, set);
}

export function nbPaletteOf(c: StretchChoices, set: NarrowbandSet): "sho" | "hoo" {
  if (!set.sii) return "hoo";
  return c.nbPalette ?? "sho";
}

/** Broadband's Vivid: the colour's strength after the balance (1 = Natural). 1.5 to start (Chris, 17 Dec). */
export const BROADBAND_VIVID = 1.5;

export const STRETCH_CHOICES: StretchChoices = {
  balance: true,
  palette: "natural",
  blend: "exact",
  addHa: true,
  haMode: "classic",
  haPath: null,
  haLow: 0,
  haHigh: 100,
  bgAi: true,
  noiseAi: true,
  removeStars: false,
  levelsAuto: true,
  // Every stack opens with Colour Off (Chris, 9 Dec; back 10 Dec: "HO definitely had off as default"): nothing waits
  // on StarNet while the early steps are set; the type (Broadband | HO | SHO) and look are kept for when it's on.
  colourOff: true,
};

const RC_KEPT = "rapidone.rcTools";
type RcTools = Pick<StretchChoices, "rcNoise" | "rcStars" | "rcDeblur">;

/** The RC buttons as last pressed on this computer: how a stack without settings of its own starts (Chris, 26 Dec: "new stacks
 *  remember the button status"). None pressed yet: all off. */
export function lastRcTools(): RcTools {
  try {
    const k = JSON.parse(localStorage.getItem(RC_KEPT) ?? "{}") ?? {};
    return { rcNoise: k.rcNoise === true, rcStars: k.rcStars === true, rcDeblur: k.rcDeblur === true };
  } catch {
    return { rcNoise: false, rcStars: false, rcDeblur: false };
  }
}

/** Remembers one RC button just pressed (the others as they were last pressed, whatever an older stack open now has). */
export function keepRcTool(tool: keyof RcTools, on: boolean): void {
  try {
    localStorage.setItem(RC_KEPT, JSON.stringify({ ...lastRcTools(), [tool]: on }));
  } catch {
    // Nowhere to keep it: only this stack has it.
  }
}

/** Everything the Rust side's Stretch takes (`stretch.rs`, `StretchParams`). */
/**
 * Where each preset puts the Mids slider (Chris, 7 Dec: "presets should still move the sliders"). The
 * presets differ only in how bright the sky comes out (15 / 25 / 30 / 35%), so on one Mids scale (Normal
 * at 50, a doubling every 25) Gentle sits lower and Deep higher; Blacks and Whites stay at 50.
 */
export const PRESET_MIDS: Record<string, number> = {
  gentle: Math.round(50 + 25 * Math.log2(15 / 25)),
  linked: 50,
  aggressive: Math.round(50 + 25 * Math.log2(30 / 25)),
  deep: Math.round(50 + 25 * Math.log2(35 / 25)),
  colours: 50,
  unlinked: 50,
};

/** Quarter turns clockwise as 0..3 (−1, a turn left, is 3). */
export const turnOf = (q: number | undefined): number => (((q ?? 0) % 4) + 4) % 4;

/** A picture turned by quarter turns clockwise, as a data URL (Stretch's Before, which the engine doesn't turn). */
export async function turnImage(src: string, quarter: number): Promise<string> {
  const q = turnOf(quarter);
  if (q === 0) return src;
  const im = new Image();
  im.src = src;
  await im.decode();
  const [w, h] = [im.naturalWidth, im.naturalHeight];
  const canvas = document.createElement("canvas");
  canvas.width = q === 2 ? w : h;
  canvas.height = q === 2 ? h : w;
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("no canvas");
  ctx.translate(canvas.width / 2, canvas.height / 2);
  ctx.rotate((q * Math.PI) / 2);
  ctx.drawImage(im, -w / 2, -h / 2);
  return canvas.toDataURL("image/jpeg", 0.92);
}

export function stretchParams(
  s: StretchSettings,
  c: StretchChoices,
  preset: string,
  haFound: string | null = null,
  nb: NarrowbandSet | null = null,
  lines: { oiii: string | null; sii: string | null } | null = null,
  dualBand = false,
  file: string | null = null,
  shoFile = false,
  seestar = false,
) {
  const v = (id: string) => s[id] ?? STRETCH_NEUTRALS[id];
  // One Colour group (Chris, 10 Dec): what the stack is (Broadband | HO | SHO) and, for HO, its look (Hubble
  // HOO | Gold look; SHO is always the Hubble palette, for now). Each type is sent as the engine's own case:
  //   Broadband: as shot (with a set: its broadband stack with the lines added, "Natural").
  //   HO: a colour stack through the dual-band method; a mono set put together as one first (`nbAsDual`).
  //   SHO: a mono set's Strict SHO with Hubble colours; a single file one already mapped (`nbPremapped`).
  const type = colourTypeOf(c, nb, dualBand, shoFile);
  // HO is Hubble HOO (Chris, 12 Dec: Hubble gold is for real SHO data), or Gold look when picked (Chris, 22 Dec: "make
  // an exception for ho and add it back"): the engine's "hubble", once named Dual band to Hubble. A stack saved with
  // `palette` "hubble" (the old default) still shows as HOO.
  const look = c.hoLook === "gold" ? ("hubble" as const) : ("hoo" as const);
  // Colour Off: the stack itself as shot, no colour step (a set shows its Ha stack, the file Stretch has open),
  // the sky levelled on screen only; no StarNet unless Separate stars is on.
  const colourOff = Boolean(c.colourOff);
  if (colourOff) nb = null;
  const premapped = !colourOff && !nb && type === "sho" && Boolean(file);
  if (premapped) nb = { ha: file!, oiii: file!, sii: file! };
  c = {
    ...c,
    colourOff,
    palette: !colourOff && type === "ho" ? look : "natural",
    nbPalette: type === "sho" ? "sho" : "hoo",
    nbBlend: false,
    // SHO's look (Chris, 10 Dec): Hubble standard (the plain mapping) | Hubble gold (green removed, orange and blue).
    nbHubble: c.nbHubble !== false,
    nbGreen: false,
    nbNatural: type === "broadband",
    nbRgbStars: true,
    starlightOut: false,
    haMode: "classic",
  };
  // A narrowband set (Chris, 8 Dec) replaces Add Ha and the dual-band HOO: Combine puts its channels together.
  // Blend If's points, each feathered over 8% (as Photoshop's split sliders, made automatic).
  const F = 8;
  // The Rust side's Blend If point: 100 no limit (Cores 0), lower keeps Ha off more.
  const base = 100 - v("haCores");
  // Colour off: broadband with nothing applied (the palette picked is kept in the choices).
  const off = Boolean(c.colourOff);
  const palette = off ? "natural" : c.palette;
  return {
    haPath: !nb && c.addHa && palette === "natural" ? (c.haPath ?? haFound) : null,
    nbHa: nb?.ha ?? null,
    nbOiii: nb?.oiii ?? null,
    nbSii: nb?.sii ?? null,
    nbPalette: nb ? nbPaletteOf(c, nb) : "hoo",
    // Up tops out at ×1.5 (Chris, 10 Dec: the published line boosts are ×1.0–1.6; ×2 lifted StarNet's leftovers);
    // down still to 0 (left out).
    nbStrength: [v("nbHaCut"), v("nbOiiiCut"), v("nbSiiCut")].map((x) => 100 + (x > 0 ? x / 2 : x)),
    // Strict SHO has Hubble colours in place of Remove green (Chris, 8 Dec).
    nbGreen: c.nbGreen !== false && !(nb && nbStrictSho(c, nb)),
    nbHubble: c.nbHubble !== false,
    // The Rust side's 0..100 with 50 standard.
    nbVivid: 50 + v("nbVividAdj") / 2,
    nbBlend: nb ? nbBlendOf(c, nb) : false,
    nbRegister: Boolean(nb?.imported),
    nbPremapped: premapped,
    nbAsDual: Boolean(nb && !premapped && type === "ho"),
    // A broadband stack with the set (Chris, 9 Dec): a palette with its stars, or Natural.
    nbRgb: nb?.rgb ?? null,
    nbNatural: Boolean(nb?.rgb && c.nbNatural),
    nbRgbStars: c.nbRgbStars !== false,
    // Add lines: OIII and SII stacks beside the colour one (broadband only), at their strengths.
    oiiiPath: !nb && palette === "natural" ? (lines?.oiii ?? null) : null,
    siiPath: !nb && palette === "natural" ? (lines?.sii ?? null) : null,
    lineAmount: [100, 100 + v("lineOiii"), 100 + v("lineSii")],
    // Broadband + HO (Chris, 17 Dec), so the broadband stack's stars keep their colours: lines made starless by
    // StarNet, matched by their spreads with stars (`lineSpread`); without StarNet, the lines with their stars and
    // the starlight their filter lets through taken out (measured on the stars). No button (it went 10 Dec).
    starlightOut: Boolean(c.starlightOut || (nb?.fromHo && !nb.starless)),
    lineSpread: nb?.fromHo && nb.starless ? [...(nb.lineSpread ?? []), 0] : [],
    // Broadband + HO (Chris, 18 Dec: speckle and paleness): faint glow read over the HO's grain, and only the glow the
    // broadband doesn't already show goes in (`lines_clean` on the Rust side).
    linesClean: Boolean(nb?.fromHo),
    // Lighten above the sky measured worse (18 Dec: M42 got nothing added, Horsehead paler): off.
    linesLighten: false,
    linesGrain: nb?.grain ?? 1,
    haLift: v("haLift") >= 0 ? 1 + v("haLift") / 100 : 1 + v("haLift") / 200,
    hooVivid: v("hooVivid"),
    haMode: c.haMode,
    haStrength: v("haStrength"),
    haProtect: v("haProtect"),
    haDetail: v("haDetail"),
    haBlue: v("haBlue"),
    fixMagenta: v("fixMagenta"),
    haBlendIf: [Math.max(0, c.haLow - F), c.haLow, c.haHigh, Math.min(100, c.haHigh + F), Math.max(0, base - F), base],
    gradient: v("gradient"),
    // Auto balance always (Chris, 17 Dec: "when selected it auto balances automatically"); Vivid on top for Broadband.
    balance: !off,
    vivid: !off && type === "broadband" && c.vivid ? BROADBAND_VIVID : 1,
    // Colour off: the sky shown neutral on screen only (Chris, 9 Dec); the move to Edit ignores it.
    previewNeutral: off,
    warmth: off ? 0 : v("warmth"),
    tint: off ? 0 : v("tint"),
    // ×0.5 at −100, ×1.0 at 0, ×2.0 at +100.
    oiii: v("oiiiLift") >= 0 ? 1 + v("oiiiLift") / 100 : 1 + v("oiiiLift") / 200,
    // HOO / Hubble's +30% colour only for a Seestar's stack (Chris, 10 Dec).
    hooBoost: seestar,
    // HO from a mono set goes through the dual-band method as one colour picture (`nbAsDual`): its look.
    palette: nb ? (type === "ho" && !premapped ? look : "natural") : palette,
    denoise: v("denoise"),
    // The Rust side's percentage: 100 as they were; up to 150 at +100, down to 0 at -100.
    // Hidden by the eye: none of the stars (StarNet's starless copy, kept per stack); the slider keeps its value.
    stars: c.starsHidden && c.removeStars ? 0 : 100 + (v("starBrightness") > 0 ? v("starBrightness") / 2 : v("starBrightness")),
    nebula: v("nebula"),
    // SHO's stars neutral by default (Chris, 10 Dec: the Hubble palette turns them magenta): for SHO the
    // slider's 0 is grey stars, up brings their recorded colour back (all of it at +100).
    starColour: !off && type === "sho" ? Math.min(0, v("starColour") - 100) : v("starColour"),
    // The Rust side's scale: 100 as they are (Size and Amount at 0), down to 0.
    starSize: 100 + Math.min(0, v("starSizeCut")),
    starAmount: 100 + Math.min(0, v("starAmountCut")),
    blend: c.blend,
    preset,
    // Down is darker, as Lightroom's Blacks (Chris, 7 Dec); the Rust side's scale runs the other way.
    black: 100 - (50 + v("blacks") / 2),
    // Relative to the picked preset's own place on the Mids scale (the Rust side's 50 = the preset's standard).
    midtones: 50 + v("mids") / 2 - (PRESET_MIDS[preset] ?? 50) + 50,
    white: 50 + v("whites") / 2,
    bgAi: c.bgAi !== false,
    bgSmoothing: v("bgSmoothing"),
    // GraXpert's denoise runs only with some strength (0: off); the Rust side uses GraXpert only when installed.
    noiseAi: c.noiseAi !== false && v("noiseStrength") > 0,
    noiseStrength: v("noiseStrength"),
    deblurStars: c.rcDeblur ? 0 : v("deblurStars"),
    rcNoise: Boolean(c.rcNoise),
    rcNoiseStrength: v("rcNoiseStrength"),
    rcStars: Boolean(c.rcStars),
    rcDeblur: Boolean(c.rcDeblur),
    rcBlurStars: v("rcBlurStars"),
    rcBlurHalos: v("rcBlurHalos"),
    rcBlurNebula: v("rcBlurNebula"),
    // Only when the stars are separated (Chris, 9 Dec): hidden stars (Preview off) with Separate stars off
    // ran StarNet before that step.
    // With colour on, HO and SHO always separate them (Chris, 10 Dec): their colour needs StarNet's starless copy
    // anyway (made once, kept), and SHO's stars go back neutral, so the Stars sliders work without Separate stars.
    starnetPreview: Boolean(c.removeStars) || (!off && (type === "sho" || type === "ho")),
    starnetUpsample: Boolean(c.starnetAccuracy),
    // Levels are the stretch (Chris, 7 Dec): the preset sets Black and Midtones, which the sliders then show.
    levelsAbs: true,
    // HOO's quick first look while the full HOO (StarNet) is made: the preview asks for it itself.
    hooQuick: false,
    // The rotate buttons' turn, put on the finished picture.
    quarter: turnOf(c.quarter),
  };
}

/** Stretch's automatic stretches (the Rust side's `auto_stretch`), our own take on the usual choices. */
export type StretchPreset = "gentle" | "linked" | "aggressive" | "deep" | "colours" | "unlinked";

export const STRETCH_PRESETS: { id: StretchPreset; label: string; key: string; title: string }[] = [
  // Lightest first. Named Light, Normal, Strong, Strongest (Chris, 9 Dec; were Gentle, Normal, Aggressive, Deep):
  // the ids stay, so saved settings keep their preset.
  { id: "gentle", label: "Light", key: "L", title: "Light: the standard stretch with a darker sky (15%), bright cores kept (auto-stretch, midtones transfer function)" },
  { id: "linked", label: "Normal", key: "N", title: "The standard auto-stretch (STF linked, sky at 25%): one setting for all channels, so Auto balance's colour is kept. The usual start" },
  { id: "aggressive", label: "Strong", key: "S", title: "Strong: the standard stretch with a brighter sky (30%), between Normal and Strongest (auto-stretch, midtones transfer function)" },
  { id: "deep", label: "Strongest", key: "T", title: "Strongest: the standard stretch with a bright sky (35%) for faint signal; shows gradients and noise too (auto-stretch, midtones transfer function)" },
  // Four in every mode (Chris, 9 Dec): Unlinked (a colour balance inside the stretch, which Auto balance does
  // before it) and Keep colours (colour is tweaked in Edit on the 32-bit file) removed.
];

/**
 * The Ha stack beside a colour stack (Colour + Ha: Stack saves them as a pair, e.g. M42_stack.tif and
 * M42_Ha.tif): a file in the same folder whose name has "Ha" as a word (Ha, _Ha_, -Ha.), not the stack
 * itself. Null when there's none.
 */
export function findHaPartner(current: string, paths: string[]): string | null {
  const dir = (p: string) => p.replace(/[\\/][^\\/]*$/, "");
  const name = (p: string) => p.split(/[\\/]/).pop() ?? p;
  const here = dir(current);
  const isHa = (p: string) => /(^|[ _.-])h[-_ ]?a(lpha)?([ _.-]|$)/i.test(name(p).replace(/\.[^.]+$/, ".")) && !/_(starless|stars)\./i.test(name(p));
  return paths.find((p) => p !== current && dir(p) === here && isHa(p)) ?? null;
}

/**
 * Stretch settings saved on an older scale, read on today's (Chris, 9 Dec: a saved look mustn't change):
 * Stars Brightness was 0..150 with 100 = as they were; Size and Amount 0..100 with 100 = no change (then
 * briefly Shrink / Fewer, 0..100 with 0 = no change).
 */
export function migrateStretchSettings(saved: Record<string, number>): Record<string, number> {
  const s = { ...saved };
  // 0 is always "unchanged" (Chris, 9 Dec): the old scales' values carried over.
  const was = (oldId: string, newId: string, lo: number, mid: number, hi: number) => {
    if (s[oldId] !== undefined && s[newId] === undefined) s[newId] = Math.round(untwo(s[oldId], lo, mid, hi));
    delete s[oldId];
  };
  if (s.oiii !== undefined && s.oiiiLift === undefined) s.oiiiLift = Math.max(0, Math.min(100, s.oiii - 100));
  delete s.oiii;
  was("blackPoint", "blacks", 0, 50, 100);
  was("midtones", "mids", 0, 50, 100);
  was("whitePoint", "whites", 0, 50, 100);
  if (s.stars !== undefined && s.starBrightness === undefined) s.starBrightness = s.stars >= 100 ? Math.min(100, (s.stars - 100) * 2) : s.stars - 100;
  if (s.starSizeCut === undefined) {
    if (s.starShrink !== undefined) s.starSizeCut = -s.starShrink;
    else if (s.starSize !== undefined) s.starSizeCut = s.starSize - 100;
  }
  if (s.starAmountCut === undefined) {
    if (s.starFewer !== undefined) s.starAmountCut = -s.starFewer;
    else if (s.starAmount !== undefined) s.starAmountCut = s.starAmount - 100;
  }
  for (const k of ["stars", "starSize", "starAmount", "starShrink", "starFewer"]) delete s[k];
  return s;
}

/**
 * A two-way slider's value (−100..100, 0 the default: Chris, 9 Dec, every slider's default is 0) on the
 * setting's own scale: `mid` at 0, `hi` at +100, `lo` at −100.
 */
export function two(v: number, lo: number, mid: number, hi: number): number {
  return v >= 0 ? mid + (v / 100) * (hi - mid) : mid + (v / 100) * (mid - lo);
}

/** The slider value for a setting's own value (`two` turned round). */
export function untwo(x: number, lo: number, mid: number, hi: number): number {
  return x >= mid ? ((x - mid) / Math.max(1e-9, hi - mid)) * 100 : ((x - mid) / Math.max(1e-9, mid - lo)) * 100;
}

/**
 * TIFFs from other stackers are paused in Stretch (Chris, 12 Dec: "pause external tifs"). A TIFF doesn't say
 * whether it is still linear or 32-bit: one already stretched, or 16-bit, would be stretched twice. Stretch
 * takes FITS stacks only for now. RapidOne's own TIFFs are untouched: Stack saves FITS, and a picture Stretch
 * finished (its layered 32-bit TIFF) still goes back to the FITS it came from. Set to true to bring them back.
 */
export const STRETCH_TAKES_OUTSIDE_TIFFS = false;

/** The files Stretch's pickers (Working file, Import and merge) offer. */
export const STRETCH_FILE_EXTENSIONS = ["fit", "fits", "fts", ...(STRETCH_TAKES_OUTSIDE_TIFFS ? ["tif", "tiff"] : [])];

/** The pickers' filter name. */
export const STRETCH_FILE_FILTER = STRETCH_TAKES_OUTSIDE_TIFFS ? "Stacked file (FITS, or a 16 / 32-bit TIFF)" : "Stacked file (FITS)";

export const isTiffPath = (p: string) => /\.tiff?$/i.test(p);

/** What Stretch says when a TIFF from elsewhere is picked while they're paused. */
export function outsideTiffPaused(path: string): string {
  const name = path.split(/[\\/]/).pop();
  return `${name} is a TIFF. Stretch takes FITS stacks only for now (a TIFF can't say whether it's stretched already). Save the stack as FITS in the stacking app and open that.`;
}
