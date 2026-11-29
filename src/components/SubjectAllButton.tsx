/**
 * "People mask: all photos" (Chris, 13 Nov): one click gives every photo in the folder a subject
 * mask (photos that have one keep theirs) and finds each subject in the background; its Exposure
 * and Contrast then show in the main panel's People Mask group (Shift+P). Beside Denoise all.
 */

import { useEffect, useRef, useState } from "react";
import { X } from "lucide-react";

/** Head and shoulders, our own drawing, as lucide's icons are drawn (24 x 24, currentColor), so it
 *  sits with the top bar's other icons. */
export function SubjectIcon({ size }: { size: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={2} strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <circle cx="12" cy="8" r="4" fill="currentColor" stroke="none" />
      <path d="M4 21v-1.5A5.5 5.5 0 0 1 9.5 14h5a5.5 5.5 0 0 1 5.5 5.5V21z" fill="currentColor" stroke="none" />
      <rect x="2" y="2" width="20" height="20" rx="3" strokeDasharray="3 2.5" />
    </svg>
  );
}

interface Props {
  /** No folder open, or no photos: nothing to do. */
  disabled: boolean;
  /** "Finding people 42/330" while running, else null. */
  progress: string | null;
  /** How far it is (0-1): the button fills as the Style button does. */
  fraction?: number | null;
  /** Photos in the folder, for the panel's wording. */
  count?: number;
  onApply: () => void;
  /** Stops the run: the × beside the button while it runs. */
  onCancel?: () => void;
}

/** A click opens a small panel saying what it does, with Cancel and Apply, as Denoise all's does
 *  (Chris, 27 Nov: two steps, so a stray click doesn't start it on the whole folder). */
export default function SubjectAllButton({ disabled, progress, fraction = null, count, onApply, onCancel }: Props) {
  const stopping = progress === "Stopping…";
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onDown = (e: PointerEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) setOpen(false);
    };
    window.addEventListener("pointerdown", onDown);
    return () => window.removeEventListener("pointerdown", onDown);
  }, [open]);

  const apply = () => {
    setOpen(false);
    onApply();
  };
  const photos = count == null ? "every photo in this folder" : `all ${count.toLocaleString()} photo${count === 1 ? "" : "s"} in this folder`;

  return (
    <div className="topbar__menu" ref={ref}>
      <button
        type="button"
        className={progress ? "is-on autostyle__button--busy" : undefined}
        disabled={disabled || Boolean(progress)}
        onClick={() => setOpen((o) => !o)}
        title="People mask: all photos. Finds the people in every photo in this folder and adds People Mask Exposure and Contrast to the main panel."
        aria-label="People mask: all photos"
      >
        {/* While it runs, it fills left to right with the progress bars' orange-to-cyan (the Style button's). */}
        {progress && (
          <span
            className={`autostyle__fill${fraction == null ? " autostyle__fill--unknown" : ""}`}
            style={fraction == null ? undefined : { width: `${Math.round(Math.min(1, Math.max(0, fraction)) * 100)}%` }}
            aria-hidden="true"
          />
        )}
        <span className="autostyle__label">
          <SubjectIcon size={14} />
        </span>
        {progress && <span className="autostyle__label">{progress}</span>}
      </button>
      {open && !progress && (
        <div className="topbar__dropdown autostyle__menu denoise__menu" role="menu" onKeyDown={(e) => e.stopPropagation()}>
          <p className="autostyle__heading">People mask: all photos</p>
          <p className="autostyle__hint">
            Masks the people in {photos}, and adds quick People Mask Exposure and Contrast sliders to the main panel.
          </p>
          <div className="autostyle__actions">
            <button type="button" onClick={() => setOpen(false)}>
              Cancel
            </button>
            <button type="button" className="is-primary" onClick={apply}>
              Apply
            </button>
          </div>
        </div>
      )}
      {progress && onCancel && !stopping && (
        <button type="button" className="subject-all__cancel" onClick={onCancel} title="Stop finding people and put every photo back as it was." aria-label="Stop finding people">
          <X size={13} />
        </button>
      )}
    </div>
  );
}
