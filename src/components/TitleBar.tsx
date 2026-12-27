import type { Mode } from "./ModeSwitch";
import { getVersion } from "@tauri-apps/api/app";
import { APP_NAME } from "../appName";
import LegacyWelcome from "./LegacyWelcome";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useState } from "react";
import { Coffee, Minus, Square, X } from "lucide-react";
import About, { COFFEE_URL } from "./About";
import BugReport, { BugIcon } from "./BugReport";
import RenderMenu from "./RenderMenu";
import GraphicsSkipped from "./GraphicsSkipped";
import { openExternal } from "../openExternal";
import { IS_MAC } from "../macKeys";
import { lastSessionCrashed } from "../appLog";
import { listen } from "@tauri-apps/api/event";
import { renderStatus, type RenderStatus } from "../api";
import { isStreaming } from "../streamHost";

/** Asked once per run (a development copy's page reload doesn't ask again). */
const CRASH_ASKED_KEY = "rapidone.crashAsked";

/** The coffee cup's hover text (Chris, 16 Dec). */
const COFFEE_HINT = "Support RapidOne's continuous development by buying Chris a coffee";

/** Chris's RapidOne tutorials on YouTube (the Learn button). */
const LEARN_URL = "https://www.youtube.com/playlist?list=PLC5lWfy1MHI8";

const appWindow = getCurrentWindow();

interface Props {
  /** A folder being read (Edit's scan): its loading bar, right of About. */
  progress?: { done: number; total: number } | null;
  /** Stops that read (the x on its loading bar). */
  onCancelRead?: () => void;
  /** Retouch's status line (engine, progress, errors) goes here, in Retouch only: in the right half,
   *  between the title and the window buttons, clear of the top bar's tools. */
  statusSlot?: (el: HTMLDivElement | null) => void;
  /** A retouched photo coming back into Edit (saving, adding, opening): shown first. */
  handBack?: { label: string; fraction: number } | null;
  /** The tab showing: a module's loading shows only on its own tab (Cull's in Cull, Retouch's in Retouch). */
  mode?: Mode;
}

/** Something loading: a label, and how far (done of total, or a fraction; neither: just working). */
interface Loading {
  label: string;
  done?: number;
  total?: number;
  fraction?: number | null;
}

/**
 * The window's own title bar: About, the loading bar (whatever Edit, Cull or Retouch is loading:
 * Edit's folder read from `progress`, the modules' from their `rapidone:loading` events), the title,
 * and the window buttons.
 */
