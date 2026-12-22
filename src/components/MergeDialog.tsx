import { useState } from "react";
import { createPortal } from "react-dom";
import { Plus, X } from "lucide-react";
import { astroStackKind } from "../api";
import { isTiffPath, outsideTiffPaused, STRETCH_FILE_EXTENSIONS, STRETCH_FILE_FILTER, STRETCH_TAKES_OUTSIDE_TIFFS } from "../stretch";

/**
 * Stretch's Import and merge (Chris, 8 Dec; 10 Dec: preloaded, and broadband too): stacked files, one per filter,
 * put together in Stretch's Colour. One row per file: the file and what it is (Broadband, Ha, OIII, SII, or mono L, R, G, B). + adds
 * a row, × takes one off. Opened by hand it starts empty; opened from a stack that has partners from the same
 * Stack run, it comes up with them already filled in and typed, to correct if anything is wrong (Chris, 10 Dec:
 * "preload the combine menu with the options selected, that way user can correct them if they're wrong").
 * Files from elsewhere are lined up by their stars first (the Rust side's `astro_align_stacks`); a set left as
 * it was preloaded (one Stack run: one grid already) isn't. Mono R, G and B (and L) stacks (Chris, 12 Dec) are put
 * together into one colour stack first, which then stands where a broadband stack would. Dual-band colour stacks
 * (Chris, 15 Dec: "build it anyway in case people want the stacked file to merge with something else"): an HO
 * (Ha + OIII filter) stack, with an SO (SII + OIII filter) one or not, go on their own: HO + SO are saved as one
 * SHO file and opened as SHO, an HO alone opens as HO. Broadband + HO (Chris, 17 Dec: e.g. an RGB stack and a Seestar's
 * LP stack of the same target): the broadband stack stays the base, the HO is split into its Ha and OIII, which go
 * in as a mono Ha + OIII set's do (Natural, with their starlight out).
 */

export type MergeKind = "rgb" | "ha" | "oiii" | "sii" | "l" | "r" | "g" | "b" | "ho" | "so";
const KINDS: { id: MergeKind; label: string; title: string }[] = [
  { id: "rgb", label: "Broad", title: "Broadband: a colour stack shot with a UV/IR-cut or no filter, its real colours and stars (RGB, one-shot colour)" },
  { id: "ha", label: "Ha", title: "Ha: a mono stack shot through a hydrogen-alpha filter (Hα, 656.3 nm)" },
  { id: "oiii", label: "OIII", title: "OIII: a mono stack shot through an oxygen filter ([O III], 500.7 nm)" },
  { id: "sii", label: "SII", title: "SII: a mono stack shot through a sulphur filter ([S II], 671.6 nm)" },
  // Mono colour filters (Chris, 12 Dec): R, G and B put together into one colour stack, with L for its detail.
  { id: "l", label: "L", title: "L: a mono stack shot through a luminance (clear) filter, for the detail (LRGB)" },
  { id: "r", label: "R", title: "R: a mono stack shot through a red filter" },
  { id: "g", label: "G", title: "G: a mono stack shot through a green filter" },
  { id: "b", label: "B", title: "B: a mono stack shot through a blue filter" },
  // Dual-band colour stacks (Chris, 15 Dec).
  { id: "ho", label: "HO", title: "HO: a colour stack shot through a dual-band Ha + OIII filter (L-eXtreme, L-eNhance, Duo-Band …)" },
  { id: "so", label: "SO", title: "SO: a colour stack shot through a dual-band SII + OIII filter (goes with an HO stack, for SHO)" },
];
/** The mono colour filters: three of them (R, G, B) make one colour stack. */
const MONO_RGB: MergeKind[] = ["r", "g", "b"];

export interface MergeRow {
  path: string | null;
  kind: MergeKind | null;
}

/** What Import and merge hands on: each kind's file, and whether they need lining up first. */
export interface MergeResult {
  rgb: string | null;
  ha: string | null;
  oiii: string | null;
  sii: string | null;
  /** Mono R, G, B (all three or none) and L (only with them): one colour stack, in place of `rgb`. */
  red: string | null;
  green: string | null;
  blue: string | null;
  lum: string | null;
  /** Dual-band colour stacks: HO (Ha + OIII) alone, with SO (SII + OIII) for SHO, or with a broadband stack (or
   * mono R, G and B) as its lines; never with mono line stacks. */
  ho: string | null;
  so: string | null;
  align: boolean;
}

