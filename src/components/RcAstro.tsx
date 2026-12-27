import { useCallback, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Loader2 } from "lucide-react";
import { open } from "@tauri-apps/plugin-dialog";
import { rcastroCheck, rcastroConnect, rcastroPick, rcastroStatus, type RcStatus, type RcTool } from "../api";
import { IS_MAC } from "../macKeys";
import { openExternal } from "../openExternal";

/**
 * RC Astro's tools in Stretch (Chris, 25 Dec): a tiny RC button in the top right corner of Noise, Stars and Deblur
 * swaps that group's tool for RC Astro's, each connected on its own (not everyone buys every tool); clicked again it
 * goes back to RapidOne's own, whose settings were never touched. Not on Grad remove: GradientXTerminator only exists
 * for Photoshop and Affinity Photo, so no other program can run it.
 */
export const RC_TOOLS: Record<string, { tool: RcTool; name: string; ours: string; does: string }> = {
  Noise: { tool: "nxt", name: "NoiseXTerminator", ours: "GraXpert", does: "takes out the noise" },
  Stars: { tool: "sxt", name: "StarXTerminator", ours: "StarNet 2", does: "separates the stars from the nebula" },
  Deblur: { tool: "bxt", name: "BlurXTerminator", ours: "RapidOne's own Deblur", does: "sharpens the stars and the nebula" },
};

const RC_SITE = "https://www.rc-astro.com";
/** Where RC Astro's own installers are, behind the user's sign-in there: they have no download an app can fetch itself (the direct links on
 * their developer pages were gone on 25 Dec). */
const RC_ACCOUNT = "https://www.rc-astro.com/account/";
const SYSTEM = IS_MAC ? "macOS" : /Windows/.test(navigator.userAgent) ? "Windows" : "Linux";
/** How often the open dialog looks whether it's been installed. */
const LOOK_MS = 3000;

/** Whether an error is one of RC Astro's tools not running (rcastro.rs, `failed`). */
export const isRcProblem = (message: string) => message.includes("Press RC in the group");

export function RcButton({ group, on, busy, onClick }: { group: string; on: boolean; busy: boolean; onClick: () => void }) {
  const t = RC_TOOLS[group];
  return (
    <button
      type="button"
      className={`mini-btn rc-btn${on ? " mini-btn--on" : ""}`}
      disabled={busy}
      aria-pressed={on}
      aria-label={`Use RC Astro's ${t.name}`}
      title={
        on
          ? `${t.name} is on. Click to go back to ${t.ours}, with its settings as you left them (X in this panel)`
          : `Use RC Astro's ${t.name} here in place of ${t.ours}. It's a paid tool: the first time, you connect your own licence (X in this panel)`
      }
      onPointerDown={(e) => e.stopPropagation()}
      onClick={(e) => {
        if (e.detail > 0) e.currentTarget.blur();
        onClick();
      }}
    >
      {busy ? <Loader2 size={10} className="spin" /> : "RC"}
    </button>
  );
}

