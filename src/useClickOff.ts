import { useEffect, useRef } from "react";

/**
 * Clicking off a panel over the photo closes it, as a pop-up would (Chris, 7-8 Dec): one shared
 * behaviour for every such panel in Edit, photography and astro alike (TIF Layers, Masks).
 *
 * While `open`, a press anywhere that isn't inside one of `keep` (CSS selectors: the panel itself,
 * its button, and whatever else works with it) calls `close`. A left press only, and not while
 * Space is held (Space + drag pans the zoomed photo).
 */
export function useClickOff(open: boolean, close: () => void, keep: readonly string[]) {
  const closeRef = useRef(close);
  closeRef.current = close;
  const keepKey = keep.join(",");
  useEffect(() => {
    if (!open) return;
    let space = false;
    const key = (e: KeyboardEvent) => {
      if (e.code === "Space") space = e.type === "keydown";
    };
    const down = (e: PointerEvent) => {
      if (e.button !== 0 || space) return;
      const t = e.target as Element | null;
      if (!t?.closest) return;
      if (t.closest(keepKey)) return;
      closeRef.current();
    };
    document.addEventListener("pointerdown", down, true);
    window.addEventListener("keydown", key, true);
    window.addEventListener("keyup", key, true);
    return () => {
      document.removeEventListener("pointerdown", down, true);
      window.removeEventListener("keydown", key, true);
      window.removeEventListener("keyup", key, true);
    };
  }, [open, keepKey]);
}