/** A filter named in a file's name ("Bubble_Ha.fits", "M16-OIII-stack.fit", "NGC7000_S2.fits"), if any. */
export function kindFromName(path: string): MergeKind | null {
  const n = (path.split(/[\\/]/).pop() ?? path).replace(/\.[^.]+$/, "").toLowerCase();
  const words = n.split(/[^a-z0-9]+/);
  // Dual-band colour stacks ("Veil_HO.fits", "Heart-SO.fit"): Stack's Dual-band SHO names them so.
  if (words.some((w) => w === "ho" || w === "hoo" || w === "haoiii")) return "ho";
  if (words.some((w) => w === "so" || w === "sioiii")) return "so";
  if (words.some((w) => w === "oiii" || w === "o3")) return "oiii";
  if (words.some((w) => w === "sii" || w === "s2")) return "sii";
  if (words.some((w) => w === "ha" || w === "halpha" || w === "h")) return "ha";
  if (words.some((w) => w === "rgb" || w === "lrgb" || w === "osc" || w === "broadband" || w === "stack")) return "rgb";
  // Mono colour filters ("M42_Red.fits", "M42-L.fit", "M42_Lum.fits").
  if (words.some((w) => w === "l" || w === "lum" || w === "luminance")) return "l";
  if (words.some((w) => w === "r" || w === "red")) return "r";
  if (words.some((w) => w === "g" || w === "green")) return "g";
  if (words.some((w) => w === "b" || w === "blue")) return "b";
  return null;
}

/** What's wrong with the rows for merging (null: they can go), as said under them. */
export function mergeProblem(rows: MergeRow[]): string | null {
  const of = (k: MergeKind) => rows.filter((r) => r.kind === k && r.path);
  const twice = KINDS.find((k) => of(k.id).length > 1);
  const has = (k: MergeKind) => of(k).length > 0;
  // Mono R, G and B (with L or not) stand in for a broadband stack: all three, never beside a broadband one.
  const monoRgb = MONO_RGB.some(has);
  const colour = has("rgb") || monoRgb;
  const lines = has("ha") || has("oiii") || has("sii");
  return twice
    ? `Two files are marked ${twice.label}: one of each.`
    : rows.some((r) => r.path && !r.kind)
      ? "Say what each file is."
      : has("so") && !has("ho")
        ? "SO needs an HO stack beside it."
        : has("so") && KINDS.some((k) => k.id !== "ho" && k.id !== "so" && has(k.id))
          ? "HO and SO stacks go on their own: an HO stack, with an SO one for SHO."
          : has("ho") && lines
            ? "An HO stack goes on its own, with an SO stack, or with a broadband stack: not with Ha, OIII or SII stacks."
            : has("ho") && !colour && !has("l")
              ? null
              : monoRgb && !MONO_RGB.every(has)
              ? "R, G and B go together: add all three."
              : has("l") && !monoRgb
                ? "L needs R, G and B stacks beside it."
                : monoRgb && has("rgb")
                  ? "One colour source: a broadband stack, or R, G and B stacks, not both."
                  : has("ho")
                    ? null
                    : monoRgb && !has("ha") && !has("oiii") && !has("sii")
                    ? null
                    : !has("ha")
                      ? `Needs an Ha stack (with OIII, or with ${monoRgb ? "R, G and B" : "a broadband stack"}), or an HO stack.`
                      : !has("oiii") && !colour
                        ? "Needs an OIII stack or a broadband stack beside the Ha."
                        : has("sii") && !has("oiii")
                          ? "SII needs an OIII stack too."
                          : null;
}

/** The rows as Import and merge hands them on: the first file of each kind. */
export function mergeResultOf(rows: MergeRow[], align: boolean): MergeResult {
  const first = (k: MergeKind) => rows.find((r) => r.kind === k && r.path)?.path ?? null;
  return { rgb: first("rgb"), ha: first("ha"), oiii: first("oiii"), sii: first("sii"), red: first("r"), green: first("g"), blue: first("b"), lum: first("l"), ho: first("ho"), so: first("so"), align };
}

