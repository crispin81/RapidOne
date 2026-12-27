import { useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Eye, EyeOff, Loader2 } from "lucide-react";
import VSlider from "./VSlider";
import { PanelTitle } from "./BottomPanel";
import { RC_TOOLS, RcButton, RcConnectDialog } from "./RcAstro";
import { LINE_SLIDERS, NB_SLIDERS, PRESET_MIDS, STRETCH_CHOICES, STRETCH_GROUPS, STRETCH_NEUTRALS, STRETCH_PRESETS, STRETCH_SLIDERS, colourTypeOf, colourTypesFor, keepRcTool, type ColourType, type NarrowbandSet, type StretchChoices, type StretchPreset, type StretchSettings } from "../stretch";
import { nudge, panelKey, type SliderDef } from "../adjustments";
import { astroDeblurReport, astroStretchStage, type DeblurReport, graxpertAccept, graxpertDecline, graxpertPrepare, graxpertStatus, onGraxpertDownload, onStarnetDownload, rcastroStatus, type RcStatus, starnetAccept, starnetDecline, starnetPrepare, starnetStatus } from "../api";

/**
 * Astro mode's Stretch panel (Chris, 1 Dec): Stretch shows Edit's own library view, filmstrip and viewer
 * (App renders them for Stretch as for Edit), with this bottom panel in Edit's place, in Edit's style and
 * with Edit's keys (the strict rule in CLAUDE.md): each group's letter underlined, Shift + it selects the
 * group, then hold a slider's letter with ↑/↓ (Ctrl: big step, Backspace: reset), or tap a choice's
 * letter. Groups, left to right as the work goes: View, Prepare (gradient, colour), Channels (palette),
 * Denoise, Auto stretch, Levels (with the histogram), Stars (StarNet 2 on the stretched picture, as
 * AstroWizard: Remove, Replace with strength, colour, Nebula boost, Exact / Soft), Next.
 */

const DEFS: Record<string, SliderDef> = Object.fromEntries(STRETCH_SLIDERS.map((d) => [d.id, d]));
const SLIDER_GROUP: Record<string, string[]> = Object.fromEntries(STRETCH_GROUPS.map((g) => [g.name, g.sliders.map((d) => d.id)]));
/** Sliders only one method uses (hidden for the other, never greyed): GraXpert's AI or our simple one. */
const AI_ONLY: Record<string, "bgAi" | "noiseAi"> = { bgSmoothing: "bgAi", noiseStrength: "noiseAi" };
const SIMPLE_ONLY: Record<string, "bgAi" | "noiseAi"> = { denoise: "noiseAi" };
// GraXpert is required (Chris, 7 Dec): installed, its sliders; our simple ones only where it can't run yet.
/** What Colour's sliders depend on: the stack's type, a mono set, Add Ha's Ha stack, lines found beside it. */
interface ColourCtx {
  type: ColourType;
  /** Colour Off: no colour step, so none of Colour's sliders (astro hides, never greys). */
  off?: boolean;
  /** SHO's Hubble gold on (its Vivid shows). */
  gold?: boolean;
  nb: NarrowbandSet | null;
  ha: boolean;
  lines: { oiii: string | null; sii: string | null } | null;
}
/** The groups RC Astro's tools can take over: which choice turns each on. */
const RC_CHOICE = { Noise: "rcNoise", Stars: "rcStars", Deblur: "rcDeblur" } as const;
type RcGroup = keyof typeof RC_CHOICE;
/** RC Astro's sliders, and the ones of ours each takes the place of (hidden, never greyed; values kept). */
const RC_SLIDERS: Record<string, string[]> = { Noise: ["rcNoiseStrength"], Deblur: ["rcBlurStars", "rcBlurHalos", "rcBlurNebula"] };
// One Colour group (Chris, 10 Dec): Warmth and Tint always; then by type. HO: Ha, OIII and Vivid (the dual-band
// method's). SHO, and Broadband with a set (Natural): each line's strength (SII's only with SII), Vivid for SHO's
// gold and teal. Broadband with its Ha stack: Ha's amount; with OIII / SII stacks beside it: theirs.
function shownSliders(group: string, ai: boolean, ctx: ColourCtx, choices: StretchChoices): string[] {
  const rc = RC_SLIDERS[group];
  if (rc) {
    if (choices[RC_CHOICE[group as RcGroup]]) return rc;
    return (SLIDER_GROUP[group] ?? []).filter((id) => !rc.includes(id) && (AI_ONLY[id] ? ai : SIMPLE_ONLY[id] ? !ai : true));
  }
  if (group === "Colour") {
    const { type, nb, ha, lines } = ctx;
    if (ctx.off) return [];
    const base = ["warmth", "tint"];
    if (type === "ho") return [...base, "haLift", "oiiiLift", "hooVivid"];
    const sets = type === "sho" || (type === "broadband" && nb);
    if (sets) return [...base, "nbHaCut", "nbOiiiCut", ...(type === "sho" || nb?.sii ? ["nbSiiCut"] : []), ...(type === "sho" && ctx.gold ? ["nbVividAdj"] : [])];
    return [...base, ...(ha ? ["haStrength"] : []), ...(lines ? LINE_SLIDERS.map((d) => d.id).filter((id) => (id === "lineOiii" ? lines.oiii : lines.sii)) : [])];
  }
  return (SLIDER_GROUP[group] ?? []).filter((id) => (AI_ONLY[id] ? ai : SIMPLE_ONLY[id] ? !ai : true));
}

/** The files being put together, as picked: a set's stacks (an HO stack once, not its two split lines), or the Ha. */
function nbFileList(nb: NarrowbandSet | null, ha: string | null): string[] {
  const all = nb ? [nb.rgb, ...(nb.fromHo ? [nb.fromHo] : [nb.ha, nb.oiii, nb.sii])] : [ha];
  return all.filter((p): p is string => Boolean(p));
}

/** An on/off or either/or button inside a group, with its letter. */
interface Choice {
  label: string;
  /** Not drawn as a button (shown another way, e.g. the Exact | Soft switch), its key still works. */
  keyOnly?: boolean;
  /** Colour's second switch (HOO | Hubble). */
  palette?: boolean;
  /** Stars' Preview button, below the Exact | Soft switch. */
  preview?: boolean;
  /** Two lines, a bigger button (Auto balance). */
  tall?: boolean;
  key: string;
  title: string;
  on: boolean;
  run: () => void;
}

/** StarNet's two modes, top to bottom (the switch reads bottom to top, Speed the default). */
const STARNET_MODES: { label: string; accuracy: boolean; title: string }[] = [
  {
    label: "Accuracy",
    accuracy: true,
    title: "Accuracy: StarNet works at twice the size. Cleaner on small, tight stars (fewer leftovers in bright nebula), about 4 times slower, and can be worse on very large stars (2× upsampling)",
  },
  { label: "Speed", accuracy: false, title: "Speed: StarNet at the picture's own size. Quicker; best for large or bloated stars (1× scale)" },
];

// AstroWizard's order (Chris, 6 Dec). Combine is hidden with a single stack; Polish comes later.
// The order things happen (Chris, 9 Dec: stars first, then Deblur after them): Grad remove (was Background),
// Noise, Stars, Deblur, Colour, Stretch.
// Combine is part of Colour now (Chris, 10 Dec: one Colour group).
const ORDER = ["Grad remove", "Noise", "Stars", "Deblur", "Colour", "Stretch", "Next"];

