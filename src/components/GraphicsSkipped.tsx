import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { renderStatus, type RenderStatus } from "../api";
import { isStreaming } from "../streamHost";

/** Said once per run (a development copy's page reload doesn't say it again). */
const TOLD_KEY = "rapidone.graphicsSkippedTold";

/**
 * The graphics driver crashed as RapidOne tried it, so that way of using the card is skipped (the
 * engine's gpu/check.rs): what happened and what's used instead, once, when it's found out. The GPU
 * menu goes on saying it. `hold`: something else is up (the question after a crash), so wait.
 */
export default function GraphicsSkipped({ hold }: { hold: boolean }) {
  const [text, setText] = useState<string | null>(null);
  useEffect(() => {
    // A streamed tablet can't choose GPU: the computer itself says it.
    if (isStreaming) return;
    const take = (s: RenderStatus) => {
      if (!s.skippedNew || !s.skipped) return;
      try {
        if (sessionStorage.getItem(TOLD_KEY) === s.skipped) return;
        sessionStorage.setItem(TOLD_KEY, s.skipped);
      } catch {
        // No storage: said again after a reload.
      }
      setText(s.skipped);
    };
    const off = listen<RenderStatus>("render-status", (e) => take(e.payload));
    // Read once it's listening: it may have been found out before the page loaded.
    void off.then(() => renderStatus().then(take, () => undefined));
    return () => void off.then((f) => f());
  }, []);
  const shown = text !== null && !hold;
  useEffect(() => {
    if (!shown) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopImmediatePropagation();
      setText(null);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [shown]);
  if (!shown) return null;
  return (
    <div className="about-modal" onClick={() => setText(null)}>
      <div className="bug-box bug-box--ask" role="dialog" aria-label="Graphics card" onClick={(e) => e.stopPropagation()}>
        <h2 className="bug-box__title">Graphics card</h2>
        <p className="bug-box__intro">
          {text} The graphics card is tested again when its driver or RapidOne is updated, or when you choose GPU in the GPU menu at the top.
        </p>
        <div className="bug-box__buttons">
          <button type="button" className="bug-box__send" autoFocus onClick={() => setText(null)}>
            OK
          </button>
        </div>
      </div>
    </div>
  );
}