/** Connects one tool: what's missing, one step at a time. `first`: what was found when RC was clicked. */
export function RcConnectDialog({ group, first, onReady, onClose }: { group: string; first: RcStatus; onReady: () => void; onClose: () => void }) {
  const { tool, name, ours, does } = RC_TOOLS[group];
  const [status, setStatus] = useState(first);
  const [busy, setBusy] = useState<string | null>(null);
  const [code, setCode] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  // (Kept in a ref: the panel re-rendering mustn't start the wait below again.)
  const done = useRef(onReady);
  done.current = onReady;

  const ask = useCallback(
    async (what: string, f: () => Promise<RcStatus>) => {
      setBusy(what);
      setProblem(null);
      try {
        const s = await f();
        if (s.state === "ready") done.current();
        else setStatus(s);
      } catch (e) {
        setProblem(String(e));
      } finally {
        setBusy(null);
      }
    },
    [],
  );
  // Not connected: whether the account owns it already (then no code is needed), asked of RC Astro once.
  useEffect(() => {
    if (first.state === "unlicensed") void ask(`Asking RC Astro about ${name}…`, () => rcastroCheck(tool));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Not installed (or too old) yet: noticed by itself once it is, then straight on to the licence. A half-finished install answers with an
  // error, so that's no answer yet.
  const waiting = !busy && (status.state === "missing" || status.state === "old");
  useEffect(() => {
    if (!waiting) return;
    let stop = false;
    let timer = 0;
    const look = async () => {
      const s = await rcastroStatus(tool).catch(() => null);
      if (stop) return;
      if (!s || s.state === "error" || s.state === "missing" || s.state === status.state) timer = window.setTimeout(look, LOOK_MS);
      else if (s.state === "unlicensed") void ask(`Asking RC Astro about ${name}…`, () => rcastroCheck(tool));
      else if (s.state === "ready") done.current();
      else setStatus(s);
    };
    timer = window.setTimeout(look, LOOK_MS);
    return () => {
      stop = true;
      window.clearTimeout(timer);
    };
  }, [waiting, status.state, tool, name, ask]);

  const again = () => void ask(`Looking for ${name}…`, () => rcastroStatus(tool));
  const connect = () => {
    const c = code.trim();
    if (!c) return;
    setCode("");
    void ask(`Connecting ${name}…`, () => rcastroConnect(tool, c));
  };
  const find = async () => {
    const p = await open({ multiple: false, directory: false, title: "RC Astro's program (rc-astro)" });
    if (typeof p !== "string") return;
    await ask(`Looking for ${name}…`, async () => {
      await rcastroPick(p);
      return rcastroStatus(tool);
    });
  };
  const link = (label: string, run: () => void, title?: string) => (
    <button type="button" className="terminal__alt" onClick={run} title={title}>
      {`> ${label}`}
    </button>
  );
  const main = (label: string, run: () => void, disabled = false) => (
    <button type="button" className="terminal__prompt" onClick={run} disabled={disabled}>
      {`> ${label}`}
    </button>
  );
  const s = status.state;
  return createPortal(
    <div
      className="starnet-dialog"
      role="dialog"
      aria-modal="true"
      aria-label={`Connect ${name}`}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Escape") onClose();
      }}
    >
      <div className="starnet-dialog__box terminal">
        <div className="terminal__line terminal__line--title">{`CONNECT // ${name}`}</div>
        {busy ? (
          <>
            <p>
              <Loader2 size={13} className="spin" /> {busy}
            </p>
            <div className="starnet-dialog__actions">{link("cancel", onClose)}</div>
          </>
        ) : (
          <>
            {s === "missing" && (
              <>
                <p>
                  <b>{name}</b> {does}. It's one of RC Astro's paid tools, by Russell Croman, and isn't part of RapidOne.
                </p>
                <p>
                  RC Astro's program isn't on this computer yet. Download it from your account at rc-astro.com (sign in, then pick {SYSTEM}) and
                  run its installer. RapidOne notices when it's installed and goes on to your licence.
                </p>
                <p>One program runs all their tools. No licence yet? You can buy one or start a free trial there.</p>
                <div className="starnet-dialog__actions">
                  {main("open the download page", () => openExternal(RC_ACCOUNT))}
                  {link("buy or try", () => openExternal(RC_SITE), "Opens rc-astro.com")}
                  {link("find it myself", () => void find(), "Pick the rc-astro program where you put it")}
                  {link("not now", onClose)}
                </div>
              </>
            )}
            {s === "old" && (
              <>
                <p>RC Astro's program on this computer is too old for RapidOne to connect {name}. Install their latest one from your account at rc-astro.com; RapidOne notices when it's there.</p>
                <div className="starnet-dialog__actions">
                  {main("open the download page", () => openExternal(RC_ACCOUNT))}
                  {link("look again", again)}
                  {link("not now", onClose)}
                </div>
              </>
            )}
            {s === "unlicensed" && (
              <>
                <p>
                  Enter the activation code from your RC Astro account to connect <b>{name}</b>. It goes straight to RC Astro's own program; RapidOne
                  doesn't keep it.
                </p>
                <p>RC Astro's code covers every tool you own, so your other tools won't ask for it again.</p>
                {status.message && <p className="rc-connect__said">RC Astro says: {status.message}</p>}
                <input
                  type="text"
                  className="testing-access__input"
                  value={code}
                  autoFocus
                  spellCheck={false}
                  autoComplete="off"
                  onChange={(e) => setCode(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") connect();
                  }}
                  aria-label="RC Astro activation code"
                />
                <div className="starnet-dialog__actions">
                  {main("connect", connect, !code.trim())}
                  {link("get my code", () => openExternal(status.codeUrl ?? RC_SITE), "Opens your RC Astro account page")}
                  {link("not now", onClose)}
                </div>
              </>
            )}
            {s === "owned" && (
              <>
                <p>
                  You own <b>{name}</b>. Connect it on this computer?
                </p>
                {status.message && <p className="rc-connect__said">RC Astro says: {status.message}</p>}
                <div className="starnet-dialog__actions">
                  {main("connect", () => void ask(`Connecting ${name}…`, () => rcastroConnect(tool, null)))}
                  {link("not now", onClose)}
                </div>
              </>
            )}
            {s === "error" && (
              <>
                <p className="stack-run__line--rejected">{status.message ?? "RC Astro's program didn't answer."}</p>
                <div className="starnet-dialog__actions">
                  {main("look again", again)}
                  {link("not now", onClose)}
                </div>
              </>
            )}
            {problem && <p className="stack-run__line--rejected">{problem}</p>}
            <p className="rc-connect__said">Until it's connected, {group} stays on {ours}.</p>
          </>
        )}
      </div>
    </div>,
    document.body,
  );
}
