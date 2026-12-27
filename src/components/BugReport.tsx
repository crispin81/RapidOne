import { getVersion } from "@tauri-apps/api/app";
import { APP_NAME } from "../appName";
import { useContext, useEffect, useMemo, useState } from "react";
import { X } from "lucide-react";
import { renderStatus } from "../api";
import { logExcerpt, showLogFile, type LogExcerpt } from "../appLog";
import { HomeModeContext } from "../astroMode";
import { openExternal } from "../openExternal";
import type { Mode } from "./ModeSwitch";

/**
 * The relay that would file the report (relay/bug-report, a Cloudflare Worker holding the GitHub token).
 * Empty on purpose (Chris, 15 Dec): for now reporters open the issue on GitHub themselves, signing in or
 * registering there; "maybe do the token thing in future". Set it to the deployed Worker's address to switch.
 */
export const REPORT_RELAY_URL = "";
/** The fallback: the public RapidOne repo's new-issue page, filled in. */
const NEW_ISSUE_URL = "https://github.com/crispin81/RapidOne/issues/new";
/** GitHub refuses very long new-issue links, so the typed text is cut to fit under this. */
const MAX_URL = 7000;
/** The app log's lines offered for the report (before the link's own limit cuts more), and what
 *  "Copy the log" copies (GitHub takes about 65,000 characters in one comment). */
const LOG_CHARS = 3000;
const COPY_CHARS = 60000;

/** A plain, filled beetle (Chris, 15 Dec: "a clear typical bug icon"): head, round body split down the
 *  middle, three legs a side and two feelers, drawn to read at title-bar size. */
export function BugIcon({ size = 15 }: { size?: number }) {
  return (
    <svg className="titlebar__bug" width={size} height={size} viewBox="0 0 16 16" aria-hidden="true">
      <g stroke="currentColor" strokeWidth="1.3" strokeLinecap="round" fill="none">
        <path d="M6.3 3.2 4.6 1.4M9.7 3.2l1.7-1.8" />
        <path d="M4.3 7.2H1.6M11.7 7.2h2.7M4.4 10.2l-2.4 1.3M11.6 10.2l2.4 1.3M4.6 5.3 2.6 4.2M11.4 5.3l2-1.1" />
      </g>
      <circle cx="8" cy="4.3" r="1.9" fill="currentColor" />
      <ellipse cx="8" cy="9.6" rx="3.7" ry="4.6" fill="currentColor" />
      <path d="M8 6v8" stroke="#101014" strokeWidth="1" />
    </svg>
  );
}

const TAB_NAMES: Record<string, string> = {
  cull: "Cull",
  edit: "Edit",
  retouch: "Retouch",
  stack: "Stack",
  stretch: "Stretch",
};

/** The computer's system, from the web view: only the family and chip type, never a name or path. */
function systemName(): string {
  const ua = navigator.userAgent;
  if (/Windows/i.test(ua)) return /Win64|x64|WOW64/i.test(ua) ? "Windows (64-bit)" : "Windows";
  if (/Mac|iPhone|iPad/i.test(ua)) return "macOS";
  if (/Linux/i.test(ua)) {
    const arch = /x86_64/i.test(ua) ? " (x86_64)" : /aarch64|arm64/i.test(ua) ? " (ARM64)" : "";
    return "Linux" + arch;
  }
  return "Unknown";
}

interface Detail {
  key: string;
  label: string;
  value: string;
}

/**
 * Reporting (title bar): a short bug form. Send posts it to the relay (REPORT_RELAY_URL), which files it
 * as an issue on the public RapidOne GitHub; the app holds no token. With no relay set, or when it fails,
 * the report opens on GitHub's new-issue page in the browser instead, filled in.
 * The details added (version, system, graphics card, where in the app) are shown and can each be
 * left out; nothing else (no file names, folders or user names) is sent.
 */