export default function TitleBar({ progress, onCancelRead, statusSlot, handBack, mode }: Props) {
  const [about, setAbout] = useState(false);
  const [report, setReport] = useState(false);
  // RapidOne didn't close normally last time (applog.rs): offer the bug form, with that session's log in it
  // (Chris, 16 Dec). A moment after starting, so it never holds up the start.
  const [crashAsk, setCrashAsk] = useState(false);
  // That question has been looked into: anything else with something to say waits for it.
  const [crashLooked, setCrashLooked] = useState(false);
  useEffect(() => {
    const t = window.setTimeout(() => {
      try {
        if (sessionStorage.getItem(CRASH_ASKED_KEY)) return setCrashLooked(true);
        sessionStorage.setItem(CRASH_ASKED_KEY, "1");
      } catch {
        // No storage: ask anyway (once per page).
      }
      lastSessionCrashed()
        .then((crashed) => crashed && setCrashAsk(true), () => undefined)
        .finally(() => setCrashLooked(true));
    }, 1500);
    return () => window.clearTimeout(t);
  }, []);
  useEffect(() => {
    if (!crashAsk) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopImmediatePropagation();
      setCrashAsk(false);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [crashAsk]);
  // The app's version (tauri.conf.json), as "V1.0" (the last digit only when it isn't 0).
  const [version, setVersion] = useState("");
  useEffect(() => {
    getVersion().then((v) => setVersion(v.replace(/^(\d+\.\d+)\.0$/, "$1")), () => undefined);
  }, []);
  const [modules, setModules] = useState<Record<string, Loading | null>>({});
  useEffect(() => {
    const on = (e: Event) => {
      const { source, loading } = (e as CustomEvent<{ source: string; loading: Loading | null }>).detail;
      setModules((m) => ({ ...m, [source]: loading }));
    };
    window.addEventListener("rapidone:loading", on);
    return () => window.removeEventListener("rapidone:loading", on);
  }, []);
  // The first launch, or a new graphics driver: the card is tested in the background (gpu/check.rs). It can't
  // tell how far it is, so the bar only moves.
  const [testingCard, setTestingCard] = useState(false);
  useEffect(() => {
    if (isStreaming) return;
    const take = (s: RenderStatus) => setTestingCard(s.testing);
    const off = listen<RenderStatus>("render-status", (e) => take(e.payload));
    void off.then(() => renderStatus().then(take, () => undefined));
    return () => void off.then((f) => f());
  }, []);
  const working: Loading | null = handBack
    ? handBack
    : progress && progress.done < progress.total
      ? { label: "Reading folder", done: progress.done, total: progress.total }
      : mode === "cull"
        ? (modules.cull ?? null)
        : mode === "retouch"
          ? (modules.retouch ?? null)
          : null;
  const testing = !working && testingCard;
  const loading: Loading | null = testing ? { label: "Testing graphics card" } : working;
  const readingFolder = !handBack && Boolean(progress && progress.done < progress.total);
  const fraction =
    loading?.fraction ?? (loading?.total ? (loading.done ?? 0) / loading.total : null);
  return (
    <div className={`titlebar${IS_MAC ? " titlebar--mac" : ""}`} data-tauri-drag-region>
      {/* Top left (Chris, 15 Dec): About (who made it, and everything each part is built on), the coffee cup,
          the bug (Reporting), Render, then Learn (the video tutorials). */}
      <div className="titlebar__links">
        <button type="button" className="titlebar__about" onClick={() => setAbout(true)} title="About RapidOne">
          About
        </button>
        {/* Buy me a coffee: a solid yellow button with a black cup in every mode (Chris, 16 Dec), App.css .titlebar__coffee. */}
        <button type="button" className="titlebar__about titlebar__coffee" onClick={() => openExternal(COFFEE_URL)} title={COFFEE_HINT} aria-label={COFFEE_HINT}>
          <Coffee size={13} aria-hidden="true" />
        </button>
        {/* Reporting: the bug alone, no word (Chris, 15 Dec); a bug form that opens an issue on RapidOne's GitHub (BugReport.tsx). */}
        <button type="button" className="titlebar__about titlebar__report" onClick={() => setReport(true)} title="Report a bug" aria-label="Report a bug">
          <BugIcon />
        </button>
        <RenderMenu retouch={mode === "retouch"} />
        <button type="button" className="titlebar__about titlebar__learn" onClick={() => openExternal(LEARN_URL)} title="Video tutorials on YouTube">
          Learn
          <svg className="titlebar__play" width="15" height="11" viewBox="0 0 15 11" aria-hidden="true">
            <rect x="0.75" y="0.75" width="13.5" height="9.5" rx="2.5" fill="#000" stroke="#ff0033" strokeWidth="1.5" />
            <path d="M6 3.2v4.6L9.9 5.5z" fill="#fff" />
          </svg>
        </button>
        {loading && (
          // The orange-to-cyan loading bar (with its sweep), after Render in the same row, so it never runs
          // over or under the buttons; up here nothing covers it, on every tab.
          <span className={"titlebar__scan" + (testing ? " titlebar__scan--testing" : "")} role="status" title={loading.label + (loading.total ? `: ${loading.done} of ${loading.total}` : "")}>
            <span className="titlebar__scan-label">{loading.label}</span>
            <span className="handback-progress__bar">
              <span className="handback-progress__fill" style={{ display: "block", width: `${Math.max(3, (fraction ?? 0.35) * 100)}%` }} />
            </span>
            {loading.total ? (
              <span className="titlebar__scan-count">
                {loading.done}/{loading.total}
              </span>
            ) : fraction != null ? (
              <span className="titlebar__scan-count">{Math.round(fraction * 100)}%</span>
            ) : null}
            {readingFolder && onCancelRead && (
              <button type="button" className="titlebar__scan-cancel" onClick={onCancelRead} title="Stop reading this folder" aria-label="Stop reading this folder">
                <X size={12} />
              </button>
            )}
          </span>
        )}
      </div>
      <LegacyWelcome />
      {about && <About onClose={() => setAbout(false)} />}
      {report && <BugReport mode={mode} onClose={() => setReport(false)} />}
      <GraphicsSkipped hold={!crashLooked || crashAsk || report} />
      {crashAsk && !report && (
        <div className="about-modal" onClick={() => setCrashAsk(false)}>
          <div className="bug-box bug-box--ask" role="dialog" aria-label="RapidOne closed unexpectedly" onClick={(e) => e.stopPropagation()}>
            <h2 className="bug-box__title">
              <BugIcon size={19} /> RapidOne closed unexpectedly last time
            </h2>
            <p className="bug-box__intro">
              Would you like to report it? The report form opens with the app log from that session added (folder and user names hidden), so
              you can see exactly what's sent.
            </p>
            <div className="bug-box__buttons">
              <button type="button" className="bug-box__secondary" onClick={() => setCrashAsk(false)}>
                Not now
              </button>
              <button
                type="button"
                className="bug-box__send"
                autoFocus
                onClick={() => {
                  setCrashAsk(false);
                  setReport(true);
                }}
              >
                Report it
              </button>
            </div>
          </div>
        </div>
      )}
      {statusSlot && <div className="titlebar__status" ref={statusSlot} />}
      <span className="titlebar__title" data-tauri-drag-region>
        {APP_NAME}{version && ` // V${version}`}
      </span>
      {/* A Mac has its own three buttons, top left (tauri.macos.conf.json). */}
      {!IS_MAC && (
        <div className="titlebar__controls">
          <button type="button" onClick={() => appWindow.minimize()} title="Minimize">
            <Minus size={13} />
          </button>
          <button type="button" onClick={() => appWindow.toggleMaximize()} title="Maximize">
            <Square size={11} />
          </button>
          <button type="button" className="titlebar__close" onClick={() => appWindow.close()} title="Close">
            <X size={13} />
          </button>
        </div>
      )}
    </div>
  );
}
