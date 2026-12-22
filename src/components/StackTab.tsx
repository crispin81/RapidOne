import { useEffect, useRef, useState } from "react";
import { Undo2 } from "lucide-react";

/** The folder part of a path (either slash). */
const folderOfPath = (p: string) => p.slice(0, Math.max(p.lastIndexOf("/"), p.lastIndexOf("\\")));
import { Plus, X } from "lucide-react";
import { DwarfLabIcon, SeestarIcon } from "./ScopeIcons";
import { astroScanFolder, astroStack, astroStackCancel, astroStackDwarf, astroStackManual, onAstroStackProgress, onAstroStackRefine } from "../api";
import VSlider from "./VSlider";
import StackTunnel from "./StackTunnel";
import TypedLine from "./TypedLine";
import {
  FRAME_EXTENSIONS,
  SIGMA_LOW,
  sigmaHighOf,
  CAPTURES,
  LAND_CAPTURES,
  captureOf,
  makesSeveralStacks,
  reuses,
  STACK_DEFAULTS,
  STACK_GROUPS,
  STACK_KINDS,
  openKind,
  fileName,
  folderProblems,
  readyToStack,
  setsFor,
  stackRoot,
  summaryLine,
  dwarfLineOf,
  type DwarfLine,
  type FolderSummary,
  type StackProgress,
  type StackResult,
  type FrameSet,
  type StackSession,
} from "../stack";

/**
 * Astro mode's Stack tab. It opens straight on the frames (no tunnel, no question,
 * Chris 26 Nov), with a Landscape | Deep space switch at the top; each frame set
 * is added from a file picker,
 * and the stacking settings in a bottom panel in Edit's style. No stacking yet:
 * the Stack button only moves on to Stretch until the engine exists.
 */
/** Which of seiza's refining passes is running, from its last line ("reintegrate estimating …",
 * "reintegrate refining …"): pass 1 of 2, then 2 of 2. */
function refinePass(last: StackProgress | null): string {
  const t = last?.kind === "info" ? last.text.toLowerCase() : "";
  if (t.includes("refin")) return "pass 2 of 2";
  if (t.includes("estimat")) return "pass 1 of 2";
  return "starting";
}

/** A frame's name made readable: the time it was taken (Seestar names end _YYYYMMDD-HHMMSS),
 * else the name without "Light_". */
function frameLabel(file: string | null | undefined): string {
  const f = file ?? "";
  const m = f.match(/_(\d{4})(\d{2})(\d{2})-(\d{2})(\d{2})(\d{2})$/);
  if (!m) return f.replace(/^Light_/, "");
  const months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
  return `frame ${Number(m[3])} ${months[Number(m[2]) - 1] ?? m[2]} ${m[4]}:${m[5]}:${m[6]}`;
}

/** seiza's fit for a frame in plain words: "1580 stars, 0.323px RMS, …" → "1580 stars · aligned to 0.32 px". */
function frameFit(text: string): string {
  const stars = text.match(/(\d+) stars/)?.[1];
  const rms = text.match(/([\d.]+)px RMS/)?.[1];
  if (!stars) return text.split(", ").slice(0, 2).join(", ");
  return rms ? `${stars} stars · aligned to ${Number(rms).toFixed(2)} px` : `${stars} stars`;
}

/** Seconds as m:ss. */
function clock(sec: number): string {
  const t = Math.max(0, Math.floor(sec));
  return `${Math.floor(t / 60)}:${String(t % 60).padStart(2, "0")}`;
}


/** Frames switch, top to bottom (it reads bottom to top, like Edit's RAW | Creative): All is the default, at the bottom. */
const FRAME_SELECT: { id: "all" | "best"; label: string; title: string }[] = [
  { id: "best", label: "Best", title: "Best: cloudy, trailed or soft frames are left out first, then the rest are weighted. Satellite and plane trails are still removed pixel by pixel (sigma clipping, set by Trails)" },
  { id: "all", label: "All", title: "All: every frame that lines up goes in, noisier ones counting for less. Satellite and plane trails are still removed pixel by pixel (sigma clipping, set by Trails)" },
];
/** Stack's pickers remember where they were (Chris, 8 Dec): per box, and the last one used by any box. */
const STACK_FOLDER_KEY = "rapidone.astro.stackFolder";
function startFolder(setId: string): string | undefined {
  try {
    return localStorage.getItem(`${STACK_FOLDER_KEY}.${setId}`) ?? localStorage.getItem(`${STACK_FOLDER_KEY}.last`) ?? undefined;
  } catch {
    return undefined;
  }
}
function rememberFolder(setId: string, folder: string) {
  try {
    localStorage.setItem(`${STACK_FOLDER_KEY}.${setId}`, folder);
    localStorage.setItem(`${STACK_FOLDER_KEY}.last`, folder);
  } catch {
    // No storage: the picker opens where the system puts it.
  }
}

