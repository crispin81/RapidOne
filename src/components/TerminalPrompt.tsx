import { useContext, useEffect, useRef, useState, type ReactElement } from "react";
import { Coffee, Hourglass, Sparkles } from "lucide-react";
import { HOME_MODES, HomeModeContext, type HomeMode } from "../astroMode";
import { openExternal } from "../openExternal";
import { COFFEE_URL } from "./About";

/** The home screen's coffee line: shown from the first public release (Chris, 24 Oct). */
const SHOW_COFFEE = true;

const CHAR_MS = 21;
const LINE_PAUSE_MS = 195;

interface Props {
  /**
   * The working folder's name, once one is open (the home screen): the
   * prompt then offers to resume editing, or to open another folder.
   */
  folderName?: string | null;
  /** The first choice: open a folder, or (home screen) resume editing. */
  onPrompt: () => void;
  /** The home screen's second choice: open another folder. */
  onOpenFolder?: () => void;
  /** A folder being read (it's opened, no photo ready yet): its name and how far along. */
  loading?: { folderName: string; done: number; total: number } | null;
  /** On a fresh start (no folder open): pick up where the last session left off, next to "open working folder". */
  resume?: { name: string; run: () => void } | null;
}

const BAR_CELLS = 20;

/** Gap between the mode names in the mode row, as typed. */
const MODE_GAP = "   ";

/** A tripod in lucide's line style (24 box, 2px round strokes), for Photography: lucide has none. */
function TripodIcon({ size = 16 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={2} strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <rect x="7" y="3" width="10" height="6" rx="1.5" />
      <path d="M12 9v4M12 13l-6 8M12 13l6 8M12 13v8" />
    </svg>
  );
}

const MODE_ICON: Record<HomeMode, (p: { size?: number }) => ReactElement> = {
  photography: TripodIcon,
  astro: (p) => <Sparkles {...p} aria-hidden="true" />,
  timelapse: (p) => <Hourglass {...p} aria-hidden="true" />,
};

/** "[██████░░░░] 40/120", the folder-reading progress as a terminal would show it. */
function progressText(done: number, total: number): string {
  const filled = total > 0 ? Math.round((done / total) * BAR_CELLS) : 0;
  return `[${"█".repeat(filled)}${"░".repeat(BAR_CELLS - filled)}] ${done}/${total || "?"}`;
}

/**
 * Start / home screen prompt in the style of a terminal: the lines type
 * themselves out, then a blinking block cursor waits on the chosen line.
 * ↑/↓ move between the choices, Enter or a click runs one.
 */