/** Colour's type switch (Chris, 10 Dec). */
const TYPE_LABEL: Record<ColourType, string> = { sho: "SHO", ho: "HO", broadband: "Broad" };
/** The look switch beside the type: each type's two looks, for a screen reader. */
const LOOK_LABEL: Record<ColourType, string> = { sho: "Hubble gold or Hubble standard", ho: "Hubble HOO or Gold look", broadband: "Natural colour or Vivid" };
const TYPE_KEY: Record<ColourType, string> = { sho: "S", ho: "H", broadband: "B" };
const TYPE_TITLE: Record<ColourType, string> = {
  sho: "SHO: SII, Ha and OIII as the Hubble palette (gold and teal). From separate SII, Ha and OIII stacks, or one file already mapped: SII red, Ha green, OIII blue (SHO Hubble palette)",
  ho: "HO: Ha and OIII (a dual-band filter's stack, a Dwarf's HO, or mono Ha + OIII), as Hubble HOO or Gold look (dual-narrowband Hα + [O III])",
  broadband: "Broadband: Natural colour, as shot (a UV/IR-cut or no filter, or a camera); with lines added, they go into the colours they are (RGB, one-shot colour)",
};

/** Blend If's Ha range, held as Edit's sliders are: F (its faint end) and T (its top end) in the Ha group. */
const HA_RANGE: Record<string, "haLow" | "haHigh"> = { KeyF: "haLow", KeyT: "haHigh" };

/** A label with its key letter underlined (as Edit's names). */
function keyed(label: string, key: string): ReactNode {
  const at = Math.max(0, label.toUpperCase().indexOf(key));
  // One span round the whole name: a button lays out its children as flex items with a gap, so loose
  // text either side of the underlined letter showed a space after it (Chris, 7 Dec).
  return (
    <span>
      {label.slice(0, at)}
      <span className="panel__key">{label[at]}</span>
      {label.slice(at + 1)}
    </span>
  );
}

/** The stretched picture's histogram (log counts), with the black and white points marked. */
function Histogram({ bins, black, white, big }: { bins: number[] | null; black: number; white: number; big?: boolean }) {
  const W = 128;
  const H = 54;
  if (!bins || bins.length !== 768) return <div className={`stretch-hist stretch-hist--empty${big ? " stretch-hist--big" : ""}`} />;
  let max = 1;
  for (const b of bins) max = Math.max(max, Math.log1p(b));
  const line = (c: number) =>
    Array.from({ length: 256 }, (_, i) => `${((i / 255) * W).toFixed(1)},${(H - (Math.log1p(bins[c * 256 + i]) / max) * H).toFixed(1)}`).join(" ");
  const clipLo = bins[0] + bins[256] + bins[512];
  const clipHi = bins[255] + bins[511] + bins[767];
  return (
    <svg className={`stretch-hist${big ? " stretch-hist--big" : ""}`} viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" aria-label="Histogram of the stretched picture">
      <title>{`Histogram (after the stretch). Pixels at pure black: ${clipLo}, at pure white: ${clipHi}`}</title>
      {["#ff5a5a", "#5aff7a", "#5a9bff"].map((col, c) => (
        <polyline key={c} points={line(c)} fill="none" stroke={col} strokeWidth="1" opacity="0.8" vectorEffect="non-scaling-stroke" />
      ))}
      <line x1={(black / 100) * W} x2={(black / 100) * W} y1="0" y2={H} className="stretch-hist__mark" vectorEffect="non-scaling-stroke" />
      <line x1={(white / 100) * W} x2={(white / 100) * W} y1="0" y2={H} className="stretch-hist__mark" vectorEffect="non-scaling-stroke" />
    </svg>
  );
}

/**
 * StarNet 2's licence and download (its licence, section 2: an app may help users download it from
 * the official site, naming it and showing its full licence for acceptance first). Download first (the
 * licence is inside the official package), then Accept installs it, Decline deletes the download.
 */
/** A separate program Stretch downloads on demand, with its licence shown first: StarNet 2 or GraXpert. */
interface Helper {
  title: string;
  name: string;
  site: string;
  intro: ReactNode;
  onDownload: (cb: (have: number, total: number) => void) => Promise<() => void>;
  prepare: () => Promise<string>;
  accept: () => Promise<unknown>;
  decline: () => Promise<void>;
}

const STARNET: Helper = {
  title: "REMOVE STARS // StarNet 2",
  name: "StarNet 2",
  site: "starnetastro.com",
  intro: (
    <>
      <b>StarNet 2</b> by Mikita (Nikita) Misiura (starnetastro.com) separates the stars from the nebula. About 145 MB, from its official
      site.
    </>
  ),
  onDownload: onStarnetDownload,
  prepare: starnetPrepare,
  accept: starnetAccept,
  decline: starnetDecline,
};

const GRAXPERT: Helper = {
  title: "BACKGROUND AND NOISE // GraXpert",
  name: "GraXpert",
  site: "GitHub",
  intro: (
    <>
      <b>GraXpert</b> by the GraXpert Development Team (open source, GPL-3.0) takes out the background and the noise with its AI. About
      450 MB; its AI models (free for non-commercial use, CC BY-NC-SA 4.0) come down the first time
      each is used.
    </>
  ),
  onDownload: onGraxpertDownload,
  prepare: graxpertPrepare,
  accept: graxpertAccept,
  decline: graxpertDecline,
};

/**
 * The separate programs Stretch needs, in ONE prompt (Chris, 7 Dec: "two is enough... downloaded in one
 * prompt"): one download button, every licence on one page, one accept. Only the ones missing are listed.
 */