/** A DwarfLab session's switch (Chris, 14 Dec): Broadband, HO or SO; HO and SO sessions together stack into SHO. */
const DWARF_LINES: [DwarfLine, string, string][] = [
  ["broadband", "Broadband", "Broadband: the Astro filter, full colour"],
  ["ho", "HO", "HO: the Ha + OIII dual-band filter (Duo-Band). With an SO session too, the two stack into SHO"],
  ["so", "SO", "SO: the SII + OIII filter (Draco SHO edition). With an HO session too, the two stack into SHO"],
];

export default function StackTab({
  session,
  onSession,
  onStacked,
  onGroupMenu,
  result,
  onResult,
}: {
  session: StackSession;
  onSession: (s: StackSession) => void;
  /** On to Stretch, with the finished stack (none while only Manual frames are set: their engine comes later). */
  /** `combine`: every stack of the run, when Auto-combine multiple stacks is ticked: straight on to Combine. */
  onStacked: (result: StackResult | null, combine?: string[]) => void;
  /** Right-click on a group: Edit's "Reset <group> settings" menu (Chris, 7 Dec). */
  onGroupMenu?: (name: string, x: number, y: number, reset: () => void) => void;
  /** The last finished stack, kept by App so it outlasts a tab switch. */
  result: StackResult | null;
  onResult: (r: StackResult | null) => void;
}) {
  // Landscape is "coming soon" (Chris, 11 Dec): a session remembered on it opens on Deep space.
  if (openKind(session.kind) !== session.kind) session = { ...session, kind: openKind(session.kind) };
  const kind = session.kind;
  const sets = setsFor(session);
  // What's in each device folder (headers only, read by the Rust side): Seestar's and DwarfLab's sessions.
  const [summaries, setSummaries] = useState<Record<string, FolderSummary | string>>({});
  const ready = readyToStack(session, summaries);
  // A stack running with seiza (Seestar folders first): its progress lines and counters.
  const [running, setRunning] = useState(false);
  const [lines, setLines] = useState<StackProgress[]>([]);
  // How far seiza has read the frames before stacking (its "reading" lines).
  const [reading, setReading] = useState<string | null>(null);
  const [last, setLast] = useState<StackProgress | null>(null);
  // Time since the stack started, and when seiza's refining passes began (for the readout).
  const [elapsed, setElapsed] = useState(0);
  // How far through refining (0–1), when the Rust side can measure it.
  const [refineTarget, setRefinePct] = useState<number | null>(null);
  // Shown steadily (Chris, 30 Nov: "averaging it out"): seiza reads in bursts, so the number on
  // screen eases towards the measured value, and creeps on at the pace so far between bursts.
  const [refinePct, setRefineShown] = useState<number | null>(null);
  const refineLive = useRef({ target: null as number | null, t0: 0 });
  refineLive.current.target = refineTarget;
  useEffect(() => {
    if (!running) {
      setRefineShown(null);
      return;
    }
    const t = window.setInterval(() => {
      const live = refineLive.current;
      if (live.target === null) return;
      if (!live.t0) live.t0 = Date.now();
      setRefineShown((cur) => {
        const shown = cur ?? 0;
        const secs = (Date.now() - live.t0) / 1000;
        // The pace so far (target per second), to keep moving while the measure waits for the next burst.
        const pace = secs > 2 ? live.target! / secs : 0;
        const toward = shown + (live.target! - shown) * 0.08;
        const creep = Math.min(shown + pace * 0.25 * 0.6, live.target! + 0.04);
        return Math.min(0.99, Math.max(shown, toward, creep));
      });
    }, 250);
    return () => {
      window.clearInterval(t);
      refineLive.current.t0 = 0;
    };
  }, [running]);
  const [refineStart, setRefineStart] = useState<number | null>(null);
  useEffect(() => {
    if (!running) return;
    const t0 = Date.now();
    setElapsed(0);
    setRefineStart(null);
    const t = window.setInterval(() => setElapsed((Date.now() - t0) / 1000), 1000);
    return () => window.clearInterval(t);
  }, [running]);
  const framesDone = last && last.total > 1 ? Math.min(1, (last.accepted + last.rejected) / (last.total - 1)) : 0;
  // Refining: every frame is in (the reference isn't counted), or seiza says it's integrating.
  const refining = running && Boolean(last) && (framesDone >= 1 || (last?.kind === "info" && /reintegrat|refin|integrat|normali/i.test(last.text)));
  useEffect(() => {
    if (refining && refineStart === null) setRefineStart(elapsed);
  }, [refining, refineStart, elapsed]);
  // The readout's frame lines, at most one new one every 1.3 s, so each has time to type itself out
  // (seiza can report several frames a second).
  // The readout's frame lines are seiza's real frames (the animation only ever shows some of them:
  // Chris, 30 Nov), the newest one at most every 1.3 s so each has time to type out. During refining
  // seiza reports no frames, so they rest and the refining line counts up instead.
  const [typedLines, setTypedLines] = useState<{ n: number; p: StackProgress }[]>([]);
  const lineSeq = useRef(0);
  const latestLines = useRef(lines);
  latestLines.current = lines;
  useEffect(() => {
    if (!running) return;
    let shown: StackProgress | null = null;
    const t = window.setInterval(() => {
      const l = latestLines.current;
      const newest = l[l.length - 1];
      if (!newest || newest === shown) return;
      shown = newest;
      lineSeq.current += 1;
      const n = lineSeq.current;
      setTypedLines((cur) => [...cur.slice(-1), { n, p: newest }]);
    }, 1280);
    return () => window.clearInterval(t);
  }, [running]);
  const [error, setError] = useState<string | null>(null);
  // Frames with thumbnails, waiting for the tunnel animation to fly them in.
  const tunnelQueue = useRef<StackProgress[]>([]);
  const capture = captureOf(session);
  // Auto-combine multiple stacks: shown only for a setup that makes several (astro: hidden, never greyed).
  const severalStacks = makesSeveralStacks(session);
  const autoCombine = severalStacks && session.autoCombine !== false;
  const seestar = kind === "deep" && capture.id === "seestar" ? (session.frames.seestarSub ?? [])[0] : undefined;
  // DwarfLab: the picked session folders (all stacked into one) and CALI_FRAME, if picked.
  const dwarf = kind === "deep" && capture.id === "draco" ? (session.frames.dracoRaw ?? []) : [];
  // Each DwarfLab session's Broadband | HO | SO: as set on its switch, else what its files say.
  const dwarfLine = (folder: string): DwarfLine => {
    const set = session.dwarfLines?.[folder];
    if (set) return set;
    const sum = summaries[folder];
    return dwarfLineOf(folder, sum && typeof sum !== "string" ? sum.filters : null);
  };
  const dwarfLines = () => Object.fromEntries(dwarf.map((f) => [f, dwarfLine(f)]));
  // A manual capture's rows as seiza runs: each row's frames and calibration folders ("Reuse from" honoured).
  const manualRows = () => {
    const first = (id: string) => session.frames[id as keyof typeof session.frames]?.[0] ?? null;
    return capture.rows
      .map((r, i) => {
        const main = r.sets[0];
        const lights = first(main.id);
        if (!lights) return null;
        const cal = (label: string) => {
          const s = r.sets.find((x) => x.label === label);
          if (!s) return null;
          if (s.reuseFrom && reuses(session, s)) return first(s.reuseFrom);
          return first(s.id);
        };
        // Mono narrowband's and mono LRGB's rows are all named by their filter (Chris, 8 Dec: "<shoot>_Ha", not
        // "<shoot>_stack"; 12 Dec: "<shoot>_Lum", "_Red" …), so Stretch knows the set and Combine puts it together;
        // elsewhere the first row is the colour stack.
        const colourFirst = i === 0 && capture.id !== "nb" && capture.id !== "lrgb";
        const filterName = main.id === "lum" ? "Lum" : main.label.replace(/[^A-Za-z0-9+]/g, "");
        // Dual-band (Chris, 15 Dec): the Ha+OIII stack says so in its header, so Stretch opens it as HO whatever the
        // frames' FILTER says (camera RAW frames have none).
        // Dual-band SHO (Chris, 15 Dec): the two are saved as <shoot>_HO and <shoot>_SO (SO marked too), and Stack
        // puts them together as one <shoot>_SHO file, which it opens; each stack stays for Import and merge.
        const sho = capture.id === "duo2";
        // Every row says what it is in its stack's header (Chris, 15 Dec: "can you check and settle it then?"), so
        // Stretch never has to guess one of ours: colour rows broadband, mono rows their filter.
        const MONO_LINE: Record<string, string> = { ha: "Ha", oiii: "OIII", sii: "SII", lum: "L", red: "R", green: "G", blue: "B" };
        const line =
          (capture.id === "duo" || sho) && main.id === "hao"
            ? "HO"
            : sho && main.id === "sio"
            ? "SO"
            : main.id === "lights" || main.id === "stars"
            ? "broadband"
            : (MONO_LINE[main.id] ?? null);
        const name = sho && line ? line : colourFirst ? "stack" : filterName;
        return { name, lights, darks: cal("Darks"), flats: cal("Flats"), bias: cal("Bias"), line };
      })
      .filter((r): r is NonNullable<typeof r> => r !== null);
  };
  const runStack = async () => {
    const manual = !seestar && !capture.device && kind === "deep" && root;
    if (!seestar && !dwarf.length && !manual) {
      onStacked(null); // Landscape: no engine yet, move on as before.
      return;
    }
    setRunning(true);
    setError(null);
    setLines([]);
    setTypedLines([]);
    setLast(null);
    onResult(null);
    tunnelQueue.current = [];
    setRefinePct(null);
    const unRefine = await onAstroStackRefine((f) => setRefinePct(f));
    setReading(null);
    const un = await onAstroStackProgress((p) => {
      // Reading the frames (seiza silent, scoring them): its own line under the tunnel, not a frame.
      if (p.kind === "reading") {
        setReading(p.text);
        return;
      }
      if (p.thumb) tunnelQueue.current.push(p);
      setLast(p);
      if (p.kind !== "info") setLines((l) => [...l.slice(-7), p]);
    });
    try {
      // Sigma only, Low fixed (Chris, 7 Dec); older sessions' Average/Median and Low are ignored.
      const sl = SIGMA_LOW;
      const sh = sigmaHighOf(session.settings);
      const keep = session.frameSelect === "best" ? 50 : 100;
      let all: StackResult[] = [];
      const r = seestar
        ? await astroStack(seestar, "sigma", sl, sh, keep)
        : dwarf.length
        ? await astroStackDwarf(dwarf, dwarfLines(), session.frames.dracoCali?.[0] ?? null, "sigma", sl, sh, keep)
        : // Every row stacked onto the first row's grid; Stretch opens the first (the colour stack) and
          // finds the others beside it (M42_stack.tif, M42_Ha.tif).
          (all = await astroStackManual(root!, manualRows(), "sigma", sl, sh, keep))[0];
      // The left-out frames (known only at the end) drop out of the tunnel first, one by one.
      const leftOut = () => tunnelQueue.current.some((q) => q.kind === "rejected");
      if (leftOut()) {
        while (leftOut()) await new Promise((ok) => window.setTimeout(ok, 300));
        await new Promise((ok) => window.setTimeout(ok, 2600));
      }
      if (r) onResult(r);
      // Auto-combine multiple stacks (Chris, 15 Dec): more than one stack made, straight on, no "on to Stretch".
      if (r && autoCombine && all.length > 1) onStacked(r, all.map((x) => x.tif));
    } catch (e) {
      setError(String(e));
    } finally {
      un();
      unRefine();
      setRunning(false);
    }
  };
  const problems = folderProblems(session, summaries);
  const root = stackRoot(session);
  const seestarFolders = [...(session.frames.seestarSub ?? []), ...(session.frames.dracoRaw ?? [])];
  useEffect(() => {
    for (const folder of seestarFolders) {
      if (summaries[folder] !== undefined) continue;
      setSummaries((m) => ({ ...m, [folder]: "reading…" }));
      astroScanFolder(folder)
        .then((sum) => setSummaries((m) => ({ ...m, [folder]: sum })))
        .catch((e) => setSummaries((m) => ({ ...m, [folder]: `couldn't read: ${e}` })));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [seestarFolders.join("\n")]);
  const setFrames = (id: FrameSet["id"], paths: string[]) => onSession({ ...session, frames: { ...session.frames, [id]: paths } });

  const addFrames = async (set: FrameSet) => {
    const { open } = await import("@tauri-apps/plugin-dialog");
    // The picker opens where this box's frames last came from, else where any box's did (Chris, 8 Dec: no
    // navigating every time).
    const defaultPath = startFolder(set.id);
    const chosen = set.folders
      ? await open({ directory: true, multiple: true, title: `Choose ${set.folderHint ?? set.label}`, ...(defaultPath ? { defaultPath } : {}) })
      : await open({
          multiple: true,
          title: `Add ${set.label.toLowerCase()} frames`,
          filters: [{ name: "RAW, TIFF and FITS frames", extensions: FRAME_EXTENSIONS }],
          ...(defaultPath ? { defaultPath } : {}),
        });
    const picked = chosen ? (Array.isArray(chosen) ? chosen : [chosen]) : [];
    if (!picked.length) return;
    rememberFolder(set.id, folderOfPath(picked[0]) || picked[0]);
    const have = session.frames[set.id] ?? [];
    setFrames(set.id, [...have, ...picked.filter((p) => !have.includes(p))]);
  };

  // A box that can take another row's darks or bias: "Reuse from …" (unticked by default; ticked, it takes that row's).
  const sourceOf = (f: FrameSet) => setsFor(session).find((x) => x.id === f.reuseFrom);
  const rowName = (id: string | undefined) => capture.rows.find((r) => r.sets.some((x) => x.id === id))?.label.replace(" (optional)", "") ?? "";
  const ReuseBox = ({ f }: { f: FrameSet }) => (
    <label className="check stack-set__reuse" title={`Use the ${rowName(f.reuseFrom)} row's ${f.label.toLowerCase()} here (the usual case: the same exposure and gain)`}>
      <input type="checkbox" checked={reuses(session, f)} onChange={(e) => onSession({ ...session, reuse: { ...session.reuse, [f.id]: e.target.checked } })} aria-label={`Reuse from ${rowName(f.reuseFrom)}`} />
      <span>{`Reuse from ${rowName(f.reuseFrom)}`}</span>
    </label>
  );
  const renderSet = (set: FrameSet) => {
    const reusable = Boolean(set.reuseFrom);
    const reuse = reuses(session, set);
    const frames = reuse ? [] : (session.frames[set.id] ?? []);
    const src = sourceOf(set);
    const haSet = src ? (session.frames[src.id] ?? []) : [];
    if (reuse)
      return (
        <section key={set.id} className="stack-set stack-set--reused">
          <header className="stack-set__head">
            <span className="stack-set__name">{set.label}</span>
            <span className="stack-set__count">{`from ${rowName(set.reuseFrom)}`}</span>
          </header>
          <p className="stack-set__about">
            {haSet.length ? `Using ${rowName(set.reuseFrom)}'s ${set.label.toLowerCase()} (${haSet.length} frame${haSet.length === 1 ? "" : "s"})` : `${rowName(set.reuseFrom)} has no ${set.label.toLowerCase()} yet`}
          </p>
          <ReuseBox f={set} />
        </section>
      );
    return (
      <section key={set.id} className={`stack-set${set.required && !frames.length ? " stack-set--needed" : ""}${problems[set.id] ? " stack-set--problem" : ""}`}>
        <header className="stack-set__head" title={set.folders ? set.about : undefined}>
          <span className="stack-set__name">{set.label}</span>
          <span className="stack-set__count">{frames.length ? `${frames.length} ${set.folders ? "folder" : "frame"}${frames.length === 1 ? "" : "s"}` : set.required ? "needed" : "optional"}</span>
        </header>
        {/* Smart scope folders: what to pick is a hover note on the box's name (Chris, 30 Nov), not text under it. */}
        {!set.folders && <p className="stack-set__about">{set.about}</p>}
        {problems[set.id] && <p className="stack-set__problem">{problems[set.id]}</p>}
        <ul className="stack-set__list">
          {frames.map((p) => (
            <li key={p} title={p}>
              <span>
                {fileName(p)}
                {(set.id === "seestarSub" || set.id === "dracoRaw") && summaries[p] !== undefined && (
                  <small className="stack-set__summary">{typeof summaries[p] === "string" ? (summaries[p] as string) : summaryLine(summaries[p] as FolderSummary)}</small>
                )}
                {/* DwarfLab (Chris, 14 Dec): what the session was shot through, set from its files; HO + SO = SHO. */}
                {set.id === "dracoRaw" && (
                  <span className="stack-set__lines" role="group" aria-label="Filter">
                    {DWARF_LINES.map(([id, label, title]) => (
                      <button
                        key={id}
                        type="button"
                        className={`mini-btn${dwarfLine(p) === id ? " mini-btn--on" : ""}`}
                        title={title}
                        aria-pressed={dwarfLine(p) === id}
                        onClick={() => onSession({ ...session, dwarfLines: { ...(session.dwarfLines ?? {}), [p]: id } })}
                      >
                        {label}
                      </button>
                    ))}
                  </span>
                )}
              </span>
              <button type="button" aria-label={`Remove ${fileName(p)}`} title="Remove this frame" onClick={() => setFrames(set.id, frames.filter((f) => f !== p))}>
                <X size={11} />
              </button>
            </li>
          ))}
        </ul>
        <div className="stack-set__actions">
          <button type="button" onClick={() => void addFrames(set)}>
            <Plus size={13} /> {set.folders ? "Add folder" : "Add frames"}
          </button>
          {frames.length > 0 && (
            <button type="button" onClick={() => setFrames(set.id, [])} title={`Clear every ${set.label.toLowerCase()} frame`}>
              Clear
            </button>
          )}
        </div>
        {reusable && <ReuseBox f={set} />}
      </section>
    );
  };

  return (
    <div className="module-host astro-tab">
      <div className="astro-tab__screen stack-screen">
        <div className="stack-head">
          <span className="stack-head__title">STACK</span>
          {/* What was shot: switches the frame sets below (frames added are kept per set). */}
          <div className={`modeswitch stack-kind${STACK_KINDS.some((k) => k.soon) ? " stack-kind--soon" : ""}`} role="tablist" aria-label="What did you shoot?">
            <span className="modeswitch__slider" style={{ transform: `translateX(${STACK_KINDS.findIndex((k) => k.id === kind) * 100}%)` }} aria-hidden="true" />
            {STACK_KINDS.map((k) => (
              <button
                key={k.id}
                type="button"
                role="tab"
                aria-selected={kind === k.id}
                // Coming soon: disabled, so no click, no Tab stop and no Enter/Space (Chris, 11 Dec).
                disabled={k.soon}
                aria-disabled={k.soon || undefined}
                className={`modeswitch__option${kind === k.id ? " modeswitch__option--on" : ""}${k.soon ? " modeswitch__option--soon" : ""}`}
                title={k.soon ? `${k.label[0].toUpperCase()}${k.label.slice(1)}: coming soon` : `${k.label[0].toUpperCase()}${k.label.slice(1)}: ${k.about}`}
                onClick={(e) => {
                  if (k.soon) return;
                  if (e.detail > 0) e.currentTarget.blur();
                  onSession({ ...session, kind: k.id });
                }}
              >
                <span>{k.id === "landscape" ? "Landscape" : "Deep space"}</span>
                {k.soon && <small className="stack-kind__soon">(coming soon)</small>}
              </button>
            ))}
          </div>
        </div>
        <div className="stack-where" title={root ?? undefined}>
          {kind === "deep"
            ? capture.device ? `${capture.label}: folders as the device saves them.` : "Deep space: each set in its own folder, a row's folders side by side (Lights, Darks, Flats, Bias in the shoot's folder)."
            : "Landscape: each set in its own folder, side by side."}
          {/* A Seestar's _sub frames folder: the stacks go beside it (Chris, 9 Dec). */}
          {root && <span>{` Saves to ${/_sub$/i.test(root) ? root.replace(/[\\/][^\\/]*$/, "") : root}/${(root.split(/[\\/]/).pop() ?? "").replace(/_sub$/i, "").trim()}_stacked`}</span>}
        </div>
        {running && (
          // The stack running: the tunnel animation fed by seiza's frames, with the readout in a
          // home-screen terminal low over it, so the animation stays in view (Chris, 30 Nov).
          <div className="stack-live">
            <StackTunnel
              queue={tunnelQueue}
              refining={refining ? "refining the stack…" : null}
              waiting={reading}
            />
            {(running || result || error) && (
              // The stack running or done: counters, the last frames' lines, then the result.
              <div className={`terminal stack-run${running ? " stack-run--live" : ""}`} role="status" aria-live="polite">
                <TypedLine className="terminal__line--title" text="STACKING // seiza" />
                {last && (
                  <div className="terminal__line">
                    {`frames ${last.accepted + last.rejected} / ${last.total} · kept ${last.accepted} · left out ${last.rejected}`}
                  </div>
                )}
                {/* Progress: the frames as they're registered, then seiza's refining passes (no count
                    of their own: a bar that sweeps, with the time so far). */}
                {/* The bar is refining's alone, 0–100 % (Chris, 30 Nov): empty while frames go in (the
                    counts show that), a sweep where refining can't be measured (not Linux). */}
                <div className={`stack-run__bar${refining && refinePct === null ? " stack-run__bar--refining" : ""}`} aria-hidden="true">
                  <span style={refining ? (refinePct === null ? undefined : { width: `${Math.round(refinePct * 100)}%` }) : { width: "0%" }} />
                </div>
                <div className="terminal__line terminal__line--later">
                  {refining
                    ? `refining ${last?.accepted ?? 0} frames · ${refinePct === null ? refinePass(last) : `${Math.round(refinePct * 100)}%`} · ${clock(elapsed - (refineStart ?? elapsed))}`
                    : `${Math.round(framesDone * 100)}% of frames · ${clock(elapsed)}`}
                </div>
                {running && typedLines.slice(-2).map(({ n, p: l }, i, arr) => (
                  // Short: the frame's time and its star count + fit (seiza's full line on hover). Each
                  // new line types itself out, as on the home screen; the cursor waits on the newest.
                  <TypedLine
                    key={n}
                    title={l.text}
                    cursor={i === arr.length - 1}
                    className={`stack-run__line${l.kind === "rejected" ? " stack-run__line--rejected" : ""}`}
                    text={`> ${frameLabel(l.file)}  ${l.kind === "rejected" ? `left out: ${l.text}` : frameFit(l.text)}`}
                  />
                ))}
                {running && last?.kind === "info" && <div className="terminal__line terminal__line--later">{last.text}</div>}
                {error && <div className="terminal__line stack-run__line--rejected">{error}</div>}
                {result && !running && (
                  <>
                    {result.previewBase64 && <img className="stack-run__preview" src={result.previewBase64} alt="The stacked image (preview stretch)" />}
                    <div className="terminal__line">{`${result.accepted} frames kept, ${result.rejected} left out · ${result.width}×${result.height} · ${Math.round(result.seconds)} s`}</div>
                    <div className="terminal__line terminal__line--later" title={result.tif}>{`saved ${fileName(result.tif)} (32-bit linear) in ${folderOfPath(result.tif)}`}</div>
                  </>
                )}
                <div className="stack-run__actions">
                  {running ? (
                    <button type="button" className="terminal__alt" onClick={() => void astroStackCancel()}>{"> cancel"}</button>
                  ) : (
                    <>
                      {result && <button type="button" className="terminal__prompt" onClick={() => onStacked(result)}>{"> on to Stretch"}</button>}
                      <button type="button" className="terminal__alt stack-run__back" title="Back to frames" aria-label="Back to frames" onClick={() => { onResult(null); setError(null); setLast(null); }}><Undo2 size={18} /></button>
                    </>
                  )}
                </div>
              </div>
            )}
          </div>
        )}
        {!running && (result || error) && (
          // The stack running or done: counters, the last frames' lines, then the result.
          <div className={`terminal stack-run${running ? " stack-run--live" : ""}`} role="status" aria-live="polite">
            <div className="terminal__line terminal__line--title">{running ? "STACKING // seiza" : error ? "STACK // stopped" : "STACK // done"}</div>
            {last && (
              <div className="terminal__line">
                {`frames ${last.accepted + last.rejected} / ${last.total} · kept ${last.accepted} · left out ${last.rejected}`}
              </div>
            )}
            {running && lines.slice(-3).map((l, i) => (
              <div key={i} className={`terminal__line stack-run__line${l.kind === "rejected" ? " stack-run__line--rejected" : ""}`}>
                {`> ${l.file ?? ""}  ${l.kind === "rejected" ? "left out: " : ""}${l.text}`}
              </div>
            ))}
            {running && last?.kind === "info" && <div className="terminal__line terminal__line--later">{last.text}</div>}
            {error && <div className="terminal__line stack-run__line--rejected">{error}</div>}
            {result && !running && (
              <>
                {result.previewBase64 && <img className="stack-run__preview" src={result.previewBase64} alt="The stacked image (preview stretch)" />}
                {result.previewBase64 && <div className="terminal__line terminal__line--later">preview only: a quick neutral stretch; the colour and stretch are set in Stretch</div>}
                <div className="terminal__line">{`${result.accepted} frames kept, ${result.rejected} left out · ${result.width}×${result.height} · ${Math.round(result.seconds)} s`}</div>
                <div className="terminal__line terminal__line--later" title={result.tif}>{`saved ${fileName(result.tif)} (32-bit linear) in ${folderOfPath(result.tif)}`}</div>
              </>
            )}
            <div className="stack-run__actions">
              {running ? (
                <button type="button" className="terminal__alt" onClick={() => void astroStackCancel()}>{"> cancel"}</button>
              ) : (
                <>
                  {result && <button type="button" className="terminal__prompt" onClick={() => onStacked(result)}>{"> on to Stretch"}</button>}
                  <button type="button" className="terminal__alt stack-run__back" title="Back to frames" aria-label="Back to frames" onClick={() => { onResult(null); setError(null); setLast(null); }}><Undo2 size={18} /></button>
                </>
              )}
            </div>
          </div>
        )}
        {(running || result || error) ? null : (
          <>
            {/* Your setup (Chris, 30 Nov): one button per common way of shooting; each shows only the boxes it needs.
                Deep space: Colour … Seestar, DwarfLab. Landscape: sky and ground together, sky alone, ground alone. */}
            {kind === "deep" && (
              // Manual (your own camera) or Smart scope (Seestar, DwarfLab) first (Chris, 30 Nov); the setups
              // below narrow to that group. Switching group picks its first setup (or the last one used there).
              <div className="modeswitch stack-source" role="tablist" aria-label="Manual or smart scope">
                <span className="modeswitch__slider" style={{ transform: `translateX(${capture.device ? 100 : 0}%)` }} aria-hidden="true" />
                {([["manual", "Manual", "Your own camera and filters"], ["smart", "Smart scope", "A Seestar or DwarfLab: folders as the device saves them"]] as const).map(([id, label, title]) => {
                  const on = (id === "smart") === Boolean(capture.device);
                  return (
                    <button
                      key={id}
                      type="button"
                      role="tab"
                      aria-selected={on}
                      className={`modeswitch__option${on ? " modeswitch__option--on" : ""}`}
                      title={title}
                      onClick={(e) => {
                        if (e.detail > 0) e.currentTarget.blur();
                        if (on) return;
                        const group = CAPTURES.filter((c) => Boolean(c.device) === (id === "smart"));
                        const back = id === "smart" ? session.lastSmart : session.lastManual;
                        const next = group.find((c) => c.id === back) ?? group[0];
                        onSession({ ...session, capture: next.id, ...(id === "smart" ? { lastManual: session.capture } : { lastSmart: session.capture }) });
                      }}
                    >
                      <span>{label}</span>
                    </button>
                  );
                })}
              </div>
            )}
            <div className="stack-captures" role="radiogroup" aria-label="Your setup">
              <div className="stack-captures__head">
              <span className="stack-captures__label">Your setup</span>
              {kind === "deep" && !capture.device && (
                // Standard | Advanced (Chris, 30 Nov): mono rigs and two-filter dual-band under Advanced.
                <span className="stack-level" role="tablist" aria-label="Standard or advanced setups">
                  {([["standard", "Standard"], ["advanced", "Advanced"]] as const).map(([id, label]) => {
                    const on = (id === "advanced") === Boolean(capture.advanced);
                    return (
                      <button
                        key={id}
                        type="button"
                        role="tab"
                        aria-selected={on}
                        className={`stack-level__btn${on ? " stack-level__btn--on" : ""}`}
                        title={id === "advanced" ? "Dual-band SHO, Mono narrowband, Mono LRGB" : "Colour, Colour + Ha, Dual-band"}
                        onClick={() => {
                          if (on) return;
                          const group = CAPTURES.filter((c) => !c.device && Boolean(c.advanced) === (id === "advanced"));
                          const back = id === "advanced" ? session.lastAdvanced : session.lastStandard;
                          const next = group.find((c) => c.id === back) ?? group[0];
                          onSession({ ...session, capture: next.id, ...(id === "advanced" ? { lastStandard: session.capture } : { lastAdvanced: session.capture }) });
                        }}
                      >
                        {label}
                      </button>
                    );
                  })}
                </span>
              )}
              </div>
              {/* The setups that fit the choices above, on their own row in a dashed group (Chris, 30 Nov). */}
              <div className={`stack-captures__group${kind === "deep" && capture.device ? " stack-captures__group--tiles" : ""}`}>
              {(kind === "deep"
                ? CAPTURES.filter((c) => Boolean(c.device) === Boolean(capture.device) && (capture.device || Boolean(c.advanced) === Boolean(capture.advanced)))
                : LAND_CAPTURES
              ).map((c) => (
                <button
                  key={c.id}
                  type="button"
                  role="radio"
                  aria-checked={capture.id === c.id}
                  className={c.device
                    // Smart scopes (Chris, 17 Dec): a big grey tile, the device's outline icon, its name underneath.
                    ? `scope-tile${capture.id === c.id ? " scope-tile--on" : ""}`
                    : `mini-btn stack-captures__btn${capture.id === c.id ? " mini-btn--on" : ""}${c.pending ? " stack-captures__btn--pending" : ""}`}
                  title={`${c.about}. Result: ${c.result}`}
                  onClick={() => onSession(kind === "deep" ? { ...session, capture: c.id } : { ...session, landCapture: c.id })}
                >
                  {c.device && (c.id === "seestar" ? <SeestarIcon /> : c.id === "draco" ? <DwarfLabIcon /> : null)}
                  {c.device ? <span>{c.label}</span> : c.label}
                </button>
              ))}
              </div>
              {/* What the chosen setup makes, as a quiet footnote inside the group (Chris, 30 Nov: out of place on its own). */}
              <div className="stack-result-line">{capture.result}</div>
            </div>
            {capture.rows.map((r) => (
              <div key={r.label} className={`stack-row${r.optional ? " stack-row--optional" : ""}`}>
                <div className="stack-row__label">{r.label}</div>
                <div className="stack-sets">{r.sets.map(renderSet)}</div>
              </div>
            ))}
            {/* Start, right under the folders (Chris, 1 Dec; it was the panel's Stack button). */}
            <div className="stack-start">
              <button
                type="button"
                className="terminal__prompt stack-start__button"
                disabled={!ready || running}
                onClick={() => void runStack()}
                title={ready ? (seestar ? "Stack the Seestar frames with seiza, then on to Stretch" : dwarf.length ? "Stack the DwarfLab sessions' frames with seiza, then on to Stretch" : kind === "deep" ? "Stack the frames with seiza, then on to Stretch" : "On to Stretch (stacking landscape frames comes next)") : Object.keys(problems).length ? "Fix the folders first (see the red notes)" : `Add ${sets.filter((s) => s.required).map((s) => s.label.toLowerCase()).join(", ")} first`}
              >
                {"> start"}
              </button>
              <span className="stack-start__note">{running ? "stacking…" : ready ? (seestar || dwarf.length || kind === "deep" ? "stacks with seiza" : "then Stretch") : Object.keys(problems).length ? "fix the folders first" : "add frames first"}</span>
            </div>
          </>
        )}
      </div>
      {/* Hidden while the stacking tunnel is on screen (Chris, 1 Dec): the animation gets the room. */}
      <div className="panel astro-panel" hidden={running}>
        {STACK_GROUPS[kind].map((group) => (
          <section
            key={group.name}
            className="panel__group"
            data-group={group.name}
            onContextMenu={(e) => {
              if (!onGroupMenu) return;
              e.preventDefault();
              onGroupMenu(group.name, e.clientX, e.clientY, () => {
                const settings = { ...session.settings };
                for (const d of group.sliders) settings[d.id] = STACK_DEFAULTS[d.id];
                onSession({ ...session, settings, ...(group.name === "Frames" ? { frameSelect: "all" as const } : {}) });
              });
            }}
          >
            <h3 className="panel__title">{group.name}</h3>
            <div className="panel__sliders">
              {group.name === "Frames" && (
                <div className="panel-switch-col stack-frames-switch">
                  <div className="modeswitch panel-switch" role="tablist" aria-label="All frames or the best">
                    <span className="modeswitch__slider" style={{ transform: `translateY(${session.frameSelect === "best" ? 0 : 100}%)` }} aria-hidden="true" />
                    {FRAME_SELECT.map((m) => {
                      const on = (session.frameSelect ?? "all") === m.id;
                      return (
                        <button
                          key={m.id}
                          type="button"
                          role="tab"
                          aria-selected={on}
                          className={`modeswitch__option${on ? " modeswitch__option--on" : ""}`}
                          onClick={(e) => {
                            if (e.detail > 0) e.currentTarget.blur();
                            onSession({ ...session, frameSelect: m.id });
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
              {group.sliders.map((def) => (
                <VSlider
                  key={def.id}
                  def={def}
                  value={session.settings[def.id] ?? def.neutral}
                  neutral={STACK_DEFAULTS[def.id]}
                  active={false}
                  showName
                  hint="Drag, scroll or type a value · double-click resets"
                  onChange={(v) => onSession({ ...session, settings: { ...session.settings, [def.id]: v } })}
                />
              ))}
            </div>
          </section>
        ))}
        {severalStacks && (
          <section className="panel__group" data-group="Combine">
            <h3 className="panel__title">Combine</h3>
            <div className="panel__sliders stack-combine">
              <label className="masklayers__show" title="When a run makes more than one stack (Ha, OIII, SII; L, R, G, B; HO and SO; colour and Ha), go straight on to Combine them, as if Combine had been OK'd. Unticked: the run stops at “on to Stretch” and asks first.">
                <input type="checkbox" checked={autoCombine} onChange={(e) => onSession({ ...session, autoCombine: e.target.checked })} />
                Auto-combine multiple stacks
              </label>
            </div>
          </section>
        )}
      </div>
    </div>
  );
}