export default function TerminalPrompt({ folderName, onPrompt, onOpenFolder, loading, resume }: Props) {
  const home = Boolean(folderName);
  // The mode row (Photography / Astrophotography / Timelapse), when App gives the home modes.
  const modes = useContext(HomeModeContext);
  const homeMode: HomeMode = modes?.homeMode ?? "photography";
  const modeRow = modes ? HOME_MODES.map((m) => m.label).join(MODE_GAP) : null;
  const intro = [
    "RapidOne // RAW engine online",
    // Nothing to say about the folder on a fresh start: just the choices below.
    // Timelapse's choices are photography's (resume / open working folder; Chris, 15 Dec), so are its lines.
    ...(homeMode !== "astro"
      ? home
        ? [`> working folder: ${folderName}`]
        : loading
          ? [`> reading folder: ${loading.folderName}`]
          : []
      : []),
  ];
  // Lines between the mode row and the choices: Astro's question.
  const heading = homeMode === "astro" ? ["What would you like to do today?"] : [];
  // folder: the choice opens the folder picker (astro's Edit runs it through editFolder, see subChoices).
  const photoChoices: { text: string; title: string; run: () => void; folder?: boolean }[] = home
    ? [
        { text: "> resume editing", title: "Back to the photo (Enter)", run: onPrompt },
        ...(onOpenFolder ? [{ text: "> open another folder", title: "Choose another working folder", run: onOpenFolder, folder: true }] : []),
      ]
    : resume && !loading
      ? [
          // The default (first, so Enter runs it) when there's a last session to go back to.
          { text: "> resume last session", title: `Open ${resume.name} again, at the photo you were on (Enter)`, run: resume.run },
          { text: "> open working folder", title: "Choose a different working folder", run: onPrompt, folder: true },
        ]
      : [{ text: "> open working folder", title: "Choose the working folder (Enter)", run: onPrompt, folder: true }];
  const choices: { text: string; title: string; run: () => void }[] =
    homeMode === "astro" && modes
      ? [
          ...(modes.astroResume
            ? [{ text: "> resume", title: `Back to ${modes.astroResume.name}, where you left off (Enter)`, run: modes.astroResume.run }]
            : []),
          { text: "> stack", title: "Turn a night of frames into one clean image", run: () => modes.openAstro("stack") },
          { text: "> stretch", title: "Bring out the faint detail in a stacked image", run: () => modes.openAstro("stretch") },
          // Edit's own choices (photography's: resume, or a folder) open to its right (Chris, 26 Nov).
          { text: "> edit", title: "Finish the picture in the editor: resume, or open a folder (→ or Enter)", run: () => openSub() },
        ]
      : photoChoices;
  // Typed in this order: intro, mode row, heading, choices.
  const pre = [...intro, ...(modeRow ? [modeRow] : [])];
  const before = pre.length + heading.length;
  const lines = [...pre, ...heading, ...choices.map((c) => c.text)];

  const reduced = typeof window !== "undefined" && window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
  const total = lines.reduce((n, l) => n + l.length, 0);
  const [typed, setTyped] = useState(reduced ? total : 0);
  const [selected, setSelected] = useState(0);
  // Astro's "> edit" choices, to its right: which one has the cursor, or null while on the main list.
  const [sub, setSub] = useState<number | null>(null);
  const editIndex = choices.findIndex((c) => c.text === "> edit");
  const subChoices =
    homeMode === "astro" && modes
      ? photoChoices.map((c) => ({
          ...c,
          // A folder choice: the picker first, Edit only once one is chosen, so a cancel stays on this menu.
          run: c.folder
            ? modes.editFolder
            : () => {
                modes.chooseEdit();
                c.run();
              },
        }))
      : [];
  const openSub = () => {
    if (editIndex >= 0) setSelected(editIndex);
    setSub(0);
  };
  // A new mode: its lines type out again below the mode row; the choice goes back to the first.
  const preLength = pre.reduce((n, l) => n + l.length, 0);
  const lastMode = useRef(homeMode);
  useEffect(() => {
    if (lastMode.current === homeMode) return;
    lastMode.current = homeMode;
    setSelected(0);
    setSub(null);
    if (!reduced) setTyped((n) => Math.min(n, preLength));
  }, [homeMode, preLength, reduced]);

  useEffect(() => {
    if (typed >= total) return;
    // Pause briefly at the end of each line, as if the machine were thinking.
    let ends = 0;
    const atLineEnd = lines.some((l) => (ends += l.length) === typed && typed > 0);
    const t = window.setTimeout(() => setTyped((n) => n + 1), atLineEnd ? LINE_PAUSE_MS : CHAR_MS);
    return () => window.clearTimeout(t);
  }, [typed, total, lines]);

  // Latest choices and selection for the key handler, registered once.
  const live = useRef({ choices, selected, modes, sub, subChoices, editIndex, openSub });
  live.current = { choices, selected, modes, sub, subChoices, editIndex, openSub };
  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      const { choices, selected, modes, sub, subChoices, editIndex, openSub } = live.current;
      // Shift + Tab is GTK's ISO_Left_Tab: WebKitGTK may not name it "Tab", so the physical key counts too.
      const isTab = e.key === "Tab" || e.key === "ISO_Left_Tab" || e.code === "Tab" || e.keyCode === 9;
      if (isTab && modes && !e.ctrlKey && !e.metaKey && !e.altKey) {
        // Tab / Shift + Tab: the next or previous mode. Ours alone: focus doesn't move round
        // the page, and the app's Tab (show / hide the panel) mustn't run.
        e.preventDefault();
        e.stopImmediatePropagation();
        const i = HOME_MODES.findIndex((m) => m.id === modes.homeMode);
        const n = HOME_MODES.length;
        modes.setHomeMode(HOME_MODES[(i + (e.shiftKey ? n - 1 : 1)) % n].id);
      } else if (e.key === "Enter") {
        e.preventDefault();
        if (sub !== null && subChoices.length > 0) subChoices[Math.min(sub, subChoices.length - 1)].run();
        else if (choices.length > 0) choices[Math.min(selected, choices.length - 1)].run();
      } else if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
        // Astro: → into Edit's choices (with the cursor on > edit), ← back to the list.
        if (editIndex < 0) return;
        e.preventDefault();
        e.stopImmediatePropagation();
        if (e.key === "ArrowRight" && selected === editIndex && sub === null) openSub();
        else if (e.key === "ArrowLeft") setSub(null);
      } else if (e.key === "ArrowUp" || e.key === "ArrowDown") {
        // Ours alone: the app's own ↑/↓ (next photo, slider nudge) mustn't also run.
        e.preventDefault();
        e.stopImmediatePropagation();
        const step = e.key === "ArrowDown" ? 1 : -1;
        if (sub !== null) {
          if (subChoices.length > 0) setSub((s) => ((s ?? 0) + step + subChoices.length) % subChoices.length);
        } else if (choices.length > 0) setSelected((s) => (s + step + choices.length) % choices.length);
      }
    }
    // Capture phase, so this runs before the app's handler on the same window.
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);

  // Split what has been typed so far back into lines.
  let left = typed;
  const shown = lines.map((l) => {
    const part = l.slice(0, Math.max(0, Math.min(l.length, left)));
    left -= l.length;
    return part;
  });
  const done = typed >= total;

  return (
    <div className="terminal" role="group" aria-label={home ? "Home" : "Choose working folder"}>
      {intro.map(
        (_, i) =>
          shown[i].length > 0 && (
            <div key={i} className={`terminal__line${i === 0 ? " terminal__line--title" : ""}`}>
              {shown[i]}
            </div>
          ),
      )}
      {/* Live, not typed out: it changes as photos are read. */}
      {loading && homeMode !== "astro" && shown[intro.length - 1].length === intro[intro.length - 1].length && (
        <div className="terminal__line terminal__progress">{progressText(loading.done, loading.total)}</div>
      )}
      {modes && modeRow && shown[intro.length].length > 0 && (
        <div className="terminal__line terminal__modes" role="tablist" aria-label="Mode">
          {(() => {
            // Each name shows as far as the row has typed; its icon with its first letter.
            let left = shown[intro.length].length;
            return HOME_MODES.map((m, i) => {
              if (i > 0) left -= MODE_GAP.length;
              const part = m.label.slice(0, Math.max(0, Math.min(m.label.length, left)));
              left -= m.label.length;
              if (part.length === 0) return null;
              const on = m.id === homeMode;
              const Icon = MODE_ICON[m.id];
              return (
                <button
                  key={m.id}
                  type="button"
                  role="tab"
                  aria-selected={on}
                  tabIndex={-1}
                  className={`terminal__mode${on ? " terminal__mode--on" : ""}${m.ready ? "" : " terminal__mode--later"}`}
                  onClick={(e) => {
                    if (e.detail > 0) e.currentTarget.blur();
                    modes.setHomeMode(m.id);
                  }}
                  title={m.ready ? `${m.label} (Tab)` : `${m.label}: coming later`}
                >
                  <Icon size={15} />
                  {part}
                </button>
              );
            });
          })()}
        </div>
      )}
      {heading.map(
        (h, i) =>
          shown[pre.length + i].length > 0 && (
            <div key={h} className="terminal__line terminal__line--ask">
              {shown[pre.length + i]}
            </div>
          ),
      )}
      {choices.map((c, i) => {
        const text = shown[before + i];
        // The first choice shows (boxed) from the start of its typing; later ones once typed.
        if (i > 0 && text.length === 0) return null;
        if (i === 0 && heading.length > 0 && shown[before - 1].length < heading[heading.length - 1].length) return null;
        const on = i === selected;
        const button = (
          <button
            key={c.text}
            type="button"
            className={`terminal__line ${on && sub === null ? "terminal__prompt" : on ? "terminal__prompt terminal__prompt--parent" : "terminal__alt"}`}
            onClick={c.run}
            onMouseEnter={() => {
              setSelected(i);
              if (i !== editIndex) setSub(null);
            }}
            title={c.title}
          >
            {text}
            {on && sub === null && <span className={`terminal__cursor${done ? " terminal__cursor--blink" : ""}`} aria-hidden="true" />}
          </button>
        );
        // Astro's > edit, while chosen: its two choices stacked to its right.
        if (i !== editIndex || !on || !done || subChoices.length === 0) return button;
        return (
          <div key={c.text} className="terminal__split">
            {button}
            <div className="terminal__sub" role="group" aria-label="Edit">
              {subChoices.map((s, k) => {
                const subOn = sub === k;
                return (
                  <button
                    key={s.text}
                    type="button"
                    className={`terminal__line ${subOn ? "terminal__prompt" : "terminal__alt"}`}
                    onClick={s.run}
                    onMouseEnter={() => setSub(k)}
                    title={s.title}
                  >
                    {s.text}
                    {subOn && <span className="terminal__cursor terminal__cursor--blink" aria-hidden="true" />}
                  </button>
                );
              })}
            </div>
          </div>
        );
      })}
      {/* At the bottom, once the prompt has typed itself out. */}
      {SHOW_COFFEE && done && (
        <button type="button" className="terminal__line terminal__coffee" onClick={() => openExternal(COFFEE_URL)} title={COFFEE_URL}>
          Buy the developer, Chris a <Coffee size={16} aria-label="coffee" />
        </button>
      )}
    </div>
  );
}