function HelpersDialog({ helpers, onDone }: { helpers: Helper[]; onDone: (installed: boolean) => void }) {
  const [phase, setPhase] = useState<"intro" | "downloading" | "licence" | "installing" | "error">("intro");
  const [got, setGot] = useState<[number, number]>([0, 0]);
  const [current, setCurrent] = useState(0);
  const [licence, setLicence] = useState("");
  const [error, setError] = useState("");
  const [agreeDownload, setAgreeDownload] = useState(false);
  const [agreeLicences, setAgreeLicences] = useState(false);
  const names = helpers.map((h) => h.name).join(" and ");
  const download = async () => {
    setPhase("downloading");
    const texts: string[] = [];
    try {
      for (let i = 0; i < helpers.length; i++) {
        const h = helpers[i];
        setCurrent(i);
        setGot([0, 0]);
        const un = await h.onDownload((have, total) => setGot([have, total]));
        try {
          texts.push(`######## ${h.name} ########\n\n${await h.prepare()}`);
        } finally {
          un();
        }
      }
      setLicence(texts.join("\n\n"));
      setPhase("licence");
    } catch (e) {
      setError(String(e));
      setPhase("error");
    }
  };
  const mb = (b: number) => `${Math.round(b / 1e6)} MB`;
  const h = helpers[current];
  // On the page itself, not inside the bottom panel: there its "fixed" box was placed against the panel
  // and ran off the bottom of the window (Chris, 7 Dec).
  return createPortal(
    <div className="starnet-dialog" role="dialog" aria-modal="true" aria-label={names} onKeyDown={(e) => e.stopPropagation()}>
      <div className="starnet-dialog__box terminal">
        <div className="terminal__line terminal__line--title">{`STRETCH'S HELPERS // ${names}`}</div>
        {phase === "intro" && (
          <>
            <p>
              Stretch needs {helpers.length > 1 ? "two separate programs" : "a separate program"}, {names}. {helpers.length > 1 ? "They aren't" : "It isn't"} part
              of RapidOne: RapidOne downloads {helpers.length > 1 ? "them" : "it"} from {helpers.length > 1 ? "their" : "its"} official sources and runs{" "}
              {helpers.length > 1 ? "each" : "it"} as {helpers.length > 1 ? "its" : "its"} own program.
            </p>
            {helpers.map((x) => (
              <p key={x.name}>{x.intro}</p>
            ))}
            <p>
              {helpers.length > 1 ? "Their licences come" : "Its licence comes"} with the download{helpers.length > 1 ? "s" : ""} and {helpers.length > 1 ? "are" : "is"} shown
              in full for you to accept before anything is installed.
            </p>
            <label className="check">
              <input type="checkbox" checked={agreeDownload} onChange={(e) => setAgreeDownload(e.target.checked)} autoFocus />
              <span>Download {names}</span>
            </label>
            <div className="starnet-dialog__actions">
              <button type="button" className="terminal__prompt" onClick={() => void download()} disabled={!agreeDownload}>
                {"> download"}
              </button>
              <button type="button" className="terminal__alt" onClick={() => onDone(false)}>
                {"> not now"}
              </button>
            </div>
          </>
        )}
        {phase === "downloading" && h && (
          <p>
            <Loader2 size={13} className="spin" /> {helpers.length > 1 ? `${current + 1} of ${helpers.length}: ` : ""}Downloading {h.name}…{" "}
            {got[0] ? `${mb(got[0])}${got[1] ? ` of ${mb(got[1])}` : ""}` : ""}
          </p>
        )}
        {phase === "licence" && (
          <>
            <p>
              {helpers.length > 1 ? "Their licences" : `${names}'s licence`}. Please read {helpers.length > 1 ? "them" : "it"}: by accepting, you agree to{" "}
              {helpers.length > 1 ? "their" : "its"} terms (RapidOne runs {names} for you, each as its own program).
            </p>
            <pre className="starnet-dialog__licence" tabIndex={0}>
              {licence}
            </pre>
            <label className="check">
              <input type="checkbox" checked={agreeLicences} onChange={(e) => setAgreeLicences(e.target.checked)} />
              <span>I accept {helpers.length > 1 ? "both licences" : "the licence"}</span>
            </label>
            <div className="starnet-dialog__actions">
              <button
                type="button"
                className="terminal__prompt"
                disabled={!agreeLicences}
                onClick={async () => {
                  setPhase("installing");
                  try {
                    for (const x of helpers) await x.accept();
                    onDone(true);
                  } catch (e) {
                    setError(String(e));
                    setPhase("error");
                  }
                }}
              >
                {"> install"}
              </button>
              <button
                type="button"
                className="terminal__alt"
                onClick={async () => {
                  for (const x of helpers) await x.decline().catch(() => {});
                  onDone(false);
                }}
              >
                {"> decline"}
              </button>
            </div>
          </>
        )}
        {phase === "installing" && (
          <p>
            <Loader2 size={13} className="spin" /> Installing {names}…
          </p>
        )}
        {phase === "error" && (
          <>
            <p className="stack-run__line--rejected">{error}</p>
            <div className="starnet-dialog__actions">
              <button type="button" className="terminal__alt" onClick={() => onDone(false)}>
                {"> close"}
              </button>
            </div>
          </>
        )}
      </div>
    </div>,
    document.body,
  );
}

/** Stretch's Edit button icon (Chris, 11 Dec): a four-point star and a bold arrow, on to the next stage. Our own drawing. */
function StarArrow() {
  return (
    <svg width="48" height="34" viewBox="0 0 32 24" fill="none" stroke="currentColor" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M7 4.5c.5 3 1.5 4 4.5 4.5-3 .5-4 1.5-4.5 4.5-.5-3-1.5-4-4.5-4.5 3-.5 4-1.5 4.5-4.5z" fill="currentColor" strokeWidth={1} />
      <circle cx={4.5} cy={17.5} r={1.1} fill="currentColor" stroke="none" />
      <path d="M13 14h14" strokeWidth={2.6} />
      <path d="M21.5 8.5 27 14l-5.5 5.5" strokeWidth={2.6} />
    </svg>
  );
}