export default function BugReport({ mode, onClose }: { mode?: Mode; onClose: () => void }) {
  const homeMode = useContext(HomeModeContext)?.homeMode ?? "photography";
  const [title, setTitle] = useState("");
  const [what, setWhat] = useState("");
  const [steps, setSteps] = useState("");
  const [expected, setExpected] = useState("");
  const [version, setVersion] = useState("unknown");
  const [gpu, setGpu] = useState("unknown");
  const [off, setOff] = useState<Record<string, boolean>>({});
  // The app's log (applog.rs): its last lines with folder and user names hidden, shown before sending.
  const [log, setLog] = useState<LogExcerpt | null>(null);
  const [showLog, setShowLog] = useState(false);
  const [copied, setCopied] = useState<null | "copied" | "failed">(null);
  /** null: the form; "sending"; a sent issue; or the relay's error (then the GitHub link is offered). */
  const [state, setState] = useState<null | "sending" | "browser" | { number: number; url: string } | { error: string }>(null);

  useEffect(() => {
    getVersion().then(setVersion, () => undefined);
    logExcerpt(LOG_CHARS, COPY_CHARS).then(setLog, () => setLog(null));
    renderStatus().then(
      (s) => setGpu(s.adapter ? s.adapter + (s.onGpu ? "" : " (rendering on the processor)") : "none found (rendering on the processor)"),
      () => undefined,
    );
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopImmediatePropagation();
      onClose();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [onClose]);

  const where =
    (homeMode === "astro" ? "Astrophotography" : homeMode === "timelapse" ? "Timelapse" : "Photography") + (mode ? `, ${TAB_NAMES[mode] ?? mode} tab` : ", home screen");
  const details: Detail[] = [
    { key: "version", label: `${APP_NAME} version`, value: version },
    { key: "system", label: "System", value: systemName() },
    { key: "gpu", label: "Graphics card", value: gpu },
    { key: "where", label: "Where in the app", value: where },
  ];

  const url = useMemo(() => {
    const kept = details.filter((d) => !off[d.key]);
    let logLines = !off.log && log ? log.lines : [];
    const fence = "`".repeat(3);
    const build = (w: string, s: string, x: string) => {
      const parts = [`### What happened\n${w.trim() || "_(not filled in)_"}`];
      if (s.trim()) parts.push(`### Steps to make it happen\n${s.trim()}`);
      if (x.trim()) parts.push(`### What I expected\n${x.trim()}`);
      if (kept.length) parts.push(`### Details\n${kept.map((d) => `- ${d.label}: ${d.value}`).join("\n")}`);
      if (logLines.length) {
        const head = `### App log${log?.lastUnclean ? " (the session that didn't close normally)" : ""}`;
        parts.push(`${head}\n${fence}\n${logLines.join("\n").split(fence).join("'''")}\n${fence}`);
      }
      parts.push("_Sent from RapidOne's Reporting form._");
      const q = new URLSearchParams({ title: title.trim() || "Bug report", body: parts.join("\n\n") });
      return `${NEW_ISSUE_URL}?${q.toString()}`;
    };
    let w = what;
    let s = steps;
    let x = expected;
    let link = build(w, s, x);
    while (link.length > MAX_URL && logLines.length > 0) {
      logLines = logLines.slice(Math.max(1, Math.ceil(logLines.length * 0.15)));
      link = build(w, s, x);
    }
    // Too long for GitHub: the log's oldest lines go first (its last ones matter most), then the
    // typed text: trim the longest text until it fits, and say so in the report.
    while (link.length > MAX_URL && (w.length + s.length + x.length) > 0) {
      const cut = (t: string) => t.slice(0, Math.max(0, Math.floor(t.length * 0.85))) ;
      if (w.length >= s.length && w.length >= x.length) w = cut(w);
      else if (s.length >= x.length) s = cut(s);
      else x = cut(x);
      link = build(w + (w !== what ? " …" : ""), s + (s !== steps ? " …" : ""), x + (x !== expected ? " …" : ""));
    }
    return link;
    // details is rebuilt each render from these values
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [title, what, steps, expected, version, gpu, where, off, log]);
  const trimmed = useMemo(() => {
    const body = new URL(url).searchParams.get("body") ?? "";
    return [what, steps, expected].some((t) => t.trim() && !body.includes(t.trim()));
  }, [url, what, steps, expected]);

  const ready = what.trim().length > 0;
  const openOnGitHub = () => {
    openExternal(url);
    setState("browser");
  };
  const send = async () => {
    if (!ready || state === "sending") return;
    if (!REPORT_RELAY_URL) return openOnGitHub();
    setState("sending");
    try {
      const res = await fetch(REPORT_RELAY_URL, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          title,
          what,
          steps,
          expected,
          details: details.filter((d) => !off[d.key]).map(({ label, value }) => ({ label, value })),
        }),
      });
      const data = (await res.json().catch(() => ({}))) as { number?: number; url?: string; error?: string };
      if (res.ok && data.number && data.url) setState({ number: data.number, url: data.url });
      else setState({ error: data.error || `The report service answered ${res.status}.` });
    } catch {
      setState({ error: "Couldn't reach the report service. Are you online?" });
    }
  };

  return (
    <div className="about-modal" onClick={onClose}>
      <div className="bug-box" onClick={(e) => e.stopPropagation()}>
        <button type="button" className="about-box__close" onClick={onClose} title="Close (Esc)">
          <X size={15} />
        </button>
        <h2 className="bug-box__title">
          <BugIcon size={19} /> Report a bug
        </h2>
        {state === "browser" ? (
          <div className="bug-box__sent">
            <p>Your browser should now show the report on GitHub, filled in.</p>
            <p>
              Check it, add a screenshot if it helps (drag it into the box there), then press <b>Create</b> to send it.
              GitHub asks you to sign in first if you aren't already (a free account).
            </p>
            <p>Thank you for helping make RapidOne better.</p>
            <div className="bug-box__buttons">
              <button type="button" className="bug-box__secondary" onClick={() => setState(null)}>
                Back to the form
              </button>
              <button type="button" className="bug-box__send" onClick={onClose}>
                Done
              </button>
            </div>
          </div>
        ) : state && typeof state === "object" && "number" in state ? (
          <div className="bug-box__sent">
            <p>
              Thank you, your report was sent as{" "}
              <button type="button" className="bug-box__link" onClick={() => openExternal(state.url)}>
                issue #{state.number}
              </button>{" "}
              on RapidOne's GitHub page.
            </p>
            <p>You can follow it there. To add a screenshot, open it and sign in to GitHub.</p>
            <div className="bug-box__buttons">
              <button type="button" className="bug-box__send" onClick={onClose}>
                Done
              </button>
            </div>
          </div>
        ) : (
          <>
            <p className="bug-box__intro">
              {REPORT_RELAY_URL
                ? "Your report goes to RapidOne's public GitHub page, so please don't include anything private. No account needed."
                : "This opens a new report on RapidOne's GitHub page in your browser, filled in for you to check and send. You'll need a free GitHub account. Reports there are public, so please don't include anything private."}
            </p>
            <label className="bug-box__field">
              <span>Short summary</span>
              <input type="text" value={title} maxLength={120} placeholder="e.g. Export stops at 50%" onChange={(e) => setTitle(e.target.value)} autoFocus />
            </label>
            <label className="bug-box__field">
              <span>What happened?</span>
              <textarea rows={4} maxLength={4000} value={what} onChange={(e) => setWhat(e.target.value)} />
            </label>
            <label className="bug-box__field">
              <span>Steps to make it happen (optional)</span>
              <textarea rows={3} maxLength={3000} value={steps} placeholder={"1. Open a folder of RAW files\n2. …"} onChange={(e) => setSteps(e.target.value)} />
            </label>
            <label className="bug-box__field">
              <span>What did you expect? (optional)</span>
              <textarea rows={2} maxLength={1500} value={expected} onChange={(e) => setExpected(e.target.value)} />
            </label>
            {log?.lastUnclean && (
              <p className="bug-box__note">
                RapidOne didn't close normally last time. The app log from that session is added below, to help find out why.
              </p>
            )}
            <div className="bug-box__details">
              <span className="bug-box__details-head">Added to the report (untick to leave out)</span>
              {details.map((d) => (
                <label key={d.key} className="bug-box__check">
                  <input type="checkbox" checked={!off[d.key]} onChange={(e) => setOff((o) => ({ ...o, [d.key]: !e.target.checked }))} />
                  <span className="bug-box__check-label">{d.label}:</span>
                  <span className="bug-box__check-value">{d.value}</span>
                </label>
              ))}
              {log && log.lines.length > 0 && (
                <>
                  <label className="bug-box__check">
                    <input type="checkbox" checked={!off.log} onChange={(e) => setOff((o) => ({ ...o, log: !e.target.checked }))} />
                    <span className="bug-box__check-label">App log:</span>
                    <span className="bug-box__check-value">
                      its last {log.lines.length} lines, with folder and user names hidden{" "}
                      <button type="button" className="bug-box__link" onClick={() => setShowLog((v) => !v)}>
                        {showLog ? "hide" : "show"}
                      </button>
                    </span>
                  </label>
                  {showLog && <pre className="bug-box__log">{log.lines.join("\n")}</pre>}
                </>
              )}
              <div className="bug-box__log-tools">
                <button
                  type="button"
                  className="bug-box__link"
                  disabled={!log?.recent}
                  onClick={() =>
                    void navigator.clipboard.writeText(log?.recent ?? "").then(
                      () => setCopied("copied"),
                      () => setCopied("failed"),
                    )
                  }
                  title="Copies the log's recent part, with folder and user names hidden, to paste into a GitHub comment"
                >
                  Copy the log
                </button>
                <button type="button" className="bug-box__link" onClick={() => void showLogFile().catch(() => undefined)} title="Shows the log file in your file manager">
                  Show the log file
                </button>
                {copied && <span className="bug-box__copied">{copied === "copied" ? "Copied" : "Couldn't copy"}</span>}
              </div>
            </div>
            {state && typeof state === "object" && "error" in state && (
              <p className="bug-box__error">
                {state.error}{" "}
                <button type="button" className="bug-box__link" onClick={openOnGitHub}>
                  Open it on GitHub instead
                </button>
              </p>
            )}
            {!REPORT_RELAY_URL && trimmed && <p className="bug-box__note">Your text is long, so the end of it was cut to fit. You can add the rest on GitHub.</p>}
            <div className="bug-box__buttons">
              <button type="button" className="bug-box__secondary" onClick={onClose}>
                Cancel
              </button>
              <button
                type="button"
                className="bug-box__send"
                onClick={() => void send()}
                disabled={!ready || state === "sending"}
                title={ready ? (REPORT_RELAY_URL ? "Send the report" : "Open the filled-in report on GitHub") : "Say what happened first"}
              >
                {state === "sending" ? "Sending…" : REPORT_RELAY_URL ? "Send report" : "Open on GitHub"}
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
