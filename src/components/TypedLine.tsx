import { useEffect, useState } from "react";

/** The home terminal's typing speed (TerminalPrompt's CHAR_MS). */
const CHAR_MS = 21;

/**
 * A line that types itself out like the home screen's terminal (Chris, 30 Nov: the stacking readout
 * too), a block cursor on it while it types (and after, with `cursor`). New text types out afresh.
 */
export default function TypedLine({ text, className, title, cursor }: { text: string; className?: string; title?: string; cursor?: boolean }) {
  const reduced = typeof window !== "undefined" && window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
  const [n, setN] = useState(reduced ? text.length : 0);
  useEffect(() => {
    setN(reduced ? text.length : 0);
  }, [text, reduced]);
  useEffect(() => {
    if (n >= text.length) return;
    const t = window.setTimeout(() => setN((k) => k + 1), CHAR_MS);
    return () => window.clearTimeout(t);
  }, [n, text]);
  const typing = n < text.length;
  return (
    <div className={`terminal__line${className ? ` ${className}` : ""}`} title={title}>
      {text.slice(0, n)}
      {(typing || cursor) && <span className={`terminal__cursor${typing ? "" : " terminal__cursor--blink"}`} aria-hidden="true" />}
    </div>
  );
}