export default function StretchPanel({
  values,
  onChange,
  choices,
  onChoices,
  preset,
  onPreset,
  previewOn,
  onPreviewOn,
  histogram,
  busy,
  showNames,
  onToggleNames,
  surround,
  onToggleSurround,
  library,
  active,
  onToEdit,
  rendering,
  haFound,
  linesFound = null,
  nbSet = null,
  dualBand = false,
  shoFile = false,
  soOnly = false,
  broadband = false,
  onHeld,
  onGroupMenu,
  presetThumbs,
}: {
  values: StretchSettings;
  onChange: (s: StretchSettings) => void;
  choices: StretchChoices;
  onChoices: (c: StretchChoices) => void;
  preset: StretchPreset;
  onPreset: (p: StretchPreset) => void;
  /** The stretch preview in the viewer (off: the linear file as it is). */
  previewOn: boolean;
  onPreviewOn: (on: boolean) => void;
  /** The stretched preview's histogram (768 bins), when there is one. */
  histogram: number[] | null;
  /** The preview is being made (StarNet can take a while). */
  busy: boolean;
  showNames: boolean;
  onToggleNames: () => void;
  /** Edit's D65 Glow (corridor and halo round the photo), shared with Edit. */
  surround: boolean;
  onToggleSurround: () => void;
  /** Library view on: the tick boxes hide, as in Edit. */
  library: boolean;
  /** Keys answer only while Stretch is the tab on screen. */
  active: boolean;
  onToEdit: () => void;
  /** The move to Edit is rendering. */
  rendering: boolean;
  /** The Ha stack found beside this one (Colour + Ha), if any. */
  haFound: string | null;
  /** OIII and SII stacks found beside the colour one (Add lines), without a full Ha + OIII set. */
  linesFound?: { oiii: string | null; sii: string | null } | null;

  /** The stack was shot through a dual-band filter (its FITS FILTER): it opens as HO. */
  dualBand?: boolean;
  /** A Dwarf SHO file (HO and SO images in one FITS): it opens as SHO. */
  shoFile?: boolean;
  /** An SO (SII + OIII) stack alone: no colour type is what it is, so only Colour Off (Chris, 15 Dec). */
  soOnly?: boolean;
  /** The stack is broadband for certain (UV/IR-cut or Dwarf Astro FILTER, RGB / LRGB from Combine, or picked as
   * broadband in Stack: `broadband_filter`): Broadband is the only type (Chris, 17 Dec). */
  broadband?: boolean;
  /** A mono narrowband set (Ha, OIII, optional SII): Combine puts its channels together. */
  nbSet?: NarrowbandSet | null;
  /** A slider's key is held: the wheel is the slider's, so the viewer mustn't zoom (as in Edit). */
  onHeld?: (held: boolean) => void;
  /** Right-click on a group: Edit's "Reset <group> settings" menu (asks first), shown by the app. */
  onGroupMenu?: (name: string, x: number, y: number, reset: () => void) => void;
  /** The six presets' thumbnails and the Levels each sets (null until made). */
  presetThumbs?: { id: string; black: number; midtones: number; url: string }[] | null;
}) {
  const [selected, setSelected] = useState<string | null>(null);
  const [held, setHeld] = useState<{ id: string; code: string } | null>(null);
  // The helpers' prompt (StarNet 2 and GraXpert together): open, and the switch to turn on once installed.
  const [ask, setAsk] = useState<null | { then?: "bgAi" | "noiseAi" | "removeStars" }>(null);
  const setStarnetAsk = (on: boolean) => setAsk(on ? {} : null);
  useEffect(() => {
    onHeld?.(held !== null);
  }, [held, onHeld]);
  const [note, setNote] = useState<string | null>(null);
  // What the engine is really doing while the preview is made (Chris, 9 Dec: the old line named StarNet or
  // Hubble from the settings, even for a quick Levels change): asked every quarter second; nothing shown for
  // a quick change.
  const [stage, setStage] = useState("");
  useEffect(() => {
    if (!busy) {
      setStage("");
      return;
    }
    let live = true;
    const tick = () =>
      astroStretchStage()
        .then((s) => live && setStage(s))
        .catch(() => undefined);
    void tick();
    const t = window.setInterval(tick, 250);
    return () => {
      live = false;
      window.clearInterval(t);
    };
  }, [busy]);

  // StarNet 2 always runs in Stretch (Chris, 6 Dec: the Nebula and Stars layers of the 32-bit TIFF come
  // from it, with Stretch's own settings): asked for when Stretch opens and it isn't there yet.
  const [starnetReady, setStarnetReady] = useState(false);
  const [starnetUnsupported, setStarnetUnsupported] = useState(false);
  const [starnetMissing, setStarnetMissing] = useState(false);
  useEffect(() => {
    let live = true;
    void starnetStatus()
      .catch(() => ({ state: "not-installed" }))
      .then((st) => {
        if (!live) return;
        if (st.state === "ready") setStarnetReady(true);
        else if (st.state === "unsupported") {
          setStarnetUnsupported(true);
          setNote("StarNet 2 has no version for this kind of computer, so Stretch can't finish here.");
        } else setStarnetMissing(true);
      });
    return () => {
      live = false;
    };
  }, []);

  // GraXpert (Background and Noise's AI, Chris 7 Dec): asked for only when an AI button is pressed.
  const [graxpert, setGraxpert] = useState<"unknown" | "ready" | "not-installed" | "unsupported">("unknown");
  useEffect(() => {
    let live = true;
    void graxpertStatus()
      .catch(() => ({ state: "not-installed" }))
      .then((st) => {
        if (live) setGraxpert(st.state === "ready" ? "ready" : st.state === "unsupported" ? "unsupported" : "not-installed");
      });
    return () => {
      live = false;
    };
  }, []);
  // Stretch opening with either helper missing: the one prompt for both (asked once per opening).
  const asked = useRef(false);
  useEffect(() => {
    if (asked.current || graxpert === "unknown") return;
    if (starnetMissing || graxpert === "not-installed") {
      asked.current = true;
      setAsk({});
    }
  }, [starnetMissing, graxpert]);
  // Deblur's readout (Chris, 8 Dec): what it found on this stack, asked for each time a preview with Deblur
  // on has been made.
  const deblurOn = !choices.rcDeblur && (values.deblurStars ?? 0) > 0;
  const [deblur, setDeblur] = useState<DeblurReport | null>(null);
  useEffect(() => {
    if (busy) return;
    if (!deblurOn) {
      setDeblur(null);
      return;
    }
    let live = true;
    void astroDeblurReport()
      .catch(() => null)
      .then((r) => live && setDeblur(r));
    return () => {
      live = false;
    };
  }, [busy, deblurOn, values.deblurStars]);
  // A Levels slider moved by hand: from then on the Levels stay as set, not the preset's.
  const LEVELS = ["blacks", "mids", "whites"];
  const change = (next: StretchSettings) => {
    if (choices.levelsAuto !== false && LEVELS.some((k) => (next[k] ?? STRETCH_NEUTRALS[k]) !== (values[k] ?? STRETCH_NEUTRALS[k]))) {
      onChoices({ ...choices, levelsAuto: false });
    }
    onChange(next);
  };

  // RC Astro's tools (Chris, 25 Dec), a group at a time: RC looks for the tool's licence on this computer and turns it
  // on, or asks to connect it. RC again goes back to ours at once; neither tool's sliders are touched by the other's.
  const [rcBusy, setRcBusy] = useState<RcGroup | null>(null);
  const [rcAsk, setRcAsk] = useState<{ group: RcGroup; status: RcStatus } | null>(null);
  const rcOn = (group: RcGroup) => {
    const { values, choices, onChange, onChoices } = live.current;
    // The first time, our strength carries over (the same 0..100), so the picture doesn't jump back to untreated.
    const from = group === "Noise" ? (["noiseStrength", "rcNoiseStrength"] as const) : group === "Deblur" ? (["deblurStars", "rcBlurStars"] as const) : null;
    if (from && RC_SLIDERS[group].every((id) => !values[id]) && (values[from[0]] ?? 0) > 0) onChange({ ...values, [from[1]]: values[from[0]] });
    keepRcTool(RC_CHOICE[group], true);
    onChoices({ ...choices, [RC_CHOICE[group]]: true });
  };
  const rcClick = (group: RcGroup) => {
    if (rcBusy) return;
    if (choices[RC_CHOICE[group]]) {
      keepRcTool(RC_CHOICE[group], false);
      onChoices({ ...choices, [RC_CHOICE[group]]: false });
      return;
    }
    setRcBusy(group);
    void rcastroStatus(RC_TOOLS[group].tool)
      .catch((e): RcStatus => ({ state: "error", message: String(e), codeUrl: null }))
      .then((status) => {
        setRcBusy(null);
        if (status.state === "ready") rcOn(group);
        else setRcAsk({ group, status });
      });
  };
  const rcButton = (group: RcGroup) => <RcButton group={group} on={Boolean(choices[RC_CHOICE[group]])} busy={rcBusy === group} onClick={() => rcClick(group)} />;

  // Right-click reset (as Edit's panels, Chris 7 Dec): the group's sliders back to neutral, and its choices.
  const resetGroup = (name: string) => {
    const ids = SLIDER_GROUP[name] ?? [];
    const next = { ...values };
    for (const id of ids) next[id] = STRETCH_NEUTRALS[id];
    onChange(next);
    const c = STRETCH_CHOICES;
    // Colour's reset: its sliders (and the lines' strengths), Broadband's look back to Natural, HO's to Hubble HOO,
    // and the type back to the stack's own.
    if (name === "Colour") {
      onChoices({ ...choices, balance: c.balance, vivid: false, colourType: undefined, palette: "hubble", hoLook: undefined });
      onChange({ ...next, ...Object.fromEntries([...NB_SLIDERS, ...LINE_SLIDERS, ...(STRETCH_GROUPS.find((g) => g.name === "Combine")?.sliders ?? [])].map((d) => [d.id, d.neutral])) });
    }
    if (name === "Stars") onChoices({ ...choices, blend: c.blend, removeStars: c.removeStars, starsHidden: false });
    if (name === "Stretch") {
      onPreset("linked");
      onChoices({ ...choices, levelsAuto: true });
    }
  };
  const menuOn = (name: string) => (e: React.MouseEvent) => {
    if (!onGroupMenu) return;
    e.preventDefault();
    onGroupMenu(name, e.clientX, e.clientY, () => resetGroup(name));
  };

  const pickPreset = (id: StretchPreset) => {
    onPreset(id);
    // The preset moves the sliders to its own settings (Chris, 7 Dec).
    // Mids show where the preset sits (Normal at 0, Gentle below, Deep above), on the −100..100 scale.
    onChange({ ...values, blacks: 0, mids: ((PRESET_MIDS[id] ?? 50) - 50) * 2, whites: 0 });
    if (choices.levelsAuto === false) onChoices({ ...choices, levelsAuto: true });
    if (!previewOn) onPreviewOn(true);
  };

  // The choices in each group (buttons with a letter, tapped in their selected group).
  const gradientOn = (values.gradient ?? STRETCH_NEUTRALS.gradient) > 0;
  const setGradient = (on: boolean) => onChange({ ...values, gradient: on ? 100 : 0 });
  // What the stack is (Broadband | HO | SHO), from the stack unless picked by hand.
  const type = colourTypeOf(choices, nbSet, dualBand, shoFile, broadband);
  const colourOff = Boolean(choices.colourOff) || soOnly;
  // The switch's rows, top to bottom: the types the data can be, then Off.
  const types = colourTypesFor(nbSet, dualBand, shoFile, soOnly, broadband);
  const rows = types.length + 1;
  const colourCtx: ColourCtx = { type, off: colourOff, gold: choices.nbHubble !== false, nb: nbSet, ha: !nbSet && Boolean(choices.haPath ?? haFound), lines: nbSet ? null : linesFound };
  const shownPresets = STRETCH_PRESETS;
  const starTool = choices.rcStars ? "StarXTerminator" : "StarNet 2";
  const groupChoices: Record<string, Choice[]> = {
    // Background (Chris, 9 Dec): GraXpert's gradient removal as a vertical On | Off switch (no strength:
    // GraXpert has none), Smoothing hidden. Keys N (on) and F (off).
    "Grad remove": [
      { label: "On", key: "N", keyOnly: true, title: "Gradient removal on: GraXpert's AI takes off the sky's glow, light pollution and moonlight (background extraction, GraXpert AI)", on: gradientOn, run: () => setGradient(true) },
      { label: "Off", key: "F", keyOnly: true, title: "Gradient removal off: the stack's sky as it is (no background extraction)", on: !gradientOn, run: () => setGradient(false) },
    ],
    // One Colour group (Chris, 10 Dec: "stick to HO, SHO, Broadband and then just hubble or hoo or sho"). What the
    // stack is, as a vertical switch read bottom to top (Broadband, HO, SHO; keys B, H, S), only the types these
    // files can be (hidden, never greyed). Then HO's look: Hubble HOO | Gold look (keys O, G). SHO is always
    // the Hubble palette ("for simplicity sake for now"). Broadband: Natural colour | Vivid (keys N, V).
    Colour: [
      ...colourTypesFor(nbSet, dualBand, shoFile, soOnly, broadband).map((t) => ({
        label: TYPE_LABEL[t],
        key: TYPE_KEY[t],
        keyOnly: true,
        title: TYPE_TITLE[t],
        on: !colourOff && type === t,
        run: () => onChoices({ ...choices, colourType: t, colourOff: false }),
      })),
      // Off, at the bottom (Chris, 9 Dec; back 10 Dec): every stack opens on it; key F.
      {
        label: "Off",
        key: "F",
        keyOnly: true,
        title: "Colour off: no colour step while you set the earlier ones (nothing waits on StarNet); the type and look picked are kept for when it's on",
        on: colourOff,
        run: () => onChoices({ ...choices, colourOff: true }),
      },
      // HO's look: Hubble HOO first and on to start; Gold look the option (Chris, 22 Dec: back as an exception for
      // HO; it was Dual band to Hubble until 12 Dec). Hubble gold is for real SHO data (with SII).
      ...(!colourOff && type === "ho"
        ? [
            {
              label: "Hubble\nHOO",
              key: "O",
              keyOnly: true,
              palette: true,
              title: "Hubble HOO: Ha red, OIII teal, closest to the colours the gas glows (bicolour HOO palette)",
              on: choices.hoLook !== "gold",
              run: () => onChoices({ ...choices, hoLook: "hoo" }),
            },
            {
              label: "Gold\nlook",
              key: "G",
              keyOnly: true,
              palette: true,
              title: "Replicates the SHO look from dual-band data (Ha and OIII)",
              on: choices.hoLook === "gold",
              run: () => onChoices({ ...choices, hoLook: "gold" }),
            },
          ]
        : []),
      // SHO's look (Chris, 10 Dec): Hubble gold first and on to start, Hubble standard the option; keys G and N
      // (staNdard; T is Tint's).
      ...(!colourOff && type === "sho"
        ? [
            {
              label: "Hubble\ngold",
              key: "G",
              keyOnly: true,
              palette: true,
              title: "Hubble gold: the popular orange-and-blue look from the Siril / PixInsight community (NASA keeps Ha green): the green taken down so Ha and SII go gold and OIII blue, stars kept neutral; Vivid sets the colour's strength; push the hues further in Edit's mixer (SCNR green removal, Average Neutral, preserve lightness)",
              on: choices.nbHubble !== false,
              run: () => onChoices({ ...choices, nbHubble: true }),
            },
            {
              label: "Hubble\nstandard",
              key: "N",
              keyOnly: true,
              palette: true,
              title: "Hubble standard: NASA / STScI's way: SII red, Ha green, OIII blue, each line stretched on its own, no green removed (\"hydrogen and nitrogen are green\", NASA). Mostly green where Ha is strong: take Ha down a touch to balance it (Hubble palette, SHO; Rector et al. 2007)",
              on: choices.nbHubble === false,
              run: () => onChoices({ ...choices, nbHubble: false }),
            },
          ]
        : []),
      // Broadband's look (Chris, 17 Dec): Natural | Vivid, as SHO's Hubble gold | standard; both auto balanced (the
      // Auto balance button is gone). Keys N and V.
      ...(!colourOff && type === "broadband"
        ? [
            {
              label: "Natural\ncolour",
              key: "N",
              keyOnly: true,
              palette: true,
              title: "Natural colour: the colours as shot, the sky neutral and the stars white balanced, Warmth and Tint after (background neutralisation, star-based white balance)",
              on: !choices.vivid,
              run: () => onChoices({ ...choices, vivid: false }),
            },
            {
              label: "Vivid",
              key: "V",
              keyOnly: true,
              palette: true,
              title: "Vivid: Natural colour's balance (neutral sky, white-balanced stars), then the colours made stronger; the sky stays grey (chroma boost)",
              on: Boolean(choices.vivid),
              run: () => onChoices({ ...choices, vivid: true }),
            },
          ]
        : []),
    ],
    Stars: [
      {
        // A proper button, as Auto balance (Chris, 9 Dec): it runs the separation; the eye above Brightness then
        // shows or hides the stars.
        // "Separate stars" (Chris, 9 Dec), was Remove stars; its key R, in "sepaRate".
        label: "Separate\nstars",
        key: "R",
        tall: true,
        title: `Separate stars: ${starTool} separates the stars from the nebula, so the Stars sliders and Preview work on them apart. Off: no ${starTool} while you work. The move to Edit always separates them (star removal, ${starTool})`,
        on: Boolean(choices.removeStars),
        run: () => (starnetReady || choices.rcStars || choices.removeStars ? onChoices({ ...choices, removeStars: !choices.removeStars }) : setAsk({ then: "removeStars" })),
      },
      { label: "Exact", key: "E", keyOnly: true, title: "Stars back by screen: as they were, cores never clip (screen blend)", on: choices.blend === "exact", run: () => onChoices({ ...choices, blend: "exact" }) },
      { label: "Soft", key: "O", keyOnly: true, title: "Stars back more gently over bright nebula", on: choices.blend === "soft", run: () => onChoices({ ...choices, blend: "soft" }) },
      // Preview (Chris, 9 Dec, in place of the eye above Brightness): lit while the stars show; off hides them to
      // compare, Brightness kept. The starless copy is kept, so it never runs StarNet again. Key P.
      {
        label: "Preview",
        key: "P",
        keyOnly: true,
        preview: true,
        title: "Preview the stars: lit, they show; off, hidden to compare (Brightness is kept)",
        on: !choices.starsHidden,
        run: () => onChoices({ ...choices, starsHidden: !choices.starsHidden }),
      },
    ],
    Stretch: shownPresets.map((p) => ({
      label: p.label,
      key: p.key,
      title: p.title,
      on: preset === p.id,
      run: () => pickPreset(p.id),
    })),
  };

  const live = useRef({ values, onChange: change, selected, held, groupChoices, choices, onChoices, rcClick, single: false, ai: false, nb: null as NarrowbandSet | null, colour: { type: "broadband", nb: null, ha: false, lines: null } as ColourCtx });
  live.current = { values, onChange: change, selected, held, groupChoices, choices, onChoices, rcClick, single: true, ai: graxpert === "ready", nb: nbSet, colour: colourCtx };

  // Edit's keys (the same scheme, so the app behaves one way everywhere).
  useEffect(() => {
    if (!active) {
      setHeld(null);
      return;
    }
    const typing = (t: EventTarget | null) => {
      const el = t as HTMLElement | null;
      return Boolean(el && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.isContentEditable) && (el as HTMLInputElement).type !== "checkbox");
    };
    const down = (e: KeyboardEvent) => {
      if (typing(e.target) || (e.ctrlKey && !e.key.startsWith("Arrow")) || e.metaKey || e.altKey) return;
      const L = live.current;
      if (e.repeat && e.code.startsWith("Key")) {
        e.preventDefault();
        return;
      }
      if (e.code.startsWith("Key") && e.shiftKey) {
        const g = ORDER.filter((n) => !(n === "Combine" && L.single)).find((n) => `Key${panelKey(n)}` === e.code);
        if (g) {
          e.preventDefault();
          setSelected(L.selected === g ? null : g);
        }
        return;
      }
      if (e.code.startsWith("Key") && L.selected === "Combine" && !L.nb && HA_RANGE[e.code]) {
        e.preventDefault();
        setHeld({ id: HA_RANGE[e.code], code: e.code });
        return;
      }
      if (e.code === "KeyX" && L.selected && L.selected in RC_CHOICE) {
        e.preventDefault();
        L.rcClick(L.selected as RcGroup);
        return;
      }
      if (e.code.startsWith("Key") && L.selected) {
        const id = shownSliders(L.selected, L.ai, L.colour, L.choices).find((s) => DEFS[s].code === e.code);
        if (id) {
          e.preventDefault();
          setHeld({ id, code: e.code });
          return;
        }
        const c = (L.groupChoices[L.selected] ?? []).find((c) => `Key${c.key}` === e.code);
        if (c) {
          e.preventDefault();
          c.run();
        }
        return;
      }
      if ((e.key === "ArrowUp" || e.key === "ArrowDown") && L.held && (L.held.id === "haLow" || L.held.id === "haHigh")) {
        e.preventDefault();
        const d = (e.key === "ArrowUp" ? 1 : -1) * (e.ctrlKey || e.metaKey ? 10 : 1);
        const c = L.choices;
        if (L.held.id === "haLow") L.onChoices({ ...c, haLow: Math.min(c.haHigh, Math.max(0, c.haLow + d)) });
        else L.onChoices({ ...c, haHigh: Math.max(c.haLow, Math.min(100, c.haHigh + d)) });
        return;
      }
      if (e.key === "Backspace" && L.held && (L.held.id === "haLow" || L.held.id === "haHigh")) {
        e.preventDefault();
        L.onChoices({ ...L.choices, ...(L.held.id === "haLow" ? { haLow: 0 } : { haHigh: 100 }) });
        return;
      }
      if ((e.key === "ArrowUp" || e.key === "ArrowDown") && L.held) {
        e.preventDefault();
        const def = DEFS[L.held.id];
        L.onChange({ ...L.values, [def.id]: nudge(def, L.values[def.id] ?? def.neutral, e.key === "ArrowUp" ? 1 : -1, e.ctrlKey || e.metaKey) });
        return;
      }
      if (e.key === "Backspace" && L.held) {
        e.preventDefault();
        L.onChange({ ...L.values, [L.held.id]: STRETCH_NEUTRALS[L.held.id] });
        return;
      }
      if (e.key === "Escape") {
        setHeld(null);
        setSelected(null);
      }
    };
    const up = (e: KeyboardEvent) => {
      if (live.current.held?.code === e.code) setHeld(null);
    };
    const wheel = (e: WheelEvent) => {
      const L = live.current;
      if (!L.held || e.deltaY === 0 || !DEFS[L.held.id]) return;
      e.preventDefault();
      const def = DEFS[L.held.id];
      L.onChange({ ...L.values, [def.id]: nudge(def, L.values[def.id] ?? def.neutral, e.deltaY < 0 ? 1 : -1, e.ctrlKey || e.metaKey) });
    };
    const blur = () => setHeld(null);
    window.addEventListener("keydown", down);
    window.addEventListener("keyup", up);
    window.addEventListener("wheel", wheel, { passive: false });
    window.addEventListener("blur", blur);
    return () => {
      window.removeEventListener("keydown", down);
      window.removeEventListener("keyup", up);
      window.removeEventListener("wheel", wheel);
      window.removeEventListener("blur", blur);
    };
  }, [active]);

  const lit = selected ?? (held ? (shownSliders("Colour", false, colourCtx, choices).includes(held.id) ? "Colour" : (STRETCH_GROUPS.find((g) => g.sliders.some((d) => d.id === held.id))?.name ?? null)) : null);
  // A click anywhere in a group selects it (as Shift + its letter); a click on the lit group's title leaves it.
  const pick = (name: string) => (e: React.PointerEvent) => {
    const onTitle = (e.target as HTMLElement).closest(".panel__title");
    setSelected(onTitle && selected === name ? null : name);
  };
  const groupClass = (name: string) => `panel__group${lit === name ? " panel__group--lit" : ""}`;

  const buttons = (name: string) => (
    <div className="stretch-choices" role="group" aria-label={name}>
      {(groupChoices[name] ?? []).filter((c) => !c.keyOnly).map((c) => (
        <button
          key={c.label}
          type="button"
          aria-pressed={c.on}
          className={`mini-btn${c.on ? " mini-btn--on" : ""}${c.tall ? " mini-btn--tall" : ""}`}
          title={`${c.title} (${c.key} in this panel; Shift+${panelKey(name)} selects it)`}
          onClick={c.run}
        >
          {keyed(c.label, c.key)}
        </button>
      ))}
    </div>
  );
  const sliders = (name: string) => (
    <div className="panel__sliders">
      {shownSliders(name, graxpert === "ready", colourCtx, choices).map((id) => {
        const def = DEFS[id];
        const slider = (
          <VSlider
            key={id}
            def={def}
            value={values[id] ?? def.neutral}
            neutral={STRETCH_NEUTRALS[id]}
            active={held?.id === id}
            showName={showNames}
            hint={`Shift+${panelKey(name)}, then hold ${def.code.replace(/^Key/, "")} with ↑/↓ (Ctrl: bigger steps, Backspace: reset)`}
            onChange={(v) => change({ ...values, [id]: v })}
          />
        );
        return slider;
      })}
    </div>
  );

  return (
    <>
      {/* Edit's tick boxes, in the same slim row above the panel (hidden in library view, as in Edit). */}
      <div className="panel__options panel__options--float" style={library ? { visibility: "hidden" } : undefined} aria-hidden={library ? true : undefined}>
        <label className="check" title="Show short names under the sliders (off: two letters, narrower)">
          <input type="checkbox" checked={showNames} onChange={onToggleNames} aria-label="Names" />
          <span>Names</span>
        </label>
        <label className="check" title="Neutral D65 corridor lines and halo round the photo (off: plain dark surround)">
          <input type="checkbox" checked={surround} onChange={onToggleSurround} aria-label="D65 Glow" />
          <span>D65 Glow</span>
        </label>
        {busy && stage && (
          <span className="stretch-busy">
            <Loader2 size={12} className="spin" /> {stage}
          </span>
        )}
        {note && <span className="stretch-busy">{note}</span>}
      </div>
      <div className={`panel astro-panel stretch-panel${lit ? " panel--focus" : ""}`}>
        <section className={groupClass("Grad remove")} data-group="Grad remove" onPointerDown={pick("Grad remove")} onContextMenu={menuOn("Grad remove")}>
          <PanelTitle name="Grad remove" />
          <div className="stretch-body">
            <div className="panel-switch-col stack-frames-switch">
              <div className="modeswitch panel-switch" role="tablist" aria-label="Gradient removal on or off">
                <span className="modeswitch__slider" style={{ transform: `translateY(${gradientOn ? 0 : 100}%)` }} aria-hidden="true" />
                {(groupChoices["Grad remove"] ?? []).map((c) => (
                  <button
                    key={c.label}
                    type="button"
                    role="tab"
                    aria-selected={c.on}
                    className={`modeswitch__option${c.on ? " modeswitch__option--on" : ""}`}
                    title={`${c.title} (${c.key} in this panel)`}
                    onClick={(e) => {
                      if (e.detail > 0) e.currentTarget.blur();
                      c.run();
                    }}
                  >
                    {keyed(c.label, c.key)}
                  </button>
                ))}
              </div>
            </div>
          </div>
        </section>
        <section className={groupClass("Noise")} data-group="Noise" onPointerDown={pick("Noise")} onContextMenu={menuOn("Noise")}>
          <PanelTitle name="Noise" />
          {rcButton("Noise")}
          <div className="stretch-body">
            {sliders("Noise")}
          </div>
        </section>
        <section className={groupClass("Stars")} data-group="Stars" onPointerDown={pick("Stars")} onContextMenu={menuOn("Stars")}>
          <PanelTitle name="Stars" />
          {rcButton("Stars")}
          <div className="stretch-body">
            <div className="stretch-side">
              {buttons("Stars")}
              {/* Exact | Soft as the top switch is (Chris, 8 Dec), under Separate stars; keys E and O still pick. */}
              <div className="modeswitch stretch-blend" role="tablist" aria-label="How the stars go back">
                <span className="modeswitch__slider" style={{ transform: `translateX(${choices.blend === "soft" ? 100 : 0}%)` }} aria-hidden="true" />
                {(groupChoices.Stars ?? [])
                  .filter((c) => c.keyOnly && !c.preview)
                  .map((c) => (
                    <button
                      key={c.label}
                      type="button"
                      role="tab"
                      aria-selected={c.on}
                      className={`modeswitch__option${c.on ? " modeswitch__option--on" : ""}`}
                      title={`${c.title} (${c.key} in this panel)`}
                      onClick={(e) => {
                        if (e.detail > 0) e.currentTarget.blur();
                        c.run();
                      }}
                    >
                      {keyed(c.label, c.key)}
                    </button>
                  ))}
              </div>
              {/* Preview only once the stars are separated (Chris, 9 Dec: hiding them ran StarNet with Separate stars off). */}
              {(groupChoices.Stars ?? [])
                .filter((c) => c.preview && choices.removeStars)
                .map((c) => (
                  <button
                    key={c.label}
                    type="button"
                    aria-pressed={c.on}
                    className={`mini-btn stretch-preview-btn${c.on ? " mini-btn--on" : ""}`}
                    title={`${c.title} (${c.key} in this panel)`}
                    onClick={(e) => {
                      if (e.detail > 0) e.currentTarget.blur();
                      c.run();
                    }}
                  >
                    {/* The eye before the word (Chris, 9 Dec): open while the stars show, crossed out when hidden. */}
                    {c.on ? <Eye size={12} aria-hidden="true" /> : <EyeOff size={12} aria-hidden="true" />}
                    {keyed(c.label, c.key)}
                  </button>
                ))}
              <span className="stack-go__note">{choices.rcStars ? "StarXTerminator, rc-astro.com" : "StarNet 2, starnetastro.com"}</span>
            </div>
            {/* Speed | Accuracy (Chris, 8 Dec): Edit's RAW | Creative switch, reading bottom to top, Speed first. StarNet's own
                modes, so not there with StarXTerminator. */}
            {!choices.rcStars && (
            <div className="panel-switch-col stack-frames-switch">
              <div className="modeswitch panel-switch" role="tablist" aria-label="Star removal: speed or accuracy">
                <span className="modeswitch__slider" style={{ transform: `translateY(${choices.starnetAccuracy ? 0 : 100}%)` }} aria-hidden="true" />
                {STARNET_MODES.map((m) => {
                  const on = Boolean(choices.starnetAccuracy) === m.accuracy;
                  return (
                    <button
                      key={m.label}
                      type="button"
                      role="tab"
                      aria-selected={on}
                      className={`modeswitch__option${on ? " modeswitch__option--on" : ""}`}
                      onClick={(e) => {
                        if (e.detail > 0) e.currentTarget.blur();
                        onChoices({ ...choices, starnetAccuracy: m.accuracy });
                      }}
                      title={m.title}
                    >
                      <span>{m.label}</span>
                    </button>
                  );
                })}
              </div>
            </div>
            )}
            {sliders("Stars")}
          </div>
        </section>
        <section className={groupClass("Deblur")} data-group="Deblur" onPointerDown={pick("Deblur")} onContextMenu={menuOn("Deblur")}>
          <PanelTitle name="Deblur" />
          {rcButton("Deblur")}
          <div className="stretch-body">
            {/* What it measured, left of the sliders (never above them: the panel keeps Edit's height). */}
            {deblurOn && deblur && !deblur.error && (
              <div className="stretch-side stretch-readout">
                <span title={`${deblur.starsFound} stars found; the blur was measured from the ${deblur.starsMeasured} cleanest; ${deblur.starsTightened} are tightened one by one, the very bright ones too`}>
                  {deblur.starsTightened} stars
                </span>
                <span title="The stars' width before Deblur (full width at half height), and how drawn out they are: both measured from this stack's own stars, cell by cell across the frame">
                  {deblur.width.toFixed(1)} px{deblur.elongation > 1.15 ? ` ×${deblur.elongation.toFixed(1)}` : ""}
                </span>
              </div>
            )}
            {deblurOn && deblur?.error && (
              <div className="stretch-side stretch-readout stretch-readout--warn" title={deblur.error}>
                <span>Not run</span>
                <span>too few stars</span>
              </div>
            )}
            {sliders("Deblur")}
          </div>
        </section>
        <section className={groupClass("Colour")} data-group="Colour" onPointerDown={pick("Colour")} onContextMenu={menuOn("Colour")}>
          <PanelTitle name="Colour" />
          <div className="stretch-body">
            {/* What the stack is: Broadband | HO | SHO, read bottom to top (only the types these files can be; none
                shown when there's only one). */}
            {(
            <div className="panel-switch-col stack-frames-switch">
              <div className={`modeswitch panel-switch${rows === 1 ? " panel-switch--one" : rows === 3 ? " panel-switch--three" : rows === 4 ? " panel-switch--four" : ""}`} role="tablist" aria-label="Colour: off, or what the stack is (Broadband, HO or SHO)">
                <span className="modeswitch__slider" style={{ transform: `translateY(${(colourOff ? types.length : Math.max(0, types.indexOf(type))) * 100}%)` }} aria-hidden="true" />
                {(groupChoices.Colour ?? [])
                  .filter((c) => c.keyOnly && !c.palette)
                  .map((c) => (
                    <button
                      key={c.label}
                      type="button"
                      role="tab"
                      aria-selected={c.on}
                      className={`modeswitch__option${c.on ? " modeswitch__option--on" : ""}`}
                      title={`${c.title} (${c.key} in this panel)`}
                      onClick={(e) => {
                        if (e.detail > 0) e.currentTarget.blur();
                        c.run();
                      }}
                    >
                      {keyed(c.label, c.key)}
                    </button>
                  ))}
              </div>
            </div>
            )}
            <div className="stretch-side">
              {/* The colour's look, two for every type: SHO's Hubble gold | standard, Broadband's Natural colour | Vivid
                  (Chris, 17 Dec), HO's Hubble HOO | Gold look (Chris, 22 Dec). */}
              {!colourOff && (
                <div className="modeswitch stretch-blend stretch-look" role="tablist" aria-label={LOOK_LABEL[type]}>
                  <span className="modeswitch__slider" style={{ transform: `translateX(${(type === "sho" ? choices.nbHubble === false : type === "ho" ? choices.hoLook === "gold" : Boolean(choices.vivid)) ? 100 : 0}%)` }} aria-hidden="true" />
                  {(groupChoices.Colour ?? [])
                    .filter((c) => c.palette)
                    .map((c) => (
                      <button
                        key={c.label}
                        type="button"
                        role="tab"
                        aria-selected={c.on}
                        className={`modeswitch__option${c.on ? " modeswitch__option--on" : ""}`}
                        title={`${c.title} (${c.key} in this panel)`}
                        onClick={(e) => {
                          if (e.detail > 0) e.currentTarget.blur();
                          c.run();
                        }}
                      >
                        {keyed(c.label, c.key)}
                      </button>
                    ))}
                </div>
              )}
              {buttons("Colour")}
              {/* The files being put together (a set, or a stack with its Ha), names on hover. */}
              {(nbSet || choices.haPath || haFound) && (
                <div className="stretch-nb-files" title={nbFileList(nbSet, choices.haPath ?? haFound).join("\n")}>
                  {nbFileList(nbSet, choices.haPath ?? haFound).map((p) => (
                    <span key={p}>{p.split(/[\\/]/).pop()}</span>
                  ))}
                </div>
              )}
            </div>
            {sliders("Colour")}
          </div>
        </section>
        <section className={groupClass("Stretch")} data-group="Stretch" onPointerDown={pick("Stretch")} onContextMenu={menuOn("Stretch")}>
          <PanelTitle name="Stretch" />
          <div className="stretch-body">
            {/* Six presets as thumbnails (a square from the centre each, Chris 7 Dec), a big histogram, then the
                Levels, which show the picked preset's black point and midtones. */}
            <div className="stretch-presets" role="radiogroup" aria-label="Stretch presets">
              {shownPresets.map((p) => {
                const t = presetThumbs?.find((x) => x.id === p.id);
                return (
                  <button
                    key={p.id}
                    type="button"
                    role="radio"
                    aria-checked={preset === p.id}
                    className={`stretch-preset${preset === p.id ? " stretch-preset--on" : ""}`}
                    title={`${p.title} (${p.key} in this panel; Shift+${panelKey("Stretch")} selects it)`}
                    onClick={() => pickPreset(p.id)}
                  >
                    {/* The engine makes them unturned; the rotate buttons' turn goes on here. */}
                    {t ? <img src={t.url} alt="" draggable={false} style={choices.quarter ? { transform: `rotate(${choices.quarter * 90}deg)` } : undefined} /> : <span className="stretch-preset__wait" />}
                    <span className="stretch-preset__name">{keyed(p.label, p.key)}</span>
                  </button>
                );
              })}
            </div>
            <Histogram bins={histogram} black={0} white={100} big />
            {sliders("Stretch")}
          </div>
        </section>
        <section className={`${groupClass("Next")} stack-go`} data-group="Next" onPointerDown={pick("Next")}>
          <PanelTitle name="Next" />
          <button
            type="button"
            className="stack-go__button stack-go__button--edit"
            onClick={() => {
              // StarNet 2 is compulsory (Chris, 6 Dec): without it, its question again (or why it can't).
              if (starnetReady || choices.rcStars) onToEdit();
              else if (starnetUnsupported) setNote("StarNet 2 has no version for this kind of computer, so Stretch can't finish here.");
              else setStarnetAsk(true);
            }}
            disabled={rendering}
            title="On to Edit: the whole stack rendered with these settings, saved as one 32-bit TIFF with two layers (Nebula, and the Stars screened on top), and opened in Edit"
          >
            {rendering ? <Loader2 size={26} className="spin" /> : <StarArrow />}
            <span>Edit</span>
          </button>
          <span className="stack-go__note">{rendering ? "rendering…" : "finish the look"}</span>
        </section>
      </div>
      {rcAsk && (
        <RcConnectDialog
          group={rcAsk.group}
          first={rcAsk.status}
          onReady={() => {
            rcOn(rcAsk.group);
            setRcAsk(null);
          }}
          onClose={() => setRcAsk(null)}
        />
      )}
      {ask && graxpert !== "unknown" && (starnetMissing || graxpert === "not-installed") && (
        <HelpersDialog
          helpers={[...(starnetMissing ? [STARNET] : []), ...(graxpert === "not-installed" ? [GRAXPERT] : [])]}
          onDone={(ok) => {
            const then = ask.then;
            setAsk(null);
            if (ok) {
              if (starnetMissing) {
                setStarnetReady(true);
                setStarnetMissing(false);
              }
              if (graxpert === "not-installed") setGraxpert("ready");
              onChoices(then ? { ...choices, [then]: true } : { ...choices });
            }
          }}
        />
      )}
    </>
  );
}
