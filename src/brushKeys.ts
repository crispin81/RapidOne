/**
 * The keys every brush in the app shares (Chris, 29 Nov: "a rule for all brushes to be consistent"),
 * so the Remove, mask and Bokeh brushes (and any new one) behave alike:
 * - [ / ] smaller / larger, a quarter a press;
 * - Shift+[ / Shift+] harder / softer, Feather 10 a press (brushes with a feather);
 * - Space held: the brush steps aside so a drag pans the zoomed photo;
 * - Alt held: the other way (paint / erase); Esc: drops a stroke in progress, then closes.
 * See CLAUDE.md, "Brushes".
 */
import { useEffect, useRef, useState } from "react";

function typing(e: KeyboardEvent): boolean {
  const t = e.target as HTMLElement | null;
  return !!t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.tagName === "SELECT" || t.isContentEditable);
}

/** Every brush's size, screen pixels across, the same on screen at any zoom (Chris, 29 Nov: the
 *  Bokeh and mask brushes were a share of the photo, so zoomed in they couldn't go small). */
export const BRUSH_PX_MIN = 2;
export const BRUSH_PX_MAX = 500;
/** The mask (Layers) brush's starting size. */
export const BRUSH_SIZE_PX = 60;

/** One press of [ or ]: the new size, a quarter smaller or larger, kept within [min, max]. */
export function stepSize(size: number, larger: boolean, min: number, max: number, round = (v: number) => v): number {
  return Math.min(max, Math.max(min, round(size * (larger ? 1.25 : 0.8))));
}

/** [ ] and Shift+[ ] while `active`: `onSize(larger)` and `onFeather(softer)` (left out: no feather). */
export function useBracketKeys(active: boolean, onSize: (larger: boolean) => void, onFeather?: (softer: boolean) => void) {
  const live = useRef({ onSize, onFeather });
  live.current = { onSize, onFeather };
  useEffect(() => {
    if (!active) return;
    const onKey = (e: KeyboardEvent) => {
      if (typing(e) || e.ctrlKey || e.metaKey || e.altKey) return;
      const smaller = e.code === "BracketLeft";
      if (!smaller && e.code !== "BracketRight") return;
      e.preventDefault();
      e.stopImmediatePropagation();
      if (e.shiftKey) live.current.onFeather?.(!smaller);
      else live.current.onSize(!smaller);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [active]);
}

/** Whether Space is held while `active` (and not mid-stroke, `busy`): the brush layer then lets
 *  the pointer through (pointer-events: none) so the viewer's zoom layer underneath pans. */
export function useSpacePan(active: boolean, busy: () => boolean = () => false): boolean {
  const [held, setHeld] = useState(false);
  const busyRef = useRef(busy);
  busyRef.current = busy;
  useEffect(() => {
    if (!active) {
      setHeld(false);
      return;
    }
    const down = (e: KeyboardEvent) => {
      if (e.code !== "Space" || typing(e)) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      if (!busyRef.current()) setHeld(true);
    };
    const up = (e: KeyboardEvent) => {
      if (e.code !== "Space") return;
      e.preventDefault();
      setHeld(false);
    };
    const blur = () => setHeld(false);
    window.addEventListener("keydown", down, true);
    window.addEventListener("keyup", up, true);
    window.addEventListener("blur", blur);
    return () => {
      window.removeEventListener("keydown", down, true);
      window.removeEventListener("keyup", up, true);
      window.removeEventListener("blur", blur);
    };
  }, [active]);
  return held;
}