export default function MergeDialog({ initial, alignAlways = false, onMerge, onClose }: { initial?: MergeRow[] | null; alignAlways?: boolean; onMerge: (r: MergeResult) => void; onClose: () => void }) {
  const preloaded = Boolean(initial && initial.length);
  const [rows, setRows] = useState<MergeRow[]>(
    preloaded
      ? initial!
      : [
          { path: null, kind: "ha" },
          { path: null, kind: "oiii" },
        ],
  );
  // Any file picked by hand, or a type changed: from elsewhere, so lined up by its stars.
  // Stacks from different sessions are lined up even untouched (`alignAlways`).
  const [touched, setTouched] = useState(!preloaded || alignAlways);
  // A TIFF picked while they're paused: said under the rows, the row left as it was.
  const [refused, setRefused] = useState<string | null>(null);
  const browse = async (i: number) => {
    const { open } = await import("@tauri-apps/plugin-dialog");
    // Stacks only: FITS (TIFFs from other stackers paused, Chris 12 Dec; were FITS or a 16 / 32-bit TIFF, 10 Dec).
    const picked = await open({ multiple: false, filters: [{ name: STRETCH_FILE_FILTER, extensions: STRETCH_FILE_EXTENSIONS }] });
    if (typeof picked !== "string") return;
    if (!STRETCH_TAKES_OUTSIDE_TIFFS && isTiffPath(picked)) {
      setRefused(outsideTiffPaused(picked));
      return;
    }
    setRefused(null);
    setTouched(true);
    // Its type from its name, else from its header (FILTER, or a 3-plane colour stack), as the rows Stretch fills in
    // itself are guessed (Chris, 12 Dec: "will it autodetect the stack type"); else the row's type as it was.
    const guessed = kindFromName(picked) ?? (((await astroStackKind(picked).catch(() => null)) as MergeKind | null) ?? null);
    setRows((rs) => rs.map((r, j) => (j === i ? { path: picked, kind: guessed ?? r.kind } : r)));
  };
  const problem = mergeProblem(rows);
  const merge = () => {
    if (problem) return;
    onMerge(mergeResultOf(rows, touched));
  };
  const name = (p: string) => p.split(/[\\/]/).pop();
  return createPortal(
    <div
      className="starnet-dialog"
      role="dialog"
      aria-modal="true"
      aria-label="Import and merge"
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Escape") onClose();
      }}
    >
      <div className="starnet-dialog__box terminal merge-dialog">
        <div className="terminal__line terminal__line--title">{preloaded ? "COMBINE // found with this stack" : "IMPORT AND MERGE // stacks you already have"}</div>
        <p>
          {preloaded
            ? "These were stacked together. Check what each one is, then merge (or cancel to stretch the one you opened on its own)."
            : "One stacked file per filter. They're lined up by their stars, then put together in Stretch's Colour."}
        </p>
        <div className="merge-dialog__rows">
          {rows.map((r, i) => (
            <div className="merge-dialog__row" key={i}>
              <button type="button" className="terminal__alt merge-dialog__file" title={r.path ?? "Choose the stacked file"} onClick={() => void browse(i)}>
                {r.path ? name(r.path) : "browse…"}
              </button>
              {/* What the file is, a switch in the top switch's look (Chris, 9 Dec: a type toggle; 12 Dec: L, R, G, B too). */}
              <div className="modeswitch merge-dialog__kind" role="tablist" aria-label="What this file is">
                {r.kind && <span className="modeswitch__slider" style={{ transform: `translateX(${KINDS.findIndex((k) => k.id === r.kind) * 100}%)` }} aria-hidden="true" />}
                {KINDS.map((k) => (
                  <button
                    key={k.id}
                    type="button"
                    role="tab"
                    aria-selected={r.kind === k.id}
                    className={`modeswitch__option${r.kind === k.id ? " modeswitch__option--on" : ""}`}
                    title={k.title}
                    onClick={(e) => {
                      if (e.detail > 0) e.currentTarget.blur();
                      if (r.kind !== k.id) setTouched(true);
                      setRows((rs) => rs.map((x, j) => (j === i ? { ...x, kind: k.id } : x)));
                    }}
                  >
                    {k.label}
                  </button>
                ))}
              </div>
              <button type="button" className="merge-dialog__remove" title="Take this row off" aria-label="Take this row off" onClick={() => setRows((rs) => rs.filter((_, j) => j !== i))}>
                <X size={13} />
              </button>
            </div>
          ))}
          {rows.length < KINDS.length && (
            <button
              type="button"
              className="terminal__alt merge-dialog__add"
              title="Add another file"
              onClick={() => setRows((rs) => [...rs, { path: null, kind: KINDS.find((k) => !rs.some((r) => r.kind === k.id))?.id ?? null }])}
            >
              <Plus size={13} /> add a file
            </button>
          )}
        </div>
        {refused ? <p className="merge-dialog__problem">{refused}</p> : problem && rows.some((r) => r.path) && <p className="merge-dialog__problem">{problem}</p>}
        <div className="starnet-dialog__actions">
          <button type="button" className="terminal__prompt" onClick={merge} disabled={Boolean(problem)}>
            {"> merge"}
          </button>
          <button type="button" className="terminal__alt" onClick={onClose}>
            {"> cancel"}
          </button>
        </div>
      </div>
    </div>,
    document.body,
  );
}
