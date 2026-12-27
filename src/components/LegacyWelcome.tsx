import { useEffect, useState } from "react";
import { APP_NAME, IS_LEGACY } from "../appName";

const SEEN = "rapidone.legacy.welcome";

/** RapidOne Legacy's first launch: what Legacy is for (Chris, 23 Dec). Once only, and never in the standard build. */
export default function LegacyWelcome() {
  const [open, setOpen] = useState(() => {
    try {
      return IS_LEGACY && localStorage.getItem(SEEN) !== "1";
    } catch {
      return IS_LEGACY;
    }
  });
  const close = () => {
    setOpen(false);
    try {
      localStorage.setItem(SEEN, "1");
    } catch {
      // Shown again next time, no harm done.
    }
  };
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopImmediatePropagation();
      close();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [open]);
  if (!open) return null;
  return (
    <div className="about-modal">
      <div className="bug-box bug-box--ask" role="dialog" aria-label={`Welcome to ${APP_NAME}`}>
        <h2 className="bug-box__title">Welcome to {APP_NAME}</h2>
        <p className="bug-box__intro">
          Legacy mode is made for older PCs, so you can get a feel for RapidOne. Some features, mainly the AI tools, may
          run slowly. For the best performance, a PC upgrade is highly recommended.
        </p>
        <div className="bug-box__buttons">
          <button type="button" className="bug-box__send" autoFocus onClick={close}>
            Got it
          </button>
        </div>
      </div>
    </div>
  );
}
